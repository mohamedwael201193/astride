#define pr_fmt(fmt) KBUILD_MODNAME ": " fmt

#include <linux/cpumask.h>
#include <linux/gfp.h>
#include <linux/hrtimer.h>
#include <linux/irq_work.h>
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
#include <linux/sched/task.h>
#include <linux/sysfs.h>
#include <linux/timekeeping.h>
#include <linux/timer.h>
#include <linux/tracepoint.h>
#include <linux/workqueue.h>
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
 * - What a thread does in the kernel is slow on another worker, and a program
 *   that begins does little else. A kernel has an idle processor take over what
 *   waits for another one, whatever that is. So those that are away do not look
 *   for anything (the vmm lets them sleep, and has the kernel not look at once
 *   when one falls idle), and this sends them what is worth it: a thread that
 *   computes and takes turns with another such on a processor at home. One that
 *   does not compute and sleeps on a lent processor wakes at home. And one that
 *   computes, but uses what others change all along, is brought home when the
 *   vmm sees that it waits for pages, and stays there for a while.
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
void virtax_guest_places(struct virtax_page *page, bool does);
int virtax_guest_takes_free(struct virtax_page *page);
bool virtax_guest_computes(u64 user, u64 in_kernel, u64 ran, u64 slept);
bool virtax_guest_asks_home(struct virtax_page *page, u64 *seen);
bool virtax_guest_comes_home(struct virtax_page *page, u32 cpu);
u64 virtax_guest_stays_for(u64 had, u64 since, u64 second);

static DEFINE_MUTEX(splitting);
static bool split;
static struct cpumask lent;
static struct virtax_page *page;

/*
 * When each processor's next timer is due, and when the turn of what it runs
 * ends, by its count of time: 0 for none. Each has a page of its own, that
 * workers which have different ones wait for nothing of each other's.
 */
struct virtax_due {
	u64 timer;
	u64 turn;
};

static void *dues;
#define VIRTAX_DUES_SIZE ((size_t)nr_cpu_ids * PAGE_SIZE)

static struct virtax_due *due_of(unsigned int cpu)
{
	return dues + cpu * PAGE_SIZE;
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
 * soon, when one was woken that did not take over at once, and else late, as
 * each tick there costs dozens of the kernel's pages, and those that wait there
 * compute. One that computes alone is left alone.
 */
#define VIRTAX_SHORT_TURN (3 * (s64)NSEC_PER_MSEC)
#define VIRTAX_TURN (100 * (s64)NSEC_PER_MSEC)

/* The count of time `ns` from now: a minute from now for any later. */
static u64 count_in(s64 ns)
{
	ns = clamp_t(s64, ns, 0, 60 * (s64)NSEC_PER_SEC);
	return rdtsc() + mul_u64_u32_div(ns, tsc_khz, NSEC_PER_MSEC);
}

/* One more is due: one that was said and is past says nothing of those after it. */
static void is_due(u64 *due, u64 at)
{
	u64 known = READ_ONCE(*due);

	if (!known || at < known || known < rdtsc())
		WRITE_ONCE(*due, at);
}

/*
 * Something takes over this processor, or goes on with it after a tick: its turn
 * is a whole one, whatever was said before. It has no end if nobody waits.
 */
static void begin_turn(unsigned int cpu, const struct task_struct *thread)
{
	WRITE_ONCE(due_of(cpu)->turn, is_idle_task(thread) || single_task_running() ?
					      0 : count_in(VIRTAX_TURN));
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
	WRITE_ONCE(due_of(cpu)->timer, next == S64_MAX ? 0 : count_in(next - now));
	if (cpu == smp_processor_id())
		begin_turn(cpu, current);
}

/*
 * The threads that were brought home, each until when it stays: found by its
 * number, and forgotten once another with the like comes. One may have ended:
 * where it was only tells it from others. Written by one work alone.
 */
static struct virtax_stay {
	const struct task_struct *thread;
	unsigned long until, length;
} stays[256];

static struct virtax_stay *stay_of(const struct task_struct *thread)
{
	return &stays[(unsigned int)thread->pid % ARRAY_SIZE(stays)];
}

static bool stays_home(const struct task_struct *thread)
{
	const struct virtax_stay *stay = stay_of(thread);

	return READ_ONCE(stay->thread) == thread && time_before(jiffies, READ_ONCE(stay->until));
}

static bool computes(const struct task_struct *thread)
{
	return !(thread->flags & PF_KTHREAD) && !stays_home(thread) &&
	       virtax_guest_computes(READ_ONCE(thread->utime), READ_ONCE(thread->stime),
				     READ_ONCE(thread->se.sum_exec_runtime),
				     READ_ONCE(thread->nvcsw));
}

/*
 * The last thread that computes which a processor's ticks found, and until when
 * two of them take turns there. The thread may have ended: it is only told from
 * others by where it is.
 */
struct virtax_turns {
	const struct task_struct *last;
	unsigned long seen, until;
};

#define VIRTAX_TURNS_WITHIN (HZ / 20)

static DEFINE_PER_CPU(struct virtax_turns, turns);

/* A thread that is to go from a processor at home to a lent one. */
struct virtax_way {
	struct task_struct *thread;
	unsigned int to;
};

static DEFINE_PER_CPU(struct virtax_way, ways);

/*
 * When one was last sent to each: until it is there and at work, the vmm may
 * still say that the processor is free.
 */
#define VIRTAX_SENT_WITHIN (HZ / 2)
static unsigned long sent[256];

/*
 * And when the last one went anywhere: what it needs goes after it, a page at a
 * time, and several at once would have everybody wait. By then it has the most.
 */
#define VIRTAX_SENT_EVERY (HZ / 8)
static unsigned long sent_last;

/*
 * A tick tells of a thread's load with the lock of its processor's queue held,
 * which waking a worker and moving a thread take as well: that is done right
 * after the tick, by the first of these, and by a worker.
 */
static void on_asked(struct irq_work *asked);
static DEFINE_IRQ_WORK(asked_by_tick, on_asked);

/* The thread runs here, in a tick. */
static void go_away(struct task_struct *thread)
{
	struct virtax_way *way = this_cpu_ptr(&ways);
	int to;

	if (READ_ONCE(way->thread) || time_before(jiffies, READ_ONCE(sent_last) + VIRTAX_SENT_EVERY))
		return;
	to = virtax_guest_takes_free(page);
	if (to < 0 || to >= ARRAY_SIZE(sent) || !cpumask_test_cpu(to, &lent) ||
	    !cpumask_test_cpu(to, thread->cpus_ptr) ||
	    time_before(jiffies, sent[to] + VIRTAX_SENT_WITHIN))
		return;
	sent[to] = jiffies;
	WRITE_ONCE(sent_last, jiffies);
	way->to = to;
	/* Whoever moves it lets go of it. */
	smp_store_release(&way->thread, get_task_struct(thread));
	irq_work_queue(&asked_by_tick);
}

/* A tick found this one in its program, on a processor at home. */
static void take_turns(struct task_struct *thread)
{
	struct virtax_turns *here = this_cpu_ptr(&turns);

	if (!computes(thread))
		return;
	if (here->last && here->last != thread && time_before(jiffies, here->seen + VIRTAX_TURNS_WITHIN))
		here->until = jiffies + VIRTAX_TURNS_WITHIN;
	here->last = thread;
	here->seen = jiffies;
	if (time_before(jiffies, here->until))
		go_away(thread);
}

/*
 * A thread that is about to sleep on a lent processor is to wake at home, where
 * it may run at all: the kernel begins to look for a place where this says it
 * was last. It is still on its processor, so nothing wakes it at this moment.
 */
static void wakes_at_home(struct task_struct *thread)
{
	unsigned int cpu, pass = thread->pid % max(cpumask_weight(cpu_online_mask) -
						   cpumask_weight(&lent), 1U);
	int home = -1;

	for_each_cpu_andnot(cpu, cpu_online_mask, &lent) {
		if (!cpumask_test_cpu(cpu, thread->cpus_ptr))
			continue;
		home = cpu;
		if (!pass--)
			break;
	}
	if (home >= 0)
		WRITE_ONCE(thread->wake_cpu, home);
}

/* What each processor runs. */
static DEFINE_PER_CPU(struct task_struct *, running);

/*
 * Has the thread go on at one of these: it may run there alone for a moment, and
 * then where it could before, unless somebody else said meanwhile where it may.
 */
static void move(struct task_struct *thread, const struct cpumask *to, struct cpumask *had)
{
	cpumask_copy(had, &thread->cpus_mask);
	if (!set_cpus_allowed_ptr(thread, to) && cpumask_equal(&thread->cpus_mask, to))
		set_cpus_allowed_ptr(thread, had);
}

static void come_home(struct task_struct *thread, struct cpumask *had, struct cpumask *home)
{
	struct virtax_stay *stay = stay_of(thread);
	bool again = stay->thread == thread;

	cpumask_andnot(home, &thread->cpus_mask, &lent);
	if (!cpumask_intersects(home, cpu_online_mask))
		return;
	stay->length = virtax_guest_stays_for(again ? stay->length : 0,
					      again && time_after(jiffies, stay->until) ?
						      jiffies - stay->until : 0, HZ);
	WRITE_ONCE(stay->until, jiffies + stay->length);
	WRITE_ONCE(stay->thread, thread);
	move(thread, home, had);
}

/* A worker: moves those that are to go and to come. */
static void moves(struct work_struct *work)
{
	struct cpumask *masks = kcalloc(2, sizeof(*masks), GFP_KERNEL);
	unsigned int cpu;

	if (!masks)
		return;
	for_each_cpu_andnot(cpu, cpu_online_mask, &lent) {
		struct virtax_way *way = per_cpu_ptr(&ways, cpu);
		struct task_struct *thread = smp_load_acquire(&way->thread);

		if (!thread)
			continue;
		move(thread, cpumask_of(way->to), &masks[0]);
		put_task_struct(thread);
		smp_store_release(&way->thread, NULL);
	}
	for_each_cpu(cpu, &lent) {
		struct task_struct *thread;

		if (!virtax_guest_comes_home(page, cpu))
			continue;
		rcu_read_lock();
		/* It is there until some time after another one runs in its place. */
		thread = READ_ONCE(per_cpu(running, cpu));
		if (thread && (is_idle_task(thread) || thread->flags & PF_KTHREAD))
			thread = NULL;
		if (thread)
			thread = tryget_task_struct(thread);
		rcu_read_unlock();
		if (thread) {
			come_home(thread, &masks[0], &masks[1]);
			put_task_struct(thread);
		}
	}
	kfree(masks);
}

static DECLARE_WORK(mover, moves);

static void on_asked(struct irq_work *asked)
{
	queue_work(system_highpri_wq, &mover);
}

/* Once no tick asks any more: those that were to go do not. */
static void stop_moving(void)
{
	unsigned int cpu;

	irq_work_sync(&asked_by_tick);
	cancel_work_sync(&mover);
	for_each_possible_cpu(cpu) {
		struct virtax_way *way = per_cpu_ptr(&ways, cpu);

		if (way->thread)
			put_task_struct(way->thread);
		way->thread = NULL;
	}
}

/* How often the vmm had asked by the last tick at home. */
static u64 asked_home;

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
	if (virtax_guest_asks_home(page, &asked_home))
		irq_work_queue(&asked_by_tick);
	regs = get_irq_regs();
	if (!regs)
		return;
	virtax_guest_ticked(page, cpu, user_mode(regs));
	if (user_mode(regs))
		take_turns(current);
}

static void on_hrtimer(void *data, struct hrtimer *timer, enum hrtimer_mode mode, bool was_armed)
{
	struct hrtimer_cpu_base *base = timer->base->cpu_base;

	if (!cpumask_test_cpu(base->cpu, &lent))
		return;
	if (is_tick(timer))
		say_next(base);
	else if (!may_wait(timer))
		is_due(&due_of(base->cpu)->timer,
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
	is_due(&due_of(cpu)->timer, count_in((s64)(expiry - jiffies) * TICK_NSEC));
}

static void on_wakeup(void *data, struct task_struct *woken)
{
	unsigned int cpu = task_cpu(woken);

	if (cpumask_test_cpu(cpu, &lent))
		is_due(&due_of(cpu)->turn, count_in(VIRTAX_SHORT_TURN));
}

/* One that comes to a processor from another one waits for its turn there, and nothing woke it. */
static void on_move(void *data, struct task_struct *moved, unsigned int to)
{
	if (cpumask_test_cpu(to, &lent))
		is_due(&due_of(to)->turn, count_in(VIRTAX_TURN));
}

static void on_switch(void *data, bool preempt, struct task_struct *before,
		      struct task_struct *after, unsigned int state)
{
	unsigned int cpu = smp_processor_id();

	__this_cpu_write(running, after);
	if (!cpumask_test_cpu(cpu, &lent)) {
		virtax_guest_switched(page, cpu);
		return;
	}
	if (!preempt && state && !is_idle_task(before) && !computes(before))
		wakes_at_home(before);
	begin_turn(cpu, after);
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
	{ "sched_migrate_task", on_move },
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
	if (!now) {
		stop_moving();
		keep_time(raw_smp_processor_id(), false);
	}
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
	unsigned int cpu;
	int error;

	if (!zalloc_cpumask_var(&now, GFP_KERNEL))
		return -ENOMEM;
	error = cpulist_parse(buffer, now);
	if (!error) {
		mutex_lock(&splitting);
		/*
		 * What takes turns on one that is lent from now on may have begun
		 * to before this was said, or the processor has left already: a
		 * tick there finds how it stands.
		 */
		for_each_cpu(cpu, now) {
			if (cpu >= nr_cpu_ids || cpumask_test_cpu(cpu, &lent))
				continue;
			cpumask_set_cpu(cpu, &lent);
			is_due(&due_of(cpu)->turn, count_in(VIRTAX_SHORT_TURN));
		}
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
	virtax_guest_places(page, true);
	return 0;
}

/* Once its files are gone: nobody sets it any more. */
void virtax_split_exit(void)
{
	set_split(false);
	virtax_guest_places(page, false);
	virtax_guest_timers_at(page, 0);
	free_pages_exact(dues, VIRTAX_DUES_SIZE);
}
