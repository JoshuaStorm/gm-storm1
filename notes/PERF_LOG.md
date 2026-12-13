# GM-STORM1 ARMv7-A Performance Log (Append-Only)

Measured via Unicorn ARMv7-A instruction counts on compiled `gm1-payload.bin`.
Latency band: optimistic `320 MIPS` (~400 MHz @ 0.8 IPC) to conservative `150 MIPS` (~250 MHz @ 0.6 IPC) + `40 ns/line` `DCCMVAC`.

## 2026-12-09 21:57 — `abb5b29` (baseline)
- `payload_size_bytes`: 32068 B (7.12% of 440 KiB cave)
- `workflow_boot_init`: 893,469 insns | est 2.79-5.96 ms
- `workflow_1btn_iso_dial_tick`: 344 insns | est 0.0011-0.0023 ms
- `workflow_hud_render_720x480`: 7,304,461 insns (107,879 px, 43,200 DCCMVAC) | est 23.69-50.42 ms
- `workflow_isp_lut_upload_10x10x10`: 113,907 insns (0 DCCMVAC) | est 0.356-0.759 ms
- `workflow_slider_rebake_33_and_solve`: 75,887,294 insns | est 237.15-505.92 ms
- `workflow_mode_b_yuyv_720x480_est`: 529.0 insns/px (182,822,400 insns) | est 571.8-1219.7 ms
- `workflow_mode_b_still_16mp_est`: 529.0 insns/px (8,375,771,264 insns) | est 26194-55878 ms

## 2026-12-09 22:01 — `2825d05` (pre-commit)
- `payload_size_bytes`: 33956 B (7.54% of 440 KiB cave)
- `workflow_boot_init`: 893,714 insns | est 2.79-5.96 ms
- `workflow_1btn_iso_dial_tick`: 344 insns | est 0.0011-0.0023 ms
- `workflow_hud_render_720x480`: 7,304,468 insns (107,879 px, 43,200 DCCMVAC) | est 23.69-50.42 ms
- `workflow_isp_lut_upload_10x10x10`: 113,907 insns (0 DCCMVAC) | est 0.356-0.759 ms
- `workflow_slider_rebake_33_and_solve`: 75,887,294 insns | est 237.15-505.92 ms
- `workflow_mode_b_yuyv_720x480_est`: 521.0 insns/px (180,057,600 insns) | est 563.1-1201.2 ms
- `workflow_mode_b_still_16mp_est`: 521.0 insns/px (8,249,105,536 insns) | est 25798-55034 ms
- `grain_fast_hash_small`: 60.3 insns/px | 720x480: 65.5-139.8 ms | 16MP: 3003-6403 ms
- `grain_fast_hash_large`: 60.3 insns/px | 720x480: 65.5-139.8 ms | 16MP: 3003-6403 ms
- `grain_organic_halide_small`: 179.3 insns/px | 720x480: 194.1-413.9 ms | 16MP: 8891-18964 ms
- `grain_organic_halide_large`: 179.3 insns/px | 720x480: 194.1-413.9 ms | 16MP: 8891-18964 ms
- `grain_blue_noise_small`: 52.3 insns/px | 720x480: 56.9-121.3 ms | 16MP: 2607-5559 ms
- `grain_blue_noise_large`: 52.3 insns/px | 720x480: 56.9-121.3 ms | 16MP: 2607-5559 ms

## 2026-12-10 18:57 — `f598453` (pre-commit)
- `payload_size_bytes`: 36428 B (8.09% of 440 KiB cave)
- `workflow_boot_init`: 893,714 insns | est 2.79-5.96 ms
- `workflow_1btn_iso_dial_tick`: 344 insns | est 0.0011-0.0023 ms
- `workflow_hud_render_720x480`: 1,825,121 insns (107,879 px, 14,040 DCCMVAC) | est 5.98-12.73 ms
- `workflow_isp_lut_upload_10x10x10`: 113,907 insns (236 DCCMVAC) | est 0.361-0.769 ms
- `workflow_slider_rebake_33_and_solve`: 3,552,037 insns | est 11.10-23.69 ms
- `workflow_mode_b_yuyv_720x480_est`: 169.5 insns/px (58,582,237 insns) | est 183.5-391.4 ms
- `workflow_mode_b_still_16mp_est`: 169.5 insns/px (2,683,869,271 insns) | est 8407-17932 ms
- `grain_fast_hash_small`: 21.2 insns/px | 720x480: 23.3-49.6 ms | 16MP: 1067-2273 ms
- `grain_fast_hash_large`: 18.2 insns/px | 720x480: 20.1-42.8 ms | 16MP: 920-1959 ms
- `grain_organic_halide_small`: 57.5 insns/px | 720x480: 62.5-133.4 ms | 16MP: 2865-6110 ms
- `grain_organic_halide_large`: 54.5 insns/px | 720x480: 59.3-126.5 ms | 16MP: 2717-5793 ms
- `grain_blue_noise_small`: 21.6 insns/px | 720x480: 23.8-50.7 ms | 16MP: 1089-2321 ms
- `grain_blue_noise_large`: 19.1 insns/px | 720x480: 21.1-44.9 ms | 16MP: 965-2057 ms

## 2026-12-10 19:43 — `ef266ba` — Track 2: Sub-ms incremental 10^3 slider preview and bounds-check-free ModeB tetrahedral
- `payload_size_bytes`: 37380 B (8.30% of 440 KiB cave)
- `workflow_boot_init`: 1,118,566 insns | est 3.50-7.46 ms
- `workflow_1btn_iso_dial_tick`: 357 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,825,126 insns (107,879 px, 14,040 DCCMVAC) | est 5.98-12.73 ms
- `workflow_isp_lut_upload_10x10x10`: 112,056 insns (236 DCCMVAC) | est 0.355-0.756 ms
- `workflow_slider_preview_10_fast`: 133,721 insns | est 0.423-0.901 ms
- `workflow_slider_rebake_33_and_solve`: 3,412,338 insns | est 10.67-22.76 ms
- `workflow_mode_b_yuyv_720x480_est`: 172.3 insns/px (59,562,675 insns) | est 186.6-397.9 ms
- `workflow_mode_b_still_16mp_est`: 172.3 insns/px (2,728,786,744 insns) | est 8547-18231 ms
- `grain_fast_hash_small`: 21.2 insns/px | 720x480: 23.3-49.6 ms | 16MP: 1067-2273 ms
- `grain_fast_hash_large`: 18.2 insns/px | 720x480: 20.1-42.8 ms | 16MP: 920-1959 ms
- `grain_organic_halide_small`: 57.5 insns/px | 720x480: 62.5-133.4 ms | 16MP: 2865-6110 ms
- `grain_organic_halide_large`: 54.5 insns/px | 720x480: 59.3-126.5 ms | 16MP: 2717-5793 ms
- `grain_blue_noise_small`: 21.6 insns/px | 720x480: 23.8-50.7 ms | 16MP: 1089-2321 ms
- `grain_blue_noise_large`: 19.1 insns/px | 720x480: 21.1-44.9 ms | 16MP: 965-2057 ms

## 2026-12-10 20:24 — `25b85fb` — Optimize gm1-lut hot loops, pre-tile OrganicHalide grain, tighten perf budgets
- `payload_size_bytes`: 39004 B (8.66% of 440 KiB cave)
- `workflow_boot_init`: 659,844 insns | est 2.06-4.40 ms
- `workflow_1btn_iso_dial_tick`: 357 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,825,126 insns (107,879 px, 14,040 DCCMVAC) | est 5.98-12.73 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 3,219,321 insns | est 10.07-21.47 ms
- `workflow_mode_b_yuyv_720x480_est`: 172.4 insns/px (59,573,137 insns) | est 186.6-398.0 ms
- `workflow_mode_b_still_16mp_est`: 172.4 insns/px (2,729,266,070 insns) | est 8549-18235 ms
- `grain_fast_hash_small`: 15.6 insns/px | 720x480: 17.3-36.8 ms | 16MP: 792-1688 ms
- `grain_fast_hash_large`: 12.1 insns/px | 720x480: 13.5-28.8 ms | 16MP: 620-1320 ms
- `grain_organic_halide_small`: 21.5 insns/px | 720x480: 23.6-50.3 ms | 16MP: 1081-2304 ms
- `grain_organic_halide_large`: 21.5 insns/px | 720x480: 23.6-50.3 ms | 16MP: 1081-2304 ms
- `grain_blue_noise_small`: 15.1 insns/px | 720x480: 16.7-35.6 ms | 16MP: 767-1633 ms
- `grain_blue_noise_large`: 12.6 insns/px | 720x480: 14.0-29.9 ms | 16MP: 643-1370 ms

## 2026-12-10 20:28 — `4e6d862` — Add visual LUT editor slider bars, 1-tap Live View slot cycling, and E2E journey 7
- `payload_size_bytes`: 40464 B (8.98% of 440 KiB cave)
- `workflow_boot_init`: 659,845 insns | est 2.06-4.40 ms
- `workflow_1btn_iso_dial_tick`: 357 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,825,215 insns (107,879 px, 14,040 DCCMVAC) | est 5.98-12.73 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 3,219,321 insns | est 10.07-21.47 ms
- `workflow_mode_b_yuyv_720x480_est`: 172.4 insns/px (59,573,137 insns) | est 186.6-398.0 ms
- `workflow_mode_b_still_16mp_est`: 172.4 insns/px (2,729,266,070 insns) | est 8549-18235 ms
- `grain_fast_hash_small`: 15.6 insns/px | 720x480: 17.3-36.8 ms | 16MP: 792-1688 ms
- `grain_fast_hash_large`: 12.1 insns/px | 720x480: 13.5-28.8 ms | 16MP: 620-1320 ms
- `grain_organic_halide_small`: 21.5 insns/px | 720x480: 23.6-50.3 ms | 16MP: 1081-2304 ms
- `grain_organic_halide_large`: 21.5 insns/px | 720x480: 23.6-50.3 ms | 16MP: 1081-2304 ms
- `grain_blue_noise_small`: 15.1 insns/px | 720x480: 16.7-35.6 ms | 16MP: 767-1633 ms
- `grain_blue_noise_large`: 12.6 insns/px | 720x480: 14.0-29.9 ms | 16MP: 643-1370 ms

## 2026-12-10 20:38 — `34b9c84` — Add ARMv7-A NEON 3-channel tetrahedral SIMD for ModeB (106.5 insns/px)
- `payload_size_bytes`: 39576 B (8.78% of 440 KiB cave)
- `workflow_boot_init`: 659,845 insns | est 2.06-4.40 ms
- `workflow_1btn_iso_dial_tick`: 369 insns | est 0.0012-0.0025 ms
- `workflow_hud_render_720x480`: 1,825,217 insns (107,879 px, 14,040 DCCMVAC) | est 5.98-12.73 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 3,212,119 insns | est 10.04-21.42 ms
- `workflow_mode_b_yuyv_720x480_est`: 106.5 insns/px (36,813,487 insns) | est 115.5-246.3 ms
- `workflow_mode_b_still_16mp_est`: 106.5 insns/px (1,686,562,208 insns) | est 5290-11283 ms
- `grain_fast_hash_small`: 15.6 insns/px | 720x480: 17.3-36.8 ms | 16MP: 792-1688 ms
- `grain_fast_hash_large`: 12.1 insns/px | 720x480: 13.5-28.8 ms | 16MP: 620-1320 ms
- `grain_organic_halide_small`: 21.5 insns/px | 720x480: 23.6-50.3 ms | 16MP: 1081-2304 ms
- `grain_organic_halide_large`: 21.5 insns/px | 720x480: 23.6-50.3 ms | 16MP: 1081-2304 ms
- `grain_blue_noise_small`: 15.1 insns/px | 720x480: 16.7-35.6 ms | 16MP: 767-1633 ms
- `grain_blue_noise_large`: 12.6 insns/px | 720x480: 14.0-29.9 ms | 16MP: 643-1370 ms

## 2026-12-10 21:01 — `d7f82c2` — Add ARMv7-A NEON 8-pixel YUYV film grain kernel (5.0-5.5 insns/px)
- `payload_size_bytes`: 43040 B (9.55% of 440 KiB cave)
- `workflow_boot_init`: 659,845 insns | est 2.06-4.40 ms
- `workflow_1btn_iso_dial_tick`: 369 insns | est 0.0012-0.0025 ms
- `workflow_hud_render_720x480`: 1,825,217 insns (107,879 px, 14,040 DCCMVAC) | est 5.98-12.73 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 3,212,119 insns | est 10.04-21.42 ms
- `workflow_mode_b_yuyv_720x480_est`: 108.1 insns/px (37,345,387 insns) | est 117.1-249.8 ms
- `workflow_mode_b_still_16mp_est`: 108.1 insns/px (1,710,930,517 insns) | est 5366-11446 ms
- `grain_fast_hash_small`: 5.5 insns/px | 720x480: 6.3-13.4 ms | 16MP: 290-615 ms
- `grain_fast_hash_large`: 5.5 insns/px | 720x480: 6.3-13.4 ms | 16MP: 290-615 ms
- `grain_organic_halide_small`: 11.7 insns/px | 720x480: 13.0-27.7 ms | 16MP: 596-1270 ms
- `grain_organic_halide_large`: 11.7 insns/px | 720x480: 13.0-27.7 ms | 16MP: 596-1270 ms
- `grain_blue_noise_small`: 8.7 insns/px | 720x480: 9.8-20.8 ms | 16MP: 449-955 ms
- `grain_blue_noise_large`: 5.0 insns/px | 720x480: 5.9-12.5 ms | 16MP: 269-571 ms

## 2026-12-10 21:04 — `dee2d6b` — Add touch-tap LUT sliders, in-camera [A|B] split pill, 3-stage Clean HUD, analog EV meter, and grain badge
- `payload_size_bytes`: 45332 B (10.06% of 440 KiB cave)
- `workflow_boot_init`: 659,852 insns | est 2.06-4.40 ms
- `workflow_1btn_iso_dial_tick`: 366 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 288 insns (1,835,133 px, 0 DCCMVAC) | est 0.00-0.00 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 3,212,119 insns | est 10.04-21.42 ms
- `workflow_mode_b_yuyv_720x480_est`: 108.1 insns/px (37,345,387 insns) | est 117.1-249.8 ms
- `workflow_mode_b_still_16mp_est`: 108.1 insns/px (1,710,930,517 insns) | est 5366-11446 ms
- `grain_fast_hash_small`: 5.5 insns/px | 720x480: 6.3-13.4 ms | 16MP: 290-615 ms
- `grain_fast_hash_large`: 5.5 insns/px | 720x480: 6.3-13.4 ms | 16MP: 290-615 ms
- `grain_organic_halide_small`: 11.7 insns/px | 720x480: 13.0-27.7 ms | 16MP: 596-1270 ms
- `grain_organic_halide_large`: 11.7 insns/px | 720x480: 13.0-27.7 ms | 16MP: 596-1270 ms
- `grain_blue_noise_small`: 8.7 insns/px | 720x480: 9.8-20.8 ms | 16MP: 449-955 ms
- `grain_blue_noise_large`: 5.0 insns/px | 720x480: 5.9-12.5 ms | 16MP: 269-571 ms

## 2026-12-10 21:17 — `3220392` — Add NEON 8-pixel OSD fill_solid (4.7-10.0 ms HUD), fused ModeB+grain, fix perf_bench sentinel
- `payload_size_bytes`: 45284 B (10.05% of 440 KiB cave)
- `workflow_boot_init`: 659,852 insns | est 2.06-4.40 ms
- `workflow_1btn_iso_dial_tick`: 366 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,409,788 insns (110,248 px, 14,040 DCCMVAC) | est 4.69-9.96 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 3,211,542 insns | est 10.04-21.42 ms
- `workflow_mode_b_yuyv_720x480_est`: 106.9 insns/px (36,937,687 insns) | est 115.9-247.1 ms
- `workflow_mode_b_still_16mp_est`: 106.9 insns/px (1,692,252,270 insns) | est 5308-11321 ms
- `grain_fast_hash_small`: 5.5 insns/px | 720x480: 6.3-13.4 ms | 16MP: 290-615 ms
- `grain_fast_hash_large`: 5.5 insns/px | 720x480: 6.3-13.4 ms | 16MP: 290-615 ms
- `grain_organic_halide_small`: 11.7 insns/px | 720x480: 13.0-27.7 ms | 16MP: 596-1270 ms
- `grain_organic_halide_large`: 11.7 insns/px | 720x480: 13.0-27.7 ms | 16MP: 596-1270 ms
- `grain_blue_noise_small`: 8.7 insns/px | 720x480: 9.8-20.8 ms | 16MP: 449-955 ms
- `grain_blue_noise_large`: 5.0 insns/px | 720x480: 5.9-12.5 ms | 16MP: 269-571 ms

## 2026-12-10 22:03 — `6b8e194` — Add full linear-light RAW pipeline (.ARW/.RW2), 64x64 halide grain (5.0 insns/px), and RAW-backed demo media
- `payload_size_bytes`: 45340 B (10.06% of 440 KiB cave)
- `workflow_boot_init`: 659,852 insns | est 2.06-4.40 ms
- `workflow_1btn_iso_dial_tick`: 366 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,409,788 insns (110,248 px, 14,040 DCCMVAC) | est 4.69-9.96 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 3,211,542 insns | est 10.04-21.42 ms
- `workflow_mode_b_yuyv_720x480_est`: 106.9 insns/px (36,937,687 insns) | est 115.9-247.1 ms
- `workflow_mode_b_still_16mp_est`: 106.9 insns/px (1,692,252,270 insns) | est 5308-11321 ms
- `grain_fast_hash_small`: 4.5 insns/px | 720x480: 5.3-11.3 ms | 16MP: 244-517 ms
- `grain_fast_hash_large`: 4.5 insns/px | 720x480: 5.3-11.3 ms | 16MP: 244-517 ms
- `grain_organic_halide_small`: 5.0 insns/px | 720x480: 6.5-13.8 ms | 16MP: 269-572 ms
- `grain_organic_halide_large`: 5.0 insns/px | 720x480: 6.5-13.7 ms | 16MP: 269-572 ms
- `grain_blue_noise_small`: 8.6 insns/px | 720x480: 9.8-20.8 ms | 16MP: 447-951 ms
- `grain_blue_noise_large`: 5.0 insns/px | 720x480: 5.9-12.5 ms | 16MP: 269-571 ms

## 2026-12-11 06:19 — `c4f50f7` — Overhaul film grain to Fuji-grade Gaussian + isotropic 64x64 band-pass tiles, add --grain-sheet
- `payload_size_bytes`: 43220 B (9.59% of 440 KiB cave)
- `workflow_boot_init`: 659,852 insns | est 2.06-4.40 ms
- `workflow_1btn_iso_dial_tick`: 366 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,409,788 insns (110,248 px, 14,040 DCCMVAC) | est 4.69-9.96 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 3,211,542 insns | est 10.04-21.42 ms
- `workflow_mode_b_yuyv_720x480_est`: 106.9 insns/px (36,937,687 insns) | est 115.9-247.1 ms
- `workflow_mode_b_still_16mp_est`: 106.9 insns/px (1,692,252,270 insns) | est 5308-11321 ms
- `grain_fast_hash_small`: 4.8 insns/px | 720x480: 6.1-12.9 ms | 16MP: 257-545 ms
- `grain_fast_hash_large`: 4.8 insns/px | 720x480: 6.5-13.8 ms | 16MP: 257-545 ms
- `grain_organic_halide_small`: 4.8 insns/px | 720x480: 6.6-14.0 ms | 16MP: 257-546 ms
- `grain_organic_halide_large`: 4.8 insns/px | 720x480: 7.0-15.0 ms | 16MP: 257-547 ms
- `grain_blue_noise_small`: 4.8 insns/px | 720x480: 6.6-13.9 ms | 16MP: 257-546 ms
- `grain_blue_noise_large`: 4.8 insns/px | 720x480: 7.0-15.0 ms | 16MP: 257-547 ms

## 2026-12-11 06:28 — `5e604d8` — Add high-accuracy HalideCoprime and ColorDyeCloud NEON film grain modes
- `payload_size_bytes`: 48488 B (10.76% of 440 KiB cave)
- `workflow_boot_init`: 659,852 insns | est 2.06-4.40 ms
- `workflow_1btn_iso_dial_tick`: 366 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,409,765 insns (110,248 px, 14,040 DCCMVAC) | est 4.69-9.96 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 3,211,542 insns | est 10.04-21.42 ms
- `workflow_mode_b_yuyv_720x480_est`: 106.9 insns/px (36,937,687 insns) | est 115.9-247.1 ms
- `workflow_mode_b_still_16mp_est`: 106.9 insns/px (1,692,252,270 insns) | est 5308-11321 ms
- `grain_fast_hash_small`: 4.8 insns/px | 720x480: 6.1-12.9 ms | 16MP: 256-544 ms
- `grain_fast_hash_large`: 4.8 insns/px | 720x480: 6.5-13.8 ms | 16MP: 257-545 ms
- `grain_organic_halide_small`: 4.8 insns/px | 720x480: 6.6-14.0 ms | 16MP: 257-545 ms
- `grain_organic_halide_large`: 4.8 insns/px | 720x480: 7.0-14.9 ms | 16MP: 257-546 ms
- `grain_blue_noise_small`: 4.8 insns/px | 720x480: 6.5-13.9 ms | 16MP: 257-545 ms
- `grain_blue_noise_large`: 4.8 insns/px | 720x480: 7.0-14.9 ms | 16MP: 257-546 ms
- `grain_halide_coprime_small`: 9.2 insns/px | 720x480: 12.1-25.8 ms | 16MP: 478-1016 ms
- `grain_halide_coprime_large`: 9.2 insns/px | 720x480: 12.9-27.5 ms | 16MP: 478-1018 ms
- `grain_color_dye_cloud_small`: 16.2 insns/px | 720x480: 22.1-47.1 ms | 16MP: 827-1762 ms
- `grain_color_dye_cloud_large`: 16.2 insns/px | 720x480: 22.9-48.9 ms | 16MP: 828-1764 ms

## 2026-12-11 07:24 — `983b091` — Task 1: Lossless ARMv7-A perf pass (static grain cache, usat, fast rebake, NEON draw_box)
- `payload_size_bytes`: 47832 B (10.62% of 440 KiB cave)
- `workflow_boot_init`: 659,852 insns | est 2.06-4.40 ms
- `workflow_1btn_iso_dial_tick`: 366 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,395,119 insns (136,560 px, 13,860 DCCMVAC) | est 4.64-9.86 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 2,760,921 insns | est 8.63-18.42 ms
- `workflow_mode_b_yuyv_720x480_est`: 101.7 insns/px (35,161,087 insns) | est 110.3-235.3 ms
- `workflow_mode_b_still_16mp_est`: 101.7 insns/px (1,610,859,644 insns) | est 5054-10779 ms
- `grain_fast_hash_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_fast_hash_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_halide_coprime_small`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_halide_coprime_large`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_color_dye_cloud_small`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms
- `grain_color_dye_cloud_large`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms

## 2026-12-11 07:27 — `280dca2` — Task 2: Add opt-in --patch-hooks Thumb-2 trampoline patcher and E2E Unicorn verification
- `payload_size_bytes`: 48128 B (10.68% of 440 KiB cave)
- `workflow_boot_init`: 659,852 insns | est 2.06-4.40 ms
- `workflow_1btn_iso_dial_tick`: 366 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,395,119 insns (136,560 px, 13,860 DCCMVAC) | est 4.64-9.86 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 2,760,921 insns | est 8.63-18.42 ms
- `workflow_mode_b_yuyv_720x480_est`: 101.7 insns/px (35,161,087 insns) | est 110.3-235.3 ms
- `workflow_mode_b_still_16mp_est`: 101.7 insns/px (1,610,859,644 insns) | est 5054-10779 ms
- `grain_fast_hash_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_fast_hash_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_halide_coprime_small`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_halide_coprime_large`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_color_dye_cloud_small`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms
- `grain_color_dye_cloud_large`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms

## 2026-12-11 07:30 — `a8e82f1` — Task 3: Expand built-in film recipes to 12 curated stocks with matched grain & contact sheets
- `payload_size_bytes`: 48256 B (10.71% of 440 KiB cave)
- `workflow_boot_init`: 661,338 insns | est 2.07-4.41 ms
- `workflow_1btn_iso_dial_tick`: 366 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,395,363 insns (136,560 px, 13,860 DCCMVAC) | est 4.64-9.86 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 2,760,921 insns | est 8.63-18.42 ms
- `workflow_mode_b_yuyv_720x480_est`: 101.7 insns/px (35,161,087 insns) | est 110.3-235.3 ms
- `workflow_mode_b_still_16mp_est`: 101.7 insns/px (1,610,859,644 insns) | est 5054-10779 ms
- `grain_fast_hash_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_fast_hash_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_halide_coprime_small`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_halide_coprime_large`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_color_dye_cloud_small`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms
- `grain_color_dye_cloud_large`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms

## 2026-12-11 07:31 — `9038f44` — Task 4: Add gm1-sim live photo switcher, 2x loupe zoom, GM1 perf overlay, and PNG export
- `payload_size_bytes`: 48256 B (10.71% of 440 KiB cave)
- `workflow_boot_init`: 661,338 insns | est 2.07-4.41 ms
- `workflow_1btn_iso_dial_tick`: 366 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,395,363 insns (136,560 px, 13,860 DCCMVAC) | est 4.64-9.86 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 2,760,921 insns | est 8.63-18.42 ms
- `workflow_mode_b_yuyv_720x480_est`: 101.7 insns/px (35,161,087 insns) | est 110.3-235.3 ms
- `workflow_mode_b_still_16mp_est`: 101.7 insns/px (1,610,859,644 insns) | est 5054-10779 ms
- `grain_fast_hash_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_fast_hash_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_halide_coprime_small`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_halide_coprime_large`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_color_dye_cloud_small`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms
- `grain_color_dye_cloud_large`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms

## 2026-12-11 07:35 — `2a0609d` — Task 5 & 5b: Add bringup SD recipe bundle, window RAM analyzer, and multi-slot cold-boot E2E tests
- `payload_size_bytes`: 48256 B (10.71% of 440 KiB cave)
- `workflow_boot_init`: 661,338 insns | est 2.07-4.41 ms
- `workflow_1btn_iso_dial_tick`: 366 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,395,363 insns (136,560 px, 13,860 DCCMVAC) | est 4.64-9.86 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 2,760,921 insns | est 8.63-18.42 ms
- `workflow_mode_b_yuyv_720x480_est`: 101.7 insns/px (35,161,087 insns) | est 110.3-235.3 ms
- `workflow_mode_b_still_16mp_est`: 101.7 insns/px (1,610,859,644 insns) | est 5054-10779 ms
- `grain_fast_hash_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_fast_hash_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_halide_coprime_small`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_halide_coprime_large`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_color_dye_cloud_small`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms
- `grain_color_dye_cloud_large`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms

## 2026-12-11 07:37 — `8333ddb` — Task 6b: Final lossless perf pass (integer Q16 ISP solver -28%, opaque OSD text -23%)
- `payload_size_bytes`: 48120 B (10.68% of 440 KiB cave)
- `workflow_boot_init`: 661,338 insns | est 2.07-4.41 ms
- `workflow_1btn_iso_dial_tick`: 366 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,071,594 insns (143,041 px, 13,860 DCCMVAC) | est 3.63-7.70 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 1,980,652 insns | est 6.19-13.21 ms
- `workflow_mode_b_yuyv_720x480_est`: 101.7 insns/px (35,161,087 insns) | est 110.3-235.3 ms
- `workflow_mode_b_still_16mp_est`: 101.7 insns/px (1,610,859,644 insns) | est 5054-10779 ms
- `grain_fast_hash_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_fast_hash_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_halide_coprime_small`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_halide_coprime_large`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_color_dye_cloud_small`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms
- `grain_color_dye_cloud_large`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms

## 2026-12-11 07:39 — `8926eb3` — Task 6: Refresh multi-image feature demos, 12-recipe sheet, README, and final firmware build
- `payload_size_bytes`: 48120 B (10.68% of 440 KiB cave)
- `workflow_boot_init`: 661,338 insns | est 2.07-4.41 ms
- `workflow_1btn_iso_dial_tick`: 366 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,071,594 insns (143,041 px, 13,860 DCCMVAC) | est 3.63-7.70 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 1,980,652 insns | est 6.19-13.21 ms
- `workflow_mode_b_yuyv_720x480_est`: 101.7 insns/px (35,161,087 insns) | est 110.3-235.3 ms
- `workflow_mode_b_still_16mp_est`: 101.7 insns/px (1,610,859,644 insns) | est 5054-10779 ms
- `grain_fast_hash_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_fast_hash_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_halide_coprime_small`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_halide_coprime_large`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_color_dye_cloud_small`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms
- `grain_color_dye_cloud_large`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms

## 2026-12-11 08:08 — `cf175d5` — Upgrade demo to 3-scene RAW walkthrough with pro-graded natural & stylistic showcase grid
- `payload_size_bytes`: 48120 B (10.68% of 440 KiB cave)
- `workflow_boot_init`: 661,338 insns | est 2.07-4.41 ms
- `workflow_1btn_iso_dial_tick`: 366 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,071,594 insns (143,041 px, 13,860 DCCMVAC) | est 3.63-7.70 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 1,980,652 insns | est 6.19-13.21 ms
- `workflow_mode_b_yuyv_720x480_est`: 101.7 insns/px (35,161,087 insns) | est 110.3-235.3 ms
- `workflow_mode_b_still_16mp_est`: 101.7 insns/px (1,610,859,644 insns) | est 5054-10779 ms
- `grain_fast_hash_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_fast_hash_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_halide_coprime_small`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_halide_coprime_large`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_color_dye_cloud_small`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms
- `grain_color_dye_cloud_large`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms

## 2026-12-11 08:12 — `aa82ad1` — Add all-5 film grain showcase and In-Camera Live View vs Final Capture comparison to README
- `payload_size_bytes`: 48120 B (10.68% of 440 KiB cave)
- `workflow_boot_init`: 661,338 insns | est 2.07-4.41 ms
- `workflow_1btn_iso_dial_tick`: 366 insns | est 0.0011-0.0024 ms
- `workflow_hud_render_720x480`: 1,071,594 insns (143,041 px, 13,860 DCCMVAC) | est 3.63-7.70 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 1,980,652 insns | est 6.19-13.21 ms
- `workflow_mode_b_yuyv_720x480_est`: 101.7 insns/px (35,161,087 insns) | est 110.3-235.3 ms
- `workflow_mode_b_still_16mp_est`: 101.7 insns/px (1,610,859,644 insns) | est 5054-10779 ms
- `grain_fast_hash_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_fast_hash_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_halide_coprime_small`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_halide_coprime_large`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_color_dye_cloud_small`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms
- `grain_color_dye_cloud_large`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms

## 2026-12-11 20:17 — `eed4b17` — Add Touch-AF focus point reticle, 95% IRE highlight zebras, 1-click Reset Sliders, and custom slot naming
- `payload_size_bytes`: 49008 B (10.88% of 440 KiB cave)
- `workflow_boot_init`: 661,699 insns | est 2.07-4.41 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,129,129 insns (146,544 px, 16,290 DCCMVAC) | est 3.85-8.18 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 1,980,652 insns | est 6.19-13.21 ms
- `workflow_mode_b_yuyv_720x480_est`: 101.7 insns/px (35,161,087 insns) | est 110.3-235.3 ms
- `workflow_mode_b_still_16mp_est`: 101.7 insns/px (1,610,859,644 insns) | est 5054-10779 ms
- `grain_fast_hash_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_fast_hash_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_halide_coprime_small`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_halide_coprime_large`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_color_dye_cloud_small`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms
- `grain_color_dye_cloud_large`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms

## 2026-12-11 20:20 — `e268fa1` — Add Ghidra RAM struct map, batch LUT validator/packager, and updated AF/ZEB/RST HUD stills
- `payload_size_bytes`: 49008 B (10.88% of 440 KiB cave)
- `workflow_boot_init`: 661,699 insns | est 2.07-4.41 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,129,129 insns (146,544 px, 16,290 DCCMVAC) | est 3.85-8.18 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 1,980,652 insns | est 6.19-13.21 ms
- `workflow_mode_b_yuyv_720x480_est`: 101.7 insns/px (35,161,087 insns) | est 110.3-235.3 ms
- `workflow_mode_b_still_16mp_est`: 101.7 insns/px (1,610,859,644 insns) | est 5054-10779 ms
- `grain_fast_hash_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_fast_hash_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_halide_coprime_small`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_halide_coprime_large`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_color_dye_cloud_small`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms
- `grain_color_dye_cloud_large`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms

## 2026-12-11 22:11 — `94e014c` — Add Lean 4 bv_decide proofs, cargo-anneal scaffold, and Z3 CEGIS superoptimizer
- `payload_size_bytes`: 49008 B (10.88% of 440 KiB cave)
- `workflow_boot_init`: 661,699 insns | est 2.07-4.41 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,129,129 insns (146,544 px, 16,290 DCCMVAC) | est 3.85-8.18 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 1,980,652 insns | est 6.19-13.21 ms
- `workflow_mode_b_yuyv_720x480_est`: 101.7 insns/px (35,161,087 insns) | est 110.3-235.3 ms
- `workflow_mode_b_still_16mp_est`: 101.7 insns/px (1,610,859,644 insns) | est 5054-10779 ms
- `grain_fast_hash_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_fast_hash_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_halide_coprime_small`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_halide_coprime_large`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_color_dye_cloud_small`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms
- `grain_color_dye_cloud_large`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms

## 2026-12-11 22:17 — `bb5104e` — Optimize Mode B YUYV with Lean-proven branchless tetrahedron and fused 2-px NEON RGB->YUYV
- `payload_size_bytes`: 48840 B (10.84% of 440 KiB cave)
- `workflow_boot_init`: 661,699 insns | est 2.07-4.41 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,129,129 insns (146,544 px, 16,290 DCCMVAC) | est 3.85-8.18 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 1,980,652 insns | est 6.19-13.21 ms
- `workflow_mode_b_yuyv_720x480_est`: 97.9 insns/px (33,841,800 insns) | est 106.2-226.5 ms
- `workflow_mode_b_still_16mp_est`: 97.9 insns/px (1,550,418,198 insns) | est 4865-10376 ms
- `grain_fast_hash_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_fast_hash_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_organic_halide_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_small`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_blue_noise_large`: 4.8 insns/px | 720x480: 5.6-11.8 ms | 16MP: 256-543 ms
- `grain_halide_coprime_small`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_halide_coprime_large`: 9.2 insns/px | 720x480: 10.4-22.1 ms | 16MP: 477-1014 ms
- `grain_color_dye_cloud_small`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms
- `grain_color_dye_cloud_large`: 15.7 insns/px | 720x480: 17.3-36.9 ms | 16MP: 795-1693 ms

## 2026-12-11 22:19 — `41e1f72` — Unroll all 5 ARMv7-A NEON grain kernels to 16-px Q-register blocks (4.0 / 7.9 / 13.6 insns/px)
- `payload_size_bytes`: 49416 B (10.97% of 440 KiB cave)
- `workflow_boot_init`: 661,699 insns | est 2.07-4.41 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,129,129 insns (146,544 px, 16,290 DCCMVAC) | est 3.85-8.18 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 1,980,652 insns | est 6.19-13.21 ms
- `workflow_mode_b_yuyv_720x480_est`: 97.9 insns/px (33,841,800 insns) | est 106.2-226.5 ms
- `workflow_mode_b_still_16mp_est`: 97.9 insns/px (1,550,418,198 insns) | est 4865-10376 ms
- `grain_fast_hash_small`: 4.0 insns/px | 720x480: 4.8-10.2 ms | 16MP: 219-465 ms
- `grain_fast_hash_large`: 4.0 insns/px | 720x480: 4.8-10.2 ms | 16MP: 219-465 ms
- `grain_organic_halide_small`: 4.0 insns/px | 720x480: 4.8-10.2 ms | 16MP: 219-465 ms
- `grain_organic_halide_large`: 4.0 insns/px | 720x480: 4.8-10.2 ms | 16MP: 219-465 ms
- `grain_blue_noise_small`: 4.0 insns/px | 720x480: 4.8-10.2 ms | 16MP: 219-465 ms
- `grain_blue_noise_large`: 4.0 insns/px | 720x480: 4.8-10.2 ms | 16MP: 219-465 ms
- `grain_halide_coprime_small`: 7.9 insns/px | 720x480: 9.0-19.0 ms | 16MP: 410-872 ms
- `grain_halide_coprime_large`: 7.9 insns/px | 720x480: 9.0-19.0 ms | 16MP: 410-872 ms
- `grain_color_dye_cloud_small`: 13.6 insns/px | 720x480: 15.1-32.1 ms | 16MP: 691-1472 ms
- `grain_color_dye_cloud_large`: 13.6 insns/px | 720x480: 15.1-32.1 ms | 16MP: 691-1472 ms

## 2026-12-11 22:20 — `18df2a2` — Document formal verification + Z3 CEGIS superoptimization strategy and updated ARMv7 metrics
- `payload_size_bytes`: 49416 B (10.97% of 440 KiB cave)
- `workflow_boot_init`: 661,699 insns | est 2.07-4.41 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,129,129 insns (146,544 px, 16,290 DCCMVAC) | est 3.85-8.18 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 1,980,652 insns | est 6.19-13.21 ms
- `workflow_mode_b_yuyv_720x480_est`: 97.9 insns/px (33,841,800 insns) | est 106.2-226.5 ms
- `workflow_mode_b_still_16mp_est`: 97.9 insns/px (1,550,418,198 insns) | est 4865-10376 ms
- `grain_fast_hash_small`: 4.0 insns/px | 720x480: 4.8-10.2 ms | 16MP: 219-465 ms
- `grain_fast_hash_large`: 4.0 insns/px | 720x480: 4.8-10.2 ms | 16MP: 219-465 ms
- `grain_organic_halide_small`: 4.0 insns/px | 720x480: 4.8-10.2 ms | 16MP: 219-465 ms
- `grain_organic_halide_large`: 4.0 insns/px | 720x480: 4.8-10.2 ms | 16MP: 219-465 ms
- `grain_blue_noise_small`: 4.0 insns/px | 720x480: 4.8-10.2 ms | 16MP: 219-465 ms
- `grain_blue_noise_large`: 4.0 insns/px | 720x480: 4.8-10.2 ms | 16MP: 219-465 ms
- `grain_halide_coprime_small`: 7.9 insns/px | 720x480: 9.0-19.0 ms | 16MP: 410-872 ms
- `grain_halide_coprime_large`: 7.9 insns/px | 720x480: 9.0-19.0 ms | 16MP: 410-872 ms
- `grain_color_dye_cloud_small`: 13.6 insns/px | 720x480: 15.1-32.1 ms | 16MP: 691-1472 ms
- `grain_color_dye_cloud_large`: 13.6 insns/px | 720x480: 15.1-32.1 ms | 16MP: 691-1472 ms

## 2026-12-11 22:44 — `1dc9fd9` — Superopt: Pre-double GRAIN_CACHE rows to eliminate per-scanline memcpy (2.5 / 3.6 / 5.4 insns/px)
- `payload_size_bytes`: 49256 B (10.93% of 440 KiB cave)
- `workflow_boot_init`: 661,699 insns | est 2.07-4.41 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,129,129 insns (146,544 px, 16,290 DCCMVAC) | est 3.85-8.18 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 132,367 insns | est 0.418-0.892 ms
- `workflow_slider_rebake_33_and_solve`: 1,980,652 insns | est 6.19-13.21 ms
- `workflow_mode_b_yuyv_720x480_est`: 97.9 insns/px (33,841,800 insns) | est 106.2-226.5 ms
- `workflow_mode_b_still_16mp_est`: 97.9 insns/px (1,550,418,198 insns) | est 4865-10376 ms
- `grain_fast_hash_small`: 2.5 insns/px | 720x480: 3.1-6.5 ms | 16MP: 142-299 ms
- `grain_fast_hash_large`: 2.5 insns/px | 720x480: 3.1-6.5 ms | 16MP: 142-299 ms
- `grain_organic_halide_small`: 2.5 insns/px | 720x480: 3.1-6.5 ms | 16MP: 142-299 ms
- `grain_organic_halide_large`: 2.5 insns/px | 720x480: 3.1-6.5 ms | 16MP: 142-299 ms
- `grain_blue_noise_small`: 2.5 insns/px | 720x480: 3.1-6.5 ms | 16MP: 142-299 ms
- `grain_blue_noise_large`: 2.5 insns/px | 720x480: 3.1-6.5 ms | 16MP: 142-299 ms
- `grain_halide_coprime_small`: 3.6 insns/px | 720x480: 4.3-9.1 ms | 16MP: 196-416 ms
- `grain_halide_coprime_large`: 3.6 insns/px | 720x480: 4.3-9.1 ms | 16MP: 196-416 ms
- `grain_color_dye_cloud_small`: 5.4 insns/px | 720x480: 6.2-13.3 ms | 16MP: 286-608 ms
- `grain_color_dye_cloud_large`: 5.4 insns/px | 720x480: 6.2-13.3 ms | 16MP: 286-608 ms

## 2026-12-11 22:45 — `dc0102e` — Superopt: Eliminate software divisions in init_identity and apply_fast_slider_preview (-55.4% slider preview)
- `payload_size_bytes`: 49328 B (10.95% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,129,123 insns (146,544 px, 16,290 DCCMVAC) | est 3.85-8.18 ms
- `workflow_isp_lut_upload_10x10x10`: 31,008 insns (236 DCCMVAC) | est 0.102-0.216 ms
- `workflow_slider_preview_10_fast`: 59,078 insns | est 0.189-0.403 ms
- `workflow_slider_rebake_33_and_solve`: 1,980,646 insns | est 6.19-13.21 ms
- `workflow_mode_b_yuyv_720x480_est`: 97.9 insns/px (33,839,775 insns) | est 106.2-226.5 ms
- `workflow_mode_b_still_16mp_est`: 97.9 insns/px (1,550,325,425 insns) | est 4865-10375 ms
- `grain_fast_hash_small`: 2.5 insns/px | 720x480: 3.1-6.5 ms | 16MP: 142-299 ms
- `grain_fast_hash_large`: 2.5 insns/px | 720x480: 3.1-6.5 ms | 16MP: 142-299 ms
- `grain_organic_halide_small`: 2.5 insns/px | 720x480: 3.1-6.5 ms | 16MP: 142-299 ms
- `grain_organic_halide_large`: 2.5 insns/px | 720x480: 3.1-6.5 ms | 16MP: 142-299 ms
- `grain_blue_noise_small`: 2.5 insns/px | 720x480: 3.1-6.5 ms | 16MP: 142-299 ms
- `grain_blue_noise_large`: 2.5 insns/px | 720x480: 3.1-6.5 ms | 16MP: 142-299 ms
- `grain_halide_coprime_small`: 3.6 insns/px | 720x480: 4.3-9.1 ms | 16MP: 196-416 ms
- `grain_halide_coprime_large`: 3.6 insns/px | 720x480: 4.3-9.1 ms | 16MP: 196-416 ms
- `grain_color_dye_cloud_small`: 5.4 insns/px | 720x480: 6.2-13.3 ms | 16MP: 286-608 ms
- `grain_color_dye_cloud_large`: 5.4 insns/px | 720x480: 6.2-13.3 ms | 16MP: 286-608 ms

## 2026-12-11 22:46 — `358fa32` — Superopt: 4x unrolled DCCMVAC, 16-px NEON OSD fill, and pointer-walk fill_contiguous (-5.8% HUD)
- `payload_size_bytes`: 49392 B (10.96% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 1,979,885 insns | est 6.19-13.21 ms
- `workflow_mode_b_yuyv_720x480_est`: 97.7 insns/px (33,770,587 insns) | est 106.0-226.0 ms
- `workflow_mode_b_still_16mp_est`: 97.7 insns/px (1,547,155,689 insns) | est 4855-10354 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms
- `grain_color_dye_cloud_large`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms

## 2026-12-11 22:47 — `b60f88e` — Superopt: Vectorize 33^3 bake_working_lut fast path with 4-entry NEON vld3/vst3 (-59.1% rebake)
- `payload_size_bytes`: 49696 B (11.03% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 809,586 insns | est 2.53-5.41 ms
- `workflow_mode_b_yuyv_720x480_est`: 97.7 insns/px (33,770,587 insns) | est 106.0-226.0 ms
- `workflow_mode_b_still_16mp_est`: 97.7 insns/px (1,547,155,689 insns) | est 4855-10354 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms
- `grain_color_dye_cloud_large`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms

## 2026-12-11 22:48 — `50100ac` — Superopt: Hoist 64-bit reciprocal multiplies in HybridIspLut::solve_from_33 (-27.5%, 586k insns total)
- `payload_size_bytes`: 49792 B (11.05% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 586,840 insns | est 1.84-3.92 ms
- `workflow_mode_b_yuyv_720x480_est`: 97.7 insns/px (33,770,587 insns) | est 106.0-226.0 ms
- `workflow_mode_b_still_16mp_est`: 97.7 insns/px (1,547,155,689 insns) | est 4855-10354 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms
- `grain_color_dye_cloud_large`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms

## 2026-12-11 22:50 — `48f7ea9` — Add verified_kernels.rs for cargo-anneal request, GitHub Actions CI, and full-firmware NEON ABI audit
- `payload_size_bytes`: 49792 B (11.05% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 586,840 insns | est 1.84-3.92 ms
- `workflow_mode_b_yuyv_720x480_est`: 97.7 insns/px (33,770,587 insns) | est 106.0-226.0 ms
- `workflow_mode_b_still_16mp_est`: 97.7 insns/px (1,547,155,689 insns) | est 4855-10354 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms
- `grain_color_dye_cloud_large`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms

## 2026-12-11 22:51 — `7afab11` — Superopt: Packed-stride 3-comparison branchless tetrahedron sort (-9.7% Mode B YUYV, 88.2 insns/px)
- `payload_size_bytes`: 49680 B (11.03% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 586,840 insns | est 1.84-3.92 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms
- `grain_color_dye_cloud_large`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms

## 2026-12-11 22:52 — `5fbf59a` — Document per-commit super-optimization results and Anneal Rosetta integrity finding
- `payload_size_bytes`: 49680 B (11.03% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 586,840 insns | est 1.84-3.92 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms
- `grain_color_dye_cloud_large`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms

## 2026-12-12 09:21 — `5fbf59a` (pre-commit; staged: README.md, perf_bench.py)
- `payload_size_bytes`: 49680 B (11.03% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 586,840 insns | est 1.84-3.92 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms
- `grain_color_dye_cloud_large`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms

## 2026-12-12 09:53 — `cdedd3d` (pre-commit; staged: formal-verify.yml, Proof.lean, Spec.lean)
- `payload_size_bytes`: 49680 B (11.03% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 586,840 insns | est 1.84-3.92 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms
- `grain_color_dye_cloud_large`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms

## 2026-12-12 09:58 — `36cfbbb` (pre-commit; staged: formal-verify.yml)
- `payload_size_bytes`: 49680 B (11.03% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 586,840 insns | est 1.84-3.92 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms
- `grain_color_dye_cloud_large`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms

## 2026-12-12 10:00 — `82ad470` (pre-commit; staged: formal-verify.yml)
- `payload_size_bytes`: 49680 B (11.03% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 586,840 insns | est 1.84-3.92 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms
- `grain_color_dye_cloud_large`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms

## 2026-12-12 10:02 — `7e837f9` (pre-commit; staged: cube.rs)
- `payload_size_bytes`: 49680 B (11.03% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 586,840 insns | est 1.84-3.92 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms
- `grain_color_dye_cloud_large`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms

## 2026-12-12 10:07 — `0fa5bba` (pre-commit; staged: pipeline.rs)
- `payload_size_bytes`: 49728 B (11.04% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 592,418 insns | est 1.86-3.96 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms
- `grain_color_dye_cloud_large`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms

## 2026-12-12 10:09 — `f82b53e` (pre-commit; staged: formal-verify.yml)
- `payload_size_bytes`: 49728 B (11.04% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 592,418 insns | est 1.86-3.96 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms
- `grain_color_dye_cloud_large`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms

## 2026-12-12 10:42 — `ac00e48` (pre-commit; staged: formal-verify.yml, pipeline.rs)
- `payload_size_bytes`: 49728 B (11.04% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 592,418 insns | est 1.86-3.96 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms
- `grain_color_dye_cloud_large`: 5.2 insns/px | 720x480: 6.0-12.8 ms | 16MP: 276-586 ms

## 2026-12-12 10:46 — `cae6c64` (pre-commit; staged: formal-verify.yml, grain.rs, lib.rs, pipeline.rs, +8 more)
- `payload_size_bytes`: 49768 B (11.05% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 589,067 insns | est 1.85-3.94 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 10:49 — `ba1e491` (pre-commit; staged: pipeline.rs, recipes.rs, verified_kernels.rs, Proof.lean)
- `payload_size_bytes`: 49784 B (11.05% of 440 KiB cave)
- `workflow_boot_init`: 639,298 insns | est 2.00-4.26 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 30,247 insns (236 DCCMVAC) | est 0.099-0.211 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 576,801 insns | est 1.81-3.85 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 10:53 — `77a461e` (pre-commit; staged: formal-verify.yml, lib.rs, grain.rs, pipeline.rs, +5 more)
- `payload_size_bytes`: 48992 B (10.87% of 440 KiB cave)
- `workflow_boot_init`: 590,856 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 10:56 — `270cb53` (pre-commit; staged: formal-verify.yml, README.md, VERIFICATION_COVERAGE.md, Proof.lean, +3 more)
- `payload_size_bytes`: 48992 B (10.87% of 440 KiB cave)
- `workflow_boot_init`: 590,856 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 10:59 — `ea0b01e` (pre-commit; staged: lib.rs, 20261212.md)
- `payload_size_bytes`: 48992 B (10.87% of 440 KiB cave)
- `workflow_boot_init`: 590,856 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 11:03 — `06baf2b` (pre-commit; staged: pipeline.rs)
- `payload_size_bytes`: 48992 B (10.87% of 440 KiB cave)
- `workflow_boot_init`: 590,856 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 484 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,063,613 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 11:33 — `5df03dd` (pre-commit; staged: lib.rs, main.rs, input.rs, lib.rs, +5 more)
- `payload_size_bytes`: 55384 B (12.29% of 440 KiB cave)
- `workflow_boot_init`: 590,844 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 488 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,614 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 11:36 — `66ad38a` (pre-commit; staged: main.rs, lib.rs, lib.rs, splash.rs, +3 more)
- `payload_size_bytes`: 55184 B (12.25% of 440 KiB cave)
- `workflow_boot_init`: 590,844 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 488 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,596 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 11:40 — `ab7e9a2` (pre-commit; staged: main.rs, lib.rs, lib.rs, splash.rs, +5 more)
- `payload_size_bytes`: 55524 B (12.32% of 440 KiB cave)
- `workflow_boot_init`: 590,598 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 493 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,636 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 11:53 — `de24b77` (pre-commit; staged: formal-verify.yml, pipeline.rs, verified_kernels.rs, lib.rs, +7 more)
- `payload_size_bytes`: 55644 B (12.35% of 440 KiB cave)
- `workflow_boot_init`: 590,598 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,636 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 11:53 — `4e43014` (pre-commit; staged: formal-verify.yml)
- `payload_size_bytes`: 55644 B (12.35% of 440 KiB cave)
- `workflow_boot_init`: 590,598 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,636 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 11:55 — `4d3a9c4` (pre-commit; staged: verified_ui_kernels.rs)
- `payload_size_bytes`: 55644 B (12.35% of 440 KiB cave)
- `workflow_boot_init`: 590,598 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,636 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 11:57 — `aa433a6` (pre-commit; staged: verified_ui_kernels.rs)
- `payload_size_bytes`: 55636 B (12.35% of 440 KiB cave)
- `workflow_boot_init`: 590,598 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,636 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 11:59 — `e34a05a` (pre-commit; staged: verified_ui_kernels.rs)
- `payload_size_bytes`: 55644 B (12.35% of 440 KiB cave)
- `workflow_boot_init`: 590,598 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,636 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 12:01 — `96d0f13` (pre-commit; staged: verified_ui_kernels.rs)
- `payload_size_bytes`: 55652 B (12.35% of 440 KiB cave)
- `workflow_boot_init`: 590,598 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,636 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 12:04 — `33127b0` (pre-commit; staged: verified_ui_kernels.rs)
- `payload_size_bytes`: 55652 B (12.35% of 440 KiB cave)
- `workflow_boot_init`: 590,598 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,636 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 13:17 — `ce0dc99` (pre-commit; staged: lib.rs, VERIFICATION_COVERAGE.md, 20261212.md)
- `payload_size_bytes`: 55652 B (12.35% of 440 KiB cave)
- `workflow_boot_init`: 590,598 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,636 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 13:19 — `fa8002d` (pre-commit; staged: formal-verify.yml, VERIFICATION_COVERAGE.md, Proof.lean, Spec.lean, +8 more)
- `payload_size_bytes`: 55652 B (12.35% of 440 KiB cave)
- `workflow_boot_init`: 590,598 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,636 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 13:31 — `1ac24b9` (pre-commit; staged: Cargo.lock, README.md, lib.rs, main.rs, +21 more)
- `payload_size_bytes`: 56172 B (12.47% of 440 KiB cave)
- `workflow_boot_init`: 590,601 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,642 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 13:38 — `4c3c6d0` (pre-commit; staged: README.md)
- `payload_size_bytes`: 56172 B (12.47% of 440 KiB cave)
- `workflow_boot_init`: 590,601 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,642 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 14:09 — `7ab2974` (pre-commit; staged: README.md, harness.rs, main.rs, raw.rs, +2 more)
- `payload_size_bytes`: 56172 B (12.47% of 440 KiB cave)
- `workflow_boot_init`: 590,601 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 496 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,642 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 14:46 — `eebe090` (pre-commit; staged: README.md, lib.rs, main.rs, glitch.rs, +10 more)
- `payload_size_bytes`: 57000 B (12.65% of 440 KiB cave)
- `workflow_boot_init`: 590,434 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 488 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,631 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 567,116 insns | est 1.78-3.79 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 14:53 — `1ae5202` (pre-commit; staged: README.md, lib.rs, glitch.rs, lib.rs, +9 more)
- `payload_size_bytes`: 60220 B (13.37% of 440 KiB cave)
- `workflow_boot_init`: 590,791 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 489 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,652 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 563,882 insns | est 1.77-3.77 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 14:54 — `231a7a6` (pre-commit; staged: AGENTS.md, README.md)
- `payload_size_bytes`: 60220 B (13.37% of 440 KiB cave)
- `workflow_boot_init`: 590,791 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 489 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,652 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 563,882 insns | est 1.77-3.77 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 14:56 — `90b9525` (pre-commit; staged: README.md)
- `payload_size_bytes`: 60220 B (13.37% of 440 KiB cave)
- `workflow_boot_init`: 590,791 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 489 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,652 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 563,882 insns | est 1.77-3.77 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 15:22 — `1e01401` (pre-commit; staged: harness.rs, main.rs, recipes_12_sheet.png, styles_showcase_grid.png)
- `payload_size_bytes`: 60220 B (13.37% of 440 KiB cave)
- `workflow_boot_init`: 590,791 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 489 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,063,652 insns (146,544 px, 16,290 DCCMVAC) | est 3.65-7.74 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 563,882 insns | est 1.77-3.77 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 17:27 — `ac09cfe` (pre-commit; staged: lib.rs, lib.rs, pipeline.rs, harness.rs, +7 more)
- `payload_size_bytes`: 61876 B (13.73% of 440 KiB cave)
- `workflow_boot_init`: 590,794 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 481 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,051,908 insns (146,382 px, 16,290 DCCMVAC) | est 3.61-7.66 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 563,882 insns | est 1.77-3.77 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 17:31 — `3a06724` (pre-commit; staged: README.md, README.md, aerochrome_3photos_compare.png, cinestill_accuracy_compare.png, +1 more)
- `payload_size_bytes`: 61876 B (13.73% of 440 KiB cave)
- `workflow_boot_init`: 590,794 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 481 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,051,908 insns (146,382 px, 16,290 DCCMVAC) | est 3.61-7.66 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 563,882 insns | est 1.77-3.77 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 17:38 — `dac4b5f` (pre-commit; staged: Cargo.toml, LICENSE, README.md)
- `payload_size_bytes`: 61876 B (13.73% of 440 KiB cave)
- `workflow_boot_init`: 590,794 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 481 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,051,908 insns (146,382 px, 16,290 DCCMVAC) | est 3.61-7.66 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 563,882 insns | est 1.77-3.77 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 18:54 — `7ca8702` (pre-commit; staged: README.md, lib.rs, lib.rs, light_leak.rs, +16 more)
- `payload_size_bytes`: 65644 B (14.57% of 440 KiB cave)
- `workflow_boot_init`: 590,614 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 488 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 1,316,355 insns (185,897 px, 18,090 DCCMVAC) | est 4.48-9.50 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 563,882 insns | est 1.77-3.77 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 19:14 — `24764a7` (pre-commit; staged: README.md, lib.rs, glitch.rs, lib.rs, +13 more)
- `payload_size_bytes`: 67036 B (14.88% of 440 KiB cave)
- `workflow_boot_init`: 591,047 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 480 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,316,351 insns (185,897 px, 18,090 DCCMVAC) | est 4.48-9.50 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 563,882 insns | est 1.77-3.77 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 19:29 — `49fc518` (pre-commit; staged: lib.rs, main.rs, glitch.rs, verified_kernels.rs, +5 more)
- `payload_size_bytes`: 85880 B (19.06% of 440 KiB cave)
- `workflow_boot_init`: 591,047 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 480 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 1,316,351 insns (185,897 px, 18,090 DCCMVAC) | est 4.48-9.50 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 563,882 insns | est 1.77-3.77 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms

## 2026-12-12 19:31 — `146691d` (pre-commit; staged: font_9x18_bold.raw, lib.rs, test_perf_budgets.py, perf_bench.py)
- `payload_size_bytes`: 84280 B (18.71% of 440 KiB cave)
- `workflow_boot_init`: 591,047 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 480 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 563,053 insns (185,897 px, 18,090 DCCMVAC) | est 2.12-4.48 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 563,882 insns | est 1.77-3.77 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `workflow_mode_b17_l1_est`: 201.5 insns/px | 720x480: 218.0-465.0 ms | 16MP: 9987-21304 ms
- `fx_halation_cine800t`: 2081.7 insns/px | 720x480: 2248.7-4797.1 ms
- `fx_light_leak_dual`: 89.5 insns/px | 720x480: 97.1-207.0 ms
- `fx_glitch_bent_cmos`: 59.1 insns/px | 720x480: 64.3-137.1 ms

## 2026-12-12 19:35 — `7d58f31` (pre-commit; staged: README.md, light_leak.rs, pipeline.rs, VERIFICATION_COVERAGE.md, +3 more)
- `payload_size_bytes`: 84088 B (18.66% of 440 KiB cave)
- `workflow_boot_init`: 591,047 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 480 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 563,053 insns (185,897 px, 18,090 DCCMVAC) | est 2.12-4.48 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 563,882 insns | est 1.77-3.77 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `workflow_mode_b17_l1_est`: 183.3 insns/px | 720x480: 198.4-423.2 ms | 16MP: 9089-19388 ms
- `fx_halation_cine800t`: 254.7 insns/px | 720x480: 275.5-587.7 ms
- `fx_light_leak_dual`: 57.6 insns/px | 720x480: 62.6-133.5 ms
- `fx_glitch_bent_cmos`: 59.1 insns/px | 720x480: 64.3-137.1 ms

## 2026-12-12 19:38 — `aa1b5a3` (pre-commit; staged: formal-verify.yml, Proof.lean, Spec.lean, request.json, +4 more)
- `payload_size_bytes`: 84088 B (18.66% of 440 KiB cave)
- `workflow_boot_init`: 591,047 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 480 insns | est 0.0015-0.0032 ms
- `workflow_hud_render_720x480`: 563,053 insns (185,897 px, 18,090 DCCMVAC) | est 2.12-4.48 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 563,882 insns | est 1.77-3.77 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `workflow_mode_b17_l1_est`: 183.3 insns/px | 720x480: 198.4-423.2 ms | 16MP: 9089-19388 ms
- `fx_halation_cine800t`: 254.7 insns/px | 720x480: 275.5-587.7 ms
- `fx_light_leak_dual`: 57.6 insns/px | 720x480: 62.6-133.5 ms
- `fx_glitch_bent_cmos`: 59.1 insns/px | 720x480: 64.3-137.1 ms

## 2026-12-12 20:35 — `5b9703f` (pre-commit; staged: README.md, lib.rs, main.rs, Cargo.toml, +14 more)
- `payload_size_bytes`: 104928 B (23.29% of 440 KiB cave)
- `workflow_boot_init`: 590,793 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 495 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 563,217 insns (185,897 px, 18,090 DCCMVAC) | est 2.12-4.48 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 557,340 insns | est 1.75-3.73 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `workflow_mode_b17_l1_est`: 183.3 insns/px | 720x480: 198.4-423.2 ms | 16MP: 9089-19388 ms
- `fx_halation_cine800t`: 254.7 insns/px | 720x480: 275.5-587.7 ms
- `fx_light_leak_dual`: 57.6 insns/px | 720x480: 62.6-133.5 ms
- `fx_glitch_bent_cmos`: 59.1 insns/px | 720x480: 64.3-137.1 ms

## 2026-12-12 20:39 — `11ac69f` (pre-commit; staged: neural.rs)
- `payload_size_bytes`: 105904 B (23.50% of 440 KiB cave)
- `workflow_boot_init`: 590,793 insns | est 1.85-3.94 ms
- `workflow_1btn_iso_dial_tick`: 495 insns | est 0.0015-0.0033 ms
- `workflow_hud_render_720x480`: 563,217 insns (185,897 px, 18,090 DCCMVAC) | est 2.12-4.48 ms
- `workflow_isp_lut_upload_10x10x10`: 8,318 insns (236 DCCMVAC) | est 0.031-0.065 ms
- `workflow_slider_preview_10_fast`: 58,317 insns | est 0.187-0.398 ms
- `workflow_slider_rebake_33_and_solve`: 557,340 insns | est 1.75-3.73 ms
- `workflow_mode_b_yuyv_720x480_est`: 88.2 insns/px (30,487,387 insns) | est 95.7-204.1 ms
- `workflow_mode_b_still_16mp_est`: 88.2 insns/px (1,396,740,137 insns) | est 4385-9351 ms
- `grain_fast_hash_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_fast_hash_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_organic_halide_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_small`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_blue_noise_large`: 2.3 insns/px | 720x480: 2.9-6.1 ms | 16MP: 132-278 ms
- `grain_halide_coprime_small`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_halide_coprime_large`: 3.4 insns/px | 720x480: 4.1-8.6 ms | 16MP: 186-394 ms
- `grain_color_dye_cloud_small`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `grain_color_dye_cloud_large`: 5.1 insns/px | 720x480: 6.0-12.7 ms | 16MP: 273-580 ms
- `workflow_mode_b17_l1_est`: 183.3 insns/px | 720x480: 198.4-423.2 ms | 16MP: 9089-19388 ms
- `fx_halation_cine800t`: 254.7 insns/px | 720x480: 275.5-587.7 ms
- `fx_light_leak_dual`: 57.6 insns/px | 720x480: 62.6-133.5 ms
- `fx_glitch_bent_cmos`: 59.1 insns/px | 720x480: 64.3-137.1 ms

