#define pr_fmt(fmt) KBUILD_MODNAME ": " fmt

#include <linux/icmp.h>
#include <linux/ip.h>
#include <linux/kernel.h>
#include <linux/kthread.h>
#include <linux/ktime.h>
#include <linux/mm.h>
#include <linux/module.h>
#include <linux/sched.h>
#include <linux/skbuff.h>
#include <linux/tcp.h>
#include <linux/version.h>
#include <net/inet_hashtables.h>
#include <net/ip.h>
#include <net/net_namespace.h>
#include <net/route.h>
#include <net/tcp.h>

#include "peers.h"

/*
 * A machine whose server was lost goes on at another one a moment later, and its
 * TCP connections with it. Whoever talked with it has asked in vain meanwhile,
 * and waits twice as long after each time: one that had just asked for the third
 * time as the machine came back hears nothing for the better part of a second
 * more, though the machine is there.
 *
 * TCP knows of this. A host that is told by ICMP that the way to another is
 * lost takes that for the reason of the silence, and not that there is too
 * much on the way: it takes one doubling back, and asks again at once if it has
 * waited for long enough by then (RFC 6069; Linux does so since 2.6.32, always). It is
 * the router before the lost host that would say so. Here nobody was left
 * to, so the machine says it itself as soon as it runs: to each that it has a
 * connection with, for the next byte that it waits for, and once for each
 * doubling. It is late, and it is true. A host that did not ask in vain
 * makes nothing of it, and no connection ends by it.
 *
 * What the machine sent itself and nobody answered is sent again at once too, and not
 * after the time that it had for that left as it was held still.
 *
 * In a copy of a machine the connections are the other one's. Its words have the other
 * one's address then and do not get past its server; those who get them have heard
 * from the other one since, and take them for old.
 */

/* So many connections are told of at the most, and so many doublings: 200 ms become 1.6 s with three. */
#define MOST 4096
#define DOUBLINGS 3

static bool is_talking(const struct sock *sk)
{
	switch (sk->sk_state) {
	case TCP_ESTABLISHED:
	case TCP_FIN_WAIT1:
	case TCP_FIN_WAIT2:
	case TCP_CLOSE_WAIT:
	case TCP_CLOSING:
	case TCP_LAST_ACK:
		break;
	default:
		return false;
	}
	if (sk->sk_family == AF_INET6) {
#if IS_ENABLED(CONFIG_IPV6)
		if (!ipv6_addr_v4mapped(&sk->sk_v6_daddr))
			return false;
#else
		return false;
#endif
	} else if (sk->sk_family != AF_INET) {
		return false;
	}
	return !ipv4_is_loopback(inet_sk(sk)->inet_daddr);
}

/* All of its connections to others, held: how many. */
static unsigned int finds(struct sock **all)
{
	struct inet_hashinfo *hashed = init_net.ipv4.tcp_death_row.hashinfo;
	unsigned int slot, many = 0;

	for (slot = 0; slot <= hashed->ehash_mask && many < MOST; slot++) {
		struct inet_ehash_bucket *bucket = &hashed->ehash[slot];
		spinlock_t *lock = inet_ehash_lockp(hashed, slot);
		struct hlist_nulls_node *node;
		struct sock *sk;

		if (hlist_nulls_empty(&bucket->chain))
			continue;
		spin_lock_bh(lock);
		sk_nulls_for_each(sk, node, &bucket->chain) {
			if (many == MOST)
				break;
			if (!is_talking(sk) || !refcount_inc_not_zero(&sk->sk_refcnt))
				continue;
			all[many++] = sk;
		}
		spin_unlock_bh(lock);
		cond_resched();
	}
	return many;
}

static void says_lost(struct sock *sk)
{
	const struct inet_sock *inet = inet_sk(sk);
	struct net *net = sock_net(sk);
	struct flowi4 flow = {
		.daddr = inet->inet_daddr,
		.saddr = inet->inet_saddr,
		.flowi4_proto = IPPROTO_ICMP,
		.flowi4_oif = READ_ONCE(sk->sk_bound_dev_if),
	};
	struct rtable *way = ip_route_output_key(net, &flow);
	struct iphdr *ip, *lost;
	struct icmphdr *icmp;
	struct sk_buff *skb;
	__be32 *asked;
	const unsigned int length = sizeof(*icmp) + sizeof(*lost) + 8;

	if (IS_ERR(way))
		return;
	skb = alloc_skb(LL_MAX_HEADER + sizeof(*ip) + length, GFP_KERNEL);
	if (!skb) {
		ip_rt_put(way);
		return;
	}
	skb_reserve(skb, LL_MAX_HEADER);
	skb_reset_network_header(skb);
	ip = skb_put_zero(skb, sizeof(*ip));
	ip->version = 4;
	ip->ihl = sizeof(*ip) / 4;
	ip->ttl = 64;
	ip->protocol = IPPROTO_ICMP;
	ip->saddr = flow.saddr;
	ip->daddr = flow.daddr;

	skb_set_transport_header(skb, sizeof(*ip));
	icmp = skb_put_zero(skb, sizeof(*icmp));
	icmp->type = ICMP_DEST_UNREACH;
	icmp->code = ICMP_HOST_UNREACH;
	/* The head of what was asked in vain: from there to here, and its first byte's number. */
	lost = skb_put_zero(skb, sizeof(*lost));
	lost->version = 4;
	lost->ihl = sizeof(*lost) / 4;
	lost->tot_len = htons(sizeof(*lost) + sizeof(struct tcphdr));
	lost->ttl = 64;
	lost->protocol = IPPROTO_TCP;
	lost->saddr = flow.daddr;
	lost->daddr = flow.saddr;
	lost->check = ip_fast_csum(lost, lost->ihl);
	asked = skb_put(skb, 8);
	asked[0] = htonl((u32)ntohs(inet->inet_dport) << 16 | ntohs(inet->inet_sport));
	asked[1] = htonl(READ_ONCE(tcp_sk(sk)->rcv_nxt));
	icmp->checksum = csum_fold(csum_partial(icmp, length, 0));

	skb->protocol = htons(ETH_P_IP);
	skb->ip_summed = CHECKSUM_NONE;
	skb_dst_set(skb, &way->dst);
	ip_local_out(net, NULL, skb);
}

static void sends_again(struct sock *sk)
{
	bh_lock_sock(sk);
	if (!sock_owned_by_user(sk) && tcp_sk(sk)->packets_out &&
	    tcp_rtx_queue_head(sk))
		inet_csk_reset_xmit_timer(sk, ICSK_TIME_RETRANS, 1, TCP_RTO_MAX);
	bh_unlock_sock(sk);
}

static atomic64_t told = ATOMIC64_INIT(0);

static void hear(ktime_t told_at)
{
	struct sock **all = kvmalloc_array(MOST, sizeof(*all), GFP_KERNEL);
	unsigned int many, one, time;
	ktime_t began = ktime_get(), found;

	if (!all)
		return;
	many = finds(all);
	found = ktime_get();
	local_bh_disable();
	for (one = 0; one < many; one++)
		sends_again(all[one]);
	local_bh_enable();
	for (time = 0; time < DOUBLINGS; time++)
		for (one = 0; one < many; one++)
			says_lost(all[one]);
	for (one = 0; one < many; one++)
		sock_gen_put(all[one]);
	kvfree(all);
	if (many)
		pr_info("%u that it has connections with hear that it is back: begun %lld us after the notice, found in %lld us, told in %lld us\n",
			many, ktime_us_delta(began, told_at), ktime_us_delta(found, began),
			ktime_us_delta(ktime_get(), found));
}

/*
 * Whatever the machine ran when it was saved runs on now, and wants its processors: a
 * work in the kernel's common queue waited a quarter of a second behind that, one in a queue of
 * its own a tenth, and the clients with it. So a thread that goes before all of these waits for it.
 */
static struct task_struct *teller;

static int tells(void *unused)
{
	while (!kthread_should_stop()) {
		s64 at;

		set_current_state(TASK_INTERRUPTIBLE);
		at = atomic64_xchg(&told, 0);
		if (!at) {
			schedule();
			continue;
		}
		__set_current_state(TASK_RUNNING);
		hear(at);
	}
	__set_current_state(TASK_RUNNING);
	return 0;
}

void virtax_peers_tell(void)
{
	struct task_struct *thread = READ_ONCE(teller);

	if (!thread)
		return;
	atomic64_set(&told, ktime_get());
	wake_up_process(thread);
}

int virtax_peers_init(void)
{
	struct task_struct *thread = kthread_create(tells, NULL, "virtax-peers");

	if (IS_ERR(thread))
		return PTR_ERR(thread);
	sched_set_fifo_low(thread);
	WRITE_ONCE(teller, thread);
	wake_up_process(thread);
	return 0;
}

void virtax_peers_exit(void)
{
	struct task_struct *thread = teller;

	WRITE_ONCE(teller, NULL);
	if (thread)
		kthread_stop(thread);
}
