#ifndef VIRTAX_GUEST_SPLIT_H
#define VIRTAX_GUEST_SPLIT_H

struct kobject;
struct task_struct;
struct virtax_page;

int virtax_split_init(struct kobject *directory, struct virtax_page *page);
void virtax_split_exit(void);

#endif
