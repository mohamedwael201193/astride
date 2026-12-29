/*
 * maps SECONDS THREADS [wrong]: threads of one program, one on each processor, change
 * the program's page tables all along. Each maps 6 MiB, finds it empty, writes
 * it, gives half of it back and finds that half empty again, reads all of it
 * back and unmaps it; and reads pages that all of them share before it writes
 * them. Whatever is not as it should be is counted: ends with 1 if anything was.
 * With `wrong` one thread leaves a word out now and then, which has to be found.
 */
#define _GNU_SOURCE
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <unistd.h>

#define MOST 256
#define SIZE (6ul << 20)
#define WORDS (SIZE / 8)
#define STEP (512 * 3)
#define SHARED 1024

static _Atomic int over;
static int wrongly;
static _Atomic uint64_t wrong, mapped, added;
static _Atomic uint64_t *shared;

static void is(int id, const char *what, uint64_t found, uint64_t wanted)
{
	if (found != wanted && atomic_fetch_add(&wrong, 1) < 6)
		printf("processor %d: %s: %lx for %lx\n", id, what, (unsigned long)found, (unsigned long)wanted);
}

static void empty(int id, const uint64_t *memory, uint64_t words)
{
	for (uint64_t at = 0; at < words; at += STEP)
		is(id, "a new page is not empty", memory[at], 0);
}

static void fill(uint64_t *memory, uint64_t words, uint64_t key)
{
	for (uint64_t at = 0; at < words; at += STEP) {
		memory[at] = key + at;
		memory[at + 511] = key ^ at;
	}
}

static void *run(void *which)
{
	int id = (int)(intptr_t)which;
	cpu_set_t only;

	CPU_ZERO(&only);
	CPU_SET(id, &only);
	sched_setaffinity(0, sizeof(only), &only);
	for (uint64_t round = 1; !atomic_load(&over); round++) {
		uint64_t key = round * 1000003 + id;
		uint64_t *memory = mmap(NULL, SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);

		if (memory == MAP_FAILED) {
			is(id, "nothing is mapped", 1, 0);
			break;
		}
		empty(id, memory, WORDS);
		fill(memory, WORDS, key);
		if (wrongly && id == 0 && round % 8 == 1)
			memory[STEP] = 0;
		if (round % 4 == 0) {
			madvise(memory, SIZE / 2, MADV_DONTNEED);
			empty(id, memory, WORDS / 2);
			fill(memory, WORDS / 2, key);
		}
		for (uint64_t at = 0; at < WORDS; at += STEP) {
			is(id, "a page's first word", memory[at], key + at);
			is(id, "a page's last word", memory[at + 511], key ^ at);
		}
		munmap(memory, SIZE);
		atomic_fetch_add_explicit(&mapped, 1, memory_order_relaxed);
		for (int more = 0; more < 64; more++) {
			(void)atomic_load(&shared[((round * 31 + more) % SHARED) * 512 + id]);
			atomic_fetch_add(&shared[((round * 7 + more) % SHARED) * 512 + MOST], 1);
		}
		atomic_fetch_add_explicit(&added, 64, memory_order_relaxed);
	}
	return NULL;
}

int main(int count, char **words)
{
	int seconds = count > 1 ? atoi(words[1]) : 0, threads = count > 2 ? atoi(words[2]) : 0;
	pthread_t each[MOST];
	uint64_t found = 0;

	wrongly = count > 3;

	if (seconds < 1 || threads < 1 || threads > MOST) {
		fprintf(stderr, "usage: maps SECONDS THREADS [wrong]\n");
		return 2;
	}
	shared = mmap(NULL, SHARED * 4096, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
	if (shared == MAP_FAILED) {
		perror("maps");
		return 2;
	}
	/* Every page is read first, and only then written, by one or the other. */
	for (int page = 0; page < SHARED; page++)
		is(-1, "a shared page is not empty", atomic_load(&shared[page * 512]), 0);
	for (int id = 0; id < threads; id++)
		pthread_create(&each[id], NULL, run, (void *)(intptr_t)id);
	sleep(seconds);
	atomic_store(&over, 1);
	for (int id = 0; id < threads; id++)
		pthread_join(each[id], NULL);
	for (int page = 0; page < SHARED; page++)
		found += atomic_load(&shared[page * 512 + MOST]);
	is(-1, "additions", found, atomic_load(&added));
	printf("%lu times 6 MiB mapped and unmapped, %lu additions, %lu wrong\n", (unsigned long)atomic_load(&mapped),
	       (unsigned long)atomic_load(&added), (unsigned long)atomic_load(&wrong));
	return atomic_load(&wrong) != 0;
}
