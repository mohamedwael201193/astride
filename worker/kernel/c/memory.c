#include <linux/mutex.h>
#include <linux/slab.h>
#include <linux/uaccess.h>

#include "abi.h"
#include "virtax.h"

static DEFINE_MUTEX(virtax_taking);

/*
 * What a file of the memory device has taken: the memory, and whether the
 * take is still open, so that write() may lay into its regions.
 */
struct virtax_taken {
	void *memory;
	bool open;
	/* Who parted the memory in two halves: the vmm, by its table of files. */
	fl_owner_t parted;
};

void *virtax_taken_memory(struct file *file)
{
	struct virtax_taken *taken = smp_load_acquire(&file->private_data);

	return taken ? taken->memory : NULL;
}

static long virtax_memory_release_pages(struct file *file, unsigned long argument)
{
	struct virtax_release release;

	if (copy_from_user(&release, (void __user *)argument, sizeof(release)))
		return -EFAULT;
	if (!virtax_taken_memory(file))
		return -EINVAL;
	if (release.first + release.count < release.first)
		return -EINVAL;
	release.released = virtax_release(virtax_taken_memory(file), release.first, release.count);
	return copy_to_user((void __user *)argument, &release, sizeof(release)) ? -EFAULT : 0;
}

/*
 * Seals an open take: from then on write() refuses the memory's regions.
 * Returns once no write() into them is in flight, so that a vmm that runs
 * the machine after this never sees a page replaced under it: 0 when this
 * call sealed it, 1 when the take was sealed already (a plain take, or one
 * sealed before).
 */
static long virtax_memory_seal(struct file *file)
{
	struct virtax_taken *taken;
	bool already;

	mutex_lock(&virtax_taking);
	taken = file->private_data;
	if (!taken) {
		mutex_unlock(&virtax_taking);
		return -EINVAL;
	}
	already = !taken->open;
	if (taken->open) {
		virtax_memory_sealed(taken->memory);
		taken->open = false;
	}
	mutex_unlock(&virtax_taking);
	virtax_memory_laid(taken->memory);
	return already ? 1 : 0;
}

static long virtax_memory_lend_out(void *memory, void __user *argument)
{
	struct virtax_passed passed;
	struct page *page = NULL;
	int answer;

	if (copy_from_user(&passed, argument, sizeof(passed)))
		return -EFAULT;
	answer = virtax_memory_lend(memory, passed.page, passed.how, passed.patient, &page);
	if (answer < 0)
		return answer;
	passed.answer = answer;
	passed.zero = !page || virtax_page_is_zero(page);
	/* No side writes the page until the other has it: it is copied with no lock held. */
	if (page && !passed.zero && passed.buffer)
		answer = virtax_page_to_user(passed.buffer, page);
	else
		answer = 0;
	if (page)
		put_page(page);
	if (answer)
		return answer;
	return copy_to_user(argument, &passed, sizeof(passed)) ? -EFAULT : 0;
}

static long virtax_memory_come_in(void *memory, void __user *argument)
{
	struct virtax_passed passed;
	struct page *page = NULL;
	int answer;

	if (copy_from_user(&passed, argument, sizeof(passed)))
		return -EFAULT;
	if (passed.buffer) {
		page = virtax_page_new();
		if (!page)
			return -ENOMEM;
		answer = virtax_page_from_user(page, passed.buffer);
		if (answer) {
			put_page(page);
			return answer;
		}
	}
	answer = virtax_memory_come(memory, passed.page, passed.how, page, passed.zero);
	/* A page laid is the layer's from then on; one refused is still ours. */
	if (page && answer)
		put_page(page);
	return answer;
}

static long virtax_memory_pass_untouched(void *memory, void __user *argument)
{
	struct virtax_untouched some;
	u64 *bits;
	long answer = 0;
	size_t size;
	u32 at;

	if (copy_from_user(&some, argument, sizeof(some)))
		return -EFAULT;
	if (!some.count || some.count > VIRTAX_UNTOUCHED || some.from + some.count < some.from)
		return -EINVAL;
	size = DIV_ROUND_UP(some.count, 64) * sizeof(u64);
	bits = memdup_user((void __user *)some.bits, size);
	if (IS_ERR(bits))
		return PTR_ERR(bits);
	for (at = 0; at < some.count; at++) {
		if (!(bits[at / 64] >> (at % 64) & 1))
			continue;
		answer = virtax_memory_untouched(memory, some.from + at, some.give);
		if (answer < 0)
			break;
		if (!answer)
			bits[at / 64] &= ~(1ULL << (at % 64));
		if (at % 512 == 511)
			cond_resched();
	}
	if (answer >= 0)
		answer = copy_to_user((void __user *)some.bits, bits, size) ? -EFAULT : 0;
	kfree(bits);
	return answer;
}

static long virtax_memory_leave_some(void *memory, void __user *argument)
{
	struct virtax_left left;
	u64 pages[64];
	u32 done, at, some;
	int answer;

	if (copy_from_user(&left, argument, sizeof(left)))
		return -EFAULT;
	for (done = 0; done < left.count; done += some) {
		some = min_t(u32, left.count - done, ARRAY_SIZE(pages));
		if (copy_from_user(pages, (u64 __user *)left.pages + done, some * sizeof(pages[0])))
			return -EFAULT;
		for (at = 0; at < some; at++) {
			answer = virtax_memory_leave(memory, pages[at], left.leave);
			if (answer)
				return answer;
		}
		cond_resched();
	}
	return 0;
}

/* The calls of a memory in two halves, on the file that took it. */
static long virtax_memory_halves(struct file *file, unsigned int command, void __user *argument)
{
	void *memory = virtax_taken_memory(file);
	struct virtax_wants wants;
	struct virtax_waits waits;
	struct virtax_next next;
	struct virtax_part part;
	long answer;

	if (!memory)
		return -EINVAL;
	switch (command) {
	case VIRTAX_MEMORY_PART:
		if (copy_from_user(&part, argument, sizeof(part)))
			return -EFAULT;
		answer = virtax_memory_part(memory, part.all_here, part.keeps);
		if (!answer)
			WRITE_ONCE(((struct virtax_taken *)file->private_data)->parted, current->files);
		return answer;
	case VIRTAX_MEMORY_LOSE:
		return virtax_memory_lose(memory);
	case VIRTAX_MEMORY_LOST:
		return min_t(u32, virtax_memory_losses(memory), INT_MAX);
	case VIRTAX_MEMORY_WANTS:
		if (copy_from_user(&wants, argument, sizeof(wants)))
			return -EFAULT;
		if (!virtax_memory_waits(memory))
			return -EINVAL;
		answer = virtax_apart_wants(virtax_memory_waits(memory), &wants);
		if (answer)
			return answer;
		return copy_to_user(argument, &wants, sizeof(wants)) ? -EFAULT : 0;
	case VIRTAX_MEMORY_WAITS:
		if (copy_from_user(&waits, argument, sizeof(waits)))
			return -EFAULT;
		if (!virtax_memory_waits(memory))
			return -EINVAL;
		answer = virtax_apart_waits(virtax_memory_waits(memory), &waits);
		if (answer)
			return answer;
		return copy_to_user(argument, &waits, sizeof(waits)) ? -EFAULT : 0;
	case VIRTAX_MEMORY_HURRY:
		if (!virtax_memory_waits(memory))
			return -EINVAL;
		virtax_apart_hurry(virtax_memory_waits(memory), !!argument);
		return 0;
	case VIRTAX_MEMORY_LEAVE:
		return virtax_memory_leave_some(memory, argument);
	case VIRTAX_MEMORY_LEND:
		return virtax_memory_lend_out(memory, argument);
	case VIRTAX_MEMORY_COME:
		return virtax_memory_come_in(memory, argument);
	case VIRTAX_MEMORY_JOIN:
		return virtax_memory_join(memory);
	case VIRTAX_MEMORY_UNTOUCHED:
		return virtax_memory_pass_untouched(memory, argument);
	case VIRTAX_MEMORY_NEXT:
		if (copy_from_user(&next, argument, sizeof(next)))
			return -EFAULT;
		next.found = virtax_memory_next(memory, next.from, next.there);
		return copy_to_user(argument, &next, sizeof(next)) ? -EFAULT : 0;
	}
	return -ENOTTY;
}

static long virtax_memory_unlocked_ioctl(struct file *file, unsigned int command, unsigned long argument)
{
	struct virtax_taken *taken;
	struct virtax_take take;
	void *inode;
	void *memory;
	int bound;

	if (command == VIRTAX_MEMORY_RELEASE)
		return virtax_memory_release_pages(file, argument);
	if (command == VIRTAX_MEMORY_SEAL)
		return virtax_memory_seal(file);
	if (command != VIRTAX_MEMORY_TAKE)
		return virtax_memory_halves(file, command, (void __user *)argument);
	if (copy_from_user(&take, (void __user *)argument, sizeof(take)))
		return -EFAULT;
	if (take.mode & ~VIRTAX_TAKE_OPEN)
		return -EINVAL;
	if (READ_ONCE(file->private_data))
		return -EBUSY;
	bound = virtax_binds(take.memory);
	if (bound)
		return bound;
	taken = kmalloc(sizeof(*taken), GFP_KERNEL);
	if (!taken)
		return -ENOMEM;
	taken->open = take.mode & VIRTAX_TAKE_OPEN;
	taken->parted = NULL;
	memory = virtax_memory_take(take.memory, &take.size, &inode, taken->open);
	taken->memory = memory;
	if (memory) {
		/*
		 * The file's mapping is the memory's before the file says it is
		 * taken: mmap reads private_data with acquire and then links the
		 * VMA to f_mapping, so a mapping made at once is always the
		 * memory's, which written, freeze, release and eviction reach.
		 */
		mutex_lock(&virtax_taking);
		if (file->private_data) {
			mutex_unlock(&virtax_taking);
			virtax_memory_give(memory, taken->open);
			kfree(taken);
			return -EBUSY;
		}
		file->f_mapping = ((struct inode *)inode)->i_mapping;
		smp_store_release(&file->private_data, taken);
		mutex_unlock(&virtax_taking);
		take.failure = 0;
	} else {
		kfree(taken);
		take.failure = VIRTAX_NO_SUCH_MEMORY;
	}
	return copy_to_user((void __user *)argument, &take, sizeof(take)) ? -EFAULT : 0;
}

static int virtax_memory_mmap(struct file *file, struct vm_area_struct *vma)
{
	if (!virtax_taken_memory(file) || !(vma->vm_flags & VM_SHARED))
		return -EINVAL;
	/*
	 * VM_MIXEDMAP lets a fault map a run's neighbours with vm_insert_page;
	 * it also has fork() copy every PTE of the mapping into the child,
	 * under the parent's mmap lock held for writing (12 ms a GiB mapped).
	 * A child (a vmm or a helper the worker starts) never uses its parent's
	 * mapping of a machine's memory: VM_DONTCOPY leaves it out of the child.
	 */
	vm_flags_set(vma, VM_DONTEXPAND | VM_MIXEDMAP | VM_DONTCOPY);
	vma->vm_ops = &virtax_memory_vm_operations;
	return 0;
}

static int virtax_memory_open(struct inode *inode, struct file *file)
{
	file->private_data = NULL;
	return 0;
}

/*
 * The program that has the memory in two halves, the vmm, ends without a word:
 * nobody brings a page any more. It is lost, so that nobody else that has it
 * (the storage server, KVM's own workers) waits for one for ever. One that
 * goes on and closes one of its descriptors of the file loses nothing.
 */
static int virtax_memory_flush(struct file *file, fl_owner_t id)
{
	struct virtax_taken *taken = smp_load_acquire(&file->private_data);

	if (current->flags & PF_EXITING && taken && READ_ONCE(taken->parted) && taken->parted == id)
		virtax_memory_lose(taken->memory);
	return 0;
}

static int virtax_memory_release(struct inode *inode, struct file *file)
{
	struct virtax_taken *taken = file->private_data;

	if (taken) {
		virtax_memory_give(taken->memory, taken->open);
		kfree(taken);
	}
	return 0;
}

static const struct file_operations virtax_memory_operations = {
	.owner = THIS_MODULE,
	.open = virtax_memory_open,
	.flush = virtax_memory_flush,
	.release = virtax_memory_release,
	.unlocked_ioctl = virtax_memory_unlocked_ioctl,
	.mmap = virtax_memory_mmap,
};

struct miscdevice virtax_memory_device = {
	.minor = MISC_DYNAMIC_MINOR,
	.name = "virtax-memory",
	.fops = &virtax_memory_operations,
	.mode = 0600,
};
