#define pr_fmt(fmt) KBUILD_MODNAME ": " fmt

#include <linux/cpumask.h>
#include <linux/gfp.h>
#include <linux/hrtimer.h>
#include <linux/jiffies.h>
#include <linux/kallsyms.h>
#include <linux/kobject.h>
#include <linux/kprobes.h>
#include <linux/math64.h>
#include <linux/mm.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/percpu.h>
#include <linux/sched.h>
#include <linux/sched/stat.h>
#include <linux/sysfs.h>
#include <linux/timekeeping.h>
#include <linux/timer.h>
#include <linux/tracepoint.h>
#include <asm/io.h>
#include <asm/irq_regs.h>
#include <asm/ptrace.h>
#include <asm/tsc.h>

#include "split.h"

/*
 * A machine on two workers, as init says in /sys/kernel/virtax: "split" while
 * it is on two, and "lent", its processors that are on the other one now.
 * Whatever processors have in common crosses between the workers then, a page
 * at a time, and the kernel has a great deal in common on every tick. The vmm
 * has the processors that are away tick seldom, and this has it lose nothing
 * by that:
 *
 * - On a tick, ten times a second for each program, the kernel has the
 *   program's thread look at every processor the machine has, for the numbers
 *   it gives the program's threads by processor (task_mm_cid_work). On one
 *   worker that is nothing; on two a program that does nothing but compute
 *   waits for these pages for most of its time. The scan only packs the
 *   numbers closer together, so it is put off while the machine is split.
 * - A processor that ticks seldom finds its other timers due late, and gives a
 *   program that waits for its turn there none. So this says when the next
 *   timer is, and when such a program is to have had its turn, and the vmm has
 *   the processor tick then.
 * - Each tick of a processor at home is counted, by whether it found it in a
 *   program or in the kernel, and each time it goes from one thread to
 *   another. A program that computes gains by running on the other worker; one
 *   that keeps the kernel busy, whose memory all processors share, or that
 *   sleeps and wakes all along, loses. The vmm judges by that whom to send.
 * - One processor's ticks move the time on for all, a thousand times a second,
 *   and write three pages that every processor reads whenever it is in the
 *   kernel. One that is away waits for them anew each time. So while some are
 *   away nobody has that duty. The kernel sees to it that the time does not
 *   stand still for that: whoever finds it so at five ticks in a row moves it on
 *   by all of them. What time it is stays exact, as that is read from the
 *   processor's count.
 *
 * All of it hangs on tracepoints: what the scheduler says of a thread's load
 * (pelt_se), which it does on each tick before it looks whether a scan is due,
 * the setting of timers, the waking of threads, and the switches. On none while
 * the machine is whole.
 */

struct virtax_wheel {
	u64 due[16];
	u32 many;
};

bool virtax_guest_puts_off(u64 now, u64 *next, u64 second);
void virtax_guest_ticked(struct virtax_page *page, u32 cpu, bool user);
void virtax_guest_switched(struct virtax_page *page, u32 cpu);
void virtax_guest_timers_at(struct virtax_page *page, u64 frame);
void virtax_guest_pages_at(struct virtax_page *page, u64 first, u64 how);
void virtax_guest_wheel_adds(struct virtax_wheel *wheel, u64 at);
u64 virtax_guest_wheel_next(struct virtax_wheel *wheel, u64 now);

static DEFINE_MUTEX(splitting);
static bool split;
static struct cpumask lent;
static struct virtax_page *page;

/*
 * When each processor's next timer is due, by its count of time: 0 for none.
 * Each has a page of its own, that workers which have different ones wait for
 * nothing of each other's.
 */
static u64 *dues;
#define VIRTAX_DUES_SIZE ((size_t)nr_cpu_ids * PAGE_SIZE)

static u64 *due_of(unsigned int cpu)
{
	return dues + cpu * (PAGE_SIZE / sizeof(u64));
}

static DEFINE_PER_CPU(struct virtax_wheel, wheels);
static DEFINE_PER_CPU(raw_spinlock_t, wheel_locks);

/* Two of the kernel's own timers, told from the others by name: modules have none for them. */
static void *tick, *deadline;

static bool is_called(const struct hrtimer *timer, const char *called, void **known)
{
	void *function = (void *)ACCESS_PRIVATE(timer, function);
	char name[KSYM_SYMBOL_LEN];

	if (READ_ONCE(*known))
		return function == *known;
	sprint_symbol_no_offset(name, (unsigned long)function);
	if (strcmp(name, called))
		return false;
	WRITE_ONCE(*known, function);
	return true;
}

static bool is_tick(const struct hrtimer *timer)
{
	return is_called(timer, "tick_nohz_handler", &tick);
}

/*
 * Whether the timer may wait for the next tick, whenever that is: the one by
 * which each processor sees once a second that its real-time threads left the
 * others a twentieth of it. It is late by as much as they are.
 */
static bool may_wait(const struct hrtimer *timer)
{
	return is_called(timer, "dl_task_timer", &deadline) &&
	       container_of(timer, struct sched_dl_entity, dl_timer)->dl_server;
}

/* Which processor's ticks move the time on for all: NULL if it is not known. No processor has the last number. */
static int *timekeeper;
#define VIRTAX_NOBODY INT_MAX

/*
 * Kprobes look a name up before they see that this one is no place in the code
 * to stop at, and leave where it is.
 */
static int *find_timekeeper(void)
{
	struct kprobe probe = { .symbol_name = "tick_do_timer_cpu", .flags = KPROBE_FLAG_DISABLED };

	if (register_kprobe(&probe) != -EINVAL)
		return NULL;
	return (int *)probe.addr;
}

/* On a tick at home while any are lent, or once none is. */
static void keep_time(unsigned int cpu, bool any_lent)
{
	int keeper;

	if (!timekeeper)
		return;
	keeper = READ_ONCE(*timekeeper);
	if (any_lent && keeper >= 0 && keeper != VIRTAX_NOBODY)
		WRITE_ONCE(*timekeeper, VIRTAX_NOBODY);
	else if (!any_lent && keeper == VIRTAX_NOBODY)
		WRITE_ONCE(*timekeeper, cpu);
}

/*
 * How long a thread has a lent processor while others wait for it. What ends
 * its turn is a tick, so one is said to be due for as long as somebody waits:
 * soon, when one that slept may be among them, and later among those that all
 * compute, as each tick there costs several of the kernel's pages. One that
 * computes alone is left alone.
 */
#define VIRTAX_SHORT_TURN (3 * (s64)NSEC_PER_MSEC)
#define VIRTAX_TURN (15 * (s64)NSEC_PER_MSEC)

/* The count of time `ns` from now: a minute from now for any later. */
static u64 count_in(s64 ns)
{
	ns = clamp_t(s64, ns, 0, 60 * (s64)NSEC_PER_SEC);
	return rdtsc() + mul_u64_u32_div(ns, tsc_khz, NSEC_PER_MSEC);
}

/* A timer was set: one that was said and is past says nothing of those after it. */
static void is_due(unsigned int cpu, u64 at)
{
	u64 known;

	if (cpu >= nr_cpu_ids)
		return;
	known = READ_ONCE(*due_of(cpu));
	if (!known || at < known || known < rdtsc())
		WRITE_ONCE(*due_of(cpu), at);
}

/*
 * A lent processor's tick is about to be set again: its queue of timers, whose
 * lock is held, has all the others.
 */
static void say_next(struct hrtimer_cpu_base *base)
{
	unsigned int cpu = base->cpu;
	s64 now = ktime_get_ns(), next = S64_MAX;
	unsigned long flags;
	u64 wheel;
	int at;

	for (at = 0; at < HRTIMER_MAX_CLOCK_BASES; at++) {
		struct timerqueue_node *node = timerqueue_getnext(&base->clock_base[at].active);

		while (node && may_wait(container_of(node, struct hrtimer, node)))
			node = timerqueue_iterate_next(node);
		if (node)
			next = min(next, ktime_to_ns(ktime_sub(node->expires,
							       base->clock_base[at].offset)));
	}
	raw_spin_lock_irqsave(per_cpu_ptr(&wheel_locks, cpu), flags);
	wheel = virtax_guest_wheel_next(per_cpu_ptr(&wheels, cpu), jiffies);
	raw_spin_unlock_irqrestore(per_cpu_ptr(&wheel_locks, cpu), flags);
	if (wheel)
		next = min(next, now + (s64)(wheel - jiffies) * TICK_NSEC);
	if (cpu == smp_processor_id() && !is_idle_task(current) && !single_task_running())
		next = min(next, now + VIRTAX_TURN);
	WRITE_ONCE(*due_of(cpu), next == S64_MAX ? 0 : count_in(next - now));
}

static void on_load(void *data, struct sched_entity *entity)
{
	unsigned int cpu = smp_processor_id();
	struct pt_regs *regs;

#ifdef CONFIG_SCHED_MM_CID
	struct mm_struct *mm = current->mm;

	if (mm && !(current->flags & PF_KTHREAD)) {
		u64 next = READ_ONCE(mm->mm_cid_next_scan);

		if (virtax_guest_puts_off(jiffies, &next, HZ))
			WRITE_ONCE(mm->mm_cid_next_scan, next);
	}
#endif
	if (!in_hardirq() || cpumask_test_cpu(cpu, &lent))
		return;
	keep_time(cpu, !cpumask_empty(&lent));
	regs = get_irq_regs();
	if (regs)
		virtax_guest_ticked(page, cpu, user_mode(regs));
}

static void on_hrtimer(void *data, struct hrtimer *timer, enum hrtimer_mode mode, bool was_armed)
{
	struct hrtimer_cpu_base *base = timer->base->cpu_base;

	if (!cpumask_test_cpu(base->cpu, &lent))
		return;
	if (is_tick(timer))
		say_next(base);
	else if (!may_wait(timer))
		is_due(base->cpu,
		       count_in(ktime_to_ns(ktime_sub(hrtimer_get_expires(timer), timer->base->offset)) -
				ktime_get_ns()));
}

static void on_timer(void *data, struct timer_list *timer, unsigned long expiry)
{
	unsigned int cpu = timer->flags & TIMER_CPUMASK;
	unsigned long flags;

	if (cpu >= nr_cpu_ids || !cpumask_test_cpu(cpu, &lent))
		return;
	/* One that may wait until the processor is awake may wait for its tick. */
	if (timer->flags & TIMER_DEFERRABLE)
		return;
	raw_spin_lock_irqsave(per_cpu_ptr(&wheel_locks, cpu), flags);
	virtax_guest_wheel_adds(per_cpu_ptr(&wheels, cpu), expiry);
	raw_spin_unlock_irqrestore(per_cpu_ptr(&wheel_locks, cpu), flags);
	is_due(cpu, count_in((s64)(expiry - jiffies) * TICK_NSEC));
}

static void on_wakeup(void *data, struct task_struct *woken)
{
	unsigned int cpu = task_cpu(woken);

	if (cpumask_test_cpu(cpu, &lent))
		is_due(cpu, count_in(VIRTAX_SHORT_TURN));
}

static void on_switch(void *data, bool preempt, struct task_struct *before,
		      struct task_struct *after, unsigned int state)
{
	unsigned int cpu = smp_processor_id();

	if (!cpumask_test_cpu(cpu, &lent))
		virtax_guest_switched(page, cpu);
	else if (!is_idle_task(after) && !single_task_running())
		is_due(cpu, count_in(preempt ? VIRTAX_TURN : VIRTAX_SHORT_TURN));
}

/* The kernel has these and gives modules no name for them. */
static struct {
	const char *name;
	void *probe;
	struct tracepoint *point;
} hooks[] = {
	{ "pelt_se_tp", on_load },
	{ "hrtimer_start", on_hrtimer },
	{ "timer_start", on_timer },
	{ "sched_wakeup", on_wakeup },
	{ "sched_wakeup_new", on_wakeup },
	{ "sched_switch", on_switch },
};

static void find(struct tracepoint *point, void *data)
{
	int at;

	for (at = 0; at < ARRAY_SIZE(hooks); at++)
		if (!strcmp(point->name, hooks[at].name))
			hooks[at].point = point;
}

static void unhang(void)
{
	int at;

	for (at = 0; at < ARRAY_SIZE(hooks); at++)
		if (hooks[at].point)
			tracepoint_probe_unregister(hooks[at].point, hooks[at].probe, NULL);
	tracepoint_synchronize_unregister();
}

static int hang(void)
{
	int at, error = 0;

	for (at = 0; at < ARRAY_SIZE(hooks) && !error; at++)
		if (hooks[at].point)
			error = tracepoint_probe_register(hooks[at].point, hooks[at].probe, NULL);
	if (error)
		unhang();
	return error;
}

static int set_split(bool now)
{
	int error = 0;

	mutex_lock(&splitting);
	if (now && !split)
		error = hang();
	else if (!now && split)
		unhang();
	/* No tick tells any more. */
	if (!now)
		keep_time(raw_smp_processor_id(), false);
	if (!error)
		split = now;
	mutex_unlock(&splitting);
	return error;
}

static ssize_t split_show(struct kobject *object, struct kobj_attribute *attribute, char *buffer)
{
	return sysfs_emit(buffer, "%d\n", READ_ONCE(split));
}

static ssize_t split_store(struct kobject *object, struct kobj_attribute *attribute,
			   const char *buffer, size_t count)
{
	bool now;
	int error = kstrtobool(buffer, &now);

	if (!error)
		error = set_split(now);
	return error ? error : count;
}

static ssize_t lent_show(struct kobject *object, struct kobj_attribute *attribute, char *buffer)
{
	ssize_t length;

	mutex_lock(&splitting);
	length = sysfs_emit(buffer, "%*pbl\n", cpumask_pr_args(&lent));
	mutex_unlock(&splitting);
	return length;
}

static ssize_t lent_store(struct kobject *object, struct kobj_attribute *attribute,
			  const char *buffer, size_t count)
{
	cpumask_var_t now;
	int error;

	if (!zalloc_cpumask_var(&now, GFP_KERNEL))
		return -ENOMEM;
	error = cpulist_parse(buffer, now);
	if (!error) {
		mutex_lock(&splitting);
		cpumask_copy(&lent, now);
		mutex_unlock(&splitting);
	}
	free_cpumask_var(now);
	return error ? error : count;
}

static struct kobj_attribute split_attribute = __ATTR(split, 0600, split_show, split_store);
static struct kobj_attribute lent_attribute = __ATTR(lent, 0600, lent_show, lent_store);

int virtax_split_init(struct kobject *directory, struct virtax_page *shared)
{
	unsigned int cpu;
	int error;

	page = shared;
	dues = alloc_pages_exact(VIRTAX_DUES_SIZE, GFP_KERNEL | __GFP_ZERO);
	if (!dues)
		return -ENOMEM;
	for_each_possible_cpu(cpu)
		raw_spin_lock_init(per_cpu_ptr(&wheel_locks, cpu));
	for_each_kernel_tracepoint(find, NULL);
	timekeeper = find_timekeeper();
	error = sysfs_create_file(directory, &split_attribute.attr);
	if (!error)
		error = sysfs_create_file(directory, &lent_attribute.attr);
	if (error) {
		free_pages_exact(dues, VIRTAX_DUES_SIZE);
		return error;
	}
	virtax_guest_timers_at(page, virt_to_phys(dues) >> PAGE_SHIFT);
	virtax_guest_pages_at(page, (unsigned long)pfn_to_page(0),
			      sizeof(struct page) | offsetof(struct page, mapping) << 8 |
				      offsetof(struct page, compound_head) << 16 |
				      offsetof(struct page, page_type) << 24 |
				      (u64)offsetof(struct page, private) << 32 | (u64)PGTY_buddy << 40);
	return 0;
}

/* Once its files are gone: nobody sets it any more. */
void virtax_split_exit(void)
{
	set_split(false);
	virtax_guest_timers_at(page, 0);
	free_pages_exact(dues, VIRTAX_DUES_SIZE);
}
