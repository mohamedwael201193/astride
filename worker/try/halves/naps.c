/*
 * naps CPU THREADS [MS]: that many threads on one processor wait for something that never comes, each
 * for a third of a second longer than the one before it. SO_RCVTIMEO is a timer of the kernel's
 * wheel, which nothing but a tick of that processor sees to. Says how late the last to wake was,
 * and ends with 1 if any was later than MS (a second and a half), or never woke.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

#define MOST 64

static int cpu;
static int late[MOST];

static long now(void)
{
	struct timespec at;

	clock_gettime(CLOCK_MONOTONIC, &at);
	return at.tv_sec * 1000 + at.tv_nsec / 1000000;
}

static void *naps(void *which)
{
	int id = (int)(intptr_t)which, ends[2];
	long wait = 1000 + 333L * id, began;
	struct timeval until = { .tv_sec = wait / 1000, .tv_usec = wait % 1000 * 1000 };
	cpu_set_t only;
	char nothing;

	late[id] = -1;
	CPU_ZERO(&only);
	CPU_SET(cpu, &only);
	if (sched_setaffinity(0, sizeof(only), &only) || socketpair(AF_UNIX, SOCK_STREAM, 0, ends) ||
	    setsockopt(ends[0], SOL_SOCKET, SO_RCVTIMEO, &until, sizeof(until)))
		return NULL;
	began = now();
	if (recv(ends[0], &nothing, 1, 0) != -1 || errno != EAGAIN)
		return NULL;
	late[id] = (int)(now() - began - wait);
	return NULL;
}

int main(int count, char **words)
{
	int threads = count > 2 ? atoi(words[2]) : 24, latest = 0, never = 0;
	int most = count > 3 ? atoi(words[3]) : 1500;
	pthread_t all[MOST];

	cpu = count > 1 ? atoi(words[1]) : 0;
	if (threads > MOST)
		return 2;
	for (int id = 0; id < threads; id++)
		if (pthread_create(&all[id], NULL, naps, (void *)(intptr_t)id))
			return 2;
	printf("begun\n");
	fflush(stdout);
	/* The last is due by then, and as late as is still right. */
	usleep((1000 + 333 * threads + most) * 1000);
	for (int id = 0; id < threads; id++) {
		never += late[id] < 0;
		if (late[id] > latest)
			latest = late[id];
	}
	printf("%d of %d woke, the latest %d ms after its time\n", threads - never, threads, latest);
	fflush(stdout);
	_exit(never || latest > most);
}
