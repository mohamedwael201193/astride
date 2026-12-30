#include <linux/delay.h>
#include <linux/ktime.h>
#include <linux/mm.h>
#include <linux/sched/signal.h>
#include <linux/slab.h>
#include <linux/spinlock.h>
#include <linux/uaccess.h>
#include <linux/wait.h>

#include "abi.h"
#include "virtax.h"

/*
 * What the faults of a memory in two halves wait on, and the pages they ask
 * of the other side, for its vmm to read. Each fault that waits asks for one
 * page at most, and a page is asked for once until it comes, so the ring is
 * full only with more faults waiting than it holds; those try again.
 */
#define VIRTAX_WANTS 4096
#define VIRTAX_CAME 64
/*
 * The vmm asks what is wanted many times a second. One that has not for this
 * long is gone, or as good as. It is given long: a server whose disk is slow may
 * hold it up as memory is put away there, and what is said to be lost here ends
 * the machine.
 */
#define VIRTAX_UNASKED (120 * HZ)
/* Of so many threads it is counted how long each waited: a machine's processors are at most half as many. */
#define VIRTAX_WAITERS 512

/* How long a thread waited for pages of this memory in all. */
struct virtax_waiter {
	pid_t thread;
	atomic64_t waited;
};

struct virtax_apart {
	spinlock_t lock;
	u32 first;
	u32 count;
	bool ended;
	bool lost;
	/* Whoever a signal is pending for is waited for: it waits for no page. */
	bool hurry;
	/* When the vmm last asked what is wanted, in jiffies. */
	unsigned long asked;
	/* What that was when it seemed long ago, and when it did so first. */
	unsigned long doubted;
	unsigned long doubts;
	/* How often it was, since the memory was made: never less again. */
	atomic_t losses;
	wait_queue_head_t wants;
	wait_queue_head_t came[VIRTAX_CAME];
	atomic_t arrivals[VIRTAX_CAME];
	u64 ring[VIRTAX_WANTS];
	struct virtax_waiter waiters[VIRTAX_WAITERS];
};

void *virtax_apart_new(void)
{
	struct virtax_apart *apart = kvzalloc(sizeof(*apart), GFP_KERNEL);
	u32 at;

	if (!apart)
		return NULL;
	spin_lock_init(&apart->lock);
	apart->asked = jiffies;
	init_waitqueue_head(&apart->wants);
	for (at = 0; at < VIRTAX_CAME; at++)
		init_waitqueue_head(&apart->came[at]);
	return apart;
}

void virtax_apart_free(struct virtax_apart *apart)
{
	kvfree(apart);
}

bool virtax_apart_ended(struct virtax_apart *apart)
{
	return smp_load_acquire(&apart->ended);
}

void virtax_apart_end(struct virtax_apart *apart)
{
	u32 at;

	WRITE_ONCE(apart->lost, false);
	smp_store_release(&apart->ended, true);
	wake_up_all(&apart->wants);
	for (at = 0; at < VIRTAX_CAME; at++) {
		atomic_inc(&apart->arrivals[at]);
		wake_up_all(&apart->came[at]);
	}
}

/*
 * The other side is gone for good, and the pages it had alone with it: what
 * waits for one is told so (virtax_fault), and what reads the memory for
 * somebody else asks whether it is lost once it has read.
 */
void virtax_apart_lose(struct virtax_apart *apart)
{
	u32 at;

	/* Counted before a fault is given a page that is none of the machine's. */
	atomic_inc(&apart->losses);
	smp_store_release(&apart->lost, true);
	wake_up_all(&apart->wants);
	for (at = 0; at < VIRTAX_CAME; at++) {
		atomic_inc(&apart->arrivals[at]);
		wake_up_all(&apart->came[at]);
	}
}

bool virtax_apart_lost(struct virtax_apart *apart)
{
	return smp_load_acquire(&apart->lost);
}

/* Those that wait look for a signal of theirs again: it was sent before this is said. */
void virtax_apart_hurry(struct virtax_apart *apart, bool on)
{
	u32 at;

	smp_store_release(&apart->hurry, on);
	for (at = 0; on && at < VIRTAX_CAME; at++)
		wake_up_all(&apart->came[at]);
}

u32 virtax_apart_losses(struct virtax_apart *apart)
{
	return atomic_read_acquire(&apart->losses);
}

/* A memory joined and now in halves again: nothing asked before counts. */
void virtax_apart_again(struct virtax_apart *apart)
{
	spin_lock(&apart->lock);
	apart->first = 0;
	apart->count = 0;
	spin_unlock(&apart->lock);
	WRITE_ONCE(apart->asked, jiffies);
	WRITE_ONCE(apart->lost, false);
	smp_store_release(&apart->ended, false);
}

bool virtax_apart_want(struct virtax_apart *apart, u64 want)
{
	bool room;

	spin_lock(&apart->lock);
	room = apart->count < VIRTAX_WANTS;
	if (room)
		apart->ring[(apart->first + apart->count++) % VIRTAX_WANTS] = want;
	spin_unlock(&apart->lock);
	if (room)
		wake_up(&apart->wants);
	return room;
}

void virtax_apart_came(struct virtax_apart *apart, u64 page)
{
	atomic_inc(&apart->arrivals[page % VIRTAX_CAME]);
	wake_up_all(&apart->came[page % VIRTAX_CAME]);
}

u32 virtax_apart_seen(struct virtax_apart *apart, u64 page)
{
	return atomic_read(&apart->arrivals[page % VIRTAX_CAME]);
}

/*
 * A vmm that ended while the machine was in two halves leaves nobody to bring
 * a page. What it left behind may wait for one still: KVM's own threads do,
 * which no signal ends and the last of the vmm's threads waits for, so that
 * neither would ever go. The other side counts as lost then.
 *
 * A worker that stood still for so long finds the same as it goes on, and its vmm is as
 * alive as this thread: so it is one that has not asked for half a second more either.
 */
static void virtax_apart_unasked(struct virtax_apart *apart)
{
	unsigned long asked = READ_ONCE(apart->asked);

#ifdef VIRTAX_TEST_HOOKS
	if (virtax_jump_unasked())
		asked = jiffies - VIRTAX_UNASKED - HZ;
#endif
	if (!time_after(jiffies, asked + VIRTAX_UNASKED) || virtax_apart_ended(apart) || virtax_apart_lost(apart))
		return;
	if (READ_ONCE(apart->doubted) != asked || !READ_ONCE(apart->doubts)) {
		WRITE_ONCE(apart->doubted, asked);
		WRITE_ONCE(apart->doubts, jiffies | 1);
		return;
	}
	if (time_after(jiffies, READ_ONCE(apart->doubts) + HZ / 2))
		virtax_apart_lose(apart);
}

/* This thread waited since `since`: its vmm judges by that where a processor is best off. */
static void virtax_apart_waited(struct virtax_apart *apart, u64 since)
{
	pid_t self = task_pid_nr(current);
	u32 at, tried;

	for (tried = 0, at = self % VIRTAX_WAITERS; tried < VIRTAX_WAITERS; tried++, at = (at + 1) % VIRTAX_WAITERS) {
		struct virtax_waiter *waiter = &apart->waiters[at];
		pid_t thread = READ_ONCE(waiter->thread);

		if (!thread)
			thread = cmpxchg(&waiter->thread, 0, self) ?: self;
		if (thread == self) {
			atomic64_add(ktime_get_ns() - since, &waiter->waited);
			return;
		}
	}
}

/* How long each thread waited in all, as far as there is room for them in `entries`. */
long virtax_apart_waits(struct virtax_apart *apart, struct virtax_waits *waits)
{
	struct virtax_wait __user *into = (void __user *)waits->entries;
	u32 at, count = 0;

	for (at = 0; at < VIRTAX_WAITERS && count < waits->capacity; at++) {
		struct virtax_wait wait = {
			.thread = READ_ONCE(apart->waiters[at].thread),
			.waited = atomic64_read(&apart->waiters[at].waited),
		};

		if (!wait.thread)
			continue;
		if (copy_to_user(&into[count++], &wait, sizeof(wait)))
			return -EFAULT;
	}
	waits->count = count;
	return 0;
}

/*
 * Waits until a page of this page's queue came since `seen` was read, under
 * the page's bucket, or a second passed: the fault is then taken again. A
 * signal ends the wait, so that a processor's thread is stopped as ever.
 *
 * The kernel itself may be what touched the page, for the program (KVM writes
 * a processor's stolen time so): then the access is made again at once, signal
 * or not, and never gets to where the signal would be seen to. Were the wait
 * over at once each time, the thread would go round for good without giving
 * its processor away, and with one such thread on each processor nothing would
 * be left to bring the page. So a wait of the kernel's that begins with a
 * signal pending sleeps all the same, a moment at a time: KVM's own look for a
 * page sees the signal after the first.
 */
void virtax_apart_wait(struct virtax_apart *apart, u64 page, u32 seen, bool by_user)
{
	u32 at = page % VIRTAX_CAME;
	u64 since = ktime_get_ns();
	long left;

	if (!by_user && signal_pending(current)) {
		virtax_apart_wait_briefly(apart, page, seen, NULL);
		return;
	}
	left = wait_event_interruptible_timeout(apart->came[at],
					      atomic_read(&apart->arrivals[at]) != seen || READ_ONCE(apart->ended) ||
						      READ_ONCE(apart->lost),
					      HZ);
	virtax_apart_waited(apart, since);
	if (!left)
		virtax_apart_unasked(apart);
}

/* How long a wait under the lock of the process goes on, and one of a thread that is wanted elsewhere. */
#define VIRTAX_BRIEFLY 1000
#define VIRTAX_WANTED 4
/* And one of such a thread while the vmm cannot wait for it, in microseconds. */
#define VIRTAX_HURRIED 5

/*
 * As virtax_apart_wait, for a fault whose caller holds the lock of its
 * process's memory (`vmf`) and was told not to wait: it waits all the same,
 * until something else needs that lock to write under it. That may be the vmm
 * itself, which brings the page. Whether a page came.
 *
 * To give up is dear: KVM then has a thread of its own fetch the page, always
 * to be written, so that one that both halves only read is taken from the
 * other, and meanwhile it tells the machine's kernel to run something else.
 *
 * Without `vmf` it is a wait of a thread that a signal is pending for, a few
 * milliseconds long. The end of the program cuts either short: a processor's
 * thread that is wanted for something else is had a moment later, when the
 * page is here. A signal cuts either short too while the vmm says that it cannot
 * wait: it holds all processors out, and the page may come from another worker
 * that waits for this one to have done so.
 */
bool virtax_apart_wait_briefly(struct virtax_apart *apart, u64 page, u32 seen, struct vm_fault *vmf)
{
	u32 at = page % VIRTAX_CAME, left = vmf ? VIRTAX_BRIEFLY : VIRTAX_WANTED;
	u64 since = ktime_get_ns();
	bool came = false, called = false;

	/* KVM's look for a page sees the signal then; an access of its own is made again, and gives its processor away. */
	if (!vmf && READ_ONCE(apart->hurry)) {
		usleep_range(VIRTAX_HURRIED, 2 * VIRTAX_HURRIED);
		return false;
	}
	while (left--) {
		if (!wait_event_hrtimeout(apart->came[at],
					  atomic_read(&apart->arrivals[at]) != seen || READ_ONCE(apart->ended) ||
						  READ_ONCE(apart->lost) ||
						  (called = READ_ONCE(apart->hurry) && signal_pending(current)),
					  ms_to_ktime(1))) {
			came = !called;
			break;
		}
		if (fatal_signal_pending(current) || (vmf && mmap_lock_is_contended(vmf->vma->vm_mm)))
			break;
	}
	virtax_apart_waited(apart, since);
	if (!came)
		virtax_apart_unasked(apart);
	return came;
}

/* The pages asked for, oldest first: waits up to `wait_ms` for the first. */
long virtax_apart_wants(struct virtax_apart *apart, struct virtax_wants *wants)
{
	u64 taken[64];
	u32 at = 0;
	u64 until;
	long left;

	WRITE_ONCE(apart->asked, jiffies);
	/* Asks come in quick succession: it looks for the next a moment before it sleeps. */
	until = ktime_get_ns() + (u64)min_t(u32, wants->awake_us, 1000) * NSEC_PER_USEC;
	while (!READ_ONCE(apart->count) && !READ_ONCE(apart->ended) && ktime_get_ns() < until) {
		if (need_resched() || signal_pending(current))
			break;
		cpu_relax();
	}
	left = wait_event_interruptible_timeout(apart->wants, READ_ONCE(apart->count) || READ_ONCE(apart->ended),
						msecs_to_jiffies(wants->wait_ms));
	if (left < 0)
		return -EINTR;
	spin_lock(&apart->lock);
	while (apart->count && at < ARRAY_SIZE(taken) && at < wants->capacity) {
		taken[at++] = apart->ring[apart->first];
		apart->first = (apart->first + 1) % VIRTAX_WANTS;
		apart->count--;
	}
	spin_unlock(&apart->lock);
	wants->count = at;
	return copy_to_user((void __user *)wants->pages, taken, at * sizeof(taken[0])) ? -EFAULT : 0;
}
