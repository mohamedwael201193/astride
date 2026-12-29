/*
 * check SECONDS THREADS [wrong]: threads of one program, one on each processor, work on
 * the same memory all along, and every write that is lost, torn or read too old
 * is counted. Ends with 1 if there was any.
 *
 * Each thread, again and again: adds to words that all of them add to; takes a
 * lock that all of them take, and finds 64 words as whoever had it before left
 * them; writes a part of its own pages (74 of 512) and reads them back; and passes a turn on.
 *
 * With `wrong` the additions are a read and then a write, as a program with a
 * mistake does them: some are lost, and a check that finds none finds nothing.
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
#define SHARED (64 * 512)
/* Fewer pages of each thread's own for a try in which all of them are to be kept. */
#ifndef OWN
#define OWN 512
#endif

struct did {
	uint64_t added, locked, read_back;
};

static _Atomic uint64_t *shared;
static uint64_t *own;
static int threads, wrongly;
static _Atomic int over;
static _Atomic uint64_t wrong, turn;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static uint64_t under[64], locked;
static struct did did[MOST];

static void *run(void *which)
{
	int id = (int)(intptr_t)which;
	uint64_t *mine = own + (uint64_t)id * OWN * 512;
	uint64_t dice = id * 7919 + 1, round = 0;
	cpu_set_t only;

	CPU_ZERO(&only);
	CPU_SET(id, &only);
	sched_setaffinity(0, sizeof(only), &only);
	while (!atomic_load(&over)) {
		for (int more = 0; more < 200; more++, did[id].added++) {
			dice ^= dice << 13;
			dice ^= dice >> 7;
			dice ^= dice << 17;
			if (wrongly)
				atomic_store(&shared[(dice >> 9) % 8], atomic_load(&shared[(dice >> 9) % 8]) + 1);
			else
				atomic_fetch_add(&shared[(dice >> 9) % SHARED], 1);
		}
		for (int more = 0; more < 20; more++, did[id].locked++) {
			uint64_t before;

			pthread_mutex_lock(&lock);
			before = locked++;
			for (int at = 0; at < 64; at++) {
				if (under[at] != before)
					atomic_fetch_add(&wrong, 1);
				under[at] = before + 1;
			}
			pthread_mutex_unlock(&lock);
		}
		round++;
		for (uint64_t page = 0; page < OWN; page += 7)
			mine[page * 512 + (round & 511)] = round * 31 + page;
		for (uint64_t page = 0; page < OWN; page += 7, did[id].read_back++)
			if (mine[page * 512 + (round & 511)] != round * 31 + page)
				atomic_fetch_add(&wrong, 1);
		if (atomic_load(&turn) % threads == (uint64_t)id)
			atomic_fetch_add(&turn, 1);
	}
	return NULL;
}

int main(int count, char **words)
{
	int seconds = count > 1 ? atoi(words[1]) : 0;
	pthread_t each[MOST];
	struct did all = { 0 };
	uint64_t found = 0;

	threads = count > 2 ? atoi(words[2]) : 0;
	wrongly = count > 3;
	if (seconds < 1 || threads < 1 || threads > MOST) {
		fprintf(stderr, "usage: check SECONDS THREADS [wrong]\n");
		return 2;
	}
	shared = mmap(NULL, SHARED * 8, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
	own = mmap(NULL, (size_t)threads * OWN * 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
	if (shared == MAP_FAILED || own == MAP_FAILED) {
		perror("check");
		return 2;
	}
	for (int id = 0; id < threads; id++)
		pthread_create(&each[id], NULL, run, (void *)(intptr_t)id);
	for (int second = 1; second <= seconds; second++) {
		sleep(1);
		printf("%d s, %lu wrong\n", second, (unsigned long)atomic_load(&wrong));
		fflush(stdout);
	}
	atomic_store(&over, 1);
	printf("additions by each processor:");
	for (int id = 0; id < threads; id++) {
		pthread_join(each[id], NULL);
		printf(" %lu", (unsigned long)did[id].added);
		all.added += did[id].added;
		all.locked += did[id].locked;
		all.read_back += did[id].read_back;
	}
	printf("\n");
	for (int at = 0; at < SHARED; at++)
		found += atomic_load(&shared[at]);
	if (found != all.added || locked != all.locked)
		atomic_fetch_add(&wrong, 1);
	printf("%lu additions, %lu found; %lu times under the lock, %lu found; %lu pages read back; %lu wrong\n",
	       (unsigned long)all.added, (unsigned long)found, (unsigned long)all.locked, (unsigned long)locked,
	       (unsigned long)all.read_back, (unsigned long)atomic_load(&wrong));
	return atomic_load(&wrong) != 0;
}
