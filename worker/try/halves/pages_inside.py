"""Inside the machine, as root: what each page of its memory is, one page in hex a line in
the file named; prints the page and its kind. The kernel says it itself: its symbols, its
memory and the flags of its pages (/proc/kallsyms, /proc/kcore, /proc/kpageflags)."""

import struct
import sys

HOLE, ABOVE = 0xC0000, 0x40000  # the pages from 3 GiB on are at 4 GiB in the machine
KINDS = ((10, "free"), (26, "page tables"), (7, "slab"), (12, "programs"), (11, "files"), (5, "files"))

symbols = {name: int(at, 16) for at, _, name, *_ in (line.split() for line in open("/proc/kallsyms"))}
core = open("/proc/kcore", "rb")
head = core.read(64)
first, many = struct.unpack_from("<Q", head, 32)[0], struct.unpack_from("<H", head, 56)[0]
parts = []
for at in range(many):
    core.seek(first + 56 * at)
    _, _, offset, address, _, _, size, _ = struct.unpack("<IIQQQQQQ", core.read(56))
    parts.append((address, size, offset))


def word(at):
    for address, size, offset in parts:
        if address <= at < address + size:
            core.seek(offset + at - address)
            return struct.unpack("<Q", core.read(8))[0]
    return 0


KERNEL = 0xFFFFFFFF80000000
direct, moved = word(symbols["page_offset_base"]), word(symbols["phys_base"])
own = []
for cpu in range(4096):
    base = word(symbols["__per_cpu_offset"] + 8 * cpu)
    if not base or (own and base == own[0]):
        break
    own.append(base)
begin, end = symbols["__per_cpu_start"], symbols["__per_cpu_end"]
flags = open("/proc/kpageflags", "rb")


def kind(page):
    at = (page + (ABOVE if page >= HOLE else 0)) << 12
    if symbols["_text"] <= at - moved + KERNEL + 4095 < symbols["_end"] + 4095:
        return "the kernel itself"
    # What is made for each processor later is in the same place behind that, a little less than 400 KiB.
    if any(begin - 4096 < (at + direct - base) & (1 << 64) - 1 < end + 0x60000 for base in own):
        return "each processor's own"
    flags.seek((at >> 12) * 8)
    said = struct.unpack("<Q", flags.read(8))[0]
    return next((name for bit, name in KINDS if said >> bit & 1), "other of the kernel's")


for line in open(sys.argv[1]):
    print(line.strip(), kind(int(line, 16)))
