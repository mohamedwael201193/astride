const magic = "virtaxcb".*;
const version: u32 = 1;
const random_length = 64;

const Page = extern struct {
    magic: [8]u8,
    version: u32,
    why: u32,
    sequence: u64,
    time: u64,
    random: [random_length]u8,
    knows: u32,
    reserved: u32,
    resumes: u64,
    resumed: u64,
};

const knows_resumes: u32 = 1;
// The module takes slots' notices and lets their devices go (arm64's
// "virtax,slots"): the vmm plugs into or unplugs from a running machine only
// while this is set (its comeback.rs, KNOWS_SLOTS).
const knows_slots: u32 = 2;
// The module takes a carry's new randomness on the processor it is told on,
// before that processor runs anything else of the machine, and then says so:
// the vmm holds the machine's other processors until it has (its
// comeback.rs, KNOWS_RESEEDS).
const knows_reseeds: u32 = 4;

const Taken = extern struct {
    sequence: u64,
    time: u64,
    why: u32,
    random: [random_length]u8,
    resumes: u64,
    resumed: u64,
};

const Why = enum(u32) {
    booted = 0,
    carried = 1,
    _,
};

export fn virtax_guest_ready(page: *const volatile Page) callconv(.c) c_int {
    for (magic, 0..) |byte, at| {
        if (page.magic[at] != byte) return 0;
    }
    return @intFromBool(page.version == version);
}

export fn virtax_guest_sequence(page: *const volatile Page) callconv(.c) u64 {
    return page.sequence;
}

export fn virtax_guest_resumes(page: *const volatile Page) callconv(.c) u64 {
    return page.resumes;
}

export fn virtax_guest_know_resumes(page: *volatile Page) callconv(.c) void {
    page.knows |= knows_resumes;
}

export fn virtax_guest_know_reseeds(page: *volatile Page) callconv(.c) void {
    page.knows |= knows_reseeds;
}

export fn virtax_guest_forget_reseeds(page: *volatile Page) callconv(.c) void {
    page.knows &= ~knows_reseeds;
}

// The new randomness of a carry, read and left in the page: the restore that
// follows takes it as before.
export fn virtax_guest_random(page: *const volatile Page, random: *[random_length]u8) callconv(.c) void {
    for (random, 0..) |*byte, at| byte.* = page.random[at];
}

export fn virtax_guest_take(page: *volatile Page, taken: *Taken) callconv(.c) void {
    taken.sequence = page.sequence;
    taken.time = page.time;
    taken.why = page.why;
    taken.resumes = page.resumes;
    taken.resumed = page.resumed;
    for (&taken.random, 0..) |*byte, at| {
        byte.* = page.random[at];
        page.random[at] = 0;
    }
}

export fn virtax_guest_why(why: u32) callconv(.c) [*:0]const u8 {
    return switch (@as(Why, @fromBackingInt(@intCast(why)))) {
        .booted => "booted",
        .carried => "carried",
        _ => "unknown",
    };
}

export fn virtax_guest_forget(taken: *volatile Taken) callconv(.c) void {
    for (&taken.random) |*byte| byte.* = 0;
}

// How long a scan is put off, and from how near on, in seconds: a program's
// next one is written once in some seconds, not at each tick, and comes again
// this soon after the last processor was given back.
const puts_off_for = 10;
const puts_off_from = 5;

// Whether a program's scan that is due at `next` is to be put off at `now`,
// and then until when: both in the kernel's ticks, `second` to a second. A
// program that has just begun has 0 there, for none yet.
export fn virtax_guest_puts_off(now: u64, next: *u64, second: u64) callconv(.c) bool {
    const left: i64 = @bitCast(next.* -% now);
    if (left >= @as(i64, @intCast(puts_off_from * second))) return false;
    next.* = now +% puts_off_for * second;
    return true;
}

// How often a tick found each processor in a program, and how often in the
// kernel, while the machine is on two workers: in the second half of the page,
// two words for each processor. The vmm reads them (its halves/usage.rs).
const ticks_at = 2048;
const ticks_most = 256;
// And how often each went from one thread to another: a word for each before
// them.
const switches_at = 1024;

export fn virtax_guest_ticked(page: *volatile Page, cpu: u32, user: bool) callconv(.c) void {
    if (cpu >= ticks_most) return;
    const ticks: *volatile [ticks_most][2]u32 = @ptrFromInt(@intFromPtr(page) + ticks_at);
    ticks[cpu][@intFromBool(!user)] +%= 1;
}

export fn virtax_guest_switched(page: *volatile Page, cpu: u32) callconv(.c) void {
    if (cpu >= ticks_most) return;
    const switches: *volatile [ticks_most]u32 = @ptrFromInt(@intFromPtr(page) + switches_at);
    switches[cpu] +%= 1;
}

// Where the vmm finds when each processor's next timer is due: the frame of
// the first of the module's pages, one for each processor, whose first word
// says it. 0 for none.
const timers_at = 512;

export fn virtax_guest_timers_at(page: *volatile Page, frame: u64) callconv(.c) void {
    const at: *volatile u64 = @ptrFromInt(@intFromPtr(page) + timers_at);
    at.* = frame;
}

// Whether the module sees to where the machine's threads run while some of its
// processors are lent: then the vmm says what it needs for that, and has none
// of these look for something to do by itself.
const places_at = 536;

export fn virtax_guest_places(page: *volatile Page, does: bool) callconv(.c) void {
    const at: *volatile u32 = @ptrFromInt(@intFromPtr(page) + places_at);
    at.* = @intFromBool(does);
}

// The lent processors that have nothing to do, as the vmm says anew some times a
// second: a bit for each.
const free_at = 584;

// One of them that is among those that a thread `may` run on, `words` of 64 bits,
// and that is not free any more: -1 for none.
export fn virtax_guest_takes_free(page: *Page, may: [*]const u64, words: u32) callconv(.c) i32 {
    const free: *[ticks_most / 64]u64 = @ptrFromInt(@intFromPtr(page) + free_at);
    for (free[0..@min(words, free.len)], may[0..@min(words, free.len)], 0..) |*word, allowed, at| {
        var bits = @atomicLoad(u64, word, .monotonic) & allowed;
        while (bits != 0) : (bits &= bits - 1) {
            const bit = bits & (~bits + 1);
            if (@atomicRmw(u64, word, .And, ~bit, .acquire) & bit != 0)
                return @intCast(at * 64 + @ctz(bit));
        }
    }
    return -1;
}

// The lent processors on which a program may begin: a bit for each. None while the
// machine does better without them.
const begins_at = 616;

export fn virtax_guest_may_begin(page: *const Page, cpu: u32) callconv(.c) bool {
    if (cpu >= ticks_most) return false;
    const may: *const [ticks_most / 64]u64 = @ptrFromInt(@intFromPtr(page) + begins_at);
    return @atomicLoad(u64, &may[cpu / 64], .monotonic) >> @intCast(cpu % 64) & 1 == 1;
}

// Whether a program that had `user` time so far, and has so many `pages`, is worth
// having them all go to another worker and back, which costs the machine `each` for one:
// it is once it goes on for as long as that. By what others of the same file did, up to
// `lasts`, it is known before; else it is taken to go on for as long as it did by now.
export fn virtax_guest_is_worth(user: u64, lasts: u64, pages: u64, each: u64) callconv(.c) bool {
    return @max(user, (lasts -| user) / 2) >= pages *| each;
}

test "a program goes early if others of its kind went on for long" {
    const std = @import("std");
    const ms = 1_000_000;
    // A hundred megabytes: two and a half seconds, by itself.
    try std.testing.expect(!virtax_guest_is_worth(500 * ms, 0, 25_000, ms / 10));
    try std.testing.expect(virtax_guest_is_worth(2500 * ms, 0, 25_000, ms / 10));
    try std.testing.expect(virtax_guest_is_worth(500 * ms, 8000 * ms, 25_000, ms / 10));
    // Near its end it is not worth it any more, unless it goes on past what they did.
    try std.testing.expect(!virtax_guest_is_worth(2400 * ms, 3000 * ms, 25_000, ms / 10));
    try std.testing.expect(virtax_guest_is_worth(9000 * ms, 8000 * ms, 25_000, ms / 10));
    var bytes: [4096]u8 align(8) = @splat(0);
    bytes[begins_at + 8] = 0b10;
    try std.testing.expect(virtax_guest_may_begin(@ptrCast(&bytes), 65));
    try std.testing.expect(!virtax_guest_may_begin(@ptrCast(&bytes), 64));
    try std.testing.expect(!virtax_guest_may_begin(@ptrCast(&bytes), 256));
}

// The vmm has the threads that run on some lent processors come home: a bit for
// each of these, and a count that goes up each time (its halves/usage.rs).
const home_at = 544;

const Home = extern struct {
    asked: u64,
    whose: [ticks_most / 64]u64,
};

fn home_of(page: *Page) *Home {
    return @ptrFromInt(@intFromPtr(page) + home_at);
}

// Whether it asked since `seen`, which is up to date from then on. Every tick at
// home asks this: it writes nothing unless it is so, as `seen` may lie with what
// lent processors read.
export fn virtax_guest_asks_home(page: *Page, seen: *u64) callconv(.c) bool {
    const asked = @atomicLoad(u64, &home_of(page).asked, .acquire);
    if (@atomicLoad(u64, seen, .monotonic) == asked) return false;
    return @atomicRmw(u64, seen, .Xchg, asked, .monotonic) != asked;
}

// Whether it asked so of this processor: once for each time.
export fn virtax_guest_comes_home(page: *Page, cpu: u32) callconv(.c) bool {
    if (cpu >= ticks_most) return false;
    const bit = @as(u64, 1) << @intCast(cpu % 64);
    return @atomicRmw(u64, &home_of(page).whose[cpu / 64], .And, ~bit, .acquire) & bit != 0;
}

// For how many ticks a thread that came home is to stay there, which had to stay
// for `had` ticks, 0 for never, and could go again since `since` ticks: for
// longer each time that it soon comes home again.
export fn virtax_guest_stays_for(had: u64, since: u64, second: u64) callconv(.c) u64 {
    if (had == 0 or since > 4 * had) return 5 * second;
    return @min(2 * had, 80 * second);
}

// Whether a thread computes: it did for a tenth of a second at the least, and
// hardly kept the kernel busy meanwhile or slept. Going to another worker costs
// it about as long as that, and what costs as much as it has lived for by now is
// worth it for one that lives on. `user` and `kernel`: how long it was in its
// program and in the kernel, as the ticks found it; `ran`: how long it had a
// processor in all; `slept`: how often it gave one up by itself. In nanoseconds.
export fn virtax_guest_computes(user: u64, in_kernel: u64, ran: u64, slept: u64) callconv(.c) bool {
    const ms = 1_000_000;
    return user >= 100 * ms and user / 4 >= in_kernel and virtax_guest_seldom_sleeps(ran, slept);
}

// Whether a thread that `ran` for so long, and gave its processor away so many times, keeps
// it busy: each time for two milliseconds or more.
export fn virtax_guest_seldom_sleeps(ran: u64, slept: u64) callconv(.c) bool {
    const ms = 1_000_000;
    return ran >= 100 * ms and ran / (2 * ms) >= slept;
}

// Whether a thread waits for no other: each time that it gives its processor away it had
// it for fifty milliseconds or more. Eight threads that share two processors were asked:
// those of openssl, primesieve and stockfish have it for 370 and more, and are done sooner
// on more servers; those of john and x265, that wait for one another, for 7 at the most.
// Nobody said of its program that it is to spread, so the first kind goes and the other
// stays where its threads find each other soonest.
export fn virtax_guest_waits_for_none(ran: u64, slept: u64) callconv(.c) bool {
    const ms = 1_000_000;
    return ran >= 100 * ms and ran / (50 * ms) >= slept;
}

test "one that waits for others is told from one that does not" {
    const std = @import("std");
    const ms = 1_000_000;
    try std.testing.expect(virtax_guest_waits_for_none(4000 * ms, 11));
    try std.testing.expect(virtax_guest_waits_for_none(100 * ms, 2));
    try std.testing.expect(!virtax_guest_waits_for_none(100 * ms, 3));
    try std.testing.expect(!virtax_guest_waits_for_none(1000 * ms, 1000 / 7));
    try std.testing.expect(!virtax_guest_waits_for_none(99 * ms, 0));
}

test "one that keeps its processor busy is told from one that waits all the time" {
    const std = @import("std");
    const ms = 1_000_000;
    try std.testing.expect(virtax_guest_seldom_sleeps(100 * ms, 50));
    try std.testing.expect(!virtax_guest_seldom_sleeps(100 * ms, 51));
    try std.testing.expect(!virtax_guest_seldom_sleeps(99 * ms, 0));
}

// Whether a thread does little but have the kernel work for it: on another worker
// that has every processor wait for what they share. By a few ticks there.
export fn virtax_guest_asks_kernel(user: u64, in_kernel: u64) callconv(.c) bool {
    return in_kernel >= 30_000_000 and in_kernel > user / 2;
}

// What a lent processor does with the thread that its tick found: `asks` the kernel all
// along, `takes` memory all along or not, is `ordered` home by the vmm, is in its
// `program`, and whether a processor at home is `idle`. 0: it stays; 1: it goes to the
// idle one; 2: to its own at home, whoever is there; 3: as 2, and the order is done.
export fn virtax_guest_goes_home(asks: bool, takes: bool, ordered: bool, program: bool, idle: bool) callconv(.c) c_int {
    if (asks and idle) return 1;
    if (program and ordered) return 3;
    if (program and takes) return 2;
    return 0;
}

test "an order to come home is not put off by a thread that asks the kernel" {
    const std = @import("std");
    // It asks, and nobody at home is idle: the vmm's order counts all the same.
    try std.testing.expectEqual(3, virtax_guest_goes_home(true, false, true, true, false));
    try std.testing.expectEqual(1, virtax_guest_goes_home(true, false, true, true, true));
    try std.testing.expectEqual(0, virtax_guest_goes_home(true, false, true, false, false));
    try std.testing.expectEqual(0, virtax_guest_goes_home(true, false, false, true, false));
    try std.testing.expectEqual(2, virtax_guest_goes_home(false, true, false, true, false));
}

test "one that has the kernel work for it all along is told from one that computes" {
    const std = @import("std");
    const ms = 1_000_000;
    try std.testing.expect(virtax_guest_asks_kernel(0, 30 * ms));
    try std.testing.expect(!virtax_guest_asks_kernel(0, 20 * ms));
    try std.testing.expect(!virtax_guest_asks_kernel(1000 * ms, 400 * ms));
}

// The timers of one processor that the kernel keeps in its wheel, by when they
// are due: the next ones of those started since the processor was lent. One
// that was taken back is still here, and costs a tick for nothing.
const Wheel = extern struct {
    due: [16]u64,
    many: u32,
    // The latest of those there was no room for: 0 for none.
    left: u64,
};

export fn virtax_guest_wheel_adds(wheel: *Wheel, expiry: u64) callconv(.c) void {
    const at = if (expiry == 0) 1 else expiry;
    const due = wheel.due[0..wheel.many];
    var latest: usize = 0;
    for (due, 0..) |other, place| {
        if (other == at) return;
        if (before(due[latest], other)) latest = place;
    }
    if (wheel.many < wheel.due.len) {
        wheel.due[wheel.many] = at;
        wheel.many += 1;
        return;
    }
    // The later one has no room.
    const later = if (before(at, due[latest])) due[latest] else at;
    if (later != at) due[latest] = at;
    if (wheel.left == 0 or before(wheel.left, later)) wheel.left = later;
}

// Whether there was no room for one that is due after `now`: when, it is not known.
export fn virtax_guest_wheel_left(wheel: *Wheel, now: u64) callconv(.c) bool {
    if (wheel.left != 0 and !before(now, wheel.left)) wheel.left = 0;
    return wheel.left != 0;
}

// The next one that is due after `now`: 0 for none. Those due by now go.
export fn virtax_guest_wheel_next(wheel: *Wheel, now: u64) callconv(.c) u64 {
    var next: u64 = 0;
    var kept: u32 = 0;
    for (wheel.due[0..wheel.many]) |at| {
        if (!before(now, at)) continue;
        wheel.due[kept] = at;
        kept += 1;
        if (next == 0 or before(at, next)) next = at;
    }
    wheel.many = kept;
    return next;
}

// The kernel's ticks go round.
fn before(one: u64, other: u64) bool {
    return @as(i64, @bitCast(one -% other)) < 0;
}

// The processors the machine is to run, one bit each (the device tree's cpu n
// is bit n), as the vmm keeps them right after the page (its arm64 psci.rs,
// PROCESSORS_AT): read on arm64 alone, where no ACPI tells the guest of them.
fn virtax_guest_processors(page: *const volatile Page, set: *[4]u64) callconv(.c) void {
    const after: *const volatile [4]u64 = @ptrFromInt(@intFromPtr(page) + @sizeOf(Page));
    for (set, 0..) |*word, at| word.* = after[at];
}

// Whether a set names no processor: a vmm that keeps none, whose bits are all
// zero, says nothing of them, and every processor stays as it is.
fn virtax_guest_none_given(set: *const [4]u64) callconv(.c) bool {
    for (set) |word| {
        if (word != 0) return false;
    }
    return true;
}

// Whether processor `cpu` is to run: processor 0 always, whatever the set
// says; any other when its bit is set.
fn virtax_guest_given(set: *const [4]u64, cpu: u32) callconv(.c) bool {
    if (cpu == 0) return true;
    if (cpu >= 256) return false;
    return set[cpu / 64] >> @intCast(cpu % 64) & 1 == 1;
}

// The hardware id the vmm's processor `cpu` has, and the device tree names it
// by: the affinity KVM gives a processor it makes (reset_mpidr), 16 to a
// cluster.
fn virtax_guest_affinity(cpu: u32) callconv(.c) u64 {
    return (@as(u64, cpu >> 4) << 8) | (cpu & 0x0f);
}

// Said on arm64 alone, where slots' notices come to the module.
fn virtax_guest_know_slots(page: *volatile Page) callconv(.c) void {
    page.knows |= knows_slots;
}

fn virtax_guest_forget_slots(page: *volatile Page) callconv(.c) void {
    page.knows &= ~knows_slots;
}

comptime {
    if (@sizeOf(Page) != 120) @compileError("the page is 120 bytes, and the vmm keeps the processors right after it");
    if (@import("builtin").cpu.arch == .aarch64) {
        @export(&virtax_guest_processors, .{ .name = "virtax_guest_processors" });
        @export(&virtax_guest_none_given, .{ .name = "virtax_guest_none_given" });
        @export(&virtax_guest_given, .{ .name = "virtax_guest_given" });
        @export(&virtax_guest_affinity, .{ .name = "virtax_guest_affinity" });
        @export(&virtax_guest_know_slots, .{ .name = "virtax_guest_know_slots" });
        @export(&virtax_guest_forget_slots, .{ .name = "virtax_guest_forget_slots" });
    }
}

test "a page of this version is taken, and its random bytes are not left in it" {
    const std = @import("std");
    var page = std.mem.zeroes(Page);
    @memcpy(&page.magic, &magic);
    page.version = version;
    page.resumes = 3;
    page.resumed = 900;
    page.random = @splat(7);
    try std.testing.expectEqual(@as(c_int, 1), virtax_guest_ready(&page));
    var taken: Taken = undefined;
    virtax_guest_take(&page, &taken);
    try std.testing.expectEqual(@as(u64, 3), taken.resumes);
    try std.testing.expectEqual(@as(u64, 900), taken.resumed);
    for (taken.random, page.random) |had, left| {
        try std.testing.expectEqual(@as(u8, 7), had);
        try std.testing.expectEqual(@as(u8, 0), left);
    }
    page.version = version + 1;
    try std.testing.expectEqual(@as(c_int, 0), virtax_guest_ready(&page));
}

test "slots are known and forgotten beside resumes, which stay known" {
    const std = @import("std");
    var page = std.mem.zeroes(Page);
    page.knows = knows_resumes;
    virtax_guest_know_slots(&page);
    try std.testing.expectEqual(knows_resumes | knows_slots, page.knows);
    try std.testing.expectEqual(@as(u32, 2), knows_slots);
    virtax_guest_forget_slots(&page);
    try std.testing.expectEqual(knows_resumes, page.knows);
}

test "a processor's timers are known in order, the next sixteen of them" {
    const std = @import("std");
    var wheel = std.mem.zeroes(Wheel);
    const begin: u64 = std.math.maxInt(u64) - 19;
    for (0..40) |more| virtax_guest_wheel_adds(&wheel, begin +% (40 - more) * 3);
    virtax_guest_wheel_adds(&wheel, begin +% 3);
    try std.testing.expectEqual(@as(u32, 16), wheel.many);
    var now = begin;
    for (1..17) |at| {
        const next = virtax_guest_wheel_next(&wheel, now);
        try std.testing.expectEqual(begin +% at * 3, next);
        now = next;
    }
    try std.testing.expectEqual(@as(u64, 0), virtax_guest_wheel_next(&wheel, now));
    // The last of the forty is due a hundred and twenty after the first was added.
    try std.testing.expect(virtax_guest_wheel_left(&wheel, now));
    try std.testing.expect(virtax_guest_wheel_left(&wheel, begin +% 119));
    try std.testing.expect(!virtax_guest_wheel_left(&wheel, begin +% 120));
    try std.testing.expect(!virtax_guest_wheel_left(&wheel, now));
}

test "one that is later than all sixteen is known to be there" {
    const std = @import("std");
    var wheel = std.mem.zeroes(Wheel);
    for (1..17) |at| virtax_guest_wheel_adds(&wheel, at * 10);
    try std.testing.expect(!virtax_guest_wheel_left(&wheel, 0));
    virtax_guest_wheel_adds(&wheel, 5000);
    try std.testing.expect(virtax_guest_wheel_left(&wheel, 4999));
    try std.testing.expect(!virtax_guest_wheel_left(&wheel, 5000));
}

test "ticks are counted past the page's fields and within the page" {
    const std = @import("std");
    var bytes: [4096]u8 align(8) = @splat(0);
    virtax_guest_ticked(@ptrCast(&bytes), 0, true);
    virtax_guest_ticked(@ptrCast(&bytes), 255, false);
    virtax_guest_ticked(@ptrCast(&bytes), 255, false);
    virtax_guest_ticked(@ptrCast(&bytes), 256, false);
    virtax_guest_switched(@ptrCast(&bytes), 0);
    virtax_guest_switched(@ptrCast(&bytes), 255);
    virtax_guest_switched(@ptrCast(&bytes), 256);
    virtax_guest_timers_at(@ptrCast(&bytes), 7);
    try std.testing.expectEqual(@as(u32, 1), std.mem.readInt(u32, bytes[2048..2052], .little));
    try std.testing.expectEqual(@as(u32, 2), std.mem.readInt(u32, bytes[4092..4096], .little));
    try std.testing.expectEqual(@as(u32, 1), std.mem.readInt(u32, bytes[1024..1028], .little));
    try std.testing.expectEqual(@as(u32, 1), std.mem.readInt(u32, bytes[2044..2048], .little));
    try std.testing.expectEqual(@as(u64, 7), std.mem.readInt(u64, bytes[512..520], .little));
    virtax_guest_places(@ptrCast(&bytes), true);
    try std.testing.expectEqual(@as(u32, 1), std.mem.readInt(u32, bytes[536..540], .little));
    const free: *[4]u64 = @ptrCast(@alignCast(bytes[584..616]));
    free[0] = 0b1100;
    free[3] = 1 << 63;
    const all: [4]u64 = @splat(std.math.maxInt(u64));
    const some = [_]u64{ 0b1010, 0 };
    try std.testing.expectEqual(3, virtax_guest_takes_free(@ptrCast(&bytes), &some, 2));
    try std.testing.expectEqual(-1, virtax_guest_takes_free(@ptrCast(&bytes), &some, 2));
    try std.testing.expectEqual(2, virtax_guest_takes_free(@ptrCast(&bytes), &all, 1));
    try std.testing.expectEqual(-1, virtax_guest_takes_free(@ptrCast(&bytes), &all, 1));
    try std.testing.expectEqual(255, virtax_guest_takes_free(@ptrCast(&bytes), &all, 4));
    try std.testing.expectEqual(-1, virtax_guest_takes_free(@ptrCast(&bytes), &all, 4));
    const home: *[5]u64 = @ptrCast(@alignCast(bytes[544..584]));
    var seen: u64 = 0;
    try std.testing.expect(!virtax_guest_asks_home(@ptrCast(&bytes), &seen));
    home[0] = 1;
    home[2] = 1 << 6;
    try std.testing.expect(virtax_guest_asks_home(@ptrCast(&bytes), &seen));
    try std.testing.expect(!virtax_guest_asks_home(@ptrCast(&bytes), &seen));
    try std.testing.expect(!virtax_guest_comes_home(@ptrCast(&bytes), 6));
    try std.testing.expect(virtax_guest_comes_home(@ptrCast(&bytes), 70));
    try std.testing.expect(!virtax_guest_comes_home(@ptrCast(&bytes), 70));
    try std.testing.expect(!virtax_guest_comes_home(@ptrCast(&bytes), 256));
    home[0] = 0;
    for (bytes[544..1024]) |byte| try std.testing.expectEqual(@as(u8, 0), byte);
    for (bytes[0..512]) |byte| try std.testing.expectEqual(@as(u8, 0), byte);
}

test "one that computes has done so for a while, and seldom sleeps or asks the kernel" {
    const std = @import("std");
    const ms = 1_000_000;
    try std.testing.expect(virtax_guest_computes(100 * ms, 5 * ms, 110 * ms, 3));
    try std.testing.expect(!virtax_guest_computes(99 * ms, 0, 99 * ms, 0));
    try std.testing.expect(!virtax_guest_computes(200 * ms, 60 * ms, 260 * ms, 0));
    try std.testing.expect(!virtax_guest_computes(200 * ms, 0, 200 * ms, 101));
    // One that is away ticks seldom: it is judged by how long it had a processor.
    try std.testing.expect(virtax_guest_computes(200 * ms, 0, 9_000 * ms, 900));
}

test "one that soon comes home again stays there for longer each time" {
    const std = @import("std");
    var stays: u64 = 0;
    for ([_]u64{ 5, 10, 20, 40, 80, 80 }) |seconds| {
        stays = virtax_guest_stays_for(stays, 700, 1000);
        try std.testing.expectEqual(seconds * 1000, stays);
    }
    try std.testing.expectEqual(@as(u64, 5000), virtax_guest_stays_for(10_000, 40_001, 1000));
}

test "a scan is put off once in some seconds, whatever the time is" {
    const std = @import("std");
    for ([_]u64{ 1000, 4_294_667_296, std.math.maxInt(u64) - 3000 }) |begin| {
        var next: u64 = 0;
        var written: u32 = 0;
        for (0..60_000) |tick| {
            const now = begin +% tick;
            if (virtax_guest_puts_off(now, &next, 1000)) written += 1;
            const left: i64 = @bitCast(next -% now);
            try std.testing.expect(left > 0 and left <= 10_000);
        }
        try std.testing.expect(written <= 13);
    }
}

test "processor 0 runs whatever the set says" {
    const std = @import("std");
    try std.testing.expect(virtax_guest_given(&.{ 0, 0, 0, 0 }, 0));
    try std.testing.expect(virtax_guest_given(&.{ 0b10, 0, 0, 0 }, 0));
}

test "a processor runs when its bit is set, in any of the four words" {
    const std = @import("std");
    const set = [4]u64{ 0b1011, 1 << 1, 0, 1 << 63 };
    try std.testing.expect(virtax_guest_given(&set, 1));
    try std.testing.expect(!virtax_guest_given(&set, 2));
    try std.testing.expect(virtax_guest_given(&set, 3));
    try std.testing.expect(!virtax_guest_given(&set, 4));
    try std.testing.expect(virtax_guest_given(&set, 65));
    try std.testing.expect(!virtax_guest_given(&set, 64));
    try std.testing.expect(virtax_guest_given(&set, 255));
    try std.testing.expect(!virtax_guest_given(&set, 256));
}

test "a set of no processor says nothing" {
    const std = @import("std");
    try std.testing.expect(virtax_guest_none_given(&.{ 0, 0, 0, 0 }));
    try std.testing.expect(!virtax_guest_none_given(&.{ 0, 0, 1, 0 }));
}

test "the processors are read right after the page" {
    const std = @import("std");
    var bytes: [160]u8 align(8) = @splat(0);
    std.mem.writeInt(u64, bytes[120..128], 0b101, .little);
    std.mem.writeInt(u64, bytes[144..152], 1 << 63, .little);
    var set: [4]u64 = undefined;
    virtax_guest_processors(@ptrCast(&bytes), &set);
    try std.testing.expectEqual([4]u64{ 0b101, 0, 0, 1 << 63 }, set);
    try std.testing.expectEqual(@as(usize, 120), @sizeOf(Page));
}

test "a processor's hardware id is the affinity KVM gives it" {
    const std = @import("std");
    try std.testing.expectEqual(@as(u64, 0x0), virtax_guest_affinity(0));
    try std.testing.expectEqual(@as(u64, 0xf), virtax_guest_affinity(15));
    try std.testing.expectEqual(@as(u64, 0x100), virtax_guest_affinity(16));
    try std.testing.expectEqual(@as(u64, 0x101), virtax_guest_affinity(17));
    try std.testing.expectEqual(@as(u64, 0xf0f), virtax_guest_affinity(255));
}
