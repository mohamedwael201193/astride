/*
 * floods MIB SECONDS: writes all of its memory again and again, as fast as it can,
 * and more than any line between two workers takes. Each word says in which round it
 * was written and where it is, and each round begins with a look at the last one: a
 * page that is older, or another's, is found.
 *
 * Says every second how many MiB it wrote in it, and at its end how many words were
 * wrong. One that is killed says nothing more.
 */
#define _GNU_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <time.h>

static double now(void)
{
	struct timespec at;

	clock_gettime(CLOCK_MONOTONIC, &at);
	return at.tv_sec + at.tv_nsec / 1e9;
}

int main(int count, char **words)
{
	size_t many = count > 2 ? (size_t)atol(words[1]) << 17 : 0;
	double end = now() + (count > 2 ? atof(words[2]) : 0), said = now();
	uint64_t round = 0, wrong = 0, wrote = 0;
	uint64_t *all;

	if (!many) {
		fprintf(stderr, "usage: floods MIB SECONDS\n");
		return 2;
	}
	all = mmap(NULL, many * 8, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
	if (all == MAP_FAILED) {
		perror("floods");
		return 2;
	}
	while (now() < end) {
		for (size_t page = 0; page < many; page += 512) {
			for (size_t at = page; at < page + 512; at++) {
				wrong += round && all[at] != (round << 32 | at);
				all[at] = (round + 1) << 32 | at;
			}
			wrote += 4096;
			if ((page & 0x1ffff) == 0 && now() - said >= 1) {
				said = now();
				printf("%lu MiB\n", (unsigned long)(wrote >> 20));
				fflush(stdout);
				wrote = 0;
			}
		}
		round++;
	}
	printf("%lu rounds, %lu wrong\n", (unsigned long)round, (unsigned long)wrong);
	return wrong != 0;
}
