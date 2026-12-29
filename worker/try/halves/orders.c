/*
 * orders: a shop inside a machine and its customers outside, for as long as
 * servers are lost under the machine.
 *
 * orders serve PORT DIRECTORY COUNTERS PROCESSORS
 *     inside: a thread at a counter on each of the first COUNTERS processors, at
 *     PORT, PORT + 1 and so on, each with a journal of its own, and a clerk on each
 *     of the others. A counter takes the orders that have come over its connections,
 *     writes them into the journal, has the disk confirm that (fdatasync), and
 *     answers each only then, with what the clerk of that customer worked out.
 * orders buy ADDRESS PORT THREADS CONNECTIONS SECONDS WINDOW
 *     outside: opens so many connections, spread over the threads there, and has
 *     WINDOW orders under way on each. Says a line of JSON each second, with the
 *     longest that any of them waited for an answer which came in it, and for how long
 *     nobody had one, and a line at the end. It opens no connection twice: one that ends is counted as broken.
 * orders check DIRECTORY THREADS
 *     inside: reads the journals back, from the disk.
 *
 * An order is the number of its connection and its place in it, 1, 2, 3. The
 * answer has both, and a sum that comes of every order of that connection before
 * it, which the shop keeps in its memory alone. So a customer finds an order that
 * was forgotten, one that was taken twice, and a shop that went back in time.
 */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/futex.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

#define MOST 4096
/* As much as can come at once, from 256 connections. */
#define BATCH (256 * 64)

struct order {
	uint32_t who, zero;
	uint64_t number;
};

struct answer {
	uint32_t who, zero;
	uint64_t number, sum;
};

static uint64_t after(uint64_t sum, const struct order *order)
{
	sum = (sum ^ order->number ^ (uint64_t)order->who << 40) * 0x9e3779b97f4a7c15u;
	return sum ^ sum >> 29;
}

static double now(void)
{
	struct timespec at;

	clock_gettime(CLOCK_MONOTONIC, &at);
	return at.tv_sec + at.tv_nsec / 1e9;
}

static void fail(const char *what)
{
	perror(what);
	exit(1);
}

/*
 * The shop is as such programs are: threads that speak with the network and the
 * disk, and threads that work. The first ones stay where they are put, at the
 * machine's home; each of the others has a processor of its own, most of them on
 * servers that are lost, and keeps the books of its customers in its memory: how
 * many orders each has had, and their sum, which takes it WORK steps to work out.
 */
#define CLERKS 64
#define WORK 4000

struct batch {
	/* Goes up when there is something in it, and again when it is worked out. */
	_Atomic uint32_t state;
	uint32_t many;
	struct order orders[BATCH];
	struct answer answers[BATCH];
	int from[BATCH];
} __attribute__((aligned(4096)));

struct counter {
	pthread_t thread;
	int port, processor, id, clerks, clerks_of;
	const char *directory;
	struct batch *batches;
};

struct clerk {
	pthread_t thread;
	int processor, id, counters;
	struct counter *all;
};

static void waits_while(_Atomic uint32_t *state, uint32_t is)
{
	/* A short look first: what it waits for is most often there in a moment. */
	for (int looks = 0; looks < 2000; looks++)
		if (atomic_load_explicit(state, memory_order_acquire) != is)
			return;
	while (atomic_load_explicit(state, memory_order_acquire) == is)
		syscall(SYS_futex, state, FUTEX_WAIT, is, NULL, NULL, 0);
}

static void says_so(_Atomic uint32_t *state)
{
	atomic_fetch_add_explicit(state, 1, memory_order_release);
	syscall(SYS_futex, state, FUTEX_WAKE, 1, NULL, NULL, 0);
}

static void stays_on(int processor)
{
	cpu_set_t only;

	CPU_ZERO(&only);
	CPU_SET(processor, &only);
	if (sched_setaffinity(0, sizeof(only), &only))
		fail("a processor");
}

static uint64_t worked_out(uint64_t sum, const struct order *order)
{
	for (int step = 0; step < WORK; step++)
		sum = after(sum, order);
	return sum;
}

static void *work(void *own)
{
	struct clerk *clerk = own;
	uint64_t *sums = calloc(MOST, 8), *numbers = calloc(MOST, 8);

	stays_on(clerk->processor);
	/* One counter for each clerk: its batches are in a row, one for each clerk of it. */
	struct batch *batch = &clerk->all[clerk->id % clerk->counters].batches[clerk->id / clerk->counters];

	for (;;) {
		uint32_t state = atomic_load_explicit(&batch->state, memory_order_acquire);

		if (state % 2 == 0) {
			waits_while(&batch->state, state);
			continue;
		}
		for (uint32_t one = 0; one < batch->many; one++) {
			const struct order *order = &batch->orders[one];
			uint32_t who = order->who % MOST;

			/* What it is asked is what comes next, or it says what it has. */
			if (order->number == numbers[who] + 1) {
				numbers[who]++;
				sums[who] = worked_out(sums[who], order);
			}
			batch->answers[one] = (struct answer){ order->who, 0, numbers[who], sums[who] };
		}
		says_so(&batch->state);
	}
	return NULL;
}

static void *serve(void *own)
{
	struct counter *counter = own;
	struct epoll_event ready[256], wants = { .events = EPOLLIN };
	struct sockaddr_in at = { .sin_family = AF_INET, .sin_port = htons(counter->port) };
	int door = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK, 0), all = epoll_create1(0), yes = 1, journal;
	struct order *orders = malloc(CLERKS * BATCH * sizeof(*orders));
	char name[256];

	stays_on(counter->processor);
	snprintf(name, sizeof(name), "%s/journal.%d", counter->directory, counter->id);
	journal = open(name, O_WRONLY | O_CREAT | O_TRUNC | O_APPEND, 0600);
	setsockopt(door, SOL_SOCKET, SO_REUSEADDR, &yes, sizeof(yes));
	if (journal < 0 || bind(door, (void *)&at, sizeof(at)) || listen(door, 4096))
		fail(name);
	wants.data.fd = door;
	epoll_ctl(all, EPOLL_CTL_ADD, door, &wants);
	for (;;) {
		int many = epoll_wait(all, ready, 256, -1);
		size_t taken = 0;

		for (int clerk = 0; clerk < counter->clerks; clerk++)
			counter->batches[clerk].many = 0;
		for (int one = 0; one < many; one++) {
			int line = ready[one].data.fd;
			struct order some[64];
			struct batch *batch;
			ssize_t got;

			if (line == door) {
				/* All that wait there: one for each round had the last wait for all rounds before it. */
				while ((line = accept(door, NULL, NULL)) >= 0) {
					setsockopt(line, IPPROTO_TCP, TCP_NODELAY, &yes, sizeof(yes));
					wants.data.fd = line;
					epoll_ctl(all, EPOLL_CTL_ADD, line, &wants);
				}
				continue;
			}
			got = recv(line, some, sizeof(some), MSG_PEEK | MSG_DONTWAIT);
			if (got <= 0) {
				if (got == 0 || errno != EAGAIN)
					close(line);
				continue;
			}
			got -= got % sizeof(*some);
			/* All that come over one connection are of one customer. */
			batch = &counter->batches[some[0].who / counter->clerks_of % counter->clerks];
			if (!got)
				continue;
			got = recv(line, &batch->orders[batch->many], got, 0);
			for (ssize_t next = 0; next < got / (ssize_t)sizeof(*some); next++) {
				orders[taken++] = batch->orders[batch->many];
				batch->from[batch->many++] = line;
			}
		}
		if (!taken)
			continue;
		for (int clerk = 0; clerk < counter->clerks; clerk++)
			if (counter->batches[clerk].many)
				says_so(&counter->batches[clerk].state);
		/* On the disk before anybody is answered. */
		if (write(journal, orders, taken * sizeof(*orders)) != (ssize_t)(taken * sizeof(*orders)) || fdatasync(journal))
			fail("the journal");
		for (int clerk = 0; clerk < counter->clerks; clerk++) {
			struct batch *batch = &counter->batches[clerk];
			uint32_t state = atomic_load(&batch->state);

			if (!batch->many)
				continue;
			while (state % 2 == 1) {
				waits_while(&batch->state, state);
				state = atomic_load(&batch->state);
			}
			for (uint32_t one = 0, next; one < batch->many; one = next) {
				for (next = one + 1; next < batch->many && batch->from[next] == batch->from[one]; next++)
					;
				if (send(batch->from[one], &batch->answers[one], (next - one) * sizeof(struct answer), MSG_NOSIGNAL) < 0)
					close(batch->from[one]);
			}
		}
	}
	return NULL;
}

struct line {
	int socket;
	uint32_t who;
	uint64_t said, heard, sum;
	double last, longest;
	size_t rest;
	char bytes[64 * sizeof(struct answer)];
};

static void says(struct line *line, int window)
{
	struct order orders[64];
	int many = 0;

	while (line->said < line->heard + window && many < 64)
		orders[many++] = (struct order){ line->who, 0, ++line->said };
	if (many && send(line->socket, orders, many * sizeof(*orders), MSG_NOSIGNAL) != (ssize_t)(many * sizeof(*orders))) {
		close(line->socket);
		line->socket = -1;
	}
}

static volatile sig_atomic_t closes;

static void close_shop(int signal)
{
	closes = 1;
}

static int buy(char **words)
{
	int port = atoi(words[1]), threads = atoi(words[2]), many = atoi(words[3]), window = atoi(words[5]);
	struct line *lines = calloc(many, sizeof(*lines));
	double began = now(), end = began + atof(words[4]), told = began, gap = 0, any = 0, all_wait = 0;
	uint64_t confirmed = 0, wrong = 0, before = 0;
	int all = epoll_create1(0), yes = 1, broken = 0, open = 0, over = 0;

	if (many < 1 || many > MOST || window < 1 || window > 64)
		return 2;
	signal(SIGTERM, close_shop);
	for (int one = 0; one < many; one++) {
		struct sockaddr_in at = { .sin_family = AF_INET, .sin_port = htons(port + one % threads) };
		struct epoll_event wants = { .events = EPOLLIN, .data.u32 = one };

		inet_pton(AF_INET, words[0], &at.sin_addr);
		lines[one].who = one;
		/* The shop may be opening still. */
		for (int tries = 0;; tries++) {
			lines[one].socket = socket(AF_INET, SOCK_STREAM, 0);
			if (!connect(lines[one].socket, (void *)&at, sizeof(at)))
				break;
			if (tries == 200)
				fail("the shop");
			close(lines[one].socket);
			usleep(50000);
		}
		setsockopt(lines[one].socket, IPPROTO_TCP, TCP_NODELAY, &yes, sizeof(yes));
		epoll_ctl(all, EPOLL_CTL_ADD, lines[one].socket, &wants);
		lines[one].last = now();
		open++;
	}
	for (int one = 0; one < many; one++)
		says(&lines[one], window);
	while (open && !over) {
		struct epoll_event ready[128];
		int some = epoll_wait(all, ready, 128, 100);
		double at = now();

		if (closes && at < end)
			end = at;
		for (int one = 0; one < some; one++) {
			struct line *line = &lines[ready[one].data.u32];
			ssize_t got = line->socket < 0 ? 0 : recv(line->socket, line->bytes + line->rest, sizeof(line->bytes) - line->rest, 0);
			size_t whole;

			if (got <= 0) {
				if (line->socket >= 0) {
					close(line->socket);
					line->socket = -1;
				}
				broken++;
				open--;
				continue;
			}
			line->rest += got;
			whole = line->rest / sizeof(struct answer);
			for (size_t next = 0; next < whole; next++) {
				struct answer answer;
				struct order order = { line->who, 0, line->heard + 1 };

				memcpy(&answer, line->bytes + next * sizeof(answer), sizeof(answer));
				line->sum = worked_out(line->sum, &order);
				line->heard++;
				if (answer.who != line->who || answer.number != line->heard || answer.sum != line->sum) {
					wrong++;
					line->heard = answer.number;
					line->sum = answer.sum;
				}
				confirmed++;
			}
			memmove(line->bytes, line->bytes + whole * sizeof(struct answer), line->rest - whole * sizeof(struct answer));
			line->rest -= whole * sizeof(struct answer);
			if (at - line->last > line->longest)
				line->longest = at - line->last;
			if (at - line->last > gap)
				gap = at - line->last;
			if (any && at - any > all_wait)
				all_wait = at - any;
			any = at;
			line->last = at;
			if (at < end)
				says(line, window);
		}
		if (at - told >= 1) {
			double silent = 0;

			for (int one = 0; one < many; one++)
				if (lines[one].socket >= 0 && at - lines[one].last > silent)
					silent = at - lines[one].last;
			printf("{\"s\":%.1f,\"unix\":%.2f,\"confirmed\":%lu,\"in_it\":%lu,\"wrong\":%lu,\"broken\":%d,\"open\":%d,\"silent_s\":%.3f,\"longest_wait_s\":%.3f,\"nobody_answered_s\":%.3f}\n", at - began,
			       (double)time(NULL), confirmed, confirmed - before, wrong, broken, open, silent, gap, all_wait);
			fflush(stdout);
			before = confirmed;
			told = at;
			gap = all_wait = 0;
		}
		if (at >= end) {
			over = 1;
			for (int one = 0; one < many; one++)
				over &= lines[one].socket < 0 || lines[one].heard == lines[one].said;
			over |= at > end + 60;
		}
	}
	double longest = 0;
	uint64_t unanswered = 0;

	for (int one = 0; one < many; one++) {
		unanswered += lines[one].said - lines[one].heard;
		if (lines[one].longest > longest)
			longest = lines[one].longest;
	}
	printf("{\"over\":true,\"seconds\":%.1f,\"connections\":%d,\"broken\":%d,\"confirmed\":%lu,\"unanswered\":%lu,\"wrong\":%lu,\"longest_silence_s\":%.3f,\"heard\":[", now() - began,
	       many, broken, confirmed, unanswered, wrong, longest);
	for (int one = 0; one < many; one++)
		printf("%s%lu", one ? "," : "", lines[one].heard);
	printf("]}\n");
	return wrong || broken || unanswered;
}

/* Every order of each connection is there once, and in its place. */
static int check(const char *directory, int threads)
{
	static uint64_t numbers[MOST];
	uint64_t all = 0, twice = 0, missing = 0;

	for (int id = 0; id < threads; id++) {
		struct order orders[4096];
		char name[256];
		ssize_t got;
		int file;

		snprintf(name, sizeof(name), "%s/journal.%d", directory, id);
		file = open(name, O_RDONLY);
		if (file < 0)
			fail(name);
		while ((got = read(file, orders, sizeof(orders))) > 0)
			for (size_t one = 0; one < got / sizeof(*orders); one++) {
				uint64_t *number = &numbers[orders[one].who % MOST];

				all++;
				if (orders[one].number <= *number)
					twice++;
				else {
					missing += orders[one].number - *number - 1;
					*number = orders[one].number;
				}
			}
		close(file);
	}
	printf("{\"journal\":%lu,\"twice\":%lu,\"missing\":%lu,\"numbers\":[", all, twice, missing);
	for (int one = 0, last = MOST; one < MOST; one++) {
		if (one == 0)
			while (last > 1 && !numbers[last - 1])
				last--;
		if (one < last)
			printf("%s%lu", one ? "," : "", numbers[one]);
	}
	printf("]}\n");
	return twice || missing;
}

int main(int count, char **words)
{
	static struct counter counters[256];
	static struct clerk clerks[256];

	signal(SIGPIPE, SIG_IGN);
	if (count == 6 && !strcmp(words[1], "serve")) {
		int many = atoi(words[4]), clerks_ = atoi(words[5]) - many;

		if (many < 1 || clerks_ < many || clerks_ % many || clerks_ > 250)
			return 2;
		for (int id = 0; id < many; id++) {
			counters[id] = (struct counter){ .port = atoi(words[2]) + id, .processor = id, .id = id, .directory = words[3], .clerks = clerks_ / many, .clerks_of = many };
			counters[id].batches = mmap(NULL, clerks_ / many * sizeof(struct batch), PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
			if (counters[id].batches == MAP_FAILED)
				fail("memory");
		}
		for (int id = 0; id < clerks_; id++) {
			clerks[id] = (struct clerk){ .processor = many + id, .id = id, .counters = many, .all = counters };
			pthread_create(&clerks[id].thread, NULL, work, &clerks[id]);
		}
		for (int id = 0; id < many; id++)
			pthread_create(&counters[id].thread, NULL, serve, &counters[id]);
		printf("open\n");
		fflush(stdout);
		pthread_join(counters[0].thread, NULL);
	}
	if (count == 8 && !strcmp(words[1], "buy"))
		return buy(words + 2);
	if (count == 4 && !strcmp(words[1], "check"))
		return check(words[2], atoi(words[3]));
	fprintf(stderr, "usage: orders serve PORT DIRECTORY COUNTERS PROCESSORS | buy ADDRESS PORT THREADS CONNECTIONS SECONDS WINDOW | check DIRECTORY THREADS\n");
	return 2;
}
