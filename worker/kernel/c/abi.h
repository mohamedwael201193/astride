#ifndef VIRTAX_ABI_H
#define VIRTAX_ABI_H

#include <linux/ioctl.h>
#include <linux/types.h>

#define VIRTAX_NAME_SIZE 64
#define VIRTAX_NO_SUCH_MEMORY 5
#define VIRTAX_KIND 'x'
/*
 * The number of this ABI: the ioctls and their structs, here, in abi.zig and
 * in src/abi.rs, which must all say the same. Whoever changes any of them
 * makes it one more in all three. The module will not load when abi.zig
 * says another, and programs refuse a module whose number they do not know.
 */
#define VIRTAX_ABI 3

struct virtax_open {
	char layer[VIRTAX_NAME_SIZE];
	/* The layer's size, in bytes: a whole number of pages. */
	u64 size;
	u32 failure;
	u32 reserved;
};

struct virtax_runs {
	/* The address of the caller's array of `capacity` Pages. */
	u64 runs;
	/* How many Pages `runs` has room for (a count of entries). */
	u64 capacity;
	/* How many Pages the module wrote to `runs` (a count of entries). */
	u64 count;
};

/*
 * mode VIRTAX_TAKE_OPEN takes the memory open: write() may go on laying into
 * its regions until the taker seals it (VIRTAX_MEMORY_SEAL), which a vmm
 * does before it first runs the machine. Any other take is sealed at once.
 */
#define VIRTAX_TAKE_OPEN 1

struct virtax_take {
	char memory[VIRTAX_NAME_SIZE];
	/* The memory's size, in bytes, as the module answers it. */
	u64 size;
	u32 failure;
	u32 mode;
};

#define VIRTAX_MEMORY_TAKE _IOWR(VIRTAX_KIND, 1, struct virtax_take)
#define VIRTAX_MEMORY_SEAL _IO(VIRTAX_KIND, 3)

struct virtax_release {
	/* The first page to give back, as a page's index in the memory (in pages, not bytes). */
	u64 first;
	/* How many pages to give back (in pages, not bytes). */
	u64 count;
	/* How many pages were given back (in pages, not bytes). */
	u64 released;
};

#define VIRTAX_MEMORY_RELEASE _IOWR(VIRTAX_KIND, 2, struct virtax_release)

/*
 * A memory in two halves (Apart.zig): two vmms on two workers have it, and
 * of each page either one side may write it or both may read it.
 */
#define VIRTAX_THERE 0
#define VIRTAX_SHARED 1
#define VIRTAX_SOLE 2

struct virtax_part {
	u32 all_here;
	/* A page given up stays as it was, out of reach, for the day the other side is lost. */
	u32 keeps;
};

/* pages: where up to capacity wants go, each a page shifted left once, its lowest bit set when it is to be written. */
struct virtax_wants {
	u64 pages;
	u32 capacity;
	u32 count;
	u32 wait_ms;
	/* How long it looks for the next ask before it sleeps. */
	u32 awake_us;
};

/* A page lent out or come: buffer is its 4 KiB, or 0. answer: 0 done, 1 not here, 2 came a moment ago. */
struct virtax_passed {
	u64 page;
	u64 buffer;
	u32 how;
	u32 zero;
	u32 patient;
	u32 answer;
};

struct virtax_next {
	u64 from;
	u64 found;
	u32 there;
	u32 reserved;
};

/* Up to VIRTAX_UNTOUCHED pages from `from` on, a bit for each in bits, 64 to a word: those that are to go to the other
 * side if nothing has written them (give), and which of them did; or those that come from there so. */
#define VIRTAX_UNTOUCHED 8192
struct virtax_untouched {
	u64 from;
	u64 bits;
	u32 count;
	u32 give;
};

/* How long a thread waited for pages of the other side in all, in nanoseconds; and room for so many of them. */
struct virtax_wait {
	u32 thread;
	u32 reserved;
	u64 waited;
};

/* Pages by their numbers, count of them, that are not to be told as written from now on (leave), or are again. */
struct virtax_left {
	u64 pages;
	u32 count;
	u32 leave;
};

struct virtax_waits {
	u64 entries;
	u32 capacity;
	u32 count;
};

#define VIRTAX_MEMORY_PART _IOWR(VIRTAX_KIND, 4, struct virtax_part)
#define VIRTAX_MEMORY_WANTS _IOWR(VIRTAX_KIND, 5, struct virtax_wants)
#define VIRTAX_MEMORY_LEND _IOWR(VIRTAX_KIND, 6, struct virtax_passed)
#define VIRTAX_MEMORY_COME _IOWR(VIRTAX_KIND, 7, struct virtax_passed)
#define VIRTAX_MEMORY_JOIN _IO(VIRTAX_KIND, 8)
#define VIRTAX_MEMORY_NEXT _IOWR(VIRTAX_KIND, 9, struct virtax_next)
/* The other side is gone for good; and how often one was, since the memory was made. */
#define VIRTAX_MEMORY_LOSE _IO(VIRTAX_KIND, 10)
#define VIRTAX_MEMORY_LOST _IO(VIRTAX_KIND, 11)
#define VIRTAX_MEMORY_UNTOUCHED _IOWR(VIRTAX_KIND, 12, struct virtax_untouched)
#define VIRTAX_MEMORY_WAITS _IOWR(VIRTAX_KIND, 13, struct virtax_waits)
#define VIRTAX_MEMORY_HURRY _IOW(VIRTAX_KIND, 14, int)
#define VIRTAX_MEMORY_LEAVE _IOW(VIRTAX_KIND, 15, struct virtax_left)

#define VIRTAX_STORAGE_OUTGOING _IOWR(VIRTAX_KIND, 1, struct virtax_open)
#define VIRTAX_STORAGE_INCOMING _IOWR(VIRTAX_KIND, 2, struct virtax_open)
#define VIRTAX_STORAGE_PAGES _IOWR(VIRTAX_KIND, 3, struct virtax_runs)
#define VIRTAX_STORAGE_FINISH _IO(VIRTAX_KIND, 4)

#endif
