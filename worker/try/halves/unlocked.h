/*
 * What check.c and large.c are built with for the controls of their tries:
 * additions that are not one step, locks that nobody waits at, and no meeting
 * of the threads. Either program has to find wrong words then.
 */
#define _GNU_SOURCE
#include <pthread.h>
#include <stdatomic.h>

#undef atomic_fetch_add
#define atomic_fetch_add(word, more) atomic_store(word, atomic_load(word) + (more))
#define pthread_mutex_lock(lock) ((void)(lock))
#define pthread_mutex_unlock(lock) ((void)(lock))
#define pthread_barrier_wait(together) ((void)(together))
