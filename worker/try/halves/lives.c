/*
 * lives WHAT ...: what goes on inside a machine while a server under it is
 * lost, or while something is asked of it. Each part says on its standard
 * output what it did, and `measure` holds that against what it knows from
 * outside the machine.
 *
 * KIND ROUNDS PROGRAMS [FILE]
 *                   so many programs, each a process of its own that was started
 *                   anew and stays on a processor of its own, do so many rounds of
 *                   work. Each word that one writes into its memory comes of all
 *                   that it did before, and so does what it says after a round:
 *                   "count PROGRAM ROUND SUM". Two runs say the same, line by line,
 *                   whatever became of the processors meanwhile. With FILE each line
 *                   goes there too, for whoever loses the connection. KIND is:
 *     compute       on 64 KiB, and says nothing until its end
 *     counts        the same, and says each round
 *     mixed         writes 4 KiB of it into a file in each round as well
 *     kernel        little of its own: files and pipes are written and read back,
 *                   and a process begins and ends in each round
 *     holds         writes 24 MiB, sleeps half a second, and finds it as it was
 *     flood         on 32 MiB, all of which it writes again and again: more than
 *                   goes over a line between servers. Bound to no processor
 *     bound         the same, and each is bound to its processor, wherever that is
 *     forks         writes 48 MiB four times over in each round and forks: the
 *                   child looks whether it has it all as it was then, as the
 *                   child of a database does that saves itself
 *     direct        writes 24 MiB all along and has the disk read every seventh
 *                   64 KiB of it, past the kernel's copies (O_DIRECT), into
 *                   /var/tmp/direct-PROGRAM: `direct check` finds a block that
 *                   is not whole
 *     repeats       counts with mistakes: some rounds are said twice, some not at
 *                   all, and a word of the memory is changed. A control
 * files DIRECTORY PROCESSOR SECONDS
 *                   writes files of 64 KiB one after another, and says the
 *                   number of each once the kernel has confirmed that it is on
 *                   the disk. What is in a file follows from its number.
 * read DIRECTORY MANY
 *                   reads the files 1 to MANY back
 * echo PORT PROCESSOR SECONDS
 *                   sends back what a connection from outside says, until that
 *                   is closed, or after so many seconds
 * clock PORT PROCESSOR SECONDS
 *                   answers each byte with what time it is by the kernel's clock,
 *                   in nanoseconds: eight bytes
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
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>

#define MOST 256
#define FILE_WORDS (64 * 1024 / 8)
#define OWN_WORDS (64 * 1024 / 8)
#define HELD_WORDS (24 * 1024 * 1024 / 8)
#define FORK_PAGES (48 * 256)
#define BLOCK (64 * 1024)
#define BLOCKS (24 * 16)
#define FLOOD_WORDS (32 * 1024 * 1024 / 8)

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

static int kept = -1;

/* To whoever listens, and to the file. That nobody listens ends nothing. */
static void says(const char *line, int letters)
{
	if (write(1, line, letters) != letters && kept < 0)
		_exit(3);
	if (kept >= 0 && write(kept, line, letters) != letters)
		_exit(4);
}

/* What the kernel does with it is found again as it was. */
static uint64_t through_the_kernel(const uint64_t *own, int file, const int *pipes)
{
	static uint64_t back[FILE_WORDS];
	uint64_t wrong = 0;
	int status = -1;
	pid_t child;

	wrong += pwrite(file, own, sizeof(back), 0) != sizeof(back);
	wrong += pread(file, back, sizeof(back), 0) != sizeof(back);
	wrong += memcmp(own, back, sizeof(back)) != 0;
	for (int more = 0; more < 16; more++) {
		wrong += write(pipes[1], own + more * 512, 4096) != 4096;
		wrong += read(pipes[0], back, 4096) != 4096;
		wrong += memcmp(own + more * 512, back, 4096) != 0;
	}
	child = fork();
	if (!child)
		_exit(memcmp(own, back, 8) == 0 ? 7 : 9);
	waitpid(child, &status, 0);
	return wrong + !(WIFEXITED(status) && (WEXITSTATUS(status) == 7 || WEXITSTATUS(status) == 9));
}

/* Each page says in which round it was written, and which it is. */
static uint64_t in_a_child(uint64_t *all, uint64_t round)
{
	uint64_t wrong = 0;
	int status = -1;
	pid_t child;

	for (int again = 0; again < 4; again++)
		for (uint64_t page = 0; page < FORK_PAGES; page++)
			all[page * 512] = all[page * 512 + 511] = round << 32 | page;
	child = fork();
	for (uint64_t page = 0; page < FORK_PAGES; page++)
		wrong += all[page * 512] != (round << 32 | page) || all[page * 512 + 511] != (round << 32 | page);
	if (!child)
		_exit(wrong != 0);
	return wrong + (waitpid(child, &status, 0) != child || status != 0);
}

/* As direct.c has them, which looks at the file: each word says its round, its block and which it is. */
static uint64_t past_the_kernel(uint64_t *all, int file, uint64_t round)
{
	uint64_t wrong = 0;

	for (uint64_t at = 0; at < BLOCKS; at++)
		for (uint64_t word = 0; word < BLOCK / 8; word++)
			all[at * (BLOCK / 8) + word] = round << 32 | at << 16 | word;
	for (uint64_t at = 0; at < BLOCKS; at += round == 1 ? 1 : 7)
		wrong += pwrite(file, all + at * (BLOCK / 8), BLOCK, at * BLOCK) != BLOCK;
	return wrong + (round == 1 && fsync(file));
}

static int one(const char *kind, int id, uint64_t rounds)
{
	int in_kernel = !strcmp(kind, "kernel"), mixed = !strcmp(kind, "mixed"), holds = !strcmp(kind, "holds"), repeats = !strcmp(kind, "repeats");
	int forks = !strcmp(kind, "forks"), direct = !strcmp(kind, "direct");
	int silent = !strcmp(kind, "compute"), pipes[2], file = -1, letters;
	int bound = !strcmp(kind, "bound"), flood = bound || !strcmp(kind, "flood");
	uint64_t many = flood ? FLOOD_WORDS : OWN_WORDS, steps = in_kernel || forks || direct ? 100000 : holds ? 500000 : many == FLOOD_WORDS ? 2000000 : 10000000;
	uint64_t *own = aligned_alloc(4096, many * 8), *held = holds ? aligned_alloc(4096, HELD_WORDS * 8) : NULL;
	uint64_t at = 88172645463325252ull + id, sum = 0, wrong = 0;
	uint64_t *all = forks || direct ? mmap(NULL, 48 << 20, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0) : NULL;
	double last, longest = 0;
	char line[160], name[64];

	/*
	 * On a server with fewer processors than there are programs they share. Those that write
	 * more than the line carries are bound to none, as such a machine is to have them home.
	 */
	if (!flood || bound)
		only_on(id % (int)sysconf(_SC_NPROCESSORS_ONLN));
	if (!own || (holds && !held) || all == MAP_FAILED)
		return 2;
	if (in_kernel || mixed) {
		snprintf(name, sizeof(name), "/var/tmp/lives-%d", id);
		file = open(name, O_RDWR | O_CREAT | O_TRUNC, 0600);
		unlink(name);
		if (file < 0 || pipe(pipes)) {
			perror("lives: kernel");
			return 2;
		}
	}
	if (direct) {
		snprintf(name, sizeof(name), "/var/tmp/direct-%d", id);
		file = open(name, O_WRONLY | O_CREAT | O_TRUNC | O_DIRECT, 0600);
		if (file < 0) {
			perror("lives: direct");
			return 2;
		}
	}
	for (uint64_t word = 0; word < many; word++)
		own[word] = word;
	last = now();
	for (uint64_t round = 1; round <= rounds; round++) {
		double took;

		for (uint64_t step = 0; step < steps; step++) {
			at ^= at << 13;
			at ^= at >> 7;
			at ^= at << 17;
			sum = (sum + own[at % many]) * 0x9e3779b97f4a7c15ull;
			own[at % many] = sum ^ at;
		}
		if (in_kernel)
			wrong += through_the_kernel(own, file, pipes);
		if (forks)
			wrong += in_a_child(all, round);
		if (direct)
			wrong += past_the_kernel(all, file, round);
		if (mixed)
			wrong += pwrite(file, own, 4096, 0) != 4096;
		if (holds) {
			for (uint64_t word = 0; word < HELD_WORDS; word++)
				held[word] = word * 0x9e3779b97f4a7c15ull ^ sum;
			usleep(500000);
			for (uint64_t word = 0; word < HELD_WORDS; word++)
				wrong += held[word] != (word * 0x9e3779b97f4a7c15ull ^ sum);
		}
		if (repeats && round % 7 == 0)
			own[round % many] ^= 1;
		letters = snprintf(line, sizeof(line), "count %d %lu %016lx\n", id, (unsigned long)round, (unsigned long)sum);
		for (int times = silent || (repeats && round % 20 == 0) ? 0 : repeats && round % 10 == 0 ? 2 : 1; times; times--)
			says(line, letters);
		took = now() - last;
		last += took;
		longest = took > longest ? took : longest;
	}
	letters = snprintf(line, sizeof(line), "program %d went on to its end: %lu rounds, sum %016lx, %lu wrong, longest round %.0f ms\n", id, (unsigned long)rounds,
			   (unsigned long)sum, (unsigned long)wrong, longest * 1000);
	says(line, letters);
	return 0;
}

static int programs(const char *kind, const char *rounds, int many, const char *file)
{
	char line[160];
	int status;
	pid_t each[MOST], ended;
	double began = now();

	for (int id = 0; id < many; id++) {
		each[id] = fork();
		if (!each[id]) {
			char which[16];

			/* Not one goes on when whoever began them is stopped. */
			prctl(PR_SET_PDEATHSIG, SIGKILL);
			snprintf(which, sizeof(which), "%d", id);
			execl("/proc/self/exe", "lives", "one", kind, which, rounds, file ? file : "", NULL);
			_exit(127);
		}
	}
	says(line, snprintf(line, sizeof(line), "%d programs began\n", many));
	while ((ended = wait(&status)) > 0)
		for (int id = 0; id < many; id++)
			if (each[id] == ended && status)
				says(line, WIFSIGNALED(status) ?
						   snprintf(line, sizeof(line), "program %d was ended by signal %d after %.2f s\n", id, WTERMSIG(status), now() - began) :
						   snprintf(line, sizeof(line), "program %d gave up with %d after %.2f s\n", id, WEXITSTATUS(status), now() - began));
	says(line, snprintf(line, sizeof(line), "all ended\n"));
	return 0;
}

/* The file is begun by the first and added to by all. */
static void keeps(const char *file, int begins)
{
	signal(SIGPIPE, SIG_IGN);
	if (!*file)
		return;
	kept = open(file, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC | (begins ? O_TRUNC : 0), 0600);
	if (kept < 0) {
		perror("lives: the file");
		exit(2);
	}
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

static int echo(int port, int processor, int seconds, int tells_time)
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
		while ((bytes = read(line, what, sizeof(what))) > 0) {
			if (tells_time) {
				uint64_t at = now() * 1e9;

				memcpy(what, &at, bytes = sizeof(at));
			}
			if (write(line, what, bytes) != bytes)
				break;
		}
		/* One connection is all it is there for. */
		close(line);
		return 0;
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

	static const char *const kinds[] = { "compute", "counts", "mixed", "kernel", "holds", "flood", "bound", "forks", "direct", "repeats" };

	for (size_t kind = 0; kind < sizeof(kinds) / sizeof(*kinds); kind++)
		if ((count == 4 || count == 5) && !strcmp(what, kinds[kind]) && atoi(words[3]) > 0 && atoi(words[3]) <= MOST) {
			keeps(count == 5 ? words[4] : "", 1);
			return programs(what, words[2], atoi(words[3]), count == 5 ? words[4] : NULL);
		}
	if (count == 6 && !strcmp(what, "one")) {
		keeps(words[5], 0);
		return one(words[2], atoi(words[3]), strtoull(words[4], NULL, 10));
	}
	if (count == 5 && !strcmp(what, "files"))
		return files(words[2], atoi(words[3]), atof(words[4]));
	if (count == 4 && !strcmp(what, "read"))
		return reads(words[2], strtoull(words[3], NULL, 10));
	if (count == 5 && !strcmp(what, "echo"))
		return echo(atoi(words[2]), atoi(words[3]), atoi(words[4]), 0);
	if (count == 5 && !strcmp(what, "clock"))
		return echo(atoi(words[2]), atoi(words[3]), atoi(words[4]), 1);
	if (count == 5 && !strcmp(what, "device"))
		return device(atoi(words[2]), atof(words[3]), words[4]);
	if (count == 3 && !strcmp(what, "steps"))
		return counting(words[2]);
	if (count == 5 && !strcmp(what, "secret"))
		return secret(words[2], strtoull(words[3], NULL, 10), atof(words[4]));
	fprintf(stderr, "usage: lives compute|counts|mixed|kernel|holds|flood|bound|forks|direct|files|read|echo|clock|device|steps|secret ...\n");
	return 2;
}
