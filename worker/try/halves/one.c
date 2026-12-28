/*
 * one KIND PROCESSOR SECONDS [FILE [REST]]: a program with one thread, on one
 * processor, that does one kind of thing all the time and checks what it has
 * done. For tries in which the worker that runs the processor is lost.
 *
 *   computes   on 16 KiB of its own, with no word to the kernel until its end
 *   calls      the kernel again and again, which works far longer than it does
 *   writes     the next number to FILE, asks for it to be on the disk, and says
 *              the number only then
 *   shares     writes FILE, which others can read, as memory of its own, all of
 *              it at a time, and rests for REST milliseconds after each
 *
 * And, for whoever looks after them:
 *
 *   counts     what `writes` wrote, as the disk has it: how many numbers follow
 *              one another from the first on
 *   reads      what `shares` wrote: how many pages are as it wrote them, how
 *              many the kernel says are lost, and how many are neither
 *   forgets    takes the word away by which the guest module says that it knows
 *              what to do about a worker that is lost
 *
 * Ends with 1 if any word was not as it should be.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
#include <x86intrin.h>

#define WORDS 4096
/* How much is shared: 1 MiB, and more for a try in which it is too much. */
#ifndef PAGES
#define PAGES 256
#endif
#define PAGE 4096
#define EACH (PAGE / 8)

/* The page that the vmm shares with the guest module, and the word in it. */
#define SHARED_AT 0xd0000
#define KNOWS_AT (96 / 4)
#define KNOWS_LOST 4u

static double now(void)
{
	struct timespec at;

	clock_gettime(CLOCK_MONOTONIC, &at);
	return at.tv_sec + at.tv_nsec / 1e9;
}

static int fails(const char *what)
{
	perror(what);
	return 2;
}

static uint32_t pass(uint32_t *own)
{
	uint32_t hash = 0x9e3779b9;

	for (int at = 0; at < WORDS; at++)
		own[at] = at * 2654435761u;
	for (int round = 0; round < 8; round++)
		for (int at = 0; at < WORDS; at++) {
			hash = (hash ^ own[at]) * 16777619u;
			own[at] += hash;
		}
	return hash;
}

/*
 * Every pass is the same, and so is what comes of it. The time is told by the
 * processor's own count: the kernel's clock is in a page that it writes.
 */
static int computes(double seconds)
{
	static uint32_t own[WORDS] __attribute__((aligned(PAGE)));
	uint64_t passes = 0, wrong = 0, began = __rdtsc(), end;
	double since = now();
	uint32_t right = pass(own);

	while (now() - since < 0.05)
		;
	end = began + (uint64_t)((__rdtsc() - began) / (now() - since) * seconds);
	for (; __rdtsc() < end; passes++)
		wrong += pass(own) != right;
	printf("%lu passes, %lu wrong\n", (unsigned long)passes, (unsigned long)wrong);
	return wrong != 0;
}

static int calls(double seconds)
{
	static uint8_t into[1 << 20];
	int zeros = open("/dev/zero", O_RDONLY);
	uint64_t many = 0, wrong = 0;
	double since = now();

	if (zeros < 0)
		return fails("/dev/zero");
	for (; now() - since < seconds; many++) {
		into[many * 4099 % sizeof(into)] = 1;
		if (read(zeros, into, sizeof(into)) != sizeof(into))
			return fails("read");
		wrong += into[many * 4099 % sizeof(into)] != 0;
	}
	printf("%lu calls, %lu wrong\n", (unsigned long)many, (unsigned long)wrong);
	return wrong != 0;
}

static int writes(double seconds, const char *name)
{
	int file = open(name, O_CREAT | O_TRUNC | O_WRONLY, 0644);
	double since = now();

	if (file < 0)
		return fails(name);
	for (uint64_t number = 1; now() - since < seconds; number++) {
		if (write(file, &number, sizeof(number)) != sizeof(number) || fsync(file))
			return fails(name);
		printf("%lu\n", (unsigned long)number);
		fflush(stdout);
	}
	return 0;
}

/* What the kernel still has of the file in its own memory it forgets first. */
static int counts(const char *name)
{
	int file = open(name, O_RDONLY);
	uint64_t many = 0, number;

	if (file < 0 || posix_fadvise(file, 0, 0, POSIX_FADV_DONTNEED))
		return fails(name);
	while (read(file, &number, sizeof(number)) == sizeof(number) && number == many + 1)
		many++;
	printf("%lu\n", (unsigned long)many);
	return 0;
}

/* Each word says its place, and in which round it was written. */
static int shares(double seconds, const char *name, int rest)
{
	int file = open(name, O_CREAT | O_TRUNC | O_RDWR, 0644);
	double since = now();
	uint64_t *memory;

	if (file < 0 || ftruncate(file, PAGES * PAGE))
		return fails(name);
	memory = mmap(NULL, PAGES * PAGE, PROT_READ | PROT_WRITE, MAP_SHARED, file, 0);
	if (memory == MAP_FAILED)
		return fails(name);
	for (uint64_t round = 1; now() - since < seconds; round++) {
		for (uint64_t at = 0; at < PAGES * EACH; at++)
			memory[at] = round << 32 | at;
		if (round == 1 && fsync(file))
			return fails(name);
		if (round == 1) {
			printf("shared\n");
			fflush(stdout);
		}
		if (rest)
			usleep(rest * 1000);
	}
	return 0;
}

static int reads(const char *name)
{
	int file = open(name, O_RDONLY), whole = 0, lost = 0, wrong = 0;
	uint64_t words[EACH];

	if (file < 0)
		return fails(name);
	for (uint64_t page = 0; page < PAGES; page++) {
		ssize_t came = pread(file, words, PAGE, page * PAGE);
		int bad = came != PAGE;

		if (came < 0 && (errno == EIO || errno == EHWPOISON)) {
			lost++;
			continue;
		}
		for (uint64_t at = 0; !bad && at < EACH; at++)
			bad = !(words[at] >> 32) || (uint32_t)words[at] != page * EACH + at;
		whole += !bad;
		wrong += bad;
		if (bad && wrong < 6)
			fprintf(stderr, "page %lu: %ld bytes, words %lx, %lx and %lx\n", (unsigned long)page, (long)came,
				(unsigned long)words[0], (unsigned long)words[EACH / 2], (unsigned long)words[EACH - 1]);
	}
	printf("%d whole, %d lost, %d wrong\n", whole, lost, wrong);
	return wrong != 0;
}

static int forgets(void)
{
	int memory = open("/dev/mem", O_RDWR);
	volatile uint32_t *page;

	if (memory < 0)
		return fails("/dev/mem");
	page = mmap(NULL, PAGE, PROT_READ | PROT_WRITE, MAP_SHARED, memory, SHARED_AT);
	if (page == MAP_FAILED)
		return fails("/dev/mem");
	if (!(page[KNOWS_AT] & KNOWS_LOST)) {
		fprintf(stderr, "the guest module does not say that it knows\n");
		return 1;
	}
	page[KNOWS_AT] &= ~KNOWS_LOST;
	return 0;
}

int main(int count, char **given)
{
	const char *kind = count > 1 ? given[1] : "", *file = count > 4 ? given[4] : NULL;
	int processor = count > 2 ? atoi(given[2]) : 0;
	double seconds = count > 3 ? atof(given[3]) : 0;
	cpu_set_t only;

	CPU_ZERO(&only);
	CPU_SET(processor, &only);
	if (sched_setaffinity(0, sizeof(only), &only))
		return fails("one");
	if (!strcmp(kind, "computes"))
		return computes(seconds);
	if (!strcmp(kind, "calls"))
		return calls(seconds);
	if (!strcmp(kind, "writes") && file)
		return writes(seconds, file);
	if (!strcmp(kind, "shares") && file)
		return shares(seconds, file, count > 5 ? atoi(given[5]) : 0);
	if (!strcmp(kind, "counts") && file)
		return counts(file);
	if (!strcmp(kind, "reads") && file)
		return reads(file);
	if (!strcmp(kind, "forgets"))
		return forgets();
	fprintf(stderr, "usage: one computes|calls|writes|shares|counts|reads|forgets PROCESSOR SECONDS [FILE [REST]]\n");
	return 2;
}
