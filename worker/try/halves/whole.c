/*
 * Whether a program loses anything as it runs: it works on some memory of its own, where each word it writes comes of all that it
 * did before, and says after each round how far it is and what it has. Two runs with the same arguments say the same,
 * line by line, however often its processor was moved, held up or lost in the meantime.
 *
 *     whole KIB ROUNDS [STEPS] [FILE]
 *
 * STEPS words are written in each round. With FILE each line is also added to that file and kept on the disk before the next round.
 * The last line has the longest time between two rounds, in milliseconds, which is all that may differ.
 */
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static double now(void)
{
	struct timespec at;

	clock_gettime(CLOCK_MONOTONIC, &at);
	return at.tv_sec * 1e3 + at.tv_nsec / 1e6;
}

int main(int count, char **words)
{
	size_t many = (count > 1 ? strtoull(words[1], NULL, 0) : 1024) * 1024 / sizeof(uint64_t);
	long rounds = count > 2 ? atol(words[2]) : 1000;
	long steps = count > 3 ? atol(words[3]) : 200000;
	int file = count > 4 ? open(words[4], O_WRONLY | O_CREAT | O_TRUNC, 0644) : -1;
	uint64_t *own = malloc(many * sizeof(uint64_t)), at = 88172645463325252ull, sum = 0;
	double last, longest = 0;

	if (!own || (count > 4 && file < 0)) {
		perror("whole");
		return 1;
	}
	for (size_t word = 0; word < many; word++)
		own[word] = word;
	last = now();
	for (long round = 1; round <= rounds; round++) {
		char line[64];
		double took;
		int length;

		for (long step = 0; step < steps; step++) {
			at ^= at << 13;
			at ^= at >> 7;
			at ^= at << 17;
			sum = (sum + own[at % many]) * 0x9e3779b97f4a7c15ull;
			own[at % many] = sum ^ at;
		}
		length = snprintf(line, sizeof(line), "%ld %016llx\n", round, (unsigned long long)sum);
		if (write(1, line, length) != length)
			return 1;
		if (file >= 0 && (write(file, line, length) != length || fsync(file)))
			return 1;
		took = now() - last;
		last += took;
		if (took > longest)
			longest = took;
	}
	fprintf(stderr, "longest %.1f ms\n", longest);
	return 0;
}
