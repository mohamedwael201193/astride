/*
 * turns PROCESSOR SECONDS: two threads compute on one processor, both all the
 * time. How long each waited for its turn, and how many ticks ended them.
 */
#define _GNU_SOURCE
#include <pthread.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <x86intrin.h>

#define MOST 100000

static int processor;
static volatile int over;
static double per_ms;
static double waits[2][MOST];
static int many[2];

static double now_ms(void)
{
	struct timespec at;

	clock_gettime(CLOCK_MONOTONIC, &at);
	return at.tv_sec * 1e3 + at.tv_nsec / 1e6;
}

static void *run(void *which)
{
	int id = (int)(intptr_t)which;
	uint64_t before = __rdtsc();
	cpu_set_t only;

	CPU_ZERO(&only);
	CPU_SET(processor, &only);
	sched_setaffinity(0, sizeof(only), &only);
	while (!over) {
		uint64_t now = __rdtsc();
		double gone = (now - before) / per_ms;

		if (gone > 0.7 && many[id] < MOST)
			waits[id][many[id]++] = gone;
		before = now;
	}
	return NULL;
}

static long ticks(void)
{
	FILE *file = fopen("/proc/interrupts", "r");
	char *line = NULL, *at;
	size_t room = 0;
	long found = 0;

	while (file && getline(&line, &room, file) > 0)
		if ((at = strstr(line, "LOC:"))) {
			at += 4;
			for (int each = 0; each <= processor; each++)
				found = strtol(at, &at, 10);
		}
	if (file)
		fclose(file);
	free(line);
	return found;
}

static int larger(const void *one, const void *other)
{
	double left = *(const double *)one, right = *(const double *)other;

	return (left > right) - (left < right);
}

int main(int count, char **words)
{
	pthread_t threads[2];
	uint64_t began;
	double from;
	long before;

	if (count != 3) {
		fprintf(stderr, "usage: turns PROCESSOR SECONDS\n");
		return 2;
	}
	processor = atoi(words[1]);
	from = now_ms();
	began = __rdtsc();
	usleep(100000);
	per_ms = (__rdtsc() - began) / (now_ms() - from);
	for (int id = 0; id < 2; id++)
		pthread_create(&threads[id], NULL, run, (void *)(intptr_t)id);
	before = ticks();
	sleep(atoi(words[2]));
	before = ticks() - before;
	over = 1;
	for (int id = 0; id < 2; id++) {
		int all;

		pthread_join(threads[id], NULL);
		all = many[id];
		qsort(waits[id], all, sizeof(double), larger);
		printf("thread %d waited %d times on processor %d: ms median %.1f, p99 %.1f, most %.1f\n", id, all,
		       processor, all ? waits[id][all / 2] : 0, all ? waits[id][all * 99 / 100] : 0,
		       all ? waits[id][all - 1] : 0);
	}
	printf("%ld ticks\n", before);
	return 0;
}
