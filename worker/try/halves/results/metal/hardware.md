# What these servers are, asked on 31 December 2026. Addresses, serials and account data are left out.

## By the provider's API (GET /v2/bare-metals), 02:30 UTC
{"plan":"vbm-4c-32gb","region":"ams","cpu_count":4,"ram":"32768 MB","disk":"2x 240GB SSD","status":"active"}  (both the same; GET /v2/instances, the virtual ones: none)

## By the servers themselves
== metal-1 2026-12-31T02:30:34Z
virt: none
CPU(s):                                  8
Model name:                              Intel(R) Xeon(R) CPU E3-1270 v6 @ 3.80GHz
Thread(s) per core:                      2
Core(s) per socket:                      4
CPU(s) scaling MHz:                      86%
Virtualization:                          VT-x
hypervisor flag: 0
vmx flag: 16
kvm: crw-rw---- 1 root kvm 10, 232 Dec 31 02:29 /dev/kvm nested=Y
sys_vendor: Supermicro
product_name: Super Server
board_vendor: Supermicro
board_name: X11SSE-F
bios_vendor: American Megatrends Inc.
bios_date: 11/19/2019
chassis_type: 17
00:00.0 Host bridge: Intel Corporation Xeon E3-1200 v6/7th Gen Core Processor Host Bridge/DRAM Registers (rev 05)
00:13.0 Non-VGA unclassified device: Intel Corporation 100 Series/C230 Series Chipset Family Integrated Sensor Hub (rev 31)
00:17.0 SATA controller: Intel Corporation Q170/Q150/B150/H170/H110/Z170/CM236 Chipset SATA Controller [AHCI Mode] (rev 31)
01:00.0 Ethernet controller: Intel Corporation 82599 10 Gigabit Network Connection (rev 01)
04:00.0 VGA compatible controller: ASPEED Technology, Inc. ASPEED Graphics Family (rev 30)
cooling_device0
cooling_device1
cooling_device10
MemTotal:       32681596 kB
2026-12-31 00:28:58
== metal-2 2026-12-31T02:30:35Z
virt: none
CPU(s):                                  8
Model name:                              Intel(R) Xeon(R) CPU E3-1270 v6 @ 3.80GHz
Thread(s) per core:                      2
Core(s) per socket:                      4
CPU(s) scaling MHz:                      86%
Virtualization:                          VT-x
hypervisor flag: 0
vmx flag: 16
kvm: crw-rw---- 1 root kvm 10, 232 Dec 31 02:29 /dev/kvm nested=Y
sys_vendor: Supermicro
product_name: SYS-5039MS-X11K01-CL011
board_vendor: Supermicro
board_name: X11SSE-F
bios_vendor: American Megatrends Inc.
bios_date: 11/19/2019
chassis_type: 1
00:00.0 Host bridge: Intel Corporation Xeon E3-1200 v6/7th Gen Core Processor Host Bridge/DRAM Registers (rev 05)
00:13.0 Non-VGA unclassified device: Intel Corporation 100 Series/C230 Series Chipset Family Integrated Sensor Hub (rev 31)
00:17.0 SATA controller: Intel Corporation Q170/Q150/B150/H170/H110/Z170/CM236 Chipset SATA Controller [AHCI Mode] (rev 31)
01:00.0 Ethernet controller: Intel Corporation 82599 10 Gigabit Network Connection (rev 01)
04:00.0 VGA compatible controller: ASPEED Technology, Inc. ASPEED Graphics Family (rev 30)
cooling_device0
cooling_device1
cooling_device10
MemTotal:       32681596 kB
2026-12-31 02:12:04

## Power cuts, by the lender's own list of boots (last -x), beside the time the provider's API took the power (POST /v2/bare-metals/ID/halt)
reboot   system boot  7.0.0-56-generic 2026-12-31T02:12:19+00:00   still running
reboot   system boot  7.0.0-56-generic 2026-12-31T02:08:55+00:00   still running
reboot   system boot  7.0.0-56-generic 2026-12-31T02:05:30+00:00   still running
reboot   system boot  7.0.0-56-generic 2026-12-31T01:43:44+00:00   still running
reboot   system boot  7.0.0-56-generic 2026-12-31T01:38:28+00:00   still running
reboot   system boot  7.0.0-56-generic 2026-12-31T01:29:14+00:00   still running
reboot   system boot  7.0.0-56-generic 2026-12-31T00:34:38+00:00   still running
reboot   system boot  7.0.0-56-generic 2026-12-31T00:29:17+00:00   still running
shutdown system down  6.8.0-163-generi 2026-12-31T00:27:52+00:00 - 2026-12-31T00:29:17+00:00  (00:01)
reboot   system boot  6.8.0-163-generi 2026-12-31T00:26:26+00:00 - 2026-12-31T00:27:52+00:00  (00:01)
shutdown system down  6.8.0-163-generi 2026-12-22T16:02:28+00:00 - 2026-12-31T00:26:26+00:00 (8+08:23)
reboot   system boot  6.8.0-163-generi 2026-12-22T15:59:19+00:00 - 2026-12-22T16:02:28+00:00  (00:03)
01:27:18.059 power of 2 taken: 204
01:27:44.042 power of 2 back: 204
01:36:32.709 power of 2 taken: 204
01:36:58.493 power of 2 back: 204
01:41:47.271 power of 2 taken: 204
01:42:13.396 power of 2 back: 204
02:03:33.540 power of 2 taken: 204
02:03:59.466 power of 2 back: 204
02:06:58.524 power of 2 taken: 204
02:07:24.422 power of 2 back: 204
02:10:21.546 power of 2 taken: 204
02:10:47.610 power of 2 back: 204
