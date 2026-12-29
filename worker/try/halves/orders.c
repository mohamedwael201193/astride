/*
 * orders: a shop inside a machine and its customers outside, for as long as
 * servers are lost under the machine.
 *
 * orders serve PORT DIRECTORY PROCESSOR...
 *     inside: one thread on each of these processors, at PORT, PORT + 1 and so on.
 *     Each has a journal of its own. It takes the orders that have come over its
 *     connections, writes them into the journal, has the disk confirm that
 *     (fdatasync), and answers each only then.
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
#include <netinet/tcp.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

#define MOST 1024
#define BATCH 4096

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

struct shop {
	pthread_t thread;
	int port, processor, id;
	const char *directory;
};

static void *serve(void *own)
{
	struct shop *shop = own;
	static __thread uint64_t sums[MOST], numbers[MOST];
	static __thread struct order orders[BATCH];
	static __thread struct answer answers[BATCH];
	static __thread int from[BATCH];
	struct epoll_event ready[64], wants = { .events = EPOLLIN };
	struct sockaddr_in at = { .sin_family = AF_INET, .sin_port = htons(shop->port) };
	int door = socket(AF_INET, SOCK_STREAM, 0), all = epoll_create1(0), yes = 1, journal;
	char name[256];
	cpu_set_t only;

	CPU_ZERO(&only);
	CPU_SET(shop->processor, &only);
	if (sched_setaffinity(0, sizeof(only), &only))
		fail("a processor");
	snprintf(name, sizeof(name), "%s/journal.%d", shop->directory, shop->id);
	journal = open(name, O_WRONLY | O_CREAT | O_TRUNC | O_APPEND, 0600);
	setsockopt(door, SOL_SOCKET, SO_REUSEADDR, &yes, sizeof(yes));
	if (journal < 0 || bind(door, (void *)&at, sizeof(at)) || listen(door, 512))
		fail(name);
	wants.data.fd = door;
	epoll_ctl(all, EPOLL_CTL_ADD, door, &wants);
	for (;;) {
		int many = epoll_wait(all, ready, 64, -1), taken = 0;

		for (int one = 0; one < many; one++) {
			int line = ready[one].data.fd;
			ssize_t got;

			if (line == door) {
				line = accept(door, NULL, NULL);
				if (line < 0)
					continue;
				setsockopt(line, IPPROTO_TCP, TCP_NODELAY, &yes, sizeof(yes));
				wants.data.fd = line;
				epoll_ctl(all, EPOLL_CTL_ADD, line, &wants);
				continue;
			}
			if (taken + 64 > BATCH)
				continue;
			got = recv(line, &orders[taken], 64 * sizeof(*orders), MSG_PEEK | MSG_DONTWAIT);
			if (got <= 0) {
				if (got == 0 || errno != EAGAIN)
					close(line);
				continue;
			}
			got -= got % sizeof(*orders);
			if (!got)
				continue;
			got = recv(line, &orders[taken], got, 0);
			for (ssize_t next = 0; next < got / (ssize_t)sizeof(*orders); next++)
				from[taken++] = line;
		}
		if (!taken)
			continue;
		for (int one = 0; one < taken; one++) {
			uint32_t who = orders[one].who % MOST;

			/* What it is asked is what comes next, or it says what it has. */
			if (orders[one].number == numbers[who] + 1) {
				numbers[who]++;
				sums[who] = after(sums[who], &orders[one]);
			}
			answers[one] = (struct answer){ orders[one].who, 0, numbers[who], sums[who] };
		}
		if (write(journal, orders, taken * sizeof(*orders)) != (ssize_t)(taken * sizeof(*orders)) || fdatasync(journal))
			fail("the journal");
		for (int one = 0, next; one < taken; one = next) {
			for (next = one + 1; next < taken && from[next] == from[one]; next++)
				;
			if (send(from[one], &answers[one], (next - one) * sizeof(*answers), MSG_NOSIGNAL) < 0)
				close(from[one]);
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
				line->sum = after(line->sum, &order);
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
	static struct shop shops[256];

	signal(SIGPIPE, SIG_IGN);
	if (count > 4 && !strcmp(words[1], "serve")) {
		for (int id = 0; id < count - 4; id++) {
			shops[id] = (struct shop){ .port = atoi(words[2]) + id, .processor = atoi(words[4 + id]), .id = id, .directory = words[3] };
			pthread_create(&shops[id].thread, NULL, serve, &shops[id]);
		}
		printf("open\n");
		fflush(stdout);
		pthread_join(shops[0].thread, NULL);
	}
	if (count == 8 && !strcmp(words[1], "buy"))
		return buy(words + 2);
	if (count == 4 && !strcmp(words[1], "check"))
		return check(words[2], atoi(words[3]));
	fprintf(stderr, "usage: orders serve PORT DIRECTORY PROCESSOR... | buy ADDRESS PORT THREADS CONNECTIONS SECONDS WINDOW | check DIRECTORY THREADS\n");
	return 2;
}
