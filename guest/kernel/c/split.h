#ifndef VIRTAX_GUEST_SPLIT_H
#define VIRTAX_GUEST_SPLIT_H

struct kobject;
struct virtax_page;

int virtax_split_init(struct kobject *directory, struct virtax_page *page);
void virtax_split_exit(void);

/* What is lost with a worker (lost.c). */
void virtax_guest_know_lost(struct virtax_page *page);
void virtax_lost_init(struct virtax_page *page);
void virtax_lost_exit(void);
bool virtax_lost_asked(void);

#endif
