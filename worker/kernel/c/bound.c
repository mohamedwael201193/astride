#include <linux/capability.h>
#include <linux/list.h>
#include <linux/mutex.h>
#include <linux/pid.h>
#include <linux/sched.h>
#include <linux/sched/signal.h>
#include <linux/slab.h>
#include <linux/string.h>

#include "abi.h"
#include "virtax.h"

/*
 * A program without root's rights is a vmm in its jail. It takes the memory of its
 * machine before anything of that machine runs, so nobody has taken it over by then: and
 * to that memory it is bound from there on, as long as it lives. Whoever gets
 * into it later by way of the machine reaches the memory of no other, whatever
 * it calls it, through no file that it opens. One that lends makes its memory
 * before it takes it, and is bound then as well.
 *
 * Programs with root's rights, the worker and a vmm without a jail, are bound to nothing.
 */
struct virtax_bound {
	struct list_head next;
	struct pid *who;
	char memory[VIRTAX_NAME_SIZE];
};

static LIST_HEAD(all);
static DEFINE_MUTEX(binding);

static void forget(struct virtax_bound *bound)
{
	list_del(&bound->next);
	put_pid(bound->who);
	kfree(bound);
}

/* This program's, if it has one; those of programs that are gone go. */
static struct virtax_bound *own(void)
{
	struct virtax_bound *bound, *after, *found = NULL;

	list_for_each_entry_safe(bound, after, &all, next) {
		if (bound->who == task_tgid(current)) {
			found = bound;
			continue;
		}
		rcu_read_lock();
		if (pid_task(bound->who, PIDTYPE_TGID)) {
			rcu_read_unlock();
			continue;
		}
		rcu_read_unlock();
		forget(bound);
	}
	return found;
}

/* 0 if this program may take the memory of that name: to which it is bound then. */
int virtax_binds(const char *memory)
{
	struct virtax_bound *bound;
	int result = 0;

	if (capable(CAP_SYS_ADMIN))
		return 0;
	mutex_lock(&binding);
	bound = own();
	if (bound) {
		result = strncmp(bound->memory, memory, VIRTAX_NAME_SIZE) ? -EPERM : 0;
	} else {
		bound = kzalloc(sizeof(*bound), GFP_KERNEL);
		if (bound) {
			bound->who = get_pid(task_tgid(current));
			memcpy(bound->memory, memory, VIRTAX_NAME_SIZE);
			list_add(&bound->next, &all);
		} else {
			result = -ENOMEM;
		}
	}
	mutex_unlock(&binding);
	return result;
}

/* Whether this program may give the module this order. */
bool virtax_may_order(unsigned int command, const void *argument)
{
	char memory[VIRTAX_NAME_SIZE];
	struct virtax_bound *bound;

	if (capable(CAP_SYS_ADMIN))
		return true;
	mutex_lock(&binding);
	bound = own();
	if (bound)
		memcpy(memory, bound->memory, sizeof(memory));
	mutex_unlock(&binding);
	return !bound || virtax_control_is_within(command, argument, memory);
}

void virtax_binds_nobody(void)
{
	struct virtax_bound *bound, *after;

	list_for_each_entry_safe(bound, after, &all, next)
		forget(bound);
}
