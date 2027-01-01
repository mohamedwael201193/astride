/*
 * large MIB THREADS [ROUNDS [wrong]]: threads, one on each processor, fill so many MiB
 * of memory, each its own part, and read it back; then each reads the part of
 * the next one. Every word is known by its place and the round, so one that is
 * lost, old or of another page is counted. Ends with 1 if there was any. Of each
 * part it says how long the slowest MiB of any thread took. With
 * `wrong` each thread leaves one word out in each round, which has to be found.
 */
#define _GNU_SOURCE
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

#define MOST 256

static uint64_t *memory, words, rounds;
static int threads, wrongly;
static pthread_barrier_t together;
static _Atomic uint64_t wrong, longest;

static double now(void)
{
	struct timespec time;

	clock_gettime(CLOCK_MONOTONIC, &time);
	return time.tv_sec + time.tv_nsec / 1e9;
}

static uint64_t word(uint64_t at, uint64_t round)
{
	return (at ^ round << 48) * 0x9e3779b97f4a7c15ULL;
}

#define ONE_MIB ((1 << 20) / sizeof(uint64_t))

/* A MiB is done that was begun at `since`. */
static double done(double since)
{
	double at = now();
	uint64_t took = (at - since) * 1e6, most = atomic_load(&longest);

	while (took > most && !atomic_compare_exchange_weak(&longest, &most, took))
		;
	return at;
}

static uint64_t ends(uint64_t at, uint64_t to)
{
	return to - at < ONE_MIB ? to : at + ONE_MIB;
}

static void writes(uint64_t from, uint64_t to, uint64_t round)
{
	double since = now();

	for (uint64_t at = from, end; at < to; since = done(since))
		for (end = ends(at, to); at < end; at++)
			memory[at] = word(at, round);
}

static void reads(uint64_t from, uint64_t to, uint64_t round)
{
	uint64_t bad = 0;
	double since = now();

	for (uint64_t at = from, end; at < to; since = done(since))
		for (end = ends(at, to); at < end; at++)
			bad += memory[at] != word(at, round);
	atomic_fetch_add(&wrong, bad);
}

static void said(int id, const char *what, uint64_t round, double since)
{
	static double at;

	if (pthread_barrier_wait(&together) == PTHREAD_BARRIER_SERIAL_THREAD) {
		at = now();
		printf("round %lu, %s: %.2f GiB/s, wrong %lu, the longest MiB took %.2f s\n", (unsigned long)round, what,
		       words * 8 / (at - since) / (1 << 30), (unsigned long)atomic_load(&wrong),
		       atomic_exchange(&longest, 0) / 1e6);
		fflush(stdout);
	}
	(void)id;
	pthread_barrier_wait(&together);
}

static void *run(void *which)
{
	int id = (int)(intptr_t)which, next = (id + 1) % threads;
	uint64_t part = words / threads;
	cpu_set_t only;

	CPU_ZERO(&only);
	CPU_SET(id, &only);
	sched_setaffinity(0, sizeof(only), &only);
	for (uint64_t round = 1; round <= rounds; round++) {
		double since = now();

		writes(id * part, (id + 1) * part, round);
		if (wrongly)
			memory[id * part + part / 2] = 0;
		said(id, "each writes its own", round, since);
		since = now();
		reads(id * part, (id + 1) * part, round);
		said(id, "each reads its own", round, since);
		since = now();
		reads(next * part, (next + 1) * part, round);
		said(id, "each reads the next one's", round, since);
	}
	return NULL;
}

int main(int count, char **given)
{
	uint64_t mib = count > 1 ? strtoull(given[1], NULL, 10) : 0;
	pthread_t each[MOST];

	threads = count > 2 ? atoi(given[2]) : 0;
	rounds = count > 3 ? strtoull(given[3], NULL, 10) : 1;
	wrongly = count > 4;
	if (!mib || threads < 1 || threads > MOST) {
		fprintf(stderr, "usage: large MIB THREADS [ROUNDS [wrong]]\n");
		return 2;
	}
	words = (mib << 20) / 8 / threads * threads;
	memory = mmap(NULL, words * 8, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
	if (memory == MAP_FAILED) {
		perror("large");
		return 2;
	}
	pthread_barrier_init(&together, NULL, threads);
	for (int id = 0; id < threads; id++)
		pthread_create(&each[id], NULL, run, (void *)(intptr_t)id);
	for (int id = 0; id < threads; id++)
		pthread_join(each[id], NULL);
	printf("%lu MiB by %d threads, WRONG %lu\n", (unsigned long)mib, threads, (unsigned long)atomic_load(&wrong));
	return atomic_load(&wrong) != 0;
}
