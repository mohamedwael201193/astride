/*
 * Whether what a program writes to a file is what it had in its memory, or not there: it fills some memory with
 * words that say what they are, and writes all of it to a file, over and over, the kernel reading it for most of the time.
 *
 *     pours MIB SECONDS FILE [TIMES]   writes until then, or until it is killed
 *     pours check FILE                 says how many blocks of 4 KiB there are, and how many hold anything but what it wrote
 *
 * With TIMES it fills its memory so often before each writing, a program that computes more than it writes.
 * The file is written from its beginning each time. A block of it is of one of the times, whole.
 */
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define WORDS 512
#define AT_ONCE (1 << 20)

static uint64_t mixed(uint64_t word)
{
	word = (word ^ word >> 31) * 0x9e3779b97f4a7c15ull;
	return word ^ word >> 29;
}

/* The words of a block: which it is, at which time, and all others made of the two. */
static void fill(uint64_t *words, uint64_t block, uint64_t time)
{
	words[0] = block;
	words[1] = time;
	for (int at = 2; at < WORDS; at++)
		words[at] = mixed(block * WORDS + at) ^ mixed(time);
}

static int check(const char *path)
{
	uint64_t words[WORDS], right[WORDS];
	long blocks = 0, wrong = 0;
	int file = open(path, O_RDONLY);

	if (file < 0)
		return 1;
	while (read(file, words, sizeof(words)) == sizeof(words)) {
		fill(right, blocks, words[1]);
		if (!words[1] || memcmp(words, right, sizeof(words))) {
			int zeros = 0, others = 0;

			for (int at = 0; at < WORDS; at++) {
				zeros += !words[at];
				others += words[at] && words[at] != right[at];
			}
			if (wrong++ < 3)
				fprintf(stderr, "block %ld says it is %llu of time %llu: %d words are 0, %d others wrong\n", blocks,
					(unsigned long long)words[0], (unsigned long long)words[1], zeros, others);
		}
		blocks++;
	}
	printf("%ld blocks, %ld wrong\n", blocks, wrong);
	return wrong != 0;
}

int main(int count, char **said)
{
	size_t size, block;
	uint64_t round = 0;
	long times;
	uint64_t *own;
	time_t until;
	int file;

	if (count == 3 && !strcmp(said[1], "check"))
		return check(said[2]);
	if (count < 4)
		return 1;
	size = strtoull(said[1], NULL, 0) << 20;
	until = time(NULL) + atol(said[2]);
	times = count > 4 ? atol(said[4]) : 1;
	file = open(said[3], O_WRONLY | O_CREAT | O_TRUNC, 0644);
	if (file < 0 || posix_memalign((void **)&own, 1 << 21, size))
		return 1;
	while (time(NULL) < until) {
		for (long fills = 0; fills < times; fills++) {
			round++;
			for (block = 0; block < size >> 12; block++)
				fill(own + block * WORDS, block, round);
		}
		for (size_t at = 0; at < size; at += AT_ONCE)
			if (pwrite(file, (char *)own + at, AT_ONCE, at) != AT_ONCE)
				return 2;
	}
	return 0;
}
