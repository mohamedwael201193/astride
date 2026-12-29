/*
 * allocs DIR THREADS SECONDS: each thread, on a processor of its own, makes a file in
 * DIR past the kernel's own copies (O_DIRECT), 64 KiB at a time, reads it back, and
 * removes it, over and over. The file system finds room for each under locks that all
 * of them take, in memory that all of them write: a lock that two have at once, or a
 * count that is old, ends in the kernel's log or in a wrong block.
 */
#define _GNU_SOURCE
#include <fcntl.h>
#include <pthread.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

#define BLOCK (1 << 16)
#define WORDS (BLOCK / 8)
#define BLOCKS 16

static const char *where;
static time_t end;
static _Atomic uint64_t files, wrong, refused;

static void *run(void *which)
{
	uint64_t id = (uintptr_t)which, round = 0;
	uint64_t *own = mmap(NULL, 2 * BLOCK, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
	char name[256];
	cpu_set_t only;

	CPU_ZERO(&only);
	CPU_SET(id, &only);
	sched_setaffinity(0, sizeof(only), &only);
	snprintf(name, sizeof(name), "%s/allocs.%lu", where, id);
	for (; time(NULL) < end; round++) {
		int file = open(name, O_RDWR | O_CREAT | O_TRUNC | O_DIRECT, 0600);

		if (file < 0) {
			refused++;
			break;
		}
		for (uint64_t at = 0; at < BLOCKS; at++) {
			for (int word = 0; word < WORDS; word++)
				own[word] = round << 32 | id << 24 | at << 16 | word;
			refused += pwrite(file, own, BLOCK, at * BLOCK) != BLOCK;
		}
		for (uint64_t at = 0; at < BLOCKS; at++) {
			uint64_t *read = own + WORDS;

			if (pread(file, read, BLOCK, at * BLOCK) != BLOCK) {
				refused++;
				continue;
			}
			for (int word = 0; word < WORDS; word++)
				if (read[word] != (round << 32 | id << 24 | at << 16 | word)) {
					wrong++;
					break;
				}
		}
		close(file);
		unlink(name);
		files++;
	}
	return NULL;
}

int main(int count, char **words)
{
	pthread_t each[256];
	int many = count > 3 ? atoi(words[2]) : 0;

	if (many < 1 || many > 256) {
		fprintf(stderr, "usage: allocs DIR THREADS SECONDS\n");
		return 2;
	}
	where = words[1];
	end = time(NULL) + atoi(words[3]);
	for (int id = 0; id < many; id++)
		pthread_create(&each[id], NULL, run, (void *)(uintptr_t)id);
	for (int id = 0; id < many; id++)
		pthread_join(each[id], NULL);
	printf("%lu files, %lu refused, %lu wrong\n", files, refused, wrong);
	return wrong || refused;
}
