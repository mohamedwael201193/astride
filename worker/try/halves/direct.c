/*
 * A program that has a device read its own memory: it writes much of it all along, and from it, past the kernel's own
 * copies (O_DIRECT), one block of a file after another. What it had in its memory comes to the disk, or nothing does:
 * never anything else, whenever a server is lost.
 *
 *     direct FILE MIB SECONDS     writes FILE, which it makes first and has on the disk whole, over and over
 *     direct check FILE           says how many of its blocks are not whole
 *
 * Each block has in every word its place and the round it was written in.
 */
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

#define BLOCK (1 << 16)
#define WORDS (BLOCK / sizeof(uint64_t))

static void fill(uint64_t *block, uint64_t at, uint64_t round)
{
	for (size_t word = 0; word < WORDS; word++)
		block[word] = round << 32 | at << 16 | word;
}

static int check(const char *name)
{
	static uint64_t block[WORDS] __attribute__((aligned(4096)));
	int file = open(name, O_RDONLY | O_DIRECT);
	uint64_t at = 0, wrong = 0;

	if (file < 0) {
		perror(name);
		return 1;
	}
	for (; read(file, block, BLOCK) == BLOCK; at++) {
		/* A block may be of two rounds, as sectors reach the disk one by one: each sector is of one. */
		for (size_t word = 0; word < WORDS; word++) {
			uint64_t first = block[word / 64 * 64];

			if (!(first >> 32) || block[word] != ((first >> 32) << 32 | at << 16 | word)) {
				wrong++;
				break;
			}
		}
	}
	printf("%llu blocks, %llu wrong\n", (unsigned long long)at, (unsigned long long)wrong);
	return wrong != 0;
}

int main(int count, char **words)
{
	size_t blocks;
	uint64_t *own, round = 1;
	time_t end;
	int file;

	if (count == 3 && !strcmp(words[1], "check"))
		return check(words[2]);
	if (count < 4)
		return 2;
	blocks = strtoull(words[2], NULL, 0) * 16;
	own = mmap(NULL, blocks * BLOCK, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
	file = open(words[1], O_WRONLY | O_CREAT | O_TRUNC | O_DIRECT, 0644);
	if (own == MAP_FAILED || file < 0) {
		perror(words[1]);
		return 1;
	}
	for (size_t at = 0; at < blocks; at++) {
		fill(own + at * WORDS, at, round);
		if (pwrite(file, own + at * WORDS, BLOCK, at * BLOCK) != BLOCK)
			return 1;
	}
	if (fsync(file))
		return 1;
	printf("made\n");
	fflush(stdout);
	for (end = time(NULL) + atoi(words[3]); time(NULL) < end;) {
		round++;
		for (size_t at = 0; at < blocks; at++)
			fill(own + at * WORDS, at, round);
		for (size_t at = 0; at < blocks; at += 7)
			if (pwrite(file, own + at * WORDS, BLOCK, at * BLOCK) != BLOCK) {
				printf("a write was refused\n");
				return 1;
			}
	}
	printf("%llu rounds\n", (unsigned long long)round);
	return 0;
}
