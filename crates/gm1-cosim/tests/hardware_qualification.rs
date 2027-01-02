//! Pure-Rust Dual-CPU (`AM33-2 + Unicorn ARMv7-A`) Hardware Qualification Suite (`gm1-cosim`).
//!
//! Guards every physical-silicon failure mode directly inside `cargo test --workspace`:
//! 1. 128 B UniPhier SSC L2 cache-line masking & cross-CPU writeback false-sharing monitor.
//! 2. Enclosing 60 Hz parent OSD loop (`dirty` + `idle` frames) + real LCD VSYNC ISR (`0x7bc960e2`),
//!    with negative-control reproduction of `8cb0823` 30/60 Hz preview flicker AND live GPIO button
//!    coupling between ARM (`0x331F_ECC0`) and MN103 (`0xB31F_ECC0` / `0xB31F_ED80`).
//! 3. Hardware GIC IRQ `FPEXC = 0` VFP/NEON trap (with negative-control `VPUSH {d8}` trap check) +
//!    all 32 `D0..D31` / `FPSCR` canaries + `iwup_tsk(1)` -> Task 1 `os_tslp_ms` wakeup +
//!    `GrainAlgorithm::Off + GrainStrength::Weak -> OrganicHalide` auto-promotion.
//! 4. True 16 MP (`4592×3448`) + `1440×1080` time-coupled dual-CPU watchdog qualification across
//!    Clean (`0` IPIs, `0` ARM cycles), Date Stamp, `GrainTexture::Paper`, and 5-FX combo — plus
//!    a negative-control watchdog timeout proof (`timed_out == true`, `cnt_21090 == 1`, `YC51 == 0`)
//!    and `UniPhierMemprotFirewall` (`0x9C02_A000`) locked-page write-drop enforcement.

use gm1_cosim::monitors::{CacheCoherencyMonitor, CacheViolation, UniPhierMemprotFirewall};
use gm1_cosim::unicorn::UC_ARM_REG_FPEXC;
use gm1_cosim::{ArtifactPaths, Gm1CosimMachine, GpioButton, OsdFrameInput, StillCaptureJob};
use gm1_hal::ipc_layout;
use gm1_lut::diffusion::{DiffusionGrade, DiffusionProfile};
use gm1_lut::grain_textures::GrainTexture;
use gm1_lut::{DateStampMode, GlitchLayer, GrainAlgorithm, GrainStrength, HalationMode};

#[test]
fn uniphier_128b_l2_monitor_catches_sub128b_flush_and_l2_false_sharing() {
    let mut mon = CacheCoherencyMonitor::new();

    // 1. Sub-128 B clean (`len = 64`) is masked to `0` by UniPhier SSC L2 (`size & !127 == 0`),
    //    leaving dirty lines dirty for MN103/DMA!
    mon.on_arm_mem_access(true, 0x331F_ECC0, 4, 0x002D_4000);
    mon.on_arm_clean_invalidate(0x331F_ECC0, 64);
    mon.check_dma_read("mn103_mbox", 0x331F_ECC0, 64);
    assert_eq!(mon.violations.len(), 1);
    assert!(matches!(
        mon.violations[0],
        CacheViolation::DmaReadDirty { .. }
    ));
    mon.violations.clear();

    // 2. Cross-CPU 128 B L2 writeback false sharing: if MN103 wrote `0x331F_ECE0` on the same
    //    128 B L2 line (`0x331F_EC80..0x331F_ED00`) and ARM flushes `0x331F_EC80` (`len = 128`)
    //    without invalidating first, ARM's stale cache writeback clobbers MN103's uncached write!
    mon.on_arm_mem_access(true, 0x331F_ECC0, 4, 0x002D_4000);
    mon.mark_mn103_write(0x331F_ECE0, 4);
    mon.on_arm_clean_invalidate(0x331F_EC80, 128);
    assert_eq!(mon.violations.len(), 1);
    assert!(matches!(
        mon.violations[0],
        CacheViolation::ArmCleanClobbersMn103L2Subline {
            clobbered_line: 0x331F_ECE0,
            ..
        }
    ));
    mon.violations.clear();

    // 3. Real `ipc_layout`: `INPUT_MBOX` (`0x331F_ECC0`) and `INPUT_WE_HID_LAYER1` (`0x331F_ED80`)
    //    sit on strictly disjoint 128 B UniPhier L2 lines — zero false sharing when ARM flushes!
    mon.on_arm_mem_access(true, ipc_layout::INPUT_MBOX_ARM_BASE, 4, 0x002D_4000);
    mon.mark_mn103_write(ipc_layout::MN103_OSD_STATE_ARM_BASE, 4);
    mon.on_arm_clean_invalidate(ipc_layout::INPUT_MBOX_ARM_BASE & !127, 128);
    mon.check_dma_read("mn103_mbox", ipc_layout::INPUT_MBOX_ARM_BASE, 64);
    assert_eq!(mon.violations, Vec::new());
}

#[test]
fn uniphier_memprot_firewall_key_handshake_and_2mb_page_lock() {
    let mut fw = UniPhierMemprotFirewall::default();
    fw.set_range_locked(0x9380_0000, 0x0020_0000, true);
    assert!(fw.is_locked(0x3380_0000));
    assert!(!fw.check_arm_write(0x3380_0010, 4, 0x002D_8000));
    assert_eq!(fw.violations.len(), 1);
    assert_eq!(fw.violations[0].page_2mb, 28);

    // Valid `0x8114` + `0x1991` key handshake with `CMD_UNLOCK` (`0x5963`) unlocks page 28.
    let mut mmio = fw.export_am33_mmio_page(9);
    mmio[28 * 2..28 * 2 + 2].copy_from_slice(&UniPhierMemprotFirewall::CMD_UNLOCK.to_le_bytes());
    mmio[0x200..0x202].copy_from_slice(&9u16.to_le_bytes());
    mmio[0x240..0x242].copy_from_slice(&UniPhierMemprotFirewall::KEY_COMMIT.to_le_bytes());
    mmio[0x242..0x244].copy_from_slice(&UniPhierMemprotFirewall::KEY_UNLOCK.to_le_bytes());
    let rep = fw.apply_am33_mmio_dump(&mmio, 9);
    assert_eq!(rep.unlocked_pages, vec![28]);
    assert!(!fw.is_locked(0x3380_0000));
}

#[test]
fn parent_60hz_osd_loop_reproduces_8cb0823_flicker_and_proves_zero_flicker_across_all_modes() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot dual-CPU machine");

    // A. Negative control (`unhook_clut_hide_negative_control = true`, replicating commit 8cb0823):
    //    MUST reproduce the exact 30/60 Hz `0x0000 <-> 0x0080` Plane 2 strobe across dirty/idle frames!
    let neg_frames = [true, false, true, false].map(|dirty| OsdFrameInput {
        shell_override: Some(1),
        dirty_ec1c: dirty,
        disp_mode: 0,
        playback: false,
        stock_menu_hide: 0,
    });
    let neg_trace = mach
        .run_parent_osd_60hz_sequence(&neg_frames, true)
        .expect("negative-control parent OSD sequence");
    let neg_p2: Vec<u16> = neg_trace.iter().map(|t| t.hw_plane2_histo_6e42).collect();
    assert_eq!(
        neg_p2,
        vec![0x0000, 0x0080, 0x0000, 0x0080],
        "Unhooked 0x7bd5c17c negative control MUST reproduce 0x0000 <-> 0x0080 dirty/idle strobe!"
    );

    // B. Hooked production firmware across Splash (3), Quick HUD (2), Q.MENU (1), Stock Live View (0),
    //    DISP-off (`disp_mode = 1`), and Playback (`playback = true`) — including live ARM GPIO presses
    //    flushing `0x331F_ECC0` to prove zero 128 B L2 writeback clobber on `we_hid` (`0x331F_ED80`)!
    let mut frames = Vec::new();
    for &shell in &[3u32, 2, 1] {
        for &dirty in &[false, true, false, true] {
            frames.push(OsdFrameInput {
                shell_override: Some(shell),
                dirty_ec1c: dirty,
                disp_mode: 0,
                playback: false,
                stock_menu_hide: 0,
            });
        }
    }
    // Return to Stock Live View (`shell = 0`) starting on an IDLE tick, then dirty tick:
    frames.push(OsdFrameInput {
        shell_override: Some(0),
        dirty_ec1c: false,
        disp_mode: 0,
        playback: false,
        stock_menu_hide: 0,
    });
    frames.push(OsdFrameInput {
        shell_override: Some(0),
        dirty_ec1c: true,
        disp_mode: 0,
        playback: false,
        stock_menu_hide: 0,
    });
    // Quick HUD -> exit into Stock DISP-off (`disp_mode = 1`) must preserve `EC0C = 1`:
    frames.push(OsdFrameInput {
        shell_override: Some(2),
        dirty_ec1c: true,
        disp_mode: 1,
        playback: false,
        stock_menu_hide: 0,
    });
    frames.push(OsdFrameInput {
        shell_override: Some(0),
        dirty_ec1c: true,
        disp_mode: 1,
        playback: false,
        stock_menu_hide: 0,
    });
    // Playback (`0x7092_EBD4 == 1`) keeps stock Playback histogram visible (`0x0080`):
    frames.push(OsdFrameInput {
        shell_override: Some(1),
        dirty_ec1c: true,
        disp_mode: 0,
        playback: true,
        stock_menu_hide: 0,
    });

    let trace = mach
        .run_parent_osd_60hz_sequence(&frames, false)
        .expect("hooked parent OSD sequence");
    assert!(
        trace.iter().all(|t| t.hw_plane6_rgba_6d96 == 0x0080),
        "Plane 6 RGBA UI (0x9C01_6D96) must remain 0x0080 across every frame!"
    );
    assert_eq!(
        trace[..12]
            .iter()
            .map(|t| t.hw_plane2_histo_6e42)
            .collect::<Vec<_>>(),
        vec![0x0000; 12],
        "Plane 2 Live Histogram (0x9C01_6E42) must stay 0x0000 across ALL 12 dirty & idle UI frames!"
    );
    assert_eq!(
        (trace[12].hw_plane2_histo_6e42, trace[12].we_hid_layer1),
        (0x0080, 0),
        "Stock Live View must restore Plane 2 (0x0080) and clear we_hid immediately even on an idle tick!"
    );
    assert_eq!(trace[13].hw_plane2_histo_6e42, 0x0080);
    assert_eq!(
        (
            trace[15].hw_plane2_histo_6e42,
            trace[15].ec0c_hide_flag,
            trace[15].we_hid_layer1
        ),
        (0x0000, 1, 0),
        "Exiting Quick HUD into Stock DISP-off (disp_mode=1) must keep Plane 2 hidden!"
    );
    assert_eq!(
        trace[16].hw_plane2_histo_6e42, 0x0080,
        "Playback mode must preserve stock Playback histogram!"
    );

    // Live cross-CPU GPIO button press (`Q.MENU` opens shell, `DISP` closes) + 60 Hz OSD ticks:
    // proves ARM flushing `INPUT_MBOX` (`0x331F_ECC0`) NEVER clobbers `we_hid` (`0x331F_ED80`)!
    let open = mach
        .press_gpio_button(GpioButton::QMenu)
        .expect("press qmenu");
    assert_eq!(open.shell_active, 1);
    let live_ui = mach
        .run_parent_osd_60hz_sequence(
            &[
                OsdFrameInput {
                    shell_override: None,
                    dirty_ec1c: true,
                    disp_mode: 0,
                    playback: false,
                    stock_menu_hide: 0,
                },
                OsdFrameInput {
                    shell_override: None,
                    dirty_ec1c: false,
                    disp_mode: 0,
                    playback: false,
                    stock_menu_hide: 0,
                },
            ],
            false,
        )
        .expect("live shell OSD frames");
    assert_eq!(live_ui[0].hw_plane2_histo_6e42, 0x0000);
    assert_eq!(live_ui[1].hw_plane2_histo_6e42, 0x0000);
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn gic_irq_fpexc_zero_vfp_trap_negative_control_and_uitron_iwup_tslp_task1_wakeup() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot dual-CPU machine");

    // 1. Negative control: prove `ArmUnicorn` with `FPEXC = 0` immediately traps on a single
    //    `VPUSH {d8}` (`0xED2D_8B02`) + `BX LR` (`0xE12F_FF1E`) stub!
    let vfp_trap_stub = 0x005F_FD00u32;
    mach.arm
        .write_u32(vfp_trap_stub as u64, 0xED2D_8B02)
        .unwrap();
    mach.arm
        .write_u32((vfp_trap_stub + 4) as u64, 0xE12F_FF1E)
        .unwrap();
    mach.arm.reg_write_u32(UC_ARM_REG_FPEXC, 0).unwrap();
    let trap_res = mach.call_arm(vfp_trap_stub, 0, 0, 0, 0);
    mach.arm
        .reg_write_u32(UC_ARM_REG_FPEXC, 0x4000_0000)
        .unwrap();
    assert!(
        trap_res.is_err(),
        "FPEXC=0 negative control MUST trap on VFP/NEON instruction VPUSH {{d8}}!"
    );

    // 2. Configure Slot 0 using TYPED Rust `StormConfig` (zero raw byte offsets!):
    //    - `GrainAlgorithm::Off` + `GrainStrength::Weak` (tests auto-promotion to `OrganicHalide`!)
    //    - `DateStampMode::Quartz90s` (`'27 01 01`)
    mach.mutate_storm_config(|cfg| {
        cfg.slots[0].params.grain_algo = GrainAlgorithm::Off;
        cfg.slots[0].params.grain_strength = GrainStrength::Weak;
        cfg.slots[0].params.date_stamp = DateStampMode::Quartz90s;
    })
    .expect("mutate StormConfig");
    mach.set_rtc_date(27, 1, 1, 22, 30).expect("set RTC date");

    // 3a. 160x120 EXIF thumbnail (`width < 1000`) MUST bypass ARM grading automatically!
    let thumb_job = StillCaptureJob {
        src_y_mn103: 0x9380_0000,
        src_uv_mn103: 0,
        width: 160,
        height: 120,
        y_stride: 160,
        uv_stride: 0,
        format: 1,
        msg_id: 0xF806_0040,
        lock_firewall: false,
        bypass_mn103_hook: false,
        watchdog_outer_override: None,
    };
    assert!(
        mach.capture_still_realistic(&thumb_job)
            .expect("thumbnail check")
            .bypassed_arm,
        "160x120 EXIF thumbnail (width < 1000) must bypass ARM!"
    );

    // 3b. Run full dual-CPU realistic capture on a `1024×128` `format == 1` line-interleaved YUV422 job:
    //     executes stock `0x00024028` GIC IRQ with `FPEXC = 0` + 32 `D0..D31` canaries -> `iwup_tsk(1)` ->
    //     Task 1 `os_tslp_ms` wakeup -> `grade_still_nv16` -> `"STR1"` -> AM33-2 `0x7bd30807`!
    let job = StillCaptureJob {
        src_y_mn103: 0x9380_0000,
        src_uv_mn103: 0,
        width: 1024,
        height: 128,
        y_stride: 1024,
        uv_stride: 0,
        format: 1,
        msg_id: 0xF806_0040,
        lock_firewall: false,
        bypass_mn103_hook: false,
        watchdog_outer_override: None,
    };
    mach.seed_still_planes(&job, false).expect("seed planes");
    let before = mach
        .arm
        .mem_read(0x3380_0000, 1024 * 128 * 2)
        .expect("read before");

    let rep = mach
        .capture_still_realistic(&job)
        .expect("realistic dual-CPU capture");
    assert!(!rep.bypassed_arm);
    assert!(!rep.timed_out);
    assert_eq!(rep.iwup_calls, vec![1], "GIC IRQ must call iwup_tsk(1)");
    assert!(
        !rep.tslp_calls.is_empty(),
        "Task 1 must sleep via os_tslp_ms"
    );
    assert_eq!(rep.done_magic, 0x5354_5231);
    assert_eq!(rep.arm_status, 0);
    assert_eq!(
        rep.stages_mask,
        (1 << 5) | (1 << 8),
        "GrainAlgorithm::Off + GrainStrength::Weak MUST auto-promote to OrganicHalide (1<<5) + DateStamp (1<<8)!"
    );

    let after = mach
        .arm
        .mem_read(0x3380_0000, 1024 * 128 * 2)
        .expect("read after");
    let top_y_changed = (0..32usize)
        .flat_map(|r| (0..1024usize).map(move |x| r * 2048 + x))
        .filter(|&i| after[i] != before[i])
        .count();
    assert!(
        top_y_changed > 500,
        "Auto-promoted OrganicHalide grain must texture top Y rows (changed={top_y_changed})"
    );
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn true_16mp_4592x3448_time_coupled_watchdog_all_fx_and_timeout_negative_control() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot dual-CPU machine");
    mach.set_rtc_date(27, 1, 1, 22, 30).expect("set RTC");

    // 1. Clean shot (`STILL_FX_ACTIVE == 0`): zero-lag hardware bypass (`0` IPIs, `0` ARM instructions)!
    let clean_job = StillCaptureJob::true_16mp_nv16();
    let rep_clean = mach
        .capture_still_realistic(&clean_job)
        .expect("clean 16 MP shot");
    assert!(
        rep_clean.bypassed_arm,
        "Clean shot must bypass ARM with 0 IPIs!"
    );
    assert_eq!(rep_clean.arm_insns, 0);

    // 2. True 16 MP (`4592×3448`) Date-Stamp-only (`Quartz90s`) + `1440×1080` screennail:
    mach.mutate_storm_config(|cfg| {
        cfg.slots[0].params.date_stamp = DateStampMode::Quartz90s;
    })
    .expect("enable Quartz90s");
    mach.seed_still_planes(&clean_job, false)
        .expect("seed 16 MP planes");
    let rep_stamp = mach
        .capture_still_realistic(&clean_job)
        .expect("true 16 MP Date Stamp capture");
    assert!(!rep_stamp.timed_out, "16 MP Date Stamp timed out!");
    assert_eq!(rep_stamp.done_magic, 0x5354_5231);
    assert_eq!(rep_stamp.stages_mask, 1 << 8);
    eprintln!(
        "[16MP DateStamp] insns={} ({:.3}s, {:.1}% of {:.3}s watchdog)",
        rep_stamp.arm_insns,
        rep_stamp.arm_estimated_seconds,
        100.0 * (rep_stamp.am33_elapsed_cycles as f64)
            / (rep_stamp.am33_watchdog_budget_cycles as f64),
        (rep_stamp.am33_watchdog_budget_cycles as f64) / 240_000_000.0,
    );
    assert!(
        rep_stamp.arm_estimated_seconds < 0.70,
        "True 16 MP Date Stamp took {:.3}s ({} insns), expected < 0.70s!",
        rep_stamp.arm_estimated_seconds,
        rep_stamp.arm_insns
    );
    assert!(
        rep_stamp.am33_elapsed_cycles * 4 <= rep_stamp.am33_watchdog_budget_cycles,
        "16 MP Date Stamp must use <= 25% of MN103 watchdog budget!"
    );

    // Also qualify the `1440×1080` `format == 1` screennail / Auto-Review pass!
    let sn_job = StillCaptureJob::screennail_1440x1080_line_yuv422();
    mach.seed_still_planes(&sn_job, false)
        .expect("seed 1440x1080 screennail");
    let rep_sn = mach
        .capture_still_realistic(&sn_job)
        .expect("1440x1080 screennail Date Stamp");
    assert!(!rep_sn.timed_out);
    assert_eq!(rep_sn.stages_mask, 1 << 8);
    assert!(rep_sn.arm_estimated_seconds < 0.25);

    // 3. Negative control: artificially tiny MN103 watchdog (`outer = 50` -> `~5 ms`) MUST catch
    //    ARM exceeding the watchdog as a real AM33-2 `wait_loop` timeout (`timed_out == true`,
    //    `cnt_21090 == 1`, `YC51 == 0`)!
    let mut tiny_wd_job = StillCaptureJob::true_16mp_nv16();
    tiny_wd_job.watchdog_outer_override = Some(50);
    let rep_timeout = mach
        .capture_still_realistic(&tiny_wd_job)
        .expect("negative-control watchdog expiry");
    assert!(
        rep_timeout.timed_out,
        "Time-coupled watchdog MUST detect when ARM exceeds AM33-2 wait_loop budget!"
    );
    assert_eq!(
        rep_timeout.desc_words[0], 0,
        "Expired AM33-2 watchdog must clear YC51 magic to 0!"
    );
    assert_eq!(
        rep_timeout.desc_words[9], 1,
        "Expired AM33-2 watchdog must increment diagnostic timeout counter cnt_21090!"
    );

    // 4. True 16 MP (`4592×3448`) `GrainTexture::Paper` (`Strong`) + `DateStamp`:
    //    Previously ~8.95 BILLION instructions (~35.8 s -> hard camera freeze!); must now finish
    //    comfortably inside `< 55%` of MN103's 3.07 s watchdog!
    mach.mutate_ext_toolkit(|ext| {
        ext.0[0].grain_texture = GrainTexture::Paper;
        ext.0[0].grain_texture_strength = GrainStrength::Strong;
    })
    .expect("enable GrainTexture::Paper");
    let rep_gtex = mach
        .capture_still_realistic(&clean_job)
        .expect("true 16 MP GrainTexture::Paper + DateStamp");
    eprintln!(
        "[16MP GrainTexture::Paper + DateStamp] insns={} ({:.3}s, {:.1}% of watchdog, timed_out={})",
        rep_gtex.arm_insns,
        rep_gtex.arm_estimated_seconds,
        100.0 * (rep_gtex.am33_elapsed_cycles as f64)
            / (rep_gtex.am33_watchdog_budget_cycles as f64),
        rep_gtex.timed_out,
    );
    assert!(
        !rep_gtex.timed_out,
        "True 16 MP GrainTexture::Paper timed out ({:.3}s)!",
        rep_gtex.arm_estimated_seconds
    );
    assert_eq!(rep_gtex.stages_mask, (1 << 5) | (1 << 8));
    assert!(
        (rep_gtex.am33_elapsed_cycles as f64)
            < 0.55 * (rep_gtex.am33_watchdog_budget_cycles as f64),
        "True 16 MP GrainTexture::Paper ({:.3}s, {} insns) exceeded 55% of watchdog!",
        rep_gtex.arm_estimated_seconds,
        rep_gtex.arm_insns
    );

    // 5. True 16 MP (`4592×3448`) 5-FX combo (`HalationMode::Cine800T` + `DiffusionProfile::BlackSatin`
    //    `Grade1_4` + `OrganicHalide` `Strong` + `GlitchLayer::Trinitron` + `DateStampMode::Quartz90s`):
    mach.mutate_ext_toolkit(|ext| {
        ext.0[0].grain_texture_strength = GrainStrength::Off;
        ext.0[0].diffusion_profile = DiffusionProfile::BlackSatin;
        ext.0[0].diffusion_grade = DiffusionGrade::Grade1_4;
    })
    .expect("enable Diffusion");
    mach.mutate_storm_config(|cfg| {
        let p = &mut cfg.slots[0].params;
        p.halation = HalationMode::Cine800T;
        p.grain_algo = GrainAlgorithm::OrganicHalide;
        p.grain_strength = GrainStrength::Strong;
        p.glitch_rack.enabled_mask = GlitchLayer::Trinitron.bit();
        p.date_stamp = DateStampMode::Quartz90s;
    })
    .expect("enable 5-FX combo");
    mach.seed_still_planes(&clean_job, true)
        .expect("seed 16 MP highlights");
    let rep_combo = mach
        .capture_still_realistic(&clean_job)
        .expect("true 16 MP 5-FX combo");
    eprintln!(
        "[16MP 5-FX Combo] insns={} ({:.3}s, {:.1}% of watchdog, timed_out={}, stages=0x{:x})",
        rep_combo.arm_insns,
        rep_combo.arm_estimated_seconds,
        100.0 * (rep_combo.am33_elapsed_cycles as f64)
            / (rep_combo.am33_watchdog_budget_cycles as f64),
        rep_combo.timed_out,
        rep_combo.stages_mask,
    );
    assert!(
        !rep_combo.timed_out,
        "True 16 MP 5-FX combo timed out ({:.3}s, {} insns)!",
        rep_combo.arm_estimated_seconds, rep_combo.arm_insns
    );
    let expected_stages = (1 << 0) | (1 << 16) | (1 << 5) | (1 << 7) | (1 << 8);
    assert_eq!(rep_combo.stages_mask & expected_stages, expected_stages);
    assert!(
        (rep_combo.am33_elapsed_cycles as f64)
            < 0.80 * (rep_combo.am33_watchdog_budget_cycles as f64),
        "True 16 MP 5-FX combo ({:.3}s, {} insns) exceeded 80% of watchdog!",
        rep_combo.arm_estimated_seconds,
        rep_combo.arm_insns
    );
    assert_eq!(mach.cache_violations(), Vec::new());
    assert_eq!(mach.memprot_violations(), Vec::new());
}

#[test]
fn uniphier_memprot_firewall_drops_locked_writes_and_passes_unlocked_capture() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot dual-CPU machine");
    mach.mutate_storm_config(|cfg| {
        cfg.slots[0].params.grain_algo = GrainAlgorithm::OrganicHalide;
        cfg.slots[0].params.grain_strength = GrainStrength::Strong;
    })
    .expect("enable grain");

    let mut locked_job = StillCaptureJob {
        src_y_mn103: 0x9380_0000,
        src_uv_mn103: 0x9390_0000,
        width: 1024,
        height: 64,
        y_stride: 1024,
        uv_stride: 1024,
        format: 3,
        msg_id: 0xF806_0040,
        lock_firewall: true,
        bypass_mn103_hook: true,
        watchdog_outer_override: None,
    };
    mach.seed_still_planes(&locked_job, false).unwrap();
    let before = mach.arm.mem_read(0x3380_0000, 1024 * 64).unwrap();
    let _ = mach.capture_still_realistic(&locked_job).unwrap();
    let after_locked = mach.arm.mem_read(0x3380_0000, 1024 * 64).unwrap();
    assert_eq!(
        after_locked, before,
        "Locked 2 MiB UniPhier firewall page MUST drop all ARM SDRAM writes!"
    );
    assert!(
        !mach.memprot_violations().is_empty(),
        "Must record memprot_write_locked violation on page 28!"
    );
    mach.clear_memprot_violations();

    // Unlocked normal capture modifies pixels cleanly with zero violations.
    locked_job.lock_firewall = false;
    locked_job.bypass_mn103_hook = false;
    let rep = mach.capture_still_realistic(&locked_job).unwrap();
    assert!(!rep.timed_out);
    assert_eq!(rep.done_magic, 0x5354_5231);
    let after_unlocked = mach.arm.mem_read(0x3380_0000, 1024 * 64).unwrap();
    assert_ne!(after_unlocked, before);
    assert_eq!(mach.memprot_violations(), Vec::new());
    assert_eq!(mach.cache_violations(), Vec::new());
}
