/* SPDX-License-Identifier: GPL-2.0-only */
/*
 * Included before everything else. The kernel is built by GCC, and its configuration says
 * that the compiler knows how to name what is a processor's own (`__seg_gs`). Clang does in
 * C, but not in the kernel's inline assembly: there it leaves the segment out, without a
 * word. `preempt_disable()` then counted in the kernel's own image, where that processor's
 * count had been before the kernel started, in memory that was freed since. The kernel's
 * Kconfig has these for GCC alone.
 */
#include <linux/kconfig.h>
#undef CONFIG_CC_HAS_NAMED_AS
#undef CONFIG_USE_X86_SEG_SUPPORT
