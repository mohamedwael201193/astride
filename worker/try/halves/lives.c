/*
 * lives WHAT ...: what goes on inside a machine while a server under it is
 * lost, or while something is asked of it. Each part says on its standard
 * output what it did, and `measure` holds that against what it knows from
 * outside the machine.
 *
 * compute SECONDS   a program on each processor, each a process of its own that
 *                   was started anew and stays on its processor, computes on
 *                   memory of its own and finds each word as it left it. Says
 *                   which of them ended before their time, when and by what.
 * mixed SECONDS     the same, with programs that write 4 KiB into a file twenty
 *                   times a second beside that
 * counts SECONDS    the same as compute, with programs that say a running count
 *                   beside that, twenty times a second: "COUNT PROGRAM NUMBER"
 * flood SECONDS     the same, each on 32 MiB, which it writes as fast as it can:
 *                   more than goes over a line between servers
 * repeats SECONDS   counts, but some numbers are said twice, some are
 *                   left out, and a word of the memory is changed: a control
 * kernel SECONDS    the same as counts, with programs that write and read files and pipes
 *                   all the time, and so are in the kernel most of it
 * files DIRECTORY PROCESSOR SECONDS
 *                   writes files of 64 KiB one after another, and says the
 *                   number of each once the kernel has confirmed that it is on
 *                   the disk. What is in a file follows from its number.
 * read DIRECTORY MANY
 *                   reads the files 1 to MANY back
 * echo PORT PROCESSOR SECONDS
 *                   sends back what a connection from outside says
 * device PROCESSOR SECONDS KEY
 *                   writes a running count to the serial port, ten times a
 *                   second: "KEY:NUMBER;". Each letter is an access to a device
 * steps FILE          a thread on each processor counts, and ten times a second
 *                   the counts are written into FILE, a line each time
 * secret DROW MIB SECONDS
 *                   writes a word all over so many MiB, a thread on each
 *                   processor, and each reads what the one before it wrote.
 *                   The word is given last letter first, so that whoever hears
 *                   it being given does not hear the word.
 */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>
#include <x86intrin.h>

#define MOST 256
#define FILE_WORDS (64 * 1024 / 8)
#define OWN_WORDS (256 * 1024 / 8)

static double now(void)
{
	struct timespec at;

	clock_gettime(CLOCK_MONOTONIC, &at);
	return at.tv_sec + at.tv_nsec / 1e9;
}

static void only_on(int processor)
{
	cpu_set_t only;

	CPU_ZERO(&only);
	CPU_SET(processor, &only);
	if (sched_setaffinity(0, sizeof(only), &only)) {
		perror("lives: no such processor");
		exit(2);
	}
}

static uint64_t word(uint64_t at, uint64_t of)
{
	return (at + 1) * 0x9e3779b97f4a7c15ULL ^ of * 0xd6e8feb86659fd93ULL;
}

static double ticks_in_a_second(void)
{
	double began = now();
	uint64_t ticks = __rdtsc();

	while (now() - began < 0.05)
		;
	return (__rdtsc() - ticks) / (now() - began);
}

/* The programs of `compute` and `kernel`: the time is told by the processor's
 * own count, for the kernel's clock is on a page that all processors share. */
static int one(const char *kind, int processor, double seconds)
{
	static uint64_t back[FILE_WORDS];
	int floods = !strcmp(kind, "flood"), repeats = !strcmp(kind, "repeats");
	uint64_t words = floods ? 128 * OWN_WORDS : OWN_WORDS, *own = aligned_alloc(4096, words * 8);
	uint64_t end, wrong = 0, round = 0, count = 0, was, is, still = 0, per_ms;
	int in_kernel = !strcmp(kind, "kernel"), mixed = !strcmp(kind, "mixed"), pipes[2], file = -1;
	int says = strcmp(kind, "compute") && !mixed;
	uint64_t next = 0, step;
	char name[64], said[128];

	only_on(processor);
	if (in_kernel || mixed) {
		snprintf(name, sizeof(name), "/var/tmp/lives-%d", processor);
		file = open(name, O_RDWR | O_CREAT | O_TRUNC, 0600);
		unlink(name);
		if (file < 0 || pipe(pipes)) {
			perror("lives: kernel");
			return 2;
		}
	}
	step = ticks_in_a_second() / 20;
	end = __rdtsc() + seconds * 20 * step;
	per_ms = step / 50;
	for (uint64_t at = 0; at < words; at++)
		own[at] = word(at, processor);
	for (was = __rdtsc(); (is = __rdtsc()) < end; was = is) {
		still = is - was > still ? is - was : still;
		round++;
		if (says && is > next) {
			int letters;

			count++;
			letters = snprintf(said, sizeof(said), "count %d %lu\n", processor, (unsigned long)count);
			for (int times = !repeats || count % 10 ? 1 : count % 20 ? 2 : 0; times; times--)
				wrong += write(1, said, letters) != letters;
			next = is + step;
			if (repeats)
				own[processor] ^= 1;
		}
		if (!in_kernel) {
			for (uint64_t at = 0; at < words; at++) {
				wrong += own[at] != word(at, processor + (round - 1) * MOST);
				own[at] = word(at, processor + round * MOST);
			}
			if (mixed && __rdtsc() > next) {
				wrong += pwrite(file, own, 4096, 0) != 4096;
				next = __rdtsc() + step;
			}
			continue;
		}
		wrong += pwrite(file, own, sizeof(back), 0) != sizeof(back);
		wrong += pread(file, back, sizeof(back), 0) != sizeof(back);
		wrong += memcmp(own, back, sizeof(back)) != 0;
		for (int more = 0; more < 16; more++) {
			wrong += write(pipes[1], own + more * 512, 4096) != 4096;
			wrong += read(pipes[0], back, 4096) != 4096;
			wrong += memcmp(own + more * 512, back, 4096) != 0;
		}
	}
	snprintf(said, sizeof(said), "program %d went on to its end: %lu rounds, %lu wrong, said %lu, longest round %lu ms\n", processor, (unsigned long)round,
		 (unsigned long)wrong, (unsigned long)count, (unsigned long)(still / per_ms));
	return write(1, said, strlen(said)) < 0;
}

static int programs(const char *kind, const char *seconds)
{
	int many = sysconf(_SC_NPROCESSORS_ONLN), status;
	pid_t each[MOST], ended;
	double began = now();

	for (int id = 0; id < many; id++) {
		each[id] = fork();
		if (!each[id]) {
			char processor[16];

			snprintf(processor, sizeof(processor), "%d", id);
			execl("/proc/self/exe", "lives", "one", kind, processor, seconds, NULL);
			_exit(127);
		}
	}
	printf("%d programs began\n", many);
	fflush(stdout);
	while ((ended = wait(&status)) > 0)
		for (int id = 0; id < many; id++)
			if (each[id] == ended && status) {
				if (WIFSIGNALED(status))
					printf("program %d was ended by signal %d after %.2f s\n", id, WTERMSIG(status), now() - began);
				else
					printf("program %d gave up with %d after %.2f s\n", id, WEXITSTATUS(status), now() - began);
				fflush(stdout);
			}
	printf("all ended\n");
	return 0;
}

static int files(const char *directory, int processor, double seconds)
{
	static uint64_t what[FILE_WORDS];
	double end = now() + seconds;
	int of;

	only_on(processor);
	mkdir(directory, 0700);
	of = open(directory, O_RDONLY | O_DIRECTORY);
	/* The directory's own name is to be there as well. */
	sync();
	for (uint64_t file = 1; now() < end; file++) {
		char name[32];
		int to;

		snprintf(name, sizeof(name), "%lu", (unsigned long)file);
		for (uint64_t at = 0; at < FILE_WORDS; at++)
			what[at] = word(at, file);
		to = openat(of, name, O_WRONLY | O_CREAT | O_EXCL, 0600);
		if (to < 0 || write(to, what, sizeof(what)) != sizeof(what) || fsync(to) || close(to) || fsync(of)) {
			perror("lives: files");
			return 1;
		}
		printf("%lu\n", (unsigned long)file);
		fflush(stdout);
	}
	return 0;
}

static int reads(const char *directory, uint64_t many)
{
	static uint64_t what[FILE_WORDS + 1];
	uint64_t missing = 0, differ = 0;
	int of = open(directory, O_RDONLY | O_DIRECTORY);

	for (uint64_t file = 1; file <= many; file++) {
		char name[32];
		ssize_t bytes;
		int from, bad = 0;

		snprintf(name, sizeof(name), "%lu", (unsigned long)file);
		from = openat(of, name, O_RDONLY);
		if (from < 0) {
			missing++;
			continue;
		}
		bytes = read(from, what, sizeof(what));
		close(from);
		for (uint64_t at = 0; at < FILE_WORDS; at++)
			bad |= what[at] != word(at, file);
		differ += bad || bytes != FILE_WORDS * 8;
	}
	printf("%lu files read back, %lu missing, %lu differ\n", (unsigned long)many, (unsigned long)missing, (unsigned long)differ);
	return missing || differ;
}

static void is_over(int signal)
{
	(void)signal;
	_exit(0);
}

static int echo(int port, int processor, int seconds)
{
	struct sockaddr_in at = { .sin_family = AF_INET, .sin_port = htons(port), .sin_addr.s_addr = INADDR_ANY };
	int one = 1, listens = socket(AF_INET, SOCK_STREAM, 0);

	only_on(processor);
	signal(SIGALRM, is_over);
	alarm(seconds);
	setsockopt(listens, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
	if (bind(listens, (struct sockaddr *)&at, sizeof(at)) || listen(listens, 4)) {
		perror("lives: echo");
		return 1;
	}
	printf("listens\n");
	fflush(stdout);
	for (;;) {
		int line = accept(listens, NULL, NULL);
		char what[4096];
		ssize_t bytes;

		setsockopt(line, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
		while ((bytes = read(line, what, sizeof(what))) > 0)
			if (write(line, what, bytes) != bytes)
				break;
		close(line);
	}
}

static int device(int processor, double seconds, const char *key)
{
	double end = now() + seconds;
	int port = open("/dev/ttyS0", O_WRONLY | O_NOCTTY);

	only_on(processor);
	if (port < 0) {
		perror("lives: the serial port");
		return 1;
	}
	for (uint64_t count = 1; now() < end; count++) {
		char said[64];
		int letters = snprintf(said, sizeof(said), "%s:%lu;", key, (unsigned long)count);

		if (write(port, said, letters) != letters || tcdrain(port))
			return 1;
		usleep(100000);
	}
	return 0;
}

static struct {
	_Alignas(4096) _Atomic uint64_t rounds;
	_Atomic uint64_t wrong;
} counted[MOST];

static void *counts(void *which)
{
	int id = (int)(intptr_t)which;
	uint64_t *own = aligned_alloc(4096, 64 * 1024);

	only_on(id);
	for (uint64_t at = 0; at < 8192; at++)
		own[at] = word(at, id);
	for (uint64_t round = 1;; round++) {
		uint64_t wrong = 0;

		for (int more = 0; more < 256; more++)
			for (uint64_t at = 0; at < 8192; at++) {
				wrong += own[at] != word(at, id);
				__asm__ volatile("" : : "r"(own) : "memory");
			}
		atomic_store(&counted[id].rounds, round);
		atomic_fetch_add(&counted[id].wrong, wrong);
	}
	return NULL;
}

static int counting(const char *name)
{
	int many = sysconf(_SC_NPROCESSORS_ONLN);
	FILE *to = fopen(name, "w");
	pthread_t thread;

	if (!to) {
		perror("lives: steps");
		return 1;
	}
	for (int id = 0; id < many; id++)
		pthread_create(&thread, NULL, counts, (void *)(intptr_t)id);
	for (uint64_t line = 1;; line++) {
		uint64_t wrong = 0;

		usleep(100000);
		fprintf(to, "%d %lu", getpid(), (unsigned long)line);
		for (int id = 0; id < many; id++) {
			fprintf(to, " %lu", (unsigned long)atomic_load(&counted[id].rounds));
			wrong += atomic_load(&counted[id].wrong);
		}
		fprintf(to, " wrong %lu\n", (unsigned long)wrong);
		fflush(to);
	}
}

static char spelled[64];
static char *all;
static uint64_t part;
static int threads;
static double until;
static _Atomic uint64_t wrote, misread;
static _Atomic int over;
static pthread_barrier_t together;

static void *spells(void *which)
{
	int id = (int)(intptr_t)which, last = (id + threads - 1) % threads;

	only_on(id);
	/* All of them go on, or none: the first says which. */
	while (!atomic_load(&over)) {
		for (uint64_t at = id * part; at < (id + 1) * part; at += sizeof(spelled))
			memcpy(all + at, spelled, sizeof(spelled));
		atomic_fetch_add(&wrote, part);
		pthread_barrier_wait(&together);
		for (uint64_t at = last * part; at < (last + 1) * part; at += sizeof(spelled))
			if (memcmp(all + at, spelled, sizeof(spelled)))
				atomic_fetch_add(&misread, 1);
		pthread_barrier_wait(&together);
		if (id == 0) {
			usleep(200000);
			atomic_store(&over, now() > until);
		}
		pthread_barrier_wait(&together);
	}
	return NULL;
}

static int secret(const char *drow, uint64_t mib, double seconds)
{
	pthread_t each[MOST];
	size_t letters = strlen(drow);

	if (!letters || sizeof(spelled) % letters)
		return 2;
	for (size_t at = 0; at < sizeof(spelled); at++)
		spelled[at] = drow[letters - 1 - at % letters];
	threads = sysconf(_SC_NPROCESSORS_ONLN);
	part = (mib << 20) / threads & ~4095ul;
	all = mmap(NULL, part * threads, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
	if (all == MAP_FAILED)
		return 2;
	until = now() + seconds;
	pthread_barrier_init(&together, NULL, threads);
	for (int id = 0; id < threads; id++)
		pthread_create(&each[id], NULL, spells, (void *)(intptr_t)id);
	for (int id = 0; id < threads; id++)
		pthread_join(each[id], NULL);
	printf("%lu MiB written full of the word, each read by another processor, %lu misread\n", (unsigned long)(wrote >> 20), (unsigned long)misread);
	return misread != 0;
}

int main(int count, char **words)
{
	const char *what = count > 1 ? words[1] : "";

	if (count == 3 && (!strcmp(what, "compute") || !strcmp(what, "mixed") || !strcmp(what, "kernel") || !strcmp(what, "counts") ||
			   !strcmp(what, "flood") || !strcmp(what, "repeats")))
		return programs(what, words[2]);
	if (count == 5 && !strcmp(what, "one"))
		return one(words[2], atoi(words[3]), atof(words[4]));
	if (count == 5 && !strcmp(what, "files"))
		return files(words[2], atoi(words[3]), atof(words[4]));
	if (count == 4 && !strcmp(what, "read"))
		return reads(words[2], strtoull(words[3], NULL, 10));
	if (count == 5 && !strcmp(what, "echo"))
		return echo(atoi(words[2]), atoi(words[3]), atoi(words[4]));
	if (count == 5 && !strcmp(what, "device"))
		return device(atoi(words[2]), atof(words[3]), words[4]);
	if (count == 3 && !strcmp(what, "steps"))
		return counting(words[2]);
	if (count == 5 && !strcmp(what, "secret"))
		return secret(words[2], strtoull(words[3], NULL, 10), atof(words[4]));
	fprintf(stderr, "usage: lives compute|counts|mixed|kernel|flood|files|read|echo|device|steps|secret ...\n");
	return 2;
}
