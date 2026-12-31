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

## All 43 power cuts of the day, asked at 06:54 UTC, before both servers were given back

By the lender's own journal: each of its boots, the last entry of each, and how many lines of a shutdown it has. A server that is turned off
in order writes them; one whose power is taken just stops. The first one is our own restart into another kernel.

```
-45 began 2026-12-31 00:26:26 last entry 2026-12-31 00:27:52 lines of a shutdown: 1
-44 began 2026-12-31 00:29:17 last entry 2026-12-31 00:32:30 lines of a shutdown: 0
-43 began 2026-12-31 00:34:38 last entry 2026-12-31 01:26:07 lines of a shutdown: 0
-42 began 2026-12-31 01:29:14 last entry 2026-12-31 01:35:22 lines of a shutdown: 0
-41 began 2026-12-31 01:38:28 last entry 2026-12-31 01:40:51 lines of a shutdown: 0
-40 began 2026-12-31 01:43:44 last entry 2026-12-31 02:02:46 lines of a shutdown: 0
-39 began 2026-12-31 02:05:30 last entry 2026-12-31 02:06:17 lines of a shutdown: 0
-38 began 2026-12-31 02:08:55 last entry 2026-12-31 02:10:12 lines of a shutdown: 0
-37 began 2026-12-31 02:12:19 last entry 2026-12-31 03:39:35 lines of a shutdown: 0
-36 began 2026-12-31 03:41:33 last entry 2026-12-31 03:42:15 lines of a shutdown: 0
-35 began 2026-12-31 03:44:35 last entry 2026-12-31 03:45:21 lines of a shutdown: 0
-34 began 2026-12-31 03:53:24 last entry 2026-12-31 03:57:48 lines of a shutdown: 0
-33 began 2026-12-31 04:00:22 last entry 2026-12-31 04:01:05 lines of a shutdown: 0
-32 began 2026-12-31 04:03:33 last entry 2026-12-31 04:04:19 lines of a shutdown: 0
-31 began 2026-12-31 04:06:46 last entry 2026-12-31 04:07:28 lines of a shutdown: 0
-30 began 2026-12-31 04:09:51 last entry 2026-12-31 04:11:13 lines of a shutdown: 0
-29 began 2026-12-31 04:13:07 last entry 2026-12-31 04:32:54 lines of a shutdown: 0
-28 began 2026-12-31 04:35:41 last entry 2026-12-31 04:35:58 lines of a shutdown: 0
-27 began 2026-12-31 04:38:15 last entry 2026-12-31 04:38:41 lines of a shutdown: 0
-26 began 2026-12-31 04:40:49 last entry 2026-12-31 04:41:13 lines of a shutdown: 0
-25 began 2026-12-31 04:43:27 last entry 2026-12-31 04:44:12 lines of a shutdown: 0
-24 began 2026-12-31 04:46:04 last entry 2026-12-31 04:46:34 lines of a shutdown: 0
-23 began 2026-12-31 04:49:00 last entry 2026-12-31 04:49:27 lines of a shutdown: 0
-22 began 2026-12-31 04:51:51 last entry 2026-12-31 05:05:21 lines of a shutdown: 0
-21 began 2026-12-31 05:07:22 last entry 2026-12-31 05:18:44 lines of a shutdown: 0
-20 began 2026-12-31 05:21:43 last entry 2026-12-31 05:25:12 lines of a shutdown: 0
-19 began 2026-12-31 05:28:04 last entry 2026-12-31 05:31:34 lines of a shutdown: 0
-18 began 2026-12-31 05:34:11 last entry 2026-12-31 05:34:37 lines of a shutdown: 0
-17 began 2026-12-31 05:36:51 last entry 2026-12-31 05:37:17 lines of a shutdown: 0
-16 began 2026-12-31 05:39:33 last entry 2026-12-31 05:40:03 lines of a shutdown: 0
-15 began 2026-12-31 05:42:13 last entry 2026-12-31 05:42:38 lines of a shutdown: 0
-14 began 2026-12-31 05:44:54 last entry 2026-12-31 05:45:20 lines of a shutdown: 0
-13 began 2026-12-31 05:47:37 last entry 2026-12-31 05:48:07 lines of a shutdown: 0
-12 began 2026-12-31 05:50:11 last entry 2026-12-31 05:50:34 lines of a shutdown: 0
-11 began 2026-12-31 05:52:49 last entry 2026-12-31 05:53:17 lines of a shutdown: 0
-10 began 2026-12-31 05:55:27 last entry 2026-12-31 05:55:55 lines of a shutdown: 0
-9 began 2026-12-31 05:58:11 last entry 2026-12-31 05:58:41 lines of a shutdown: 0
-8 began 2026-12-31 06:00:47 last entry 2026-12-31 06:01:02 lines of a shutdown: 0
-7 began 2026-12-31 06:03:41 last entry 2026-12-31 06:04:07 lines of a shutdown: 0
-6 began 2026-12-31 06:06:23 last entry 2026-12-31 06:06:43 lines of a shutdown: 0
-5 began 2026-12-31 06:08:51 last entry 2026-12-31 06:09:15 lines of a shutdown: 0
-4 began 2026-12-31 06:11:28 last entry 2026-12-31 06:15:55 lines of a shutdown: 0
-3 began 2026-12-31 06:17:55 last entry 2026-12-31 06:25:28 lines of a shutdown: 0
-2 began 2026-12-31 06:27:29 last entry 2026-12-31 06:34:51 lines of a shutdown: 0
-1 began 2026-12-31 06:36:51 last entry 2026-12-31 06:44:57 lines of a shutdown: 0
0 began 2026-12-31 06:46:57 last entry 2026-12-31 06:55:04 lines of a shutdown: 0
```

By the program that asked the provider for it (`halt`, then `start`), with the answer of the API:

```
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
03:39:35.941 power of 2 taken: 204
03:40:02.219 power of 2 back: 204
03:42:37.683 power of 2 taken: 204
03:43:03.541 power of 2 back: 204
03:45:50.631 power of 2 taken: 204
03:46:19.527 power of 2 back: {"error":"Unable to start server: Cannot restart server.","status":400}400
03:58:25.003 power of 2 taken: 204
03:58:51.008 power of 2 back: 204
04:01:35.775 power of 2 taken: 204
04:02:01.748 power of 2 back: 204
04:04:50.066 power of 2 taken: 204
04:05:16.433 power of 2 back: 204
04:07:53.969 power of 2 taken: 204
04:08:19.752 power of 2 back: 204
04:11:09.689 power of 2 taken: 204
04:11:35.782 power of 2 back: 204
04:33:43.580 power of 2 taken: 204
04:34:09.108 power of 2 back: 204
04:36:17.692 power of 2 taken: 204
04:36:43.386 power of 2 back: 204
04:38:52.952 power of 2 taken: 204
04:39:18.420 power of 2 back: 204
04:41:29.438 power of 2 taken: 204
04:41:55.344 power of 2 back: 204
04:44:07.678 power of 2 taken: 204
04:44:33.360 power of 2 back: 204
04:47:03.362 power of 2 taken: 204
04:47:29.793 power of 2 back: 204
04:49:53.955 power of 2 taken: 204
04:50:19.886 power of 2 back: 204
05:05:24.969 power of 2 taken: 204
05:05:51.537 power of 2 back: 204
05:19:43.210 power of 2 taken: 204
05:20:10.865 power of 2 back: 204
05:26:05.200 power of 2 taken: 204
05:26:31.847 power of 2 back: 204
05:32:13.784 power of 2 taken: 204
05:32:40.209 power of 2 back: 204
05:34:53.632 power of 2 taken: 204
05:35:19.951 power of 2 back: 204
05:37:35.509 power of 2 taken: 204
05:38:01.923 power of 2 back: 204
05:40:14.284 power of 2 taken: 204
05:40:40.569 power of 2 back: 204
05:42:56.028 power of 2 taken: 204
05:43:23.155 power of 2 back: 204
05:45:39.222 power of 2 taken: 204
05:46:06.302 power of 2 back: 204
05:48:13.618 power of 2 taken: 204
05:48:39.773 power of 2 back: 204
05:50:52.084 power of 2 taken: 204
05:51:17.953 power of 2 back: 204
05:53:30.350 power of 2 taken: 204
05:53:56.243 power of 2 back: 204
05:56:12.191 power of 2 taken: 204
05:56:38.519 power of 2 back: 204
05:58:50.062 power of 2 taken: 204
05:59:15.949 power of 2 back: 204
06:01:21.508 power of 2 taken: 204
06:01:47.834 power of 2 back: 204
06:04:26.904 power of 2 taken: 204
06:04:52.798 power of 2 back: 204
06:06:54.914 power of 2 taken: 204
06:07:20.850 power of 2 back: 204
06:09:31.784 power of 2 taken: 204
06:09:57.831 power of 2 back: 204
06:15:58.525 power of 2 taken: 204
06:16:24.802 power of 2 back: 204
06:25:31.231 power of 2 taken: 204
06:25:57.129 power of 2 back: 204
06:34:54.102 power of 2 taken: 204
06:35:20.294 power of 2 back: 204
06:45:00.188 power of 2 taken: 204
06:45:26.194 power of 2 back: 204
```
