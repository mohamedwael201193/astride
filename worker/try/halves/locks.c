/*
 * locks SECONDS THREADS [LOCKS]: threads of one program, one on each processor, take
 * locks that are alone on their pages: such a page is all zeros while its locks are
 * free, and the same each time that one of them is held. So are the locks of a file
 * system in a kernel's memory. Under each lock a count goes up by a read and a
 * write, on a page of its own. Two that hold one lock lose a count: ends with 1 if
 * any is lost.
 */
#define _GNU_SOURCE
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <unistd.h>

#define MOST 256
#define WORDS 512

static _Atomic uint64_t *held;
static volatile uint64_t *counts;
static int threads, locks = 4;
static _Atomic int over;
static uint64_t took[MOST][8];

static void *run(void *which)
{
	int id = (int)(intptr_t)which;
	uint64_t dice = id * 7919 + 1;
	cpu_set_t only;

	CPU_ZERO(&only);
	CPU_SET(id, &only);
	sched_setaffinity(0, sizeof(only), &only);
	while (!atomic_load(&over)) {
		_Atomic uint64_t *lock;
		uint64_t none = 0;
		int one;

		dice ^= dice << 13;
		dice ^= dice >> 7;
		dice ^= dice << 17;
		one = (dice >> 9) % locks;
		lock = &held[one * WORDS];
		while (!atomic_compare_exchange_weak(lock, &none, 1)) {
			none = 0;
			if (atomic_load(&over))
				return NULL;
			sched_yield();
		}
		counts[one * WORDS] = counts[one * WORDS] + 1;
		took[id][0]++;
		atomic_store(lock, 0);
		/* Long enough for others to find the lock free. */
		for (int wait = (dice >> 20) % 2000; wait; wait--)
			atomic_signal_fence(memory_order_seq_cst);
	}
	return NULL;
}

int main(int count, char **words)
{
	int seconds = count > 1 ? atoi(words[1]) : 0;
	uint64_t all = 0, found = 0;
	pthread_t each[MOST];

	threads = count > 2 ? atoi(words[2]) : 0;
	locks = count > 3 ? atoi(words[3]) : locks;
	if (seconds < 1 || threads < 1 || threads > MOST || locks < 1 || locks > 4096) {
		fprintf(stderr, "usage: locks SECONDS THREADS [LOCKS]\n");
		return 2;
	}
	held = mmap(NULL, locks * WORDS * 8, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
	counts = mmap(NULL, locks * WORDS * 8, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
	if (held == MAP_FAILED || counts == MAP_FAILED) {
		perror("locks");
		return 2;
	}
	for (int id = 0; id < threads; id++)
		pthread_create(&each[id], NULL, run, (void *)(intptr_t)id);
	sleep(seconds);
	atomic_store(&over, 1);
	for (int id = 0; id < threads; id++) {
		pthread_join(each[id], NULL);
		all += took[id][0];
	}
	for (int one = 0; one < locks; one++)
		found += counts[one * WORDS];
	printf("%lu times under %d locks, %lu counted, %lu lost\n", (unsigned long)all, locks, (unsigned long)found,
	       (unsigned long)(all - found));
	return all != found;
}
