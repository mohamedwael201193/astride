const kernel = @import("kernel.zig");
const Away = @import("Away.zig");
const Chain = @import("Chain.zig");
const Memory = @import("Memory.zig");
const Region = @import("Region.zig");

/// A memory held by two vmms at once, each on a worker of its own: which of
/// its pages may be read here, and which may be written here. Of any page,
/// either one side alone may write it, or both may read it and neither
/// writes. A page's bits change only under the bucket of its region's page,
/// as its mappings do, so no fault maps a page this side gave up.
const Apart = @This();

const E = kernel.E;

pages: u64,
/// The pages that may be read here.
here: [*]u64,
/// The pages that may be written here: each is `here` too.
sole: [*]u64,
/// The pages asked of the other side and not yet come.
asked: [*]u64,
/// The pages that came and that no fault has used yet.
fresh: [*]u64,
/// Of those, the ones a fault here waited for: the other side is asked to wait
/// for these a moment, or two sides that write one page could pass it to and
/// fro with neither ever writing it. A page that came unasked, given back or
/// fetched ahead, keeps nobody waiting.
awaited: [*]u64,
waits: *kernel.apart.Waits,
/// A page given up stays here as it was, where nothing can reach it: should
/// the other side be lost, it is this side's again as it lies there.
keeps: bool,

pub const State = enum(u32) { there = 0, shared = 1, sole = 2 };

/// Whether the memory is in two halves now, and not only was once.
pub fn isParted(memory: *Memory) bool {
    const apart = @atomicLoad(?*Apart, &memory.apart, .acquire) orelse return false;
    return !kernel.apart.ended(apart.waits);
}

fn has(words: [*]u64, index: u64) bool {
    return @atomicLoad(u64, &words[index / 64], .monotonic) >> @intCast(index % 64) & 1 != 0;
}

fn put(words: [*]u64, index: u64, set: bool) void {
    const bit = @as(u64, 1) << @intCast(index % 64);
    if (set) {
        _ = @atomicRmw(u64, &words[index / 64], .Or, bit, .monotonic);
    } else {
        _ = @atomicRmw(u64, &words[index / 64], .And, ~bit, .monotonic);
    }
}

fn create(pages: u64, all_here: bool, keeps: bool) ?*Apart {
    const words = (pages + 63) / 64;
    const apart = kernel.heap.make(Apart) orelse return null;
    const bits = kernel.heap.words(5 * words) orelse {
        kernel.heap.free(apart);
        return null;
    };
    const waits = kernel.apart.new() orelse {
        kernel.heap.free(bits);
        kernel.heap.free(apart);
        return null;
    };
    apart.* = .{
        .pages = pages,
        .here = bits,
        .sole = bits + words,
        .asked = bits + 2 * words,
        .fresh = bits + 3 * words,
        .awaited = bits + 4 * words,
        .waits = waits,
        .keeps = keeps,
    };
    if (all_here) @memset(bits[0 .. 2 * words], ~@as(u64, 0));
    return apart;
}

pub fn free(apart: *Apart) void {
    kernel.apart.free(apart.waits);
    kernel.heap.free(apart.here);
    kernel.heap.free(apart);
}

/// Whether a fault may have the page as it wants it. Under its bucket.
pub fn allows(apart: *Apart, page: u64, write: bool) bool {
    if (page >= apart.pages or kernel.apart.ended(apart.waits)) return true;
    if (!has(if (write) apart.sole else apart.here, page)) return false;
    if (has(apart.fresh, page)) put(apart.fresh, page, false);
    return true;
}

/// The other side is lost and a program touches a page that went with it: it
/// is given one, of whatever is here, so that the program goes on and can let
/// go of the memory. It is no page of the machine's: whoever reads the memory
/// to pass on what it holds asks afterwards whether it is lost. Under its
/// bucket.
pub fn isGiven(apart: *Apart, page: u64, fault: *kernel.VmFault) bool {
    if (!kernel.apart.lost(apart.waits) or !kernel.fault.byUser(fault)) return false;
    put(apart.here, page, true);
    put(apart.sole, page, true);
    return true;
}

/// Asks the other side for the page, once until it comes. Under its bucket.
pub fn ask(apart: *Apart, page: u64, write: bool) void {
    if (has(apart.asked, page)) return;
    put(apart.asked, page, true);
    // With no room to ask, the fault is taken again and asks again.
    if (!kernel.apart.want(apart.waits, page << 1 | @intFromBool(write))) put(apart.asked, page, false);
}

fn found(memory: *Memory, page: u64, index: *u64) ?*Region {
    return memory.locate(page, index);
}

/// Starts keeping the memory in two halves: every page is here, or none is.
/// The pages mapped now stay mapped: each may be read and written here until
/// the other side asks for it.
export fn virtax_memory_part(memory: *Memory, all_here: bool, keeps: bool) callconv(.c) c_int {
    kernel.lock.hold();
    defer kernel.lock.release();
    if (@atomicLoad(?*Apart, &memory.apart, .acquire)) |before| {
        // Joined before: its marks are used again, set while nothing reads them.
        if (!kernel.apart.ended(before.waits)) return -E.BUSY;
        const words = (before.pages + 63) / 64;
        const mark: u64 = if (all_here) ~@as(u64, 0) else 0;
        for (0..2 * words) |at| @atomicStore(u64, &before.here[at], mark, .monotonic);
        for (0..3 * words) |at| @atomicStore(u64, &before.asked[at], 0, .monotonic);
        before.keeps = keeps;
        kernel.apart.again(before.waits);
        return 0;
    }
    const apart = create(memory.pages, all_here, keeps) orelse return -E.NOMEM;
    @atomicStore(?*Apart, &memory.apart, apart, .release);
    return 0;
}

/// Whole again: from now on every page is this side's. The caller has every
/// page here (or gave the other side up). The marks are kept until the
/// memory goes, for a fault that still reads them.
export fn virtax_memory_join(memory: *Memory) callconv(.c) c_int {
    const apart = @atomicLoad(?*Apart, &memory.apart, .acquire) orelse return -E.INVAL;
    kernel.apart.end(apart.waits);
    return 0;
}

/// The other side is gone, and the pages it had alone with it. The machine
/// that ran in the memory cannot go on; `virtax_memory_join` makes the memory
/// one to start a machine in again.
export fn virtax_memory_lose(memory: *Memory) callconv(.c) c_int {
    const apart = @atomicLoad(?*Apart, &memory.apart, .acquire) orelse return -E.INVAL;
    if (kernel.apart.ended(apart.waits) or kernel.apart.lost(apart.waits)) return -E.INVAL;
    kernel.apart.lose(apart.waits);
    return 0;
}

/// How often a half of the memory was lost. Who reads the memory to pass on
/// what it holds knows the count from before, and asks again once it has
/// read: another count says that what it read may be none of the machine's.
export fn virtax_memory_losses(memory: *Memory) callconv(.c) u32 {
    const apart = @atomicLoad(?*Apart, &memory.apart, .acquire) orelse return 0;
    return kernel.apart.losses(apart.waits);
}

export fn virtax_memory_waits(memory: *Memory) callconv(.c) ?*kernel.apart.Waits {
    const apart = @atomicLoad(?*Apart, &memory.apart, .acquire) orelse return null;
    return apart.waits;
}

/// Lets the other side have the page: to read (`State.shared`), when both
/// keep it, or to write (`State.sole`), when this side gives it up. `page_out`
/// is the page to send, held for the caller, or null when it reads as
/// zeros. Answers 0; 1 when the page is not here; 2 when it came a moment ago for
/// a fault that has not used it yet.
export fn virtax_memory_lend(memory: *Memory, page: u64, how: u32, patient: bool, page_out: *?*kernel.Page) callconv(.c) c_int {
    page_out.* = null;
    const apart = @atomicLoad(?*Apart, &memory.apart, .acquire) orelse return -E.INVAL;
    if (page >= apart.pages) return -E.INVAL;
    var index: u64 = 0;
    const region = found(memory, page, &index) orelse return -E.INVAL;
    const bucket = Region.bucketOf(index);
    kernel.lock.holdBucket(region.table, bucket);
    defer kernel.lock.releaseBucket(region.table, bucket);
    if (how == @backingInt(State.there)) {
        // Only looked at: how it is held, asked for, fresh and waited for.
        const chain = @atomicLoad(*Chain, &region.chain, .acquire);
        if (chain.below(index, chain.depth) catch null) |which| {
            if (which != kernel.page.zero()) {
                kernel.page.get(which);
                page_out.* = which;
            }
        }
        return 32 | @as(c_int, @intFromBool(has(apart.awaited, page))) << 4 | @as(c_int, @intFromBool(has(apart.here, page))) | @as(c_int, @intFromBool(has(apart.sole, page))) << 1 |
            @as(c_int, @intFromBool(has(apart.asked, page))) << 2 | @as(c_int, @intFromBool(has(apart.fresh, page))) << 3;
    }
    if (!has(apart.here, page)) return 1;
    if (patient and has(apart.fresh, page) and has(apart.awaited, page)) return 2;
    const chain = @atomicLoad(*Chain, &region.chain, .acquire);
    const held = chain.below(index, chain.depth) catch return -E.IO;
    if (held) |which| {
        if (which != kernel.page.zero()) {
            kernel.page.get(which);
            page_out.* = which;
        }
    }
    put(apart.sole, page, false);
    put(apart.fresh, page, false);
    // Should it come back, it is told as written like any other.
    put(region.left, index, false);
    if (how == @backingInt(State.sole)) {
        put(apart.here, page, false);
        region.zap(index, 1);
        if (!apart.keeps) {
            if (kernel.store.take(chain.top().store, index)) |own| kernel.page.put(own);
        }
    } else {
        region.zap(index, 1);
    }
    return 0;
}

/// The page the other side sent, or null when it sent none: it reads as
/// zeros (`zero`), or stays as it is here (it was shared, and may be written
/// from now on). Wakes the faults that wait for it. The layer keeps the
/// reference of the page given; when this fails, the caller still has it.
///
/// `State.there`: the page stays the other side's, and this is what it holds
/// there by now. It is laid under what this side may not reach.
export fn virtax_memory_come(memory: *Memory, page: u64, how: u32, came: ?*kernel.Page, zero: bool) callconv(.c) c_int {
    const apart = @atomicLoad(?*Apart, &memory.apart, .acquire) orelse return -E.INVAL;
    if (page >= apart.pages) return -E.INVAL;
    var index: u64 = 0;
    const region = found(memory, page, &index) orelse return -E.INVAL;
    const bucket = Region.bucketOf(index);
    kernel.lock.holdBucket(region.table, bucket);
    const is_kept = how == @backingInt(State.there);
    if (is_kept and (has(apart.here, page) or !apart.keeps)) {
        kernel.lock.releaseBucket(region.table, bucket);
        return -E.INVAL;
    }
    var failed: c_int = 0;
    const laid: ?*kernel.Page = came orelse if (zero) kernel.page.zero() else null;
    if (laid) |new| {
        const own = @atomicLoad(*Chain, &region.chain, .acquire).top();
        failed = kernel.store.set(own.store, index, new);
        // What is not here is mapped nowhere here (virtax_memory_lend).
        if (has(apart.here, page)) region.zap(index, 1);
        region.markWritten(index);
    }
    // The memory may be more than this host is to keep now, and no fault says so.
    if (is_kept) {
        kernel.lock.releaseBucket(region.table, bucket);
        if (came != null) Away.nudge();
        return failed;
    }
    if (failed == 0) {
        put(apart.here, page, true);
        put(apart.sole, page, how == @backingInt(State.sole));
        put(apart.fresh, page, true);
        put(apart.awaited, page, has(apart.asked, page));
    }
    put(apart.asked, page, false);
    kernel.lock.releaseBucket(region.table, bucket);
    kernel.apart.came(apart.waits, page);
    if (came != null) Away.nudge();
    return failed;
}

/// A page that nothing has written yet goes to the other side with no more than
/// a word (`give`), or comes from there so: a machine may have more memory
/// than either side has room for, and each part of it has its place on one of
/// them before the machine uses it. Answers whether it went, or came.
export fn virtax_memory_untouched(memory: *Memory, page: u64, give: bool) callconv(.c) c_int {
    const apart = @atomicLoad(?*Apart, &memory.apart, .acquire) orelse return -E.INVAL;
    if (page >= apart.pages) return -E.INVAL;
    var index: u64 = 0;
    const region = found(memory, page, &index) orelse return -E.INVAL;
    const bucket = Region.bucketOf(index);
    kernel.lock.holdBucket(region.table, bucket);
    defer kernel.lock.releaseBucket(region.table, bucket);
    if (!give) {
        if (has(apart.here, page)) return -E.INVAL;
        put(apart.here, page, true);
        put(apart.sole, page, true);
        put(apart.asked, page, false);
        kernel.apart.came(apart.waits, page);
        return 1;
    }
    if (!has(apart.sole, page)) return 0;
    const chain = @atomicLoad(*Chain, &region.chain, .acquire);
    const held = chain.below(index, chain.depth) catch return 0;
    if (held) |which| {
        if (which != kernel.page.zero()) return 0;
    }
    put(apart.here, page, false);
    put(apart.sole, page, false);
    put(apart.fresh, page, false);
    region.zap(index, 1);
    // Zeros of its own stay: there may be an older layer with something else in it
    // below them, and what comes back from there without a word is read here.
    return 1;
}

/// Has the pages that are told as written pass over this one from now on, or no
/// more: nothing protects a page for that which is written all along.
export fn virtax_memory_leave(memory: *Memory, page: u64, leave: bool) callconv(.c) c_int {
    var index: u64 = 0;
    if (page >= memory.pages) return -E.INVAL;
    const region = found(memory, page, &index) orelse return -E.INVAL;
    const bucket = Region.bucketOf(index);
    kernel.lock.holdBucket(region.table, bucket);
    defer kernel.lock.releaseBucket(region.table, bucket);
    put(region.left, index, leave);
    return 0;
}

/// The next page from `from` on that is this side's alone or, with `there`,
/// that is not: for bringing the halves together.
export fn virtax_memory_next(memory: *Memory, from: u64, there: bool) callconv(.c) u64 {
    const apart = @atomicLoad(?*Apart, &memory.apart, .acquire) orelse return ~@as(u64, 0);
    var page = from;
    while (page < apart.pages) {
        const word = @atomicLoad(u64, &apart.sole[page / 64], .monotonic);
        const looked = (if (there) ~word else word) >> @intCast(page % 64);
        if (looked != 0) {
            const next = page + @ctz(looked);
            return if (next < apart.pages) next else ~@as(u64, 0);
        }
        page = (page | 63) + 1;
    }
    return ~@as(u64, 0);
}
