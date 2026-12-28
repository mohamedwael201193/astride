/*
 * rate PROGRAMS SECONDS: how much a machine gets done when as many programs
 * compute at once, each on 16 KiB of its own, by the clock on the wall.
 *
 * First one computes alone, for a fifth of a second: that is what one processor
 * does. Then all of them, and each counts what it did in every tenth of a
 * second. The first line says how many processors' worth all of them did, the
 * second when they began, and the rest is the same tenth by tenth.
 *
 * They tell the time by the processor's own count. The kernel's clock is read
 * from a page that the kernel writes all along, which on a machine in two halves
 * is a load of its own.
 */
#define _GNU_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#include <x86intrin.h>

#define WORDS 4096
#define TENTHS 6000

static double clock_of(clockid_t which)
{
	struct timespec at;

	clock_gettime(which, &at);
	return at.tv_sec + at.tv_nsec / 1e9;
}

static uint32_t work(uint32_t *own)
{
	uint32_t hash = 0x9e3779b9;

	for (int round = 0; round < 4; round++)
		for (int at = 0; at < WORDS; at++) {
			hash = (hash ^ own[at]) * 16777619u;
			hash = (hash << 13 | hash >> 19) + at;
			own[at] += hash;
		}
	return hash;
}

int main(int count, char **words)
{
	int programs = count > 1 ? atoi(words[1]) : 0;
	double seconds = count > 2 ? atof(words[2]) : 0;
	int tenths = seconds * 10;
	uint32_t *own = aligned_alloc(4096, WORDS * sizeof(*own));
	volatile uint32_t sink;
	double began, per_second, alone, total = 0, wall;
	uint64_t ticks;
	long done = 0;
	float(*did)[TENTHS];

	if (programs < 1 || tenths < 1 || tenths > TENTHS || !own) {
		fprintf(stderr, "usage: rate PROGRAMS SECONDS\n");
		return 2;
	}
	memset(own, 1, WORDS * sizeof(*own));
	did = mmap(NULL, sizeof(*did) * programs, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
	if (did == MAP_FAILED) {
		perror("rate");
		return 2;
	}

	began = clock_of(CLOCK_MONOTONIC);
	ticks = __rdtsc();
	while (clock_of(CLOCK_MONOTONIC) - began < 0.05)
		;
	per_second = (__rdtsc() - ticks) / (clock_of(CLOCK_MONOTONIC) - began);

	began = clock_of(CLOCK_MONOTONIC);
	while (clock_of(CLOCK_MONOTONIC) - began < 0.2)
		for (int at = 0; at < 20; at++, done++)
			sink = work(own);
	alone = done / (clock_of(CLOCK_MONOTONIC) - began);

	wall = clock_of(CLOCK_REALTIME);
	began = clock_of(CLOCK_MONOTONIC);
	for (int which = 0; which < programs; which++) {
		static float mine[TENTHS];
		double late, at;

		if (fork())
			continue;
		memset(own, which, WORDS * sizeof(*own));
		ticks = __rdtsc();
		late = clock_of(CLOCK_MONOTONIC) - began;
		while ((at = late + (__rdtsc() - ticks) / per_second) < seconds) {
			for (int more = 0; more < 8; more++)
				sink = work(own);
			mine[(int)(at * 10)] += 8;
		}
		memcpy(did[which], mine, sizeof(mine));
		_exit(0);
	}
	while (wait(NULL) > 0)
		;
	seconds = tenths / 10.0;
	for (int which = 0; which < programs; which++)
		for (int at = 0; at < tenths; at++)
			total += did[which][at];
	printf("%d programs did what %.2f processors would in %.1f s: %.0f%%, and ended after %.2f s\n", programs,
	       total / (alone * seconds), seconds, 100 * total / (alone * programs * seconds),
	       clock_of(CLOCK_MONOTONIC) - began);
	printf("began %.3f\n", wall);
	for (int at = 0; at < tenths; at++) {
		double all = 0;

		for (int which = 0; which < programs; which++)
			all += did[which][at];
		printf("%.2f%s", all * 10 / alone, at % 10 == 9 || at == tenths - 1 ? "\n" : " ");
	}
	(void)sink;
	return 0;
}
