/*
 * litmus SECONDS CPU CPU CPU CPU: whether four processors of a machine see each
 * other's writes in an order that x86 allows, wherever each of them is.
 *
 * The four meet, and then take the parts of a small program 32 times without
 * meeting again, each time on other words of the same two pages: to meet takes
 * them far longer than the program, and pages go to and fro meanwhile. Each of
 * these is a turn: all at once, on words of two different pages, and what each has read is held against what the
 * architecture forbids (Intel SDM 3A 9.2, AMD APM 2 7.2). The parts go round,
 * so that each processor takes each. A word goes up by one a turn: "new" is this
 * turn's, "old" any before.
 *
 * After that a word goes to and fro between the first and the last of them, each
 * writing it once the other has: how long that takes, there and back.
 *
 * How often each outcome came is said for each shape, those x86 allows too: an
 * outcome that is allowed and never came says how little was tried. Ends with 1
 * if anything forbidden was seen.
 *
 * One shape is the control: message passing by a program that writes the two
 * words the wrong way round. What is forbidden in the first shape is then only
 * what the program asked for, and a run that never sees it could not have seen
 * it in the first shape either.
 */
#define _GNU_SOURCE
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

#define PAGES 24
#define WORDS 512
#define CPUS 4
#define AT_ONCE 32

enum shape {
	MESSAGE, /* one writes a, then b: who finds b new finds a new */
	FENCED,	 /* two write one each, fence, read the other's: not both find it old */
	LOADS,	 /* two read one each, then write the other's: not both find it new */
	APART,	 /* two write one each, two read both, each its own way: they agree */
	ADDS,	 /* all four add to a: each finds another number */
	UNFENCED,
	WRONGLY, /* one writes b, then a */
	SHAPES
};

static const char *const names[SHAPES] = {
	"message passing", "store buffering, fenced", "load buffering",
	"independent reads of independent writes", "atomic additions", "store buffering, unfenced",
	"control: message passing, written wrong",
};

static _Atomic uint64_t (*memory)[WORDS];
static int cpus[CPUS];
static uint64_t all_found[AT_ONCE][CPUS][2];
static uint64_t turns[SHAPES], forbidden[SHAPES], outcomes[SHAPES][16];
static _Atomic int over;
static double until;

/* A barrier in memory that all four share as they do the rest. */
static _Atomic uint64_t arrived;

static void meet(uint64_t *times)
{
	uint64_t all = ++*times * CPUS;

	atomic_fetch_add(&arrived, 1);
	while (atomic_load_explicit(&arrived, memory_order_acquire) < all)
		__builtin_ia32_pause();
}

static double now(void)
{
	struct timespec at;

	clock_gettime(CLOCK_MONOTONIC, &at);
	return at.tv_sec + at.tv_nsec / 1e9;
}

static uint64_t roll(uint64_t *dice, uint64_t sides)
{
	*dice = *dice * 6364136223846793005u + 1442695040888963407u;
	return (*dice >> 33) % sides;
}

/* Of the outcomes, as they are counted, the one that x86 forbids. */
static const int never[SHAPES] = { 2, 0, 3, 10, 0, 0, 2 };

static const char *outcome(enum shape shape, int which)
{
	static const char *const by_two[4] = { "both old", "first old, second new", "first new, second old", "both new" };
	static const char *const passed[4] = { "neither is new", "only what was written first", "only what was written second", "both are new" };
	static char said[64];

	if (shape == MESSAGE || shape == WRONGLY)
		return passed[which];
	if (shape == ADDS)
		return which ? "four different numbers" : "a number twice";
	if (shape != APART)
		return by_two[which];
	snprintf(said, sizeof(said), "one reader %s %s, the other %s %s", which & 8 ? "new" : "old", which & 4 ? "new" : "old",
		 which & 2 ? "new" : "old", which & 1 ? "new" : "old");
	return said;
}

static void judge(enum shape shape, uint64_t turn, uint64_t found[CPUS][2])
{
	int bad = 0;

	switch (shape) {
	case MESSAGE:
	case WRONGLY:
		for (int part = 1; part < CPUS; part++)
			outcomes[shape][found[part][0] * 2 + found[part][1]]++;
		break;
	case FENCED:
	case UNFENCED:
	case LOADS:
		outcomes[shape][found[0][0] * 2 + found[1][0]]++;
		break;
	case APART:
		outcomes[shape][found[2][0] * 8 + found[2][1] * 4 + found[3][0] * 2 + found[3][1]]++;
		break;
	default:
		for (int one = 0; one < CPUS; one++)
			for (int other = 0; other < one; other++)
				bad |= found[one][0] == found[other][0];
		outcomes[shape][!bad]++;
	}
	turns[shape]++;
	if (outcomes[shape][never[shape]] != forbidden[shape] && shape < UNFENCED) {
		if (!forbidden[shape])
			printf("turn %lu: %s, forbidden\n", (unsigned long)turn, names[shape]);
		forbidden[shape] = outcomes[shape][never[shape]];
	}
}

static void *run(void *which)
{
	int id = (int)(intptr_t)which;
	uint64_t same = 5, own = id + 77, times = 0;
	cpu_set_t only;

	CPU_ZERO(&only);
	CPU_SET(cpus[id], &only);
	if (sched_setaffinity(0, sizeof(only), &only)) {
		perror("litmus: no such processor");
		exit(2);
	}
	for (uint64_t turn = 1;; turn++) {
		/* All of them roll the same here. */
		enum shape shape = roll(&same, SHAPES);
		uint64_t one = roll(&same, PAGES), other = (one + 1 + roll(&same, PAGES - 1)) % PAGES;
		uint64_t first = roll(&same, WORDS);
		int part = (id + roll(&same, CPUS)) % CPUS;

#define NEW(word) (atomic_load_explicit(word, memory_order_relaxed) == turn << 8)
#define WRITE(word) atomic_store_explicit(word, turn << 8, memory_order_relaxed)
#define IN_ORDER() atomic_signal_fence(memory_order_seq_cst)
		for (int more = 0; shape == ADDS && part == 0 && more < AT_ONCE; more++)
			WRITE(&memory[one][(first + more) % WORDS]);
		meet(&times);
		for (uint64_t wait = roll(&own, 3000); wait; wait--)
			__builtin_ia32_pause();
		for (int more = 0; more < AT_ONCE; more++) {
			uint64_t at = (first + more) % WORDS;
			_Atomic uint64_t *a = &memory[one][at], *b = &memory[other][at];
			_Atomic uint64_t *mine = part ? b : a, *others = part ? a : b;
			uint64_t saw[2] = { 0, 0 };

			switch (shape) {
			case MESSAGE:
			case WRONGLY:
				if (part == 0) {
					WRITE(shape == WRONGLY ? b : a);
					IN_ORDER();
					WRITE(shape == WRONGLY ? a : b);
				} else {
					saw[0] = NEW(b);
					IN_ORDER();
					saw[1] = NEW(a);
				}
				break;
			case FENCED:
			case UNFENCED:
				if (part > 1)
					break;
				WRITE(mine);
				IN_ORDER();
				if (shape == FENCED)
					__builtin_ia32_mfence();
				saw[0] = NEW(others);
				break;
			case LOADS:
				if (part > 1)
					break;
				saw[0] = NEW(others);
				IN_ORDER();
				WRITE(mine);
				break;
			case APART:
				if (part < 2) {
					WRITE(mine);
					break;
				}
				saw[0] = NEW(part == 2 ? a : b);
				IN_ORDER();
				saw[1] = NEW(part == 2 ? b : a);
				break;
			default:
				saw[0] = atomic_fetch_add(a, 1);
			}
			all_found[more][part][0] = saw[0];
			all_found[more][part][1] = saw[1];
		}
		meet(&times);
		if (id == 0) {
			for (int more = 0; more < AT_ONCE; more++)
				judge(shape, turn, all_found[more]);
			atomic_store(&over, now() > until);
		}
		meet(&times);
		if (atomic_load(&over))
			return NULL;
	}
}

#define ROUNDS 200000

static void only_on(int cpu)
{
	cpu_set_t only;

	CPU_ZERO(&only);
	CPU_SET(cpu, &only);
	sched_setaffinity(0, sizeof(only), &only);
}

static void *echoes(void *unused)
{
	_Atomic uint64_t *word = &memory[0][0];
	uint64_t seen;

	only_on(cpus[CPUS - 1]);
	for (uint64_t next = 1; !atomic_load(&over); next += 2) {
		while ((seen = atomic_load(word)) != next && seen != ~0ul)
			__builtin_ia32_pause();
		if (seen == ~0ul)
			break;
		atomic_store(word, next + 1);
	}
	return unused;
}

static int by_length(const void *one, const void *other)
{
	uint64_t a = *(const uint64_t *)one, b = *(const uint64_t *)other;

	return (a > b) - (a < b);
}

static void there_and_back(void)
{
	static uint64_t took[ROUNDS];
	_Atomic uint64_t *word = &memory[0][0];
	uint64_t begin = __builtin_ia32_rdtsc(), done = 0, at, end;
	double began = now(), per_us;
	pthread_t other;

	atomic_store(word, 0);
	atomic_store(&over, 0);
	pthread_create(&other, NULL, echoes, NULL);
	only_on(cpus[0]);
	usleep(100000);
	per_us = (__builtin_ia32_rdtsc() - begin) / (now() - began) / 1e6;
	end = __builtin_ia32_rdtsc() + 5e6 * per_us;
	for (; done < ROUNDS && (at = __builtin_ia32_rdtsc()) < end; done++) {
		atomic_store(word, 2 * done + 1);
		while (atomic_load(word) != 2 * done + 2)
			__builtin_ia32_pause();
		took[done] = __builtin_ia32_rdtsc() - at;
	}
	atomic_store(word, ~0ul);
	pthread_join(other, NULL);
	qsort(took, done, sizeof(*took), by_length);
	printf("a word there and back%*s%8lu times, us median %.1f, p99 %.1f\n", 21, "", (unsigned long)done,
	       took[done / 2] / per_us, took[done * 99 / 100] / per_us);
}

int main(int count, char **words)
{
	pthread_t threads[CPUS];
	uint64_t bad = 0;

	if (count != 2 + CPUS) {
		fprintf(stderr, "usage: litmus SECONDS CPU CPU CPU CPU\n");
		return 2;
	}
	for (int id = 0; id < CPUS; id++)
		cpus[id] = atoi(words[2 + id]);
	memory = mmap(NULL, PAGES * sizeof(*memory), PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
	if (memory == MAP_FAILED) {
		perror("litmus");
		return 2;
	}
	until = now() + atof(words[1]);
	for (int id = 0; id < CPUS; id++)
		pthread_create(&threads[id], NULL, run, (void *)(intptr_t)id);
	for (int id = 0; id < CPUS; id++)
		pthread_join(threads[id], NULL);
	for (int shape = 0; shape < SHAPES; shape++) {
		printf("%s: %lu turns\n", names[shape], (unsigned long)turns[shape]);
		for (int which = 0; which < (shape == APART ? 16 : shape == ADDS ? 2 : 4); which++)
			printf("  %s: %lu%s\n", outcome(shape, which), (unsigned long)outcomes[shape][which],
			       which != never[shape] || shape == UNFENCED ? "" : shape == WRONGLY ? " asked for" : " forbidden");
		bad += forbidden[shape];
	}
	there_and_back();
	return bad != 0;
}
