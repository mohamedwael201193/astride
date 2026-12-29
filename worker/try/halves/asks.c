/*
 * asks KIND SECONDS PROCESSOR [OTHER]: a program that waits for an answer all the
 * time, one that comes from outside its own processor. For tries in which the
 * worker that runs the processor is lost: whatever is made twice then, or not at
 * all, is found.
 *
 *   ports     writes numbers to the machine's serial port, up to 48 with one
 *             instruction, and reads them back one by one. The port is told to hand
 *             back what it is given, and each number that is read is gone from it.
 *             So one that is written twice, or read twice, puts all after it out of
 *             step. The kernel says nothing on that port meanwhile.
 *   flushes   a thread on OTHER takes a page away from one on PROCESSOR and gives it
 *             back, again and again. For each the kernel there has to say that it
 *             has forgotten the page, and who asked stands still until then.
 *
 * Ends with 1 if anything was not as it should be.
 */
#define _GNU_SOURCE
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/io.h>
#include <sys/klog.h>
#include <sys/mman.h>
#include <time.h>

#define PORT 0x3f8
#define INTERRUPTS (PORT + 1)
#define CONTROL (PORT + 4)
#define STATUS (PORT + 5)
#define HANDS_BACK 0x10
#define MOST 48

static double now(void)
{
	struct timespec at;

	clock_gettime(CLOCK_MONOTONIC, &at);
	return at.tv_sec + at.tv_nsec / 1e9;
}

static void stays_on(int processor)
{
	cpu_set_t only;

	CPU_ZERO(&only);
	CPU_SET(processor, &only);
	if (sched_setaffinity(0, sizeof(only), &only)) {
		perror("a processor");
		exit(2);
	}
}

static int ports(double seconds)
{
	unsigned long rounds = 0, numbers = 0, wrong = 0;
	double began = now(), longest = 0;
	unsigned char before, asked, next = 0;

	if (iopl(3)) {
		perror("the ports");
		return 2;
	}
	klogctl(6, NULL, 0);
	asked = inb(INTERRUPTS);
	before = inb(CONTROL);
	outb(0, INTERRUPTS);
	outb(before | HANDS_BACK, CONTROL);
	for (int left = 0; left < 256 && inb(STATUS) & 1; left++)
		inb(PORT);
	while (now() - began < seconds && !wrong) {
		unsigned char gives[MOST];
		int many = 1 + rounds % MOST;
		double since = now(), took;

		for (int one = 0; one < many; one++)
			gives[one] = next + one;
		outsb(PORT, gives, many);
		for (int one = 0; one < many; one++)
			if (!(inb(STATUS) & 1) || inb(PORT) != (unsigned char)(next + one))
				wrong++;
		if (inb(STATUS) & 1)
			wrong++;
		next += many;
		numbers += many;
		rounds++;
		took = now() - since;
		longest = took > longest ? took : longest;
	}
	outb(before, CONTROL);
	outb(asked, INTERRUPTS);
	klogctl(7, NULL, 0);
	printf("%lu numbers written to a device and read back in %lu rounds, the longest took %.0f ms, %lu wrong\n", numbers, rounds, longest * 1000, wrong);
	return wrong != 0;
}

static volatile unsigned long *page;
static _Atomic int over;
static int whose;

static void *uses(void *unused)
{
	unsigned long sum = 0;

	stays_on(whose);
	while (!atomic_load(&over))
		sum += *page;
	return (void *)sum;
}

static int flushes(double seconds, int other)
{
	unsigned long many = 0, wrong = 0;
	double began = now(), longest = 0;
	pthread_t thread;

	page = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
	*page = 1;
	pthread_create(&thread, NULL, uses, NULL);
	stays_on(other);
	while (now() - began < seconds) {
		double since = now(), took;

		if (mprotect((void *)page, 4096, PROT_READ) || mprotect((void *)page, 4096, PROT_READ | PROT_WRITE))
			wrong++;
		*page = ++many;
		took = now() - since;
		longest = took > longest ? took : longest;
	}
	atomic_store(&over, 1);
	pthread_join(thread, NULL);
	/* Longer than the kernel at home may stand still for a loss. */
	wrong += longest > 5;
	printf("%lu times a page was taken away from another processor, the longest took %.0f ms, %lu wrong\n", many, longest * 1000, wrong);
	return wrong != 0;
}

int main(int count, char **words)
{
	if (count == 4 && !strcmp(words[1], "ports")) {
		stays_on(atoi(words[3]));
		return ports(atof(words[2]));
	}
	if (count == 5 && !strcmp(words[1], "flushes")) {
		whose = atoi(words[3]);
		return flushes(atof(words[2]), atoi(words[4]));
	}
	fprintf(stderr, "usage: asks ports SECONDS PROCESSOR | asks flushes SECONDS PROCESSOR OTHER\n");
	return 2;
}
