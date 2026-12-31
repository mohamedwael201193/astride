#define pr_fmt(fmt) KBUILD_MODNAME ": " fmt

#include <linux/cpumask.h>
#include <linux/gfp.h>
#include <linux/delay.h>
#include <linux/hash.h>
#include <linux/hrtimer.h>
#include <linux/jiffies.h>
#include <linux/kallsyms.h>
#include <linux/kobject.h>
#include <linux/kprobes.h>
#include <linux/math64.h>
#include <linux/mm.h>
#include <linux/mmzone.h>
#include <linux/nodemask.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/percpu.h>
#include <linux/rcupdate.h>
#include <linux/resume_user_mode.h>
#include <linux/sched.h>
#include <linux/sched/signal.h>
#include <linux/sched/task_stack.h>
#include <linux/sched/topology.h>
#include <linux/sched/idle.h>
#include <linux/version.h>
#include <linux/sched/stat.h>
#include <linux/sysfs.h>
#include <linux/task_work.h>
#include <linux/timekeeping.h>
#include <linux/timer.h>
#include <linux/tracepoint.h>
#include <linux/wait.h>
#include <asm/io.h>
#include <asm/irq_regs.h>
#include <asm/ptrace.h>
#include <asm/tsc.h>

#include "split.h"

/* Without this a processor's count of who may interrupt it is kept in freed memory (clang.h). */
#if defined(__clang__) && defined(CONFIG_CC_HAS_NAMED_AS)
#error "clang.h was not included first"
#endif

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
 *   computes and takes turns with another, at home or on a lent processor. One that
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
	u64 left;
};

bool virtax_guest_puts_off(u64 now, u64 *next, u64 second);
void virtax_guest_ticked(struct virtax_page *page, u32 cpu, bool user);
void virtax_guest_switched(struct virtax_page *page, u32 cpu);
void virtax_guest_timers_at(struct virtax_page *page, u64 frame);
void virtax_guest_wheel_adds(struct virtax_wheel *wheel, u64 at);
u64 virtax_guest_wheel_next(struct virtax_wheel *wheel, u64 now);
bool virtax_guest_wheel_left(struct virtax_wheel *wheel, u64 now);
void virtax_guest_places(struct virtax_page *page, bool does);
int virtax_guest_takes_free(struct virtax_page *page, const unsigned long *may, u32 words);
bool virtax_guest_computes(u64 user, u64 in_kernel, u64 ran, u64 slept);
bool virtax_guest_asks_kernel(u64 user, u64 in_kernel);
bool virtax_guest_seldom_sleeps(u64 ran, u64 slept);
bool virtax_guest_waits_for_none(u64 ran, u64 slept);
bool virtax_guest_may_begin(const struct virtax_page *page, u32 cpu);
bool virtax_guest_is_worth(u64 user, u64 lasts, u64 pages, u64 each);
int virtax_guest_goes_home(bool asks, bool takes, bool ordered, bool program, bool idle);
bool virtax_guest_asks_home(struct virtax_page *page, u64 *seen);
bool virtax_guest_comes_home(struct virtax_page *page, u32 cpu);
u64 virtax_guest_stays_for(u64 had, u64 since, u64 second);

static DEFINE_MUTEX(splitting);
static bool split;
static struct cpumask lent;
static struct virtax_page *page;

/*
 * The processors of the machine's own worker, as init has every program begin on them: a
 * program makes its threads by how many it sees, and is as fast then as on that server by
 * itself. One that begins more threads than those is sent for by what it does, as any other:
 * a thread that computes, has to share and waits for no other goes to a lent processor, and
 * may be anywhere from then on. Where somebody says otherwise (taskset), that holds. Empty: nothing was said.
 */
static struct cpumask own;

static bool is_untold(const struct task_struct *thread)
{
	return !cpumask_empty(&own) && cpumask_equal(thread->cpus_ptr, &own);
}

static const struct cpumask *may_be_on(const struct task_struct *thread)
{
	return is_untold(thread) ? cpu_possible_mask : thread->cpus_ptr;
}

/*
 * When each processor's next timer is due, and when the turn of what it runs
 * ends, by its count of time: 0 for none. And whether the next tick there is to
 * send home what it finds. Each has a page of its own, that workers which have
 * different ones wait for nothing of each other's.
 */
struct virtax_due {
	u64 timer;
	u64 turn;
	u64 sends_home;
};

static void *dues;
#define VIRTAX_DUES_SIZE ((size_t)nr_cpu_ids * PAGE_SIZE)

/*
 * The time in the kernel's ticks, by the processor's own count and not by `jiffies`: that
 * is written on every tick at home, and to read it on a lent processor is to fetch its
 * page, half a millisecond each time. All processors of the machine count alike.
 */
static u64 beat __ro_after_init = 1;

static unsigned long beats(void)
{
	return div64_u64(rdtsc(), beat);
}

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
/* Which one had that before: it cannot be unplugged, and the others can. */
static int keeper_before;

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
	if (any_lent && keeper >= 0 && keeper != VIRTAX_NOBODY) {
		WRITE_ONCE(keeper_before, keeper);
		smp_store_release(timekeeper, VIRTAX_NOBODY);
	} else if (!any_lent && keeper == VIRTAX_NOBODY) {
		keeper = READ_ONCE(keeper_before);
		WRITE_ONCE(*timekeeper, cpu_online(keeper) ? keeper : cpu);
	}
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
 * How long a lent processor sleeps at the most without a look at its own timers. Those of
 * the kernel's wheel that were set before it was lent are not known here, nor are more than
 * so many of those set since: then it looks sooner.
 */
#define VIRTAX_LOOKS (1000 * (s64)NSEC_PER_MSEC)
#define VIRTAX_LOOKS_SOONER (250 * (s64)NSEC_PER_MSEC)

/*
 * A lent processor's `own` tick is about to be set again: its queue of timers, whose
 * lock is held, has all the others. Where the kernel does not tick on in its sleep, the
 * tick is set to when it has something to do next, and that is as good as a look.
 */
static void say_next(struct hrtimer_cpu_base *base, const struct hrtimer *own)
{
	unsigned int cpu = base->cpu;
	s64 now = ktime_get_ns(), next = S64_MAX, looks = VIRTAX_LOOKS;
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
	/* One that is added to the wheel meanwhile is said after this. */
	raw_spin_lock_irqsave(per_cpu_ptr(&wheel_locks, cpu), flags);
	wheel = virtax_guest_wheel_next(per_cpu_ptr(&wheels, cpu), jiffies);
	if (wheel)
		next = min(next, now + (s64)(wheel - jiffies) * TICK_NSEC);
	if (virtax_guest_wheel_left(per_cpu_ptr(&wheels, cpu), jiffies))
		looks = VIRTAX_LOOKS_SOONER;
	looks = clamp_t(s64, ktime_to_ns(ktime_sub(hrtimer_get_expires(own), own->base->offset)) - now,
			looks, 60 * (s64)NSEC_PER_SEC);
	WRITE_ONCE(due_of(cpu)->timer, count_in(min(next, now + looks) - now));
	raw_spin_unlock_irqrestore(per_cpu_ptr(&wheel_locks, cpu), flags);
	if (cpu == smp_processor_id())
		begin_turn(cpu, current);
}

/*
 * The threads that were sent home, each until when it stays: found by its
 * number, and forgotten once another with the like comes. One may have ended:
 * where it was only tells it from others. Two that write one at once leave one
 * that stays for longer or less long.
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

	return READ_ONCE(stay->thread) == thread && time_before(beats(), READ_ONCE(stay->until));
}

/* When a thread was last sent to each lent processor, and which. */
static unsigned long sent[256];
static const struct task_struct *sent_who[256];
/* One that has just come waits for its memory at first, and does not do what it will. */
#define VIRTAX_SETTLES (5 * HZ / 2)

static bool has_just_come(const struct task_struct *thread, unsigned int cpu)
{
	return cpu < ARRAY_SIZE(sent) && READ_ONCE(sent_who[cpu]) == thread &&
	       time_before(beats(), READ_ONCE(sent[cpu]) + VIRTAX_SETTLES);
}

/*
 * What threads had done a while ago, found as those that stay: one is judged by what
 * it does of late as well. A program may have the kernel work for seconds as it begins,
 * and compute for an hour after that.
 */
static struct virtax_past {
	const struct task_struct *thread;
	unsigned long since;
	u64 user, in_kernel, ran, slept, took;
} pasts[1024];

/*
 * Whether it takes memory from the kernel all along: so many times in a millisecond of
 * its own, or more. Each is a page counted, and the counts are what all processors have
 * in common. A program that makes and throws away objects does so twenty times as often,
 * and one that works on what it has a hundred times less.
 */
static bool takes_memory(u64 user, u64 took)
{
	return took > 512 && took * NSEC_PER_MSEC > 2 * user;
}

/*
 * Whether it computed for as long as it takes to have its program's memory there and home
 * again. A page goes in 15 microseconds, and those at home wait for what they need
 * meanwhile: all in all it costs the machine about a tenth of a millisecond, measured with
 * compressors and encoders. As a tenth of a second is for one with little memory, that is
 * worth it for one that goes on for as long as it did by now.
 */
#define VIRTAX_PAGE_MOVES (100 * NSEC_PER_USEC)
/*
 * The first of a kind is a guess, and with much memory a dear one: those at home wait while
 * it goes, and once more as it comes back. Each page over so many counts for ten then, so
 * that 100 MB go as a guess after a quarter of a minute.
 */
#define VIRTAX_GUESSED 8192

static u64 guessed_pages(u64 pages)
{
	return pages <= VIRTAX_GUESSED ? pages : VIRTAX_GUESSED + 10 * (pages - VIRTAX_GUESSED);
}

/*
 * How long programs compute, by the file that they are of. Who has eight files to pack
 * runs the same program eight times, and after those eight more: the first ones show what
 * the others will do. One that is known to compute for long begins on a lent processor
 * where those at home are busy, before it has any memory: so none has to follow it, and
 * what it takes there and gives back is that worker's own.
 *
 * Found by where the file's inode is, and told from others by its number: what is another's
 * by chance costs a program a way there and home again.
 */
static struct virtax_kind {
	const struct inode *file;
	unsigned long number;
	/* For how long one of them computed, the longest of late. */
	u64 lasts;
	/*
	 * Whether they do well on another worker is found out by one of them, which goes
	 * alone, and since when it is there. If the vmm has it come home none goes until
	 * then, and longer each time.
	 */
	const struct task_struct *scout;
	unsigned long since, until, length;
	bool does_well;
	/* Since when it is known that they do. */
	unsigned long well;
	/* How many were had home of late, of one that does well, and when the last. */
	unsigned int homes;
	unsigned long homed;
} kinds[256];

/* A scout that is away for so long, and is not had home, has shown that they do well. */
#define VIRTAX_SCOUTS (5 * HZ / 2)
/* How long none of a kind goes after one was had home, at first and at the most. */
#define VIRTAX_AVOIDS (60 * HZ)
/*
 * And how long after they had done well for a while: what they do changes as they go on, and
 * a bad stretch says little of the next. How often such a try is worth it is the vmm's to say,
 * which leaves the machine whole for longer each time.
 */
#define VIRTAX_WELL (10 * HZ)
#define VIRTAX_AVOIDS_THOSE (8 * HZ)
#define VIRTAX_AVOIDS_MOST (16 * VIRTAX_AVOIDS)
/* Of a kind that does well one may lose for a while. So many, one soon after another, are all. */
#define VIRTAX_HOMES 3
#define VIRTAX_HOMES_WITHIN (5 * HZ)

static struct virtax_kind *kind_of(struct mm_struct *mm)
{
	const struct virtax_kind *known;
	struct virtax_kind *kind = NULL;
	const struct inode *file;
	struct file *program;

	rcu_read_lock();
	program = rcu_dereference(mm->exe_file);
	if (program) {
		file = file_inode(program);
		kind = &kinds[hash_ptr((void *)file, ilog2(ARRAY_SIZE(kinds)))];
		known = kind;
		if (READ_ONCE(known->file) != file || READ_ONCE(known->number) != file->i_ino) {
			WRITE_ONCE(kind->lasts, 0);
			WRITE_ONCE(kind->scout, NULL);
			WRITE_ONCE(kind->does_well, false);
			WRITE_ONCE(kind->until, beats());
			WRITE_ONCE(kind->length, 0);
			WRITE_ONCE(kind->number, file->i_ino);
			WRITE_ONCE(kind->file, file);
		}
	}
	rcu_read_unlock();
	return kind;
}

/* This thread has computed for so long: others of its kind will as well. */
static void lasts_for(const struct task_struct *thread, u64 user)
{
	struct virtax_kind *kind = thread->mm ? kind_of(thread->mm) : NULL;

	u64 lasts;

	if (!kind)
		return;
	/* Now and then is enough: whoever writes it takes the page from the others. */
	lasts = READ_ONCE(kind->lasts);
	/* Threads that began together have computed for as long, so not all at one time. */
	if (user > lasts + max_t(u64, 200 * NSEC_PER_MSEC, lasts / 8) +
			   (raw_smp_processor_id() % 16) * 20 * NSEC_PER_MSEC)
		WRITE_ONCE(kind->lasts, user);
}

/* Whether this thread may go to a lent processor, by what others of its kind did there. */
static bool may_scout(struct virtax_kind *kind, const struct task_struct *thread)
{
	const struct task_struct *scout = READ_ONCE(kind->scout);

	if (time_before(beats(), READ_ONCE(kind->until)))
		return false;
	if (READ_ONCE(kind->does_well) || scout == thread)
		return true;
	/* One that has ended meanwhile, or is held up, is followed by the next. */
	return !scout || time_after(beats(), READ_ONCE(kind->since) + 3 * VIRTAX_SCOUTS);
}

static bool computes(const struct task_struct *thread);

/* The thread runs on a lent processor, or the vmm has it come home from there. */
static void has_scouted(const struct task_struct *thread, bool goes_home)
{
	struct virtax_kind *kind = thread->mm ? kind_of(thread->mm) : NULL;
	unsigned long length;

	if (!kind)
		return;
	/* Whatever else runs there for a moment has shown nothing. */
	if (goes_home && READ_ONCE(kind->scout) != thread && !computes(thread))
		return;
	if (goes_home && READ_ONCE(kind->does_well)) {
		if (time_after(beats(), READ_ONCE(kind->homed) + VIRTAX_HOMES_WITHIN))
			WRITE_ONCE(kind->homes, 0);
		WRITE_ONCE(kind->homed, beats());
		WRITE_ONCE(kind->homes, READ_ONCE(kind->homes) + 1);
		if (READ_ONCE(kind->homes) < VIRTAX_HOMES)
			return;
		WRITE_ONCE(kind->homes, 0);
	}
	if (goes_home && time_after_eq(beats(), READ_ONCE(kind->until))) {
		length = clamp(2 * READ_ONCE(kind->length), (unsigned long)VIRTAX_AVOIDS,
			       (unsigned long)VIRTAX_AVOIDS_MOST);
		if (READ_ONCE(kind->does_well) &&
		    time_after(beats(), READ_ONCE(kind->well) + VIRTAX_WELL))
			length = VIRTAX_AVOIDS_THOSE;
		else
			WRITE_ONCE(kind->length, length);
		WRITE_ONCE(kind->until, beats() + length);
		WRITE_ONCE(kind->does_well, false);
		WRITE_ONCE(kind->scout, NULL);
	} else if (!goes_home && !READ_ONCE(kind->does_well) && READ_ONCE(kind->scout) == thread &&
		   time_after(beats(), READ_ONCE(kind->since) + VIRTAX_SCOUTS)) {
		WRITE_ONCE(kind->well, beats());
		WRITE_ONCE(kind->does_well, true);
		WRITE_ONCE(kind->length, 0);
	}
}

static bool is_worth_its_memory(const struct task_struct *thread, u64 user)
{
	const struct virtax_kind *kind;
	u64 pages;

	if (!thread->mm)
		return true;
	kind = kind_of(thread->mm);
	pages = get_mm_rss(thread->mm);
	return virtax_guest_is_worth(user, kind ? READ_ONCE(kind->lasts) : 0,
				     kind && !READ_ONCE(kind->does_well) ? guessed_pages(pages) : pages,
				     VIRTAX_PAGE_MOVES);
}

#define VIRTAX_OF_LATE (2 * HZ)

/*
 * What each processor's ticks last found its thread to have done, and when: whether it has
 * the kernel work for it is judged by what it did since then. One that worked through its
 * files for seconds as it began, and computes now, was sent home for that again and again.
 */
struct virtax_of_late {
	const struct task_struct *thread;
	unsigned long since;
	/* It is here for long enough to tell. */
	bool is_known;
	u64 user, in_kernel, was_user, was_in_kernel;
};

static DEFINE_PER_CPU(struct virtax_of_late, of_late);

static bool asks_kernel(const struct task_struct *thread)
{
	struct virtax_of_late *here = this_cpu_ptr(&of_late);
	u64 user = READ_ONCE(thread->utime), in_kernel = READ_ONCE(thread->stime);

	if (here->thread != thread || user < here->user || in_kernel < here->in_kernel) {
		here->thread = thread;
		here->since = beats();
		here->is_known = false;
		here->user = here->was_user = user;
		here->in_kernel = here->was_in_kernel = in_kernel;
	} else if (time_after(beats(), here->since + HZ / 2)) {
		/* By the last half second and what there is of the next. */
		here->since = beats();
		here->is_known = true;
		here->was_user = here->user;
		here->was_in_kernel = here->in_kernel;
		here->user = user;
		here->in_kernel = in_kernel;
	}
	/* One that has just come waits for its memory in the kernel: that passes. */
	return here->is_known &&
	       virtax_guest_asks_kernel(user - here->was_user, in_kernel - here->was_in_kernel);
}

static bool computes(const struct task_struct *thread)
{
	struct virtax_past *past = &pasts[(unsigned int)thread->pid % ARRAY_SIZE(pasts)];
	u64 user = READ_ONCE(thread->utime), in_kernel = READ_ONCE(thread->stime);
	u64 ran = READ_ONCE(thread->se.sum_exec_runtime), slept = READ_ONCE(thread->nvcsw);
	u64 took = READ_ONCE(thread->min_flt);
	bool is_known, does;

	if (thread->flags & PF_KTHREAD || stays_home(thread))
		return false;
	if (virtax_guest_computes(user, in_kernel, ran, slept) && !takes_memory(user, took))
		return true;
	is_known = READ_ONCE(past->thread) == thread && user >= READ_ONCE(past->user) &&
		   in_kernel >= READ_ONCE(past->in_kernel) && ran >= READ_ONCE(past->ran) &&
		   slept >= READ_ONCE(past->slept);
	does = is_known && virtax_guest_computes(user - READ_ONCE(past->user),
						 in_kernel - READ_ONCE(past->in_kernel),
						 ran - READ_ONCE(past->ran),
						 slept - READ_ONCE(past->slept)) &&
	       !takes_memory(user - READ_ONCE(past->user), took - READ_ONCE(past->took));
	if (!is_known || time_after(beats(), READ_ONCE(past->since) + VIRTAX_OF_LATE)) {
		WRITE_ONCE(past->thread, thread);
		WRITE_ONCE(past->since, beats());
		WRITE_ONCE(past->user, user);
		WRITE_ONCE(past->in_kernel, in_kernel);
		WRITE_ONCE(past->ran, ran);
		WRITE_ONCE(past->slept, slept);
		WRITE_ONCE(past->took, took);
	}
	return does;
}

/*
 * Which lent processor computes for a program, by its memory. Its other threads, which
 * wait for what that one does and tell others of it, write and read the same pages: they
 * wake there as well, and the pages stay. Not so if threads of it compute in two places,
 * as they are nearer to neither then. What is found here may be another program's that
 * is gone: that costs a thread a way there and home again.
 */
static struct virtax_place {
	const struct mm_struct *mm;
	/* The one that computes. */
	const struct task_struct *thread;
	unsigned int cpu;
	unsigned long seen, apart;
} places[256];

#define VIRTAX_SEEN_WITHIN (3 * HZ)
/*
 * How often that is said again. Every tick of every thread that computes comes by here, on
 * all workers: sixteen threads of one program that each wrote it down had the page go to
 * and fro all the time, and whoever ticked meanwhile waited for it.
 */
#define VIRTAX_SAID_EVERY HZ

/*
 * And each processor a little later than the one before it: they tick at one time, and all
 * would find it due together and write it, when one of them is enough.
 */
static unsigned long said_after(unsigned int cpu)
{
	return VIRTAX_SAID_EVERY + (cpu % 16) * (HZ / 16);
}

/*
 * The programs that live on other workers, by their memory: those that began there, and
 * those that went there with all they have. Whatever their threads do is best done where
 * that is: with one of them at home and one away the pages that both use go to and fro.
 * What is found may be another's that is gone; the vmm has home what gains nothing there,
 * whoever it is, and then all of it goes.
 */
static const struct mm_struct *living[256];

static bool lives_there(const struct mm_struct *mm)
{
	return mm && READ_ONCE(living[hash_ptr((void *)mm, ilog2(ARRAY_SIZE(living)))]) == mm;
}

static void lives_there_no_more(const struct mm_struct *mm)
{
	if (lives_there(mm))
		WRITE_ONCE(living[hash_ptr((void *)mm, ilog2(ARRAY_SIZE(living)))], NULL);
}

static void lives_there_now(const struct mm_struct *mm)
{
	WRITE_ONCE(living[hash_ptr((void *)mm, ilog2(ARRAY_SIZE(living)))], mm);
}

static struct virtax_place *place_of(const struct mm_struct *mm)
{
	return &places[hash_ptr(mm, ilog2(ARRAY_SIZE(places)))];
}

/* Threads of it that compute there count as one, on processors that share their memory. */
static bool is_same_place(unsigned int one, unsigned int other)
{
	return one == other || (cpumask_test_cpu(one, &lent) && cpumask_test_cpu(other, &lent) &&
				cpu_to_node(one) == cpu_to_node(other) && nr_node_ids > 1);
}

/* The thread computes on this processor, or is about to. */
static void computes_at(const struct task_struct *thread, unsigned int cpu)
{
	struct virtax_place *place = place_of(thread->mm);
	unsigned long now = beats(), seen = READ_ONCE(place->seen);
	bool is_known = READ_ONCE(place->mm) == thread->mm &&
			time_before(now, seen + VIRTAX_SEEN_WITHIN);
	bool is_other = is_known && READ_ONCE(place->thread) != thread;

	if (is_other && !is_same_place(READ_ONCE(place->cpu), cpu)) {
		if (time_before(READ_ONCE(place->apart),
				now + VIRTAX_SEEN_WITHIN - said_after(raw_smp_processor_id())))
			WRITE_ONCE(place->apart, now + VIRTAX_SEEN_WITHIN);
	} else if (cpumask_test_cpu(cpu, &lent)) {
		/* It is there already, or another of its program is where this one is. */
		if (is_known && time_before(now, seen + said_after(cpu)) &&
		    (is_other || READ_ONCE(place->cpu) == cpu))
			return;
		if (!is_known)
			WRITE_ONCE(place->apart, now);
		WRITE_ONCE(place->thread, thread);
		WRITE_ONCE(place->cpu, cpu);
		WRITE_ONCE(place->seen, now);
		WRITE_ONCE(place->mm, thread->mm);
	}
}

/*
 * This thread computes there no more. Another of its program may: one that only waited for
 * that one and goes home is no reason for it to follow.
 */
static void computes_no_more(const struct task_struct *thread)
{
	struct virtax_place *place = place_of(thread->mm);

	if (READ_ONCE(place->mm) == thread->mm && READ_ONCE(place->thread) == thread)
		WRITE_ONCE(place->mm, NULL);
}

/* The lent processor that computes for the program of this thread: -1 for none. */
static int computes_for(const struct task_struct *thread)
{
	const struct virtax_place *place;
	unsigned int cpu;

	if (!thread->mm || thread->flags & (PF_KTHREAD | PF_EXITING) || stays_home(thread))
		return -1;
	place = place_of(thread->mm);
	cpu = READ_ONCE(place->cpu);
	if (READ_ONCE(place->mm) != thread->mm ||
	    time_after(beats(), READ_ONCE(place->seen) + VIRTAX_SEEN_WITHIN) ||
	    (time_before(beats(), READ_ONCE(place->apart)) && !lives_there(thread->mm)) ||
	    !cpumask_test_cpu(cpu, &lent) ||
	    !cpumask_test_cpu(cpu, thread->cpus_ptr))
		return -1;
	return cpu;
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

#define VIRTAX_TURNS_WITHIN (HZ / 4)

static DEFINE_PER_CPU(struct virtax_turns, turns);

/*
 * A step of a thread to another processor. The thread takes it itself, as it goes
 * back from a tick to its program: it sleeps for a moment and is woken, and the
 * kernel looks for a place for one that wakes where this says that it was last.
 * So nobody else has to hold it, and where it may run is not touched: what a
 * program, a cgroup or a thread that it begins meanwhile sees and says of that
 * stays as it is.
 */
struct virtax_step {
	struct callback_head work;
	unsigned int to;
	/* From one lent processor to another. */
	bool is_among;
	bool taken;
};

/*
 * One for what a tick finds in its program, and another for what it finds in the kernel: that
 * one takes its step only as it comes out, which may be never, and nobody waits for it.
 */
static DEFINE_PER_CPU(struct virtax_step [2], steps);

struct virtax_nap {
	struct hrtimer timer;
	struct wait_queue_entry sleeper;
};

/* Long enough for it to be off its processor by then. */
#define VIRTAX_NAP (100 * NSEC_PER_USEC)

static enum hrtimer_restart end_nap(struct hrtimer *timer)
{
	struct virtax_nap *nap = container_of(timer, struct virtax_nap, timer);

	default_wake_function(&nap->sleeper, TASK_PARKED, 0, NULL);
	return HRTIMER_NORESTART;
}

/*
 * Parked is a state that nothing else wakes a program's thread from, and one in
 * which the scheduler does not keep it in its queue for a while.
 */
static void wake_up_at(unsigned int cpu)
{
	struct virtax_nap nap = { .sleeper = { .private = current } };

	hrtimer_setup_on_stack(&nap.timer, end_nap, CLOCK_MONOTONIC, HRTIMER_MODE_REL_PINNED_HARD);
	WRITE_ONCE(current->wake_cpu, cpu);
	set_special_state(TASK_PARKED);
	hrtimer_start(&nap.timer, ns_to_ktime(VIRTAX_NAP), HRTIMER_MODE_REL_PINNED_HARD);
	schedule();
	__set_current_state(TASK_RUNNING);
	hrtimer_cancel(&nap.timer);
	destroy_hrtimer_on_stack(&nap.timer);
}

/*
 * The vmm is told that this thread goes to a lent processor, or home from there, while all
 * it uses is here still: its program's tables name its memory, and that goes ahead of it.
 * Once it runs there it has taken the tables with it, and asks for the rest a page at a time.
 *
 * Where it goes, and in the next bit whether another thread of the program runs, which
 * uses the memory on; and in registers where the kernel keeps what is this thread's: a
 * vmm that does not know of this hears a word on a port that is nobody's.
 */
#define VIRTAX_GOES 0xe9
#define VIRTAX_GOES_SHARES (1U << 16)

static void says_goes(unsigned int to)
{
	const struct task_struct *other;
	unsigned int says = to;
	int most = 256;

	rcu_read_lock();
	for_each_thread(current, other)
		if (other != current && (READ_ONCE(other->on_rq) || !most--)) {
			says |= VIRTAX_GOES_SHARES;
			break;
		}
	rcu_read_unlock();
	asm volatile("outl %0, %w1"
		     : : "a"(says), "d"(VIRTAX_GOES), "b"(current), "c"(current->mm),
			 "S"(task_stack_page(current)), "D"(current->signal));
}

/*
 * This thread may be on any processor from now on. What was asked for it by init is kept
 * apart by the kernel, and all that is set later is cut to that: so it is widened first.
 */
static bool goes_anywhere(void)
{
	unsigned long flags;

	raw_spin_lock_irqsave(&current->pi_lock, flags);
	if (current->user_cpus_ptr)
		cpumask_copy(current->user_cpus_ptr, cpu_possible_mask);
	raw_spin_unlock_irqrestore(&current->pi_lock, flags);
	return !set_cpus_allowed_ptr(current, cpu_possible_mask);
}

static void take_step(struct callback_head *work)
{
	struct virtax_step *step = container_of(work, struct virtax_step, work);
	unsigned int to = step->to;
	/* By now it may be elsewhere, or none is lent any more. */
	unsigned int from = raw_smp_processor_id();
	bool is_lent = cpumask_test_cpu(from, &lent), goes_to_lent = cpumask_test_cpu(to, &lent);
	bool is_right = step->is_among ? is_lent && goes_to_lent && to != from : is_lent != goes_to_lent;

	if (is_right && !(current->flags & PF_EXITING) && cpumask_test_cpu(to, may_be_on(current)) &&
	    (cpumask_test_cpu(to, current->cpus_ptr) || goes_anywhere())) {
		if (goes_to_lent != is_lent)
			says_goes(to);
		wake_up_at(to);
	}
	smp_store_release(&step->taken, false);
}

/*
 * What this processor runs is to take a step, on a tick here: the tick is its
 * own, so it does not end meanwhile, and only others add to what it is to do. The
 * tick found it in its program, so it goes back there from here.
 */
static bool has_to_step(unsigned int to, bool is_among)
{
	struct pt_regs *regs = get_irq_regs();
	struct virtax_step *step = &(*this_cpu_ptr(&steps))[regs && user_mode(regs)];
	struct callback_head *others = READ_ONCE(current->task_works);

	if (smp_load_acquire(&step->taken) ||
	    current->flags & (PF_KTHREAD | PF_USER_WORKER | PF_EXITING))
		return false;
	step->taken = true;
	step->to = to;
	step->is_among = is_among;
	init_task_work(&step->work, take_step);
	do {
		step->work.next = others;
	} while (!try_cmpxchg(&current->task_works, &others, &step->work));
	set_notify_resume(current);
	return true;
}

/*
 * When one was last sent to each: until it is there and at work, the vmm may
 * still say that the processor is free.
 */
#define VIRTAX_SENT_WITHIN (HZ / 2)

/*
 * And when the last one went anywhere: what it needs goes after it, a page at a
 * time, and several at once would have everybody wait. By then it has the most.
 */
#define VIRTAX_SENT_EVERY (HZ / 8)
static unsigned long sent_last;

/* Those of its program that sleep now wake where it is going, if it is the one that computes. */
static void takes_along(const struct task_struct *thread, unsigned int to)
{
	struct task_struct *other;
	int most = 64;

	rcu_read_lock();
	for_each_thread(thread, other) {
		if (!most--)
			break;
		if (other != thread && !READ_ONCE(other->on_rq) && computes_for(other) == to &&
		    !computes(other))
			WRITE_ONCE(other->wake_cpu, to);
	}
	rcu_read_unlock();
}

/* The thread runs here, in a tick. */
static void go_away(const struct task_struct *thread, bool is_lent)
{
	struct virtax_kind *kind = thread->mm ? kind_of(thread->mm) : NULL;
	int to;

	if (time_before(beats(), READ_ONCE(sent_last) + VIRTAX_SENT_EVERY) ||
	    READ_ONCE((*this_cpu_ptr(&steps))[true].taken) || (kind && !is_lent && !may_scout(kind, thread)))
		return;
	if (is_untold(thread) &&
	    !virtax_guest_waits_for_none(READ_ONCE(thread->se.sum_exec_runtime), READ_ONCE(thread->nvcsw)))
		return;
	to = virtax_guest_takes_free(page, cpumask_bits(may_be_on(thread)), BITS_TO_LONGS(nr_cpu_ids));
	if (to < 0 || to >= ARRAY_SIZE(sent) || !cpumask_test_cpu(to, &lent) ||
	    time_before(beats(), sent[to] + VIRTAX_SENT_WITHIN) || !has_to_step(to, is_lent))
		return;
	computes_at(thread, to);
	if (!is_lent && thread->mm)
		lives_there_now(thread->mm);
	takes_along(thread, to);
	/* What was to be sent home from there was something else. */
	WRITE_ONCE(due_of(to)->sends_home, 0);
	WRITE_ONCE(sent_who[to], thread);
	WRITE_ONCE(sent[to], beats());
	WRITE_ONCE(sent_last, beats());
	if (kind && !is_lent && !READ_ONCE(kind->does_well)) {
		WRITE_ONCE(kind->scout, thread);
		WRITE_ONCE(kind->since, beats());
	}
}

/*
 * Those that keep a processor busy take turns of a second and not of three milliseconds,
 * and of up to three for one with much memory: so much for each of its pages. A machine
 * that has more processors than its server is given more at once, and while they are all at
 * home, eight programs share two processors: each found the caches full of what the others
 * use. Eight compressors of a hundred megabytes on two processors took 90 seconds with the
 * kernel's own turns, 77 with those of a tenth of a second and 72 with those of a second,
 * where two after two take 67. Whoever sleeps and wakes has short turns, and goes first by
 * that. No program can ask for more than a tenth of a second for itself, so these are told
 * from those.
 */
#define VIRTAX_LONG_TURN NSEC_PER_SEC
#define VIRTAX_TURN_PAGE (100 * NSEC_PER_USEC)
#define VIRTAX_LONGEST_TURN (3 * NSEC_PER_SEC)

static void has_long_turns(struct task_struct *thread)
{
#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 12, 0)
	if (!thread->se.custom_slice || thread->se.slice >= VIRTAX_LONG_TURN) {
		thread->se.slice = clamp_t(u64, get_mm_rss(thread->mm) * VIRTAX_TURN_PAGE,
					   VIRTAX_LONG_TURN, VIRTAX_LONGEST_TURN);
		thread->se.custom_slice = 1;
	}
#endif
}

/* The kernel gives it the turns of all others again. One that asked for its own keeps them. */
static void has_short_turns(struct task_struct *thread)
{
#if LINUX_VERSION_CODE >= KERNEL_VERSION(6, 12, 0)
	if (thread->se.custom_slice && thread->se.slice >= VIRTAX_LONG_TURN)
		thread->se.custom_slice = 0;
#endif
}

/*
 * A tick found this one, which computes: whether another that does was found here a moment
 * ago, so that the two take turns. Others that wait for a moment are no reason to go.
 */
static bool shares_its_turns(const struct task_struct *thread)
{
	struct virtax_turns *here = this_cpu_ptr(&turns);

	if (here->last && here->last != thread && time_before(beats(), here->seen + VIRTAX_TURNS_WITHIN))
		here->until = beats() + VIRTAX_TURNS_WITHIN;
	here->last = thread;
	here->seen = beats();
	return time_before(beats(), here->until);
}

/* A tick found this one in its program, on a processor at home. */
static void take_turns(struct task_struct *thread)
{
	/* Whether it has the kernel work for it or not: it is the caches that a turn fills. */
	if (!cpumask_empty(&lent) &&
	    virtax_guest_seldom_sleeps(READ_ONCE(thread->se.sum_exec_runtime),
				       READ_ONCE(thread->nvcsw)))
		has_long_turns(thread);
	else
		has_short_turns(thread);
	if (!computes(thread))
		return;
	computes_at(thread, smp_processor_id());
	lasts_for(thread, READ_ONCE(thread->utime));
	/* The rest of its program is away already. */
	if ((shares_its_turns(thread) || lives_there(thread->mm)) &&
	    is_worth_its_memory(thread, READ_ONCE(thread->utime)))
		go_away(thread, false);
}

/* A processor at home that the thread may run on, not the same for all: -1 for none. */
static int home_of(const struct task_struct *thread)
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
	return home;
}

/* Whether it has nothing to run, by its last switch: one at home. */
/*
 * Whether a processor has nothing to run. Every tick of the lent ones looks at those at home,
 * so it lies apart from what each writes at its own ticks, and is written when it changes.
 */
static struct {
	bool is[NR_CPUS];
} __aligned(PAGE_SIZE) idles;

/* One at home that has nothing to do: -1 for none. */
static int idle_home_of(const struct task_struct *thread)
{
	unsigned int cpu;

	for_each_cpu_andnot(cpu, cpu_online_mask, &lent)
		if (cpumask_test_cpu(cpu, thread->cpus_ptr) && READ_ONCE(idles.is[cpu]))
			return cpu;
	return -1;
}

/*
 * Where a thread that is about to sleep and does not compute is to wake: with the one
 * that computes for its program, and else at home. The kernel begins to look for a place
 * where this says it was last. The thread is still on its processor, so nothing wakes it
 * at this moment.
 */
static void wakes_where_it_belongs(struct task_struct *thread, bool is_lent)
{
	int to = computes_for(thread);

	if (is_lent && (has_just_come(thread, smp_processor_id()) || lives_there(thread->mm)))
		return;
	if (to < 0 && is_lent)
		to = home_of(thread);
	if (to >= 0)
		WRITE_ONCE(thread->wake_cpu, to);
}

/* So long the others of a kind have to have computed for one to begin on a lent processor. */
#define VIRTAX_BEGINS_THERE NSEC_PER_SEC

/*
 * What the kernel does for a program as it begins, all its memory above all, is no sign
 * that it will go on so, if others of its kind have computed for long after that.
 */
static bool has_just_begun(const struct task_struct *thread)
{
	const struct virtax_kind *kind = thread->mm ? kind_of(thread->mm) : NULL;

	return kind && READ_ONCE(thread->utime) + READ_ONCE(thread->stime) < READ_ONCE(kind->lasts) / 2;
}

/* On a tick of a lent processor: what it runs goes home, to this one, and stays there for a while. */
static bool send_home(int home)
{
	struct virtax_stay *stay = stay_of(current);
	bool again = READ_ONCE(stay->thread) == current;
	unsigned long until = READ_ONCE(stay->until);

	if (home < 0 || !has_to_step(home, false))
		return false;
	computes_no_more(current);
	lives_there_no_more(current->mm);
	WRITE_ONCE(stay->length, virtax_guest_stays_for(again ? READ_ONCE(stay->length) : 0,
							again && time_after(beats(), until) ?
								beats() - until : 0, HZ));
	WRITE_ONCE(stay->until, beats() + stay->length);
	WRITE_ONCE(stay->thread, current);
	return true;
}

/* On a tick at home: the vmm asked for what some lent processors run. They tick for that. */
static void ask_home(void)
{
	unsigned int cpu;

	for_each_cpu(cpu, &lent) {
		if (!virtax_guest_comes_home(page, cpu))
			continue;
		WRITE_ONCE(due_of(cpu)->sends_home, 1);
		is_due(&due_of(cpu)->turn, count_in(0));
	}
}

/*
 * How often the vmm had asked by the last tick at home. It lies by itself: what is beside
 * it is read by every tick of the lent processors, and home would have to have it back.
 */
static struct {
	u64 seen;
} __aligned(PAGE_SIZE) asked_home;

static void hears_home(void)
{
	if (virtax_guest_asks_home(page, &asked_home.seen))
		ask_home();
}

static void on_load(void *data, struct sched_entity *entity)
{
	unsigned int cpu = smp_processor_id();
	struct pt_regs *regs;
	bool is_in_program, is_guest;
	int goes, idle;

#ifdef CONFIG_SCHED_MM_CID
	struct mm_struct *mm = current->mm;

	if (mm && !(current->flags & PF_KTHREAD)) {
		u64 next = READ_ONCE(mm->mm_cid_next_scan);

		if (virtax_guest_puts_off(jiffies, &next, HZ))
			WRITE_ONCE(mm->mm_cid_next_scan, next);
	}
#endif
	if (!in_hardirq())
		return;
	if (cpumask_test_cpu(cpu, &lent)) {
		regs = get_irq_regs();
		is_in_program = regs && user_mode(regs);
		if (is_in_program && computes(current)) {
			computes_at(current, cpu);
			lasts_for(current, READ_ONCE(current->utime));
			has_scouted(current, false);
		}
		/*
		 * One that this finds in the kernel takes no step before it comes out,
		 * and may sleep there first. One that asks all along is out soon. It
		 * goes only where nobody has to share with it: many of them on the few
		 * processors at home would have all else there wait.
		 */
		idle = idle_home_of(current);
		is_guest = !lives_there(current->mm) && !has_just_come(current, cpu);
		goes = virtax_guest_goes_home(is_guest && !has_just_begun(current) && asks_kernel(current),
					      is_guest && is_in_program && !computes(current) &&
						      takes_memory(READ_ONCE(current->utime),
								   READ_ONCE(current->min_flt)),
					      READ_ONCE(due_of(cpu)->sends_home), is_in_program,
					      idle >= 0);
		if (goes) {
			/* An order that could not be followed now is there at the next tick still. */
			if (send_home(goes == 1 ? idle : home_of(current)) && goes == 3) {
				WRITE_ONCE(due_of(cpu)->sends_home, 0);
				has_scouted(current, true);
			}
		} else if (is_in_program && computes(current) && shares_its_turns(current) &&
			 !single_task_running()) {
			/*
			 * A turn has ended here and another waits for its own, which can be
			 * long. The kernel has only processors at home see to that for those
			 * that have nothing to do, and none that is busy itself does.
			 */
			go_away(current, true);
		}
		return;
	}
	keep_time(cpu, !cpumask_empty(&lent));
	hears_home();
	regs = get_irq_regs();
	if (!regs)
		return;
	virtax_guest_ticked(page, cpu, user_mode(regs));
	if (user_mode(regs))
		take_turns(current);
}

/*
 * A program begins: it has what it was called with and nothing else. If it is of a kind
 * that computes for long, and who runs at home has no processor to spare, it goes to a lent
 * one that has nothing to do, as it goes back to its first instruction.
 */
static void on_exec(void *data, struct task_struct *thread, pid_t before, struct linux_binprm *program)
{
	const struct virtax_kind *kind;
	unsigned int cpu;

	if (thread != current || !thread->mm || cpumask_empty(&lent))
		return;
	kind = kind_of(thread->mm);
	if (!kind || READ_ONCE(kind->lasts) < VIRTAX_BEGINS_THERE || !READ_ONCE(kind->does_well))
		return;
	preempt_disable();
	if (cpumask_test_cpu(smp_processor_id(), &lent) || single_task_running() ||
	    idle_home_of(thread) >= 0)
		goto stays;
	for_each_cpu_and(cpu, &lent, may_be_on(thread)) {
		if (cpu >= ARRAY_SIZE(sent) || !virtax_guest_may_begin(page, cpu) ||
		    time_before(beats(), READ_ONCE(sent[cpu]) + VIRTAX_SENT_WITHIN) ||
		    !READ_ONCE(idles.is[cpu]))
			continue;
		if (has_to_step(cpu, false)) {
			lives_there_now(thread->mm);
			computes_at(thread, cpu);
			WRITE_ONCE(due_of(cpu)->sends_home, 0);
			WRITE_ONCE(sent_who[cpu], thread);
			WRITE_ONCE(sent[cpu], beats());
		}
		break;
	}
stays:
	preempt_enable();
}

static void on_hrtimer(void *data, struct hrtimer *timer, enum hrtimer_mode mode, bool was_armed)
{
	struct hrtimer_cpu_base *base = timer->base->cpu_base;

	if (!cpumask_test_cpu(base->cpu, &lent)) {
		/* Also where it has nothing to run, and no thread of whose time a tick tells. */
		if (is_tick(timer) && base->cpu == raw_smp_processor_id())
			hears_home();
		return;
	}
	if (is_tick(timer))
		say_next(base, timer);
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
	is_due(&due_of(cpu)->timer, count_in((s64)(expiry - jiffies) * TICK_NSEC));
	raw_spin_unlock_irqrestore(per_cpu_ptr(&wheel_locks, cpu), flags);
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
	bool is_lent = cpumask_test_cpu(cpu, &lent);

	if (READ_ONCE(idles.is[cpu]) != is_idle_task(after))
		WRITE_ONCE(idles.is[cpu], is_idle_task(after));
	if (!preempt && state && !is_idle_task(before) && !computes(before)) {
		has_short_turns(before);
		wakes_where_it_belongs(before, is_lent);
	}
	if (!is_lent) {
		virtax_guest_switched(page, cpu);
		return;
	}
	if (is_idle_task(after))
		WRITE_ONCE(due_of(cpu)->sends_home, 0);
	begin_turn(cpu, after);
}

/*
 * The kernel has each processor look now and then whether another has more to run than
 * it has, and take some of that. One that is lent would take half a dozen threads at
 * once, whatever they are: those of a program that has just begun, each step of which
 * is the kernel's, and a page to be fetched. So a lent one takes nothing by itself, and
 * go_away sends it what is worth it.
 *
 * One at home looks among those at home as ever. To look at a lent one is to fetch the
 * pages of its queue, which that one writes all along: a third of a millisecond for each
 * of three pages for each processor, and with a server's line full many times that. Eight
 * programs had those at home wait for half of their time so. What waits on a lent one is
 * looked for only by one that has nothing else to do, and seldom. A kernel whose function
 * has another name goes on as it did.
 */
#define VIRTAX_LOOKS_EVERY (HZ / 5)

static DEFINE_PER_CPU(unsigned long, looked);

static bool looks_there(struct sched_domain *domain, enum cpu_idle_type idle)
{
	unsigned long now = beats();

	if (!domain || !cpumask_intersects(sched_domain_span(domain), &lent))
		return true;
	/* Those at home are looked at with all others here, and nowhere else. */
	if (!domain->child || cpumask_intersects(sched_domain_span(domain->child), &lent))
		return true;
	if (idle == __CPU_NOT_IDLE || time_before(now, __this_cpu_read(looked) + VIRTAX_LOOKS_EVERY))
		return false;
	__this_cpu_write(looked, now);
	return true;
}

static int takes_nothing(struct kprobe *probe, struct pt_regs *regs)
{
	unsigned int cpu = regs->di;

	if (cpu >= nr_cpu_ids || cpumask_empty(&lent) ||
	    (!cpumask_test_cpu(cpu, &lent) &&
	     looks_there((struct sched_domain *)regs->dx, (enum cpu_idle_type)regs->cx)))
		return 0;
	/* It has done nothing yet: back to where it was called, with none taken. */
	regs->ax = 0;
	regs->ip = *(unsigned long *)regs->sp;
	regs->sp += sizeof(unsigned long);
	return 1;
}
NOKPROBE_SYMBOL(takes_nothing);

/*
 * A probe that the kernel makes a jump of goes on where it was whatever its handler
 * says, and one with something to do after it is none. One by way of ftrace is the
 * other way round.
 */
static void __maybe_unused has_after(struct kprobe *probe, struct pt_regs *regs, unsigned long flags)
{
}

static struct kprobe balances = {
	.symbol_name = "sched_balance_rq",
	.pre_handler = takes_nothing,
#ifndef CONFIG_KPROBES_ON_FTRACE
	.post_handler = has_after,
#endif
};
static bool is_balanced_here;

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
	{ "sched_process_exec", on_exec },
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
	if (is_balanced_here)
		unregister_kprobe(&balances);
	is_balanced_here = false;
}

static int hang(void)
{
	int at, error = 0;

	for (at = 0; at < ARRAY_SIZE(hooks) && !error; at++)
		if (hooks[at].point)
			error = tracepoint_probe_register(hooks[at].point, hooks[at].probe, NULL);
	if (error) {
		unhang();
		return error;
	}
	/* A probe that was taken away is not taken again as it is. */
	balances.addr = NULL;
	balances.flags = 0;
	is_balanced_here = !register_kprobe(&balances);
	if (!is_balanced_here)
		pr_info("processors that are lent take over threads by themselves\n");
	return 0;
}

/*
 * The kernel counts its pages of each kind for each processor, and adds that to the count
 * all have in common once it is more than so much: 32 on a machine of a few gigabytes. A
 * program that takes memory and gives it back writes that count hundreds of times a
 * second then, and so do all others. This is the most that the kernel ever sets.
 */
#define VIRTAX_COUNTS_APART 125

/* What the kernel had it be, the same for every processor: of a node, then of its zones. */
static s8 counted[MAX_NUMNODES][1 + MAX_NR_ZONES];

static void threshold(s8 __percpu *one, s8 *was, bool apart)
{
	unsigned int cpu;
	s8 now = this_cpu_read(*one);

	if (apart && now != VIRTAX_COUNTS_APART)
		*was = now;
	/* The kernel reckons it anew when a processor comes or goes: then it is its own already. */
	if (!apart && (!*was || now != VIRTAX_COUNTS_APART))
		return;
	for_each_possible_cpu(cpu)
		WRITE_ONCE(*per_cpu_ptr(one, cpu), apart ? VIRTAX_COUNTS_APART : *was);
}

/* Counts apart while processors are lent, and as the kernel had it once none is. */
static void count_apart(bool apart)
{
	struct pglist_data *node;
	int id, at;

	for_each_online_node(id) {
		node = NODE_DATA(id);
		if (node->per_cpu_nodestats)
			threshold(&node->per_cpu_nodestats->stat_threshold, &counted[id][0], apart);
		for (at = 0; at < MAX_NR_ZONES; at++) {
			struct zone *zone = &node->node_zones[at];

			if (populated_zone(zone))
				threshold(&zone->per_cpu_zonestats->stat_threshold,
					  &counted[id][1 + at], apart);
		}
	}
}

/* A machine that is whole again has the kernel's own turns: no tick here takes long ones back. */
static void all_have_short_turns(void)
{
	struct task_struct *program, *thread;

	rcu_read_lock();
	for_each_process_thread(program, thread)
		has_short_turns(thread);
	rcu_read_unlock();
}

static int set_split(bool now)
{
	int error = 0;

	mutex_lock(&splitting);
	if (now && !split)
		error = hang();
	else if (!now && split) {
		unhang();
		all_have_short_turns();
		count_apart(false);
	}
	if (now && !error)
		count_apart(true);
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
			WRITE_ONCE(due_of(cpu)->sends_home, 0);
			is_due(&due_of(cpu)->turn, count_in(VIRTAX_SHORT_TURN));
		}
		cpumask_copy(&lent, now);
		mutex_unlock(&splitting);
	}
	free_cpumask_var(now);
	return error ? error : count;
}

static ssize_t own_show(struct kobject *object, struct kobj_attribute *attribute, char *buffer)
{
	ssize_t length;

	mutex_lock(&splitting);
	length = sysfs_emit(buffer, "%*pbl\n", cpumask_pr_args(&own));
	mutex_unlock(&splitting);
	return length;
}

static ssize_t own_store(struct kobject *object, struct kobj_attribute *attribute,
			 const char *buffer, size_t count)
{
	cpumask_var_t now;
	int error;

	if (!zalloc_cpumask_var(&now, GFP_KERNEL))
		return -ENOMEM;
	error = cpulist_parse(buffer, now);
	if (!error) {
		mutex_lock(&splitting);
		cpumask_copy(&own, now);
		mutex_unlock(&splitting);
	}
	free_cpumask_var(now);
	return error ? error : count;
}

static struct kobj_attribute own_attribute = __ATTR(own, 0600, own_show, own_store);
static struct kobj_attribute split_attribute = __ATTR(split, 0600, split_show, split_store);
static struct kobj_attribute lent_attribute = __ATTR(lent, 0600, lent_show, lent_store);

int virtax_split_init(struct kobject *directory, struct virtax_page *shared)
{
	unsigned int cpu;
	int error;

	page = shared;
	beat = max_t(u64, div_u64((u64)tsc_khz * MSEC_PER_SEC, HZ), 1);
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
	if (!error)
		error = sysfs_create_file(directory, &own_attribute.attr);
	if (error) {
		sysfs_remove_file(directory, &lent_attribute.attr);
		sysfs_remove_file(directory, &split_attribute.attr);
		free_pages_exact(dues, VIRTAX_DUES_SIZE);
		dues = NULL;
		return error;
	}
	virtax_guest_timers_at(page, virt_to_phys(dues) >> PAGE_SHIFT);
	virtax_guest_places(page, true);
	return 0;
}

/* Once its files are gone: nobody sets it any more. */
void virtax_split_exit(void)
{
	unsigned int cpu;

	if (!dues)
		return;
	set_split(false);
	/* Those that have a step to take do so as they go back to their program. */
	for_each_possible_cpu(cpu)
		while (smp_load_acquire(&(*per_cpu_ptr(&steps, cpu))[false].taken) ||
		       smp_load_acquire(&(*per_cpu_ptr(&steps, cpu))[true].taken))
			msleep(10);
	synchronize_rcu_tasks();
	virtax_guest_places(page, false);
	virtax_guest_timers_at(page, 0);
	free_pages_exact(dues, VIRTAX_DUES_SIZE);
}
