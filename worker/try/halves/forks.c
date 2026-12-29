/*
 * A program with much memory that it writes all along, and that forks again and again, as a database does that saves
 * itself: each child looks whether it has the memory as it was at that moment, and is gone.
 *
 *     forks MIB FORKS
 *
 * Every page has the number of the round it was written in and its own place, so a page of zeros, an old one or another's is
 * found. Says after each fork what the child found, and ends with 1 if any was wrong.
 */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define WORDS (4096 / sizeof(uint64_t))

static void fill(uint64_t *own, size_t pages, uint64_t round)
{
	for (size_t page = 0; page < pages; page++)
		own[page * WORDS] = own[page * WORDS + WORDS - 1] = round << 32 | page;
}

static size_t wrong(const uint64_t *own, size_t pages, uint64_t round)
{
	size_t many = 0;

	for (size_t page = 0; page < pages; page++)
		many += own[page * WORDS] != (round << 32 | page) || own[page * WORDS + WORDS - 1] != (round << 32 | page);
	return many;
}

int main(int count, char **words)
{
	size_t pages = (count > 1 ? strtoull(words[1], NULL, 0) : 256) << 8;
	uint64_t rounds = count > 2 ? strtoull(words[2], NULL, 0) : 20;
	uint64_t *own = mmap(NULL, pages * 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
	int bad = 0;

	if (own == MAP_FAILED) {
		perror("forks");
		return 1;
	}
	setvbuf(stdout, NULL, _IOLBF, 0);
	for (uint64_t round = 1; round <= rounds; round++) {
		int how;
		pid_t child;

		for (int again = 0; again < 4; again++)
			fill(own, pages, round);
		child = fork();
		if (!child)
			_exit(wrong(own, pages, round) ? 1 : 0);
		if (child < 0 || waitpid(child, &how, 0) != child || !WIFEXITED(how)) {
			printf("%llu: no child came to its end\n", (unsigned long long)round);
			return 1;
		}
		bad |= WEXITSTATUS(how) || wrong(own, pages, round);
		printf("%llu %s\n", (unsigned long long)round, WEXITSTATUS(how) ? "WRONG" : "right");
	}
	printf("%s\n", bad ? "WRONG" : "all right");
	return bad;
}
