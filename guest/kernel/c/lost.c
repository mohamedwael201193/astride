#define pr_fmt(fmt) KBUILD_MODNAME ": " fmt

#include <linux/irq_work.h>
#include <linux/memory_hotplug.h>
#include <linux/mm.h>
#include <linux/module.h>
#include <linux/percpu.h>
#include <linux/sched/signal.h>
#include <linux/sched/task.h>
#include <linux/spinlock.h>
#include <linux/workqueue.h>
#include <asm/io.h>

#include "split.h"

/*
 * A worker that ran some of this machine's processors is lost, and with it the
 * memory that it alone had. The vmm has seen to it that this is programs'
 * memory and none of the kernel's, and that those processors did nothing in the
 * kernel since it last heard of them. So it is as if some memory of a server
 * had broken, and the kernel knows what to do about that:
 *
 * - The programs that ran there are killed. What their threads had done since
 *   the vmm last heard of them is not known, so none may go on.
 * - A page of theirs that others have too, of a file or of shared memory, is
 *   given to the kernel as one that is lost (memory_failure): it reads it from
 *   its file again, or tells whoever wrote it that it is gone.
 *
 * The vmm asks for each in turn, in words of the page that the two share, and
 * an NMI says that it asked, as for all it has to say (main.c). Until the
 * programs are killed it holds those processors, and another may be waiting for
 * one of them to answer an interrupt, with its own work held up. So nothing up
 * to there waits for anything or needs a thread: it is done in an interrupt, by
 * whichever processor can take one.
 */

#if IS_ENABLED(CONFIG_MEMORY_FAILURE)

/* Where in the page, and what (the vmm's halves/lost.rs has the same). */
#define VIRTAX_LOST_AT 640
#define VIRTAX_LOST_WORDS 40

enum { VIRTAX_LOST_PROGRAMS = 1, VIRTAX_LOST_LOOK = 2, VIRTAX_LOST_PAGES = 3 };

struct virtax_lost {
	/* Goes up with each question; and the last one that was seen to. */
	u32 asked;
	u32 answered;
	u32 what;
	u32 many;
	/*
	 * The tops of address spaces. Or pages, two words for some that lie
	 * together: the first of at most 64, shifted left by 12, and how many
	 * follow it; and a bit for each of them that others have too, which the
	 * second question sets and the third goes by.
	 */
	u64 words[VIRTAX_LOST_WORDS];
	/* How many programs were killed, and how many pages given up, for all questions so far. */
	u32 killed;
	u32 given_up;
	/* It cannot be done: init ran there. */
	u32 refused;
};

static struct virtax_lost *lost;

/*
 * Whether the thread's memory begins at one of these tops. It has it for as
 * long as it says so, and this looks again after it has read the top.
 */
static bool ran_there(struct task_struct *thread, u32 many)
{
	struct mm_struct *memory = READ_ONCE(thread->mm);
	u64 top;
	u32 at;

	if (!memory || thread->flags & PF_KTHREAD)
		return false;
	top = __pa(READ_ONCE(memory->pgd));
	smp_rmb();
	if (READ_ONCE(thread->mm) != memory)
		return false;
	for (at = 0; at < many; at++)
		if ((lost->words[at] & PHYSICAL_PAGE_MASK) == top)
			return true;
	return false;
}

static void kill_programs(u32 many)
{
	struct task_struct *program, *thread;

	rcu_read_lock();
	for_each_process(program) {
		bool there = false;

		/* The first thread may have ended before the others. */
		for_each_thread(program, thread)
			there |= ran_there(thread, many);
		if (!there)
			continue;
		if (is_global_init(program)) {
			lost->refused = 1;
			continue;
		}
		pr_warn("%s (%d) ran on a worker that is lost, and is killed\n", program->comm, task_pid_nr(program));
		send_sig_info(SIGKILL, SEND_SIG_PRIV, program);
		lost->killed++;
	}
	rcu_read_unlock();
}

/*
 * Only a killed program has a page of its own that may be written: one that it
 * shares with others since a fork may only be read, and is not lost. A free
 * page has nothing to lose. What is left others may have too.
 */
static bool others_have(u64 frame)
{
	struct page *page = pfn_to_online_page(frame);
	struct folio *folio;

	if (!page)
		return false;
	folio = page_folio(page);
	return folio_ref_count(folio) && !folio_test_anon(folio);
}

static void look(u32 many)
{
	u32 at, next;

	for (at = 0; at + 1 < many; at += 2) {
		u64 first = lost->words[at] >> 12, bits = 0;

		for (next = 0; next <= (lost->words[at] & 63); next++)
			bits |= (u64)others_have(first + next) << next;
		lost->words[at + 1] = bits;
	}
}

/* That may sleep, and wait for all processors: they are all back by then. */
static void give_up(struct work_struct *work)
{
	u32 asked = smp_load_acquire(&lost->asked), many, at, next;

	if (asked == lost->answered || READ_ONCE(lost->what) != VIRTAX_LOST_PAGES)
		return;
	many = min_t(u32, READ_ONCE(lost->many), VIRTAX_LOST_WORDS);
	for (at = 0; at + 1 < many; at += 2) {
		for (next = 0; next < 64; next++) {
			if (!(lost->words[at + 1] >> next & 1))
				continue;
			memory_failure((lost->words[at] >> 12) + next, 0);
			lost->given_up++;
			cond_resched();
		}
	}
	smp_store_release(&lost->answered, asked);
}

static DECLARE_WORK(giving_up, give_up);
static DEFINE_RAW_SPINLOCK(answering);

static void answer(struct irq_work *work)
{
	u32 asked, many;

	/* Another processor is at it, or was a moment ago: the vmm says so again until it is answered. */
	if (!raw_spin_trylock(&answering))
		return;
	asked = smp_load_acquire(&lost->asked);
	many = min_t(u32, READ_ONCE(lost->many), VIRTAX_LOST_WORDS);
	if (asked != lost->answered) {
		switch (READ_ONCE(lost->what)) {
		case VIRTAX_LOST_PAGES:
			queue_work(system_highpri_wq, &giving_up);
			break;
		case VIRTAX_LOST_PROGRAMS:
			kill_programs(many);
			smp_store_release(&lost->answered, asked);
			break;
		case VIRTAX_LOST_LOOK:
			look(many);
			smp_store_release(&lost->answered, asked);
			break;
		}
	}
	raw_spin_unlock(&answering);
}

static DEFINE_PER_CPU(struct irq_work, queueing) = IRQ_WORK_INIT_HARD(answer);

/* In the handler of an NMI: whether the vmm asks for something that is not seen to yet. */
bool virtax_lost_asked(void)
{
	if (!lost || READ_ONCE(lost->asked) == READ_ONCE(lost->answered))
		return false;
	irq_work_queue(this_cpu_ptr(&queueing));
	return true;
}

void virtax_lost_init(struct virtax_page *page)
{
	lost = (void *)page + VIRTAX_LOST_AT;
	virtax_guest_know_lost(page);
}

void virtax_lost_exit(void)
{
	int cpu;

	for_each_possible_cpu(cpu)
		irq_work_sync(per_cpu_ptr(&queueing, cpu));
	cancel_work_sync(&giving_up);
	lost = NULL;
}

#else

bool virtax_lost_asked(void)
{
	return false;
}

void virtax_lost_init(struct virtax_page *page)
{
}

void virtax_lost_exit(void)
{
}

#endif
