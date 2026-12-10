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

