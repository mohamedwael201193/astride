#ifndef VIRTAX_GUEST_PEERS_H
#define VIRTAX_GUEST_PEERS_H

int virtax_peers_init(void);
void virtax_peers_exit(void);
/* From an interrupt: the machine goes on elsewhere. */
void virtax_peers_tell(void);

#endif
