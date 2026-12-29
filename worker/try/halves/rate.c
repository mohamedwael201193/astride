/*
 * rate PROGRAMS SECONDS [live]: how much a machine gets done when as many
 * programs compute at once, each on 16 KiB of its own, by the clock on the wall.
 *
 * Each counts the passes it made over its own memory in every tenth of a second.
 * The first line says how many all of them made in a second, in thousands, the
 * second when they began, and the rest is the same tenth by tenth. What that is
 * worth is for whoever runs it to say, by what another machine does: a program
 * that computes alone for a moment first is no measure, for how fast it is
 * depends on what else the server does then.
 *
 * With `live` each tenth is printed as it ends, for a machine that may end in
 * the middle of it: what all did, and then each program by itself. One that
 * stands still as a tenth ends has not said yet what it did in it, so once all
 * are done each says it all again, in a line of its own. Without `live` the
 * programs keep their counts to themselves until they are done, so that nothing
 * is shared between processors.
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

/* The kernel's clock and the processor's count at one moment: of some tries that
 * with the least between the two counts around the clock. */
static double both_at_once(uint64_t *ticks)
{
	uint64_t least = ~0ull;
	double at = 0;

	for (int more = 0; more < 200; more++) {
		uint64_t before = __rdtsc();
		double now = clock_of(CLOCK_MONOTONIC);
		uint64_t after = __rdtsc();

		if (after - before < least) {
			least = after - before;
			*ticks = before + least / 2;
			at = now;
		}
	}
	return at;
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
	int live = count > 3;
	double began, per_second, total = 0, wall;
	uint64_t ticks, then;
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

	began = both_at_once(&ticks);
	usleep(500000);
	per_second = both_at_once(&then) - began;
	per_second = (then - ticks) / per_second;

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
			if (live && at >= 0.1)
				__atomic_store(&did[which][(int)(at * 10) - 1], &mine[(int)(at * 10) - 1], __ATOMIC_RELAXED);
		}
		memcpy(did[which], mine, sizeof(mine));
		_exit(0);
	}
	if (live)
		printf("began %.3f\n", wall);
	for (int at = 0; live && at < tenths; at++) {
		double all = 0, left = began + (at + 1.3) / 10 - clock_of(CLOCK_MONOTONIC);

		if (left > 0)
			usleep(left * 1e6);
		for (int which = 0; which < programs; which++)
			all += did[which][at];
		printf("%.1f", all / 100);
		for (int which = 0; which < programs; which++)
			printf(" %.2f", did[which][at] / 100);
		printf("\n");
		fflush(stdout);
	}
	while (wait(NULL) > 0)
		;
	seconds = tenths / 10.0;
	for (int which = 0; which < programs; which++)
		for (int at = 0; at < tenths; at++)
			total += did[which][at];
	printf("%d programs: %.1f thousand passes a second for %.1f s, and ended after %.2f s\n", programs,
	       total / seconds / 1000, seconds, clock_of(CLOCK_MONOTONIC) - began);
	for (int which = 0; live && which < programs; which++) {
		printf("program %d:", which);
		for (int at = 0; at < tenths; at++)
			printf(" %.2f", did[which][at] / 100);
		printf("\n");
	}
	if (live)
		return 0;
	printf("began %.3f\n", wall);
	for (int at = 0; at < tenths; at++) {
		double all = 0;

		for (int which = 0; which < programs; which++)
			all += did[which][at];
		printf("%.1f%s", all / 100, at % 10 == 9 || at == tenths - 1 ? "\n" : " ");
	}
	(void)sink;
	return 0;
}
