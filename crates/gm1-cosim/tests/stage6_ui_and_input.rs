//! Stage 6 UI, physical button/dial input, OSD double-buffering, Stage 4b SD save,
//! and official `0x7092_EC0C` LCD/HDMI VSYNC ISR dual-CPU co-simulation tests.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs;
use std::rc::Rc;

use gm1_cosim::am33::{Am33Runner, Am33StepSpec, REG_A0, REG_A1, REG_D0, REG_D1, REG_PC, REG_SP};
use gm1_cosim::monitors::{CacheCoherencyMonitor, CacheViolation};
use gm1_cosim::unicorn::UC_HOOK_CODE;
use gm1_cosim::{ArtifactPaths, Gm1CosimMachine, GpioButton};
use gm1_hal::ipc_layout;
use gm1_mn103::patch::{patch_mn103_firmware, Mn103PatchOptions, BANK_PRESERVING_PREFIX};
use gm1_mn103::{
    encode_osd_hook, MN103_AVIO_CHANGE_GFX_ADDR, MN103_AVIO_SET_GFX_SOURCE, MN103_HW_ISO_TABLE,
    MN103_KEY_DISPATCH_TARGET, MN103_KEY_SITE1, MN103_KEY_SITE1_RETURN, MN103_NATIVE_FILE_OPEN,
    MN103_OSD_CALLER1_RETURN, MN103_OSD_CALLER1_SITE, MN103_OSD_DRAW_RETURN, MN103_OSD_DRAW_SITE,
    MN103_OSD_DRAW_TARGET, MN103_OSD_FLIP1_RETURN, MN103_OSD_FLIP1_SITE, MN103_OSD_HOOK_ADDR,
    MN103_OSD_LAYER0_HIDE_FLAG, MN103_OSD_PLAYBACK_FLAG, MN103_OSD_SWAP_OFF, MN103_OSD_SWAP_RETURN,
    MN103_OSD_SWAP_SITE, MN103_OSD_SWAP_SKIP_RETURN, MN103_OSD_SWAP_TARGET,
    MN103_STOCK_MENU_HIDE_BYTE,
};
use gm1_ui_core::{StormConfig, STORM_CFG_BYTES};

fn u32_words(bytes: &[u8]) -> Vec<u32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&c| u32::from_le_bytes(c))
        .collect()
}

fn patched_am33_runner(paths: &ArtifactPaths) -> Am33Runner {
    let mut prog = fs::read(&paths.prog_bin).expect("read 00_program");
    if prog.len() > BANK_PRESERVING_PREFIX {
        prog.truncate(BANK_PRESERVING_PREFIX);
    }
    let mut prog2 = fs::read(&paths.prog2_bin).expect("read 02_program2");
    patch_mn103_firmware(&mut prog, &mut prog2, &Mn103PatchOptions::cosim_stage6())
        .expect("patch MN103");
    Am33Runner::new(paths.sim_bin.clone(), &prog, &prog2).expect("init Am33Runner")
}

#[test]
fn stage6_input_hook_real_am33_cpu() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let am33 = patched_am33_runner(&paths);

    let run_key = |key_d1: u32, photo_style: u8, mbox_in: &[u8], dump_len: usize| {
        let mut spec = Am33StepSpec::default();
        spec.regs.insert(REG_D0, 0x0F00_0002);
        spec.regs.insert(REG_D1, key_d1);
        spec.regs.insert(REG_A0, 0);
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_KEY_SITE1);
        spec.stops.insert(
            MN103_KEY_DISPATCH_TARGET,
            "reached_stock_router".to_string(),
        );
        spec.stops
            .insert(MN103_KEY_SITE1_RETURN, "swallowed_to_ret".to_string());
        spec.mem_writes.insert(0x7010_1252, vec![photo_style]);
        spec.mem_writes
            .insert(ipc_layout::INPUT_MBOX_MN103_BASE, mbox_in.to_vec());
        spec.dumps.insert(
            "mbox".to_string(),
            (ipc_layout::INPUT_MBOX_MN103_BASE, dump_len),
        );
        am33.run(&spec).expect("AM33 step")
    };

    // 1. Shell closed + DOWN (6) at 0x4014e707 -> passes through 100% stock!
    let r0 = run_key(6, 0, &[0u8; 16], 16);
    assert_eq!(r0.stop, "reached_stock_router");
    assert_eq!(r0.registers[REG_D0], 0x0F00_0002);
    assert_eq!(r0.registers[REG_D1], 6);
    assert_eq!(u32_words(&r0.dumps["mbox"]), vec![0, 0, 0, 0]);

    // 2. Shell closed + Q.MENU/DISP (0x0A) even in Standard (0) -> opens shell!
    let r1 = run_key(0x0A, 0, &[0u8; 16], 16);
    assert_eq!(r1.stop, "swallowed_to_ret");
    assert_eq!(r1.registers[REG_D0], 0);
    assert_eq!(u32_words(&r1.dumps["mbox"]), vec![1, 0x0A, 1, 0x0A]);

    // 3a. Release event (0x0002_0006) while open -> swallowed, does not clobber ring!
    let r_rel = run_key(0x0002_0006, 1, &r1.dumps["mbox"], 16);
    assert_eq!(r_rel.stop, "swallowed_to_ret");
    assert_eq!(u32_words(&r_rel.dumps["mbox"]), vec![1, 0x0A, 1, 0x0A]);

    // 3b. shell_active=1 + DOWN (6) -> swallows and advances key_seq to 2!
    let r2 = run_key(6, 1, &r1.dumps["mbox"], 20);
    assert_eq!(r2.stop, "swallowed_to_ret");
    assert_eq!(u32_words(&r2.dumps["mbox"]), vec![1, 6, 2, 0x0A, 6]);

    // 4. shell_active=2 (HUD): Left/Right (3/4) enqueue focus keys; Up/Down (5/6) & dial (14/15)
    //    are hardware-handled in Entry 3 and swallowed without touching the ring.
    let mut hud_mbox = vec![0u8; 16];
    hud_mbox[..4].copy_from_slice(&2u32.to_le_bytes());
    for (key, enqueues) in [
        (3, true),
        (4, true),
        (5, false),
        (6, false),
        (14, false),
        (15, false),
    ] {
        let r = run_key(key, 1, &hud_mbox, 16);
        assert_eq!(r.stop, "swallowed_to_ret", "key={key}");
        let expected = if enqueues {
            vec![2, key, 1, key]
        } else {
            vec![2, 0, 0, 0]
        };
        assert_eq!(
            u32_words(&r.dumps["mbox"]),
            expected,
            "HUD Entry1 key={key}"
        );
    }
}

#[test]
fn stage6_osd_draw_swap_flip_suppression_real_am33_cpu() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let am33 = patched_am33_runner(&paths);

    // A. Draw gate across shell_active {0, 1, 2, 3}
    for (shell_active, expected) in [
        (0u32, "stock_draw"),
        (1, "skipped_draw"),
        (2, "skipped_draw"),
        (3, "skipped_draw"),
    ] {
        let mut spec = Am33StepSpec::default();
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_OSD_DRAW_SITE);
        spec.stops
            .insert(MN103_OSD_DRAW_TARGET, "stock_draw".to_string());
        spec.stops
            .insert(MN103_OSD_DRAW_RETURN, "skipped_draw".to_string());
        spec.mem_writes.insert(
            ipc_layout::INPUT_MBOX_MN103_BASE,
            shell_active.to_le_bytes().to_vec(),
        );
        let res = am33.run(&spec).expect("draw gate");
        assert_eq!(res.stop, expected, "draw gate shell_active={shell_active}");
    }

    // B. Swap gate across shell_active {0, 1, 2, 3}
    for (shell_active, expected) in [
        (0u32, "stock_swap"),
        (1, "skipped_swap"),
        (2, "skipped_swap"),
        (3, "skipped_swap"),
    ] {
        let mut spec = Am33StepSpec::default();
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_OSD_SWAP_SITE);
        spec.stops
            .insert(MN103_OSD_SWAP_TARGET, "stock_swap".to_string());
        spec.stops
            .insert(MN103_OSD_SWAP_RETURN, "stock_swap_ret".to_string());
        spec.stops
            .insert(MN103_OSD_SWAP_SKIP_RETURN, "skipped_swap".to_string());
        spec.mem_writes.insert(
            ipc_layout::INPUT_MBOX_MN103_BASE,
            shell_active.to_le_bytes().to_vec(),
        );
        let res = am33.run(&spec).expect("swap gate");
        assert_eq!(res.stop, expected, "swap gate shell_active={shell_active}");
    }

    // C. Cold-boot SetGfxDisplaySource (0x7bd263d8) non-suppression (`0x88a6488f` guardrail)
    let desc_addr = 0x700F_1000u32;
    let desc_bytes: Vec<u8> = [0u32, 6, 0x1430_0000, 720 * 4, 0, 0, 720, 480]
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .collect();
    let mut boot_spec = Am33StepSpec::default();
    boot_spec.regs.insert(REG_A0, desc_addr);
    boot_spec.regs.insert(REG_SP, 0x700F_0000);
    boot_spec.regs.insert(REG_PC, MN103_OSD_CALLER1_SITE);
    boot_spec
        .stops
        .insert(MN103_AVIO_SET_GFX_SOURCE, "reached_avio".to_string());
    boot_spec
        .stops
        .insert(MN103_OSD_CALLER1_RETURN, "suppressed_avio".to_string());
    boot_spec.mem_writes.insert(desc_addr, desc_bytes);
    boot_spec.mem_writes.insert(
        ipc_layout::INPUT_MBOX_MN103_BASE,
        0u32.to_le_bytes().to_vec(),
    );
    boot_spec
        .mem_writes
        .insert(ipc_layout::OSD_DESC_MN103_BASE, vec![0u8; 40]);
    boot_spec
        .dumps
        .insert("osd1".to_string(), (ipc_layout::OSD_DESC_MN103_BASE, 40));
    let res_boot = am33.run(&boot_spec).expect("cold-boot OSD");
    assert_eq!(res_boot.stop, "reached_avio");
    assert_eq!(
        u32::from_le_bytes(res_boot.dumps["osd1"][0..4].try_into().unwrap()),
        ipc_layout::MAGIC_OSD1
    );

    // D. Flip gate (0x7bd26e9f -> 0x7bce19c2): plane 6 updates src when shell=0, plane 18 does not,
    //    and shell in {1, 2, 3} suppresses plane-6 flips!
    let run_flip = |plane: u32, new_src: u32, shell_active: u32, init_src: u32| {
        let mut spec = Am33StepSpec::default();
        spec.regs.insert(REG_D0, 0);
        spec.regs.insert(REG_D1, plane);
        spec.regs.insert(REG_A1, new_src);
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_OSD_FLIP1_SITE);
        spec.stops
            .insert(MN103_AVIO_CHANGE_GFX_ADDR, "stock_flip".to_string());
        spec.stops
            .insert(MN103_OSD_FLIP1_RETURN, "skipped_flip".to_string());
        spec.mem_writes.insert(
            ipc_layout::INPUT_MBOX_MN103_BASE,
            shell_active.to_le_bytes().to_vec(),
        );
        spec.mem_writes.insert(
            ipc_layout::OSD_DESC_MN103_BASE + 12,
            init_src.to_le_bytes().to_vec(),
        );
        spec.dumps
            .insert("src".to_string(), (ipc_layout::OSD_DESC_MN103_BASE + 12, 4));
        am33.run(&spec).expect("flip gate")
    };

    let r_p6 = run_flip(6, 0x1440_0000, 0, 0x1111_1111);
    assert_eq!(r_p6.stop, "stock_flip");
    assert_eq!(u32_words(&r_p6.dumps["src"])[0], 0x1440_0000);

    for shell_active in [1u32, 2, 3] {
        let r_sup = run_flip(6, 0x1446_0000, shell_active, 0x1430_0000);
        assert_eq!(
            r_sup.stop, "skipped_flip",
            "flip gate shell_active={shell_active}"
        );
        assert_eq!(u32_words(&r_sup.dumps["src"])[0], 0x1430_0000);
    }

    let r_p18 = run_flip(18, 0x1449_9999, 0, 0x1440_0000);
    assert_eq!(r_p18.stop, "stock_flip");
    assert_eq!(u32_words(&r_p18.dumps["src"])[0], 0x1440_0000);
}

#[test]
fn coupled_am33_to_arm_unicorn_stage6_roundtrip() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");

    // Step 1-3: Open shell via raw Q.MENU/DISP (0x0A) -> ARM renders right half, left half transparent
    let open = mach.press_raw_key(0x0A).expect("open via 0x0A");
    assert_eq!(open.am33_stop, "swallowed_by_gm_storm1");
    assert_eq!(open.shell_active, 1);
    assert!(open.arm_drawn > 10_000);

    let fb = mach.read_osd_fb().expect("read OSD");
    let mid_row = &fb[240 * 720 * 4..241 * 720 * 4];
    assert!(
        mid_row[..350 * 4].iter().all(|&b| b == 0),
        "Left half must be undimmed transparent Live View (0x0000_0000)"
    );
    assert!(
        mid_row[370 * 4..].iter().any(|&b| b != 0),
        "Right half must render UI"
    );

    // Step 4: Second 0x0A closes shell & clears framebuffer
    let close = mach.press_raw_key(0x0A).expect("close via 0x0A");
    assert_eq!(close.am33_stop, "swallowed_by_gm_storm1");
    assert_eq!(close.arm_drawn, 0);
    assert_eq!(close.shell_active, 0);

    // Step 5: Stock draw resumes immediately on AM33-2!
    let idle = mach.tick_vsync_idle().expect("idle tick");
    assert_eq!(idle.draw_stop, "stock_draw");
    assert_eq!(idle.swap_stop, "stock_swap");
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn zero_visual_snow_idle_and_a8i8_clut_palette_guard_cosim() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach =
        Gm1CosimMachine::boot_with_geometry(&paths, 720, 480, 2).expect("boot 16-bit A8I8");

    // Open GM-STORM1 shell -> ARM renders 16-bit A8I8 UI
    let open = mach.press_raw_key(0x0A).expect("open");
    assert_eq!(open.am33_stop, "swallowed_by_gm_storm1");
    assert!(open.arm_drawn > 10_000);

    // Verify every non-transparent 16-bit pixel uses ONLY silicon-verified A8I8 CLUT indices!
    let fb_snap = mach.read_osd_fb().expect("read 16-bit OSD");
    let verified_clut: HashSet<u8> = [0x00, 0x0F, 0x1F, 0xB0, 0xE0, 0xFF].into_iter().collect();
    let mut used_clut: HashSet<u8> = HashSet::new();
    for &px in fb_snap.as_chunks::<2>().0 {
        let v = u16::from_le_bytes(px);
        if v != 0 {
            used_clut.insert((v & 0xFF) as u8);
        }
    }
    assert!(
        used_clut.is_subset(&verified_clut),
        "Unverified CLUT indices written to 16-bit OSD: {:?}",
        used_clut.difference(&verified_clut).collect::<Vec<_>>()
    );
    assert!(
        used_clut.contains(&0xE0),
        "Expected dark charcoal panel (0xE0)"
    );
    assert!(
        used_clut.contains(&0xFF),
        "Expected crisp white text (0xFF)"
    );
    assert!(used_clut.contains(&0xB0), "Expected amber highlight (0xB0)");

    // Zero-visual-snow idle guard: 10 idle ARM ticks must NOT re-draw or mutate a single byte!
    for _ in 0..10 {
        assert_eq!(
            mach.call_arm(mach.fn_ipc_dispatch, 10, 0, 0, 0)
                .expect("idle poll"),
            1
        );
    }
    assert_eq!(
        mach.read_osd_fb().expect("read OSD after idle"),
        fb_snap,
        "Idle Stage 6 ticks must not redraw/mutate live OSD framebuffer"
    );

    // Live ISP bank handoff: DOWN (6) re-bakes 0x331FB000
    let bank0_before = mach.read_isp_bank(0).expect("bank0 before");
    let down = mach.press_raw_key(6).expect("down");
    assert!(down.arm_drawn > 10_000);
    let bank0_after = mach.read_isp_bank(0).expect("bank0 after");
    assert_ne!(bank0_after, bank0_before);

    // Real GM1 hardware button scanner (0x4021588f, bit 0x80 = Q.MENU) opens shell directly
    let am33 = patched_am33_runner(&paths);
    let gpio_addr = 0x700F_2000u32;
    let sp_addr = 0x700F_0000u32;
    let mut scan = Am33StepSpec::default();
    scan.regs.insert(REG_SP, sp_addr);
    scan.regs.insert(REG_PC, 0x4021_588F);
    scan.stops.insert(
        MN103_KEY_DISPATCH_TARGET,
        "reached_stock_router".to_string(),
    );
    scan.stops
        .insert(0x4021_58A1, "scanner_finished_disp".to_string());
    scan.mem_writes
        .insert(sp_addr + 4, gpio_addr.to_le_bytes().to_vec());
    scan.mem_writes
        .insert(gpio_addr, 0x80u32.to_le_bytes().to_vec());
    scan.mem_writes.insert(0x7010_1252, vec![0]);
    scan.mem_writes
        .insert(ipc_layout::INPUT_MBOX_MN103_BASE, vec![0u8; 16]);
    scan.dumps
        .insert("mbox".to_string(), (ipc_layout::INPUT_MBOX_MN103_BASE, 16));
    let res_scan = am33.run(&scan).expect("scanner run");
    assert_eq!(res_scan.stop, "scanner_finished_disp");
    assert_eq!(u32_words(&res_scan.dumps["mbox"]), vec![1, 0x0A, 1, 0x0A]);
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn full_gm1_dual_cpu_machine_all_buttons_cfg_and_stock_fallback() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach =
        Gm1CosimMachine::boot_with_geometry(&paths, 720, 480, 2).expect("boot 16-bit machine");

    // 1. Shell closed + non-Q.MENU key (DOWN) passes through 100% stock
    mach.photo_style = 0;
    mach.publish_osd_descriptor().expect("publish OSD");
    let r0 = mach.press_gpio_button(GpioButton::Down).expect("down");
    assert_eq!(r0.am33_stop, "stock_passthrough");
    assert_eq!(r0.shell_active, 0);

    // 2. Switch to Vivid (1) and load a custom typed StormConfig via Stage 4a
    mach.photo_style = 1;
    mach.publish_osd_descriptor().expect("publish OSD");
    let mut cfg = StormConfig::default();
    cfg.slots[0].lut_index = 10; // TriX400
    cfg.slots[0].params.contrast = 5;
    cfg.slots[1].lut_index = 1;
    cfg.slots[2].lut_index = 14;
    cfg.slots[3].lut_index = 3;
    cfg.slots[4].lut_index = 4;
    cfg.active_slot = 0;
    assert_eq!(
        mach.load_storm1_cfg_via_stage4a(&cfg)
            .expect("load Stage 4a cfg"),
        0
    );

    // 3. Full interactive hardware button journey through Panasonic's real GPIO scanner
    for btn in [
        GpioButton::QMenu,
        GpioButton::Down,
        GpioButton::Up,
        GpioButton::Set,
        GpioButton::Right,
        GpioButton::Left,
        GpioButton::DialCw,
        GpioButton::DialCcw,
        GpioButton::QMenu,
    ] {
        let step = mach.press_gpio_button(btn).expect("press");
        assert_eq!(
            step.am33_stop, "swallowed_by_gm_storm1",
            "{btn:?} must swallow"
        );
        assert_eq!(step.shell_active, 1, "shell must stay open on {btn:?}");
        assert!(step.arm_drawn > 10_000, "ARM must render UI on {btn:?}");
        let idle = mach.tick_vsync_idle().expect("idle");
        assert!(idle.fb_unchanged, "Zero visual snow after {btn:?}");
        assert_eq!(idle.draw_stop, "suppressed");
        assert_eq!(idle.swap_stop, "suppressed");
    }

    // 4. Close via DISP -> shell_active=0, transparent OSD, stock draw & swap resume!
    let close_step = mach.press_gpio_button(GpioButton::Disp).expect("disp");
    assert_eq!(close_step.shell_active, 0);
    assert_eq!(close_step.arm_drawn, 0);
    let idle_after = mach.tick_vsync_idle().expect("idle after");
    assert_eq!(idle_after.draw_stop, "stock_draw");
    assert_eq!(idle_after.swap_stop, "stock_swap");

    // 5. Strict Cortex-A9 L1 + UniPhier L2 cache-coherency: ZERO violations!
    assert!(mach.cache_inv_count() > 0);
    assert!(mach.cache_cln_count() > 0);
    assert_eq!(mach.cache_violations(), Vec::new());

    // 6. Negative self-test on CacheCoherencyMonitor
    let mut mon = CacheCoherencyMonitor::new();
    mon.mark_mn103_write(0x331F_ECC0, 16);
    mon.on_arm_mem_access(false, 0x331F_ECC0, 4, 0x002D_2100);
    assert_eq!(mon.violations.len(), 1);
    assert!(matches!(
        mon.violations[0],
        CacheViolation::ArmReadStale { .. }
    ));
    mon.on_arm_mem_access(true, 0x3430_0000, 4, 0x002D_2200);
    mon.check_dma_read("lcdif_osd_dma", 0x3430_0000, 64);
    assert_eq!(mon.violations.len(), 2);
    assert!(matches!(
        mon.violations[1],
        CacheViolation::DmaReadDirty { .. }
    ));
}

#[test]
fn double_buffered_osd_flip_release_and_debounced_bake_cosim() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");

    // 1. While closed, plane-6 flip moves display to Buffer B (0x14460000); sub-plane 20 does not.
    let flip_b = mach.flip_stock_osd_buffer(6).expect("flip plane 6");
    assert_eq!(flip_b.stop, "flipped");
    assert_eq!(flip_b.active_fb_mn103, 0x1446_0000);
    assert_eq!(flip_b.osd1_src_addr, 0x1446_0000);

    let flip_sub = mach.flip_stock_osd_buffer(20).expect("flip plane 20");
    assert_eq!(flip_sub.stop, "flipped");
    assert_eq!(flip_sub.osd1_src_addr, 0x1446_0000);

    // 2. Press + release Q.MENU -> renders into Buffer B, release swallowed without advancing key_seq
    let q = mach
        .press_and_release_gpio(GpioButton::QMenu)
        .expect("qmenu");
    assert_eq!(q.press.shell_active, 1);
    assert_eq!(q.release_stop, "swallowed_by_gm_storm1");
    assert_eq!(q.key_seq_after_release, q.press.key_seq);
    assert!(q.press.arm_drawn > 10_000);

    let fb_b = mach.read_osd_fb().expect("read Buffer B");
    assert!(
        fb_b.iter().any(|&b| b != 0),
        "Buffer B must contain rendered UI"
    );
    let fb_a = mach
        .arm
        .mem_read(0x3430_0000, (mach.height * mach.stride) as usize)
        .expect("read Buffer A");
    assert!(
        fb_a.iter().all(|&b| b == 0),
        "Inactive Buffer A must remain untouched"
    );

    let sup = mach.flip_stock_osd_buffer(6).expect("suppressed flip");
    assert_eq!(sup.stop, "suppressed");
    assert_eq!(sup.active_fb_mn103, 0x1446_0000);

    // 3. Spin rear dial CW (press + release) onto uncached recipe, advance 16 idle ticks -> debounced bake!
    let bank_before = mach.read_isp_bank(0).expect("bank before");
    for _ in 0..3 {
        let r = mach
            .press_and_release_gpio(GpioButton::DialCw)
            .expect("dial_cw");
        assert_eq!(r.release_stop, "swallowed_by_gm_storm1");
        assert_eq!(r.key_seq_after_release, r.press.key_seq);
    }
    mach.advance_idle_ticks(16).expect("idle ticks");
    assert_ne!(mach.read_isp_bank(0).expect("bank after"), bank_before);
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn storm1_cfg_reload_preserves_osd1_and_flip_self_heals() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach =
        Gm1CosimMachine::boot_with_geometry(&paths, 722, 480, 4).expect("boot 722x480x4");

    // 1. Reload STORM1.CFG after OSD1 is published -> OSD1 remains intact!
    let mut cfg = StormConfig::default();
    for (i, slot) in cfg.slots.iter_mut().enumerate() {
        slot.lut_index = i as u8;
    }
    assert_eq!(mach.load_storm1_cfg_via_stage4a(&cfg).expect("load cfg"), 0);
    let osd1_after_cfg = u32_words(
        &mach
            .arm
            .mem_read(ipc_layout::OSD_DESC_ARM_BASE as u64, 36)
            .expect("read OSD1"),
    );
    assert_eq!(osd1_after_cfg[0], ipc_layout::MAGIC_OSD1);

    // 2. Zero OSD1 completely -> single plane-6 flip self-heals OSD1 (722x480, stride=2944)
    mach.arm
        .mem_write(ipc_layout::OSD_DESC_ARM_BASE as u64, &[0u8; 40])
        .expect("zero OSD1");
    mach.mark_mn103_write(ipc_layout::OSD_DESC_ARM_BASE, 40);
    let flip = mach.flip_stock_osd_buffer(6).expect("flip self-heal");
    assert_eq!(flip.stop, "flipped");
    let healed_raw = mach
        .arm
        .mem_read(ipc_layout::OSD_DESC_ARM_BASE as u64, 36)
        .expect("read healed OSD1");
    let healed = u32_words(&healed_raw);
    assert_eq!(healed[0], ipc_layout::MAGIC_OSD1);
    assert_eq!(healed[1], 0);
    assert_eq!(healed[2], 6);
    assert_eq!(healed[3], 0x1446_0000);
    assert_eq!(healed[4], 2944);
    assert_eq!(healed[7], 722);
    assert_eq!(healed[8], 480);

    // 3. Press Q.MENU while OSD1 is absent -> ARM returns 0 (does not latch); once restored, next poll renders!
    mach.arm
        .mem_write(ipc_layout::OSD_DESC_ARM_BASE as u64, &[0u8; 40])
        .expect("zero OSD1");
    mach.mark_mn103_write(ipc_layout::OSD_DESC_ARM_BASE, 40);
    let q_no_osd = mach
        .press_gpio_button(GpioButton::QMenu)
        .expect("qmenu no osd");
    assert_eq!(q_no_osd.shell_active, 1);
    assert_eq!(q_no_osd.arm_drawn, 0);

    mach.arm
        .mem_write(ipc_layout::OSD_DESC_ARM_BASE as u64, &healed_raw)
        .expect("restore OSD1");
    mach.mark_mn103_write(ipc_layout::OSD_DESC_ARM_BASE, 36);
    let drawn_after = mach
        .call_arm(mach.fn_ipc_dispatch, 10, 0, 0, 0)
        .expect("poll after restore");
    assert!(
        drawn_after > 10_000,
        "ARM must render as soon as OSD1 appears"
    );
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn qmenu_hold_repeat_and_close_release_never_leak_or_double_toggle() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach =
        Gm1CosimMachine::boot_with_geometry(&paths, 722, 480, 4).expect("boot 722x480x4");

    // 1. Open GM-STORM1 via Q.MENU press
    let q_open = mach.press_gpio_button(GpioButton::QMenu).expect("open");
    assert_eq!(q_open.shell_active, 1);
    assert!(q_open.arm_drawn > 10_000);

    // 2. Inject Q.MENU hold-repeat (0x0001_000A) while open -> must NOT close shell!
    let rep = mach.press_raw_key(0x0001_000A).expect("hold repeat");
    assert_eq!(rep.am33_stop, "swallowed_by_gm_storm1");
    assert_eq!(
        rep.shell_active, 1,
        "Q.MENU hold-repeat must not close GM-STORM1"
    );

    // 3. Close GM-STORM1 via Q.MENU press + release -> orphaned release must ALSO be swallowed!
    let q_close = mach
        .press_and_release_gpio(GpioButton::QMenu)
        .expect("close");
    assert_eq!(q_close.press.shell_active, 0);
    assert_eq!(q_close.release_stop, "swallowed_by_gm_storm1");

    // 4. Non-Q.MENU key (DOWN=6) while closed passes through cleanly to stock UI!
    let down_stock = mach.press_gpio_button(GpioButton::Down).expect("down");
    assert_eq!(down_stock.am33_stop, "stock_passthrough");
    assert_eq!(down_stock.shell_active, 0);
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn stage6_32bit_live_view_left_half_untouched_and_full_ux_journey() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach =
        Gm1CosimMachine::boot_with_geometry(&paths, 722, 480, 4).expect("boot 722x480x4");

    mach.flip_stock_osd_buffer(6).expect("flip to Buffer B");
    let half_bytes = (722 / 2) * 4;
    let sentinel = vec![0u8; half_bytes];
    for y in 0..480u32 {
        mach.arm
            .mem_write((mach.active_fb_arm + y * mach.stride) as u64, &sentinel)
            .expect("seed left half");
    }

    let left_half_intact = |m: &mut Gm1CosimMachine| -> bool {
        let fb = m.read_osd_fb().expect("read OSD");
        let stride = m.stride as usize;
        (0..480)
            .step_by(16)
            .all(|y| fb[y * stride..y * stride + half_bytes] == sentinel)
    };
    let right_half_snapshot = |m: &mut Gm1CosimMachine| -> Vec<u8> {
        let fb = m.read_osd_fb().expect("read OSD");
        let stride = m.stride as usize;
        let mut out = Vec::new();
        for y in (0..480).step_by(8) {
            out.extend_from_slice(&fb[y * stride + half_bytes..y * stride + 722 * 4]);
        }
        out
    };

    let mut prev_right = Vec::new();
    for (btn, expect_transparent_left) in [
        (GpioButton::QMenu, true),
        (GpioButton::DialCw, true),
        (GpioButton::DialCw, true),
        (GpioButton::Set, false),
        (GpioButton::Down, false),
        (GpioButton::Left, false),
        (GpioButton::QMenu, true),
    ] {
        let step = mach.press_and_release_gpio(btn).expect("step");
        assert_eq!(
            step.press.shell_active, 1,
            "shell must stay open on {btn:?}"
        );
        assert!(step.press.arm_drawn > 10_000, "ARM must render on {btn:?}");
        assert_eq!(
            left_half_intact(&mut mach),
            expect_transparent_left,
            "left-half transparency mismatch on {btn:?}"
        );
        let cur_right = right_half_snapshot(&mut mach);
        assert_ne!(
            cur_right, prev_right,
            "right-half UI did not update on {btn:?}"
        );
        prev_right = cur_right;
    }

    mach.advance_idle_ticks(16).expect("debounced bake");

    let close_step = mach
        .press_and_release_gpio(GpioButton::QMenu)
        .expect("close");
    assert_eq!(close_step.press.shell_active, 0);
    assert_eq!(close_step.release_stop, "swallowed_by_gm_storm1");
    let fb_closed = mach.read_osd_fb().expect("read closed FB");
    assert_eq!(u32::from_le_bytes(fb_closed[0..4].try_into().unwrap()), 0);
    let mid_off = (240 * mach.stride + 500 * 4) as usize;
    assert_eq!(
        u32::from_le_bytes(fb_closed[mid_off..mid_off + 4].try_into().unwrap()),
        0
    );
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn post_l2_dcimvac_ordering_and_shutter_passthrough_while_open() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach =
        Gm1CosimMachine::boot_with_geometry(&paths, 722, 480, 4).expect("boot 722x480x4");

    // 1. Verify post-L2 DCIMVAC fires strictly AFTER stock 0x0003_0AC8 on stage6_poll_step
    let events: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
    let ev_l2 = Rc::clone(&events);
    let h_l2 = mach
        .arm
        .add_code_or_block_hook(UC_HOOK_CODE, 0x0003_0AC8, 0x0003_0AC8, move |_, _, _| {
            ev_l2.borrow_mut().push("l2_inv");
        })
        .expect("hook 0x00030AC8");
    let ev_dc = Rc::clone(&events);
    let h_dc = mach
        .arm
        .add_code_or_block_hook(
            UC_HOOK_CODE,
            0x002D_2000,
            0x0034_0000,
            move |ctx, addr, size| {
                if size == 4 {
                    let bytes = ctx.mem_read(addr, 4);
                    let w = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                    if (w & 0xFFFF_0FFF) == 0xEE07_0F36 {
                        ev_dc.borrow_mut().push("dcimvac");
                    }
                }
            },
        )
        .expect("hook CODE_CAVE");
    mach.arm
        .ctl_remove_cache(0x0003_0000, 0x0003_1000)
        .expect("flush TB cache 0x30000");
    mach.arm
        .ctl_remove_cache(0x002D_2000, 0x0034_0000)
        .expect("flush TB cache CODE_CAVE");
    let _ = mach
        .call_arm(mach.fn_ipc_dispatch, 10, 0, 0, 0)
        .expect("stage6 poll");
    mach.arm.hook_del(h_l2).expect("del l2 hook");
    mach.arm.hook_del(h_dc).expect("del dc hook");

    let trace = events.borrow();
    let first_l2 = trace
        .iter()
        .position(|&e| e == "l2_inv")
        .expect("Expected stock 0x0003_0AC8 L2 invalidate call");
    assert!(
        trace[first_l2 + 1..].contains(&"dcimvac"),
        "DCIMVAC must execute AFTER 0x0003_0AC8 L2 invalidate! Trace: {:?}",
        *trace
    );
    drop(trace);

    // 2. Open GM-STORM1, then verify Shutter Half (0) & Shutter Full (1) pass through to stock!
    let q = mach
        .press_and_release_gpio(GpioButton::QMenu)
        .expect("open");
    assert_eq!(q.press.shell_active, 1);
    for shutter_key in [0u32, 1] {
        let mut spec = Am33StepSpec::default();
        spec.regs.insert(REG_D0, 0x0F00_0002);
        spec.regs.insert(REG_D1, shutter_key);
        spec.regs.insert(REG_A0, 0);
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_KEY_SITE1);
        spec.stops
            .insert(MN103_KEY_DISPATCH_TARGET, "stock_passthrough".to_string());
        spec.stops
            .insert(MN103_KEY_SITE1_RETURN, "swallowed".to_string());
        let res = mach.run_am33_with_sync(spec).expect("shutter key");
        assert_eq!(
            res.stop, "stock_passthrough",
            "Shutter key {shutter_key} must pass through while GM-STORM1 is open"
        );
    }
}

#[test]
fn live_hud_disp_cycle_stock_yield_and_dial_passthrough() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");
    mach.photo_style = 1;
    mach.publish_osd_descriptor().expect("publish OSD");

    let fb_is_transparent = |m: &mut Gm1CosimMachine| -> bool {
        m.read_osd_fb().expect("read OSD").iter().all(|&b| b == 0)
    };

    let open_hud = |m: &mut Gm1CosimMachine| {
        let step = m.press_gpio_button(GpioButton::Disp).expect("open hud");
        assert_eq!(step.am33_stop, "swallowed_by_gm_storm1");
        assert_eq!(step.shell_active, 2);
        assert!(step.arm_drawn > 10_000, "Full HUD must render on entry");
        step
    };

    // 1. Stock -> HUD (Full); stock draw/swap gated.
    open_hud(&mut mach);
    let idle = mach.tick_vsync_idle().expect("idle");
    assert_eq!(idle.draw_stop, "suppressed");

    // 2. Direct hardware exposure setters on Entry 3 across Shutter(0)->Aperture(1)->ISO(2)->EV(3)->Shutter(0)
    let assert_dial_hw =
        |m: &mut Gm1CosimMachine, edge: u32, expected_stop: &str, exp_a0: u32, exp_a1: i32| {
            let step = m.press_live_edge(edge).expect("live edge");
            assert_eq!(step.am33_stop, expected_stop, "edge=0x{edge:x}");
            assert_eq!(step.shell_active, 2);
            assert_eq!(step.am33_regs[REG_A0], exp_a0);
            assert_eq!(step.am33_regs[REG_A1], exp_a1 as u32);
        };

    assert_dial_hw(&mut mach, 0x0800_0000, "hw_dial_dispatch", 14, 1);
    assert_dial_hw(&mut mach, 0x0000_0008, "hw_dial_dispatch", 14, -1);

    let r1 = mach.press_gpio_button(GpioButton::Right).expect("right");
    assert_eq!(r1.am33_stop, "swallowed_by_gm_storm1");
    assert_dial_hw(&mut mach, 0x0000_0004, "hw_dial_dispatch", 12, 1);

    mach.press_gpio_button(GpioButton::Right)
        .expect("right -> ISO");
    let step_iso_up = mach.press_live_edge(0x0800_0000).expect("iso up");
    assert_eq!(step_iso_up.am33_stop, "hw_iso_next");
    assert_eq!(step_iso_up.am33_regs[REG_D1], 1);
    assert_eq!(step_iso_up.am33_regs[REG_A0], MN103_HW_ISO_TABLE);

    let step_iso_dn = mach.press_live_edge(0x0400_0000).expect("iso dn");
    assert_eq!(step_iso_dn.am33_stop, "hw_iso_prev");
    assert_eq!(step_iso_dn.am33_regs[REG_D1], 1);
    assert_eq!(step_iso_dn.am33_regs[REG_A0], MN103_HW_ISO_TABLE);

    mach.press_gpio_button(GpioButton::Right)
        .expect("right -> EV");
    assert_dial_hw(&mut mach, 0x0400_0000, "hw_dial_dispatch", 4, -1);

    mach.press_gpio_button(GpioButton::Right)
        .expect("right -> wrap Shutter");
    assert_dial_hw(&mut mach, 0x0800_0000, "hw_dial_dispatch", 14, 1);

    // 3. DISP. cycles Full -> Minimal -> Clean -> Full (no stock in cycle).
    let minimal = mach.press_gpio_button(GpioButton::Disp).expect("minimal");
    assert_eq!(minimal.shell_active, 2);
    assert!(minimal.arm_drawn > 0);
    let clean = mach.press_gpio_button(GpioButton::Disp).expect("clean");
    assert_eq!(clean.shell_active, 2);
    assert!(
        fb_is_transparent(&mut mach),
        "Clean HUD draws zero OSD pixels"
    );
    let wrapped = mach.press_gpio_button(GpioButton::Disp).expect("wrap full");
    assert_eq!(wrapped.am33_stop, "swallowed_by_gm_storm1");
    assert_eq!(wrapped.shell_active, 2);
    assert!(wrapped.arm_drawn > 10_000);

    // 4. D-pad Left/Right enqueues focus keys directly on Entry 3 & visibly updates HUD highlight!
    let fb_before_dpad = mach.read_osd_fb().expect("fb before dpad");
    for (edge, expected_focus) in [(0x01u32, 3u32), (0x02, 0)] {
        let step = mach.press_live_edge(edge).expect("dpad edge");
        assert_eq!(step.am33_stop, "swallowed_by_gm_storm1");
        assert_eq!(step.shell_active, 2);
        assert_eq!(step.hud_focus, expected_focus);
    }
    mach.press_gpio_button(GpioButton::Right)
        .expect("right highlight");
    assert_ne!(mach.read_osd_fb().expect("fb after dpad"), fb_before_dpad);

    // 5. MENU/SET yields to stock on both raw-key and live-edge paths.
    let step_set = mach.press_gpio_button(GpioButton::Set).expect("set yield");
    assert_eq!(step_set.am33_stop, "stock_passthrough");
    assert_eq!(step_set.shell_active, 0);
    assert!(fb_is_transparent(&mut mach));
    let idle2 = mach.tick_vsync_idle().expect("idle stock menu");
    assert_eq!(idle2.draw_stop, "stock_draw");

    open_hud(&mut mach);
    let step_edge_set = mach.press_live_edge(0x10).expect("edge set yield");
    assert_eq!(step_edge_set.am33_stop, "stock_live_dispatch");
    assert_eq!(step_edge_set.shell_active, 0);

    // 6. Legacy: Q.MENU shell still owns the D-pad.
    let q = mach.press_gpio_button(GpioButton::QMenu).expect("qmenu");
    assert_eq!(q.shell_active, 1);
    let d = mach.press_gpio_button(GpioButton::Down).expect("down");
    assert_eq!(d.am33_stop, "swallowed_by_gm_storm1");
    assert_eq!(d.shell_active, 1);
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn p3_startup_splash_gate_and_instant_dismiss_cosim() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");

    let idle0 = mach.tick_vsync_idle().expect("idle0");
    assert_eq!(idle0.draw_stop, "stock_draw");
    assert_eq!(idle0.swap_stop, "stock_swap");

    mach.arm
        .write_u32(ipc_layout::INPUT_MBOX_ARM_BASE as u64, 3)
        .expect("set splash");
    mach.mark_mn103_write(ipc_layout::INPUT_MBOX_ARM_BASE, 4);
    let idle3 = mach.tick_vsync_idle().expect("idle3");
    assert_eq!(idle3.draw_stop, "suppressed");
    assert_eq!(idle3.swap_stop, "suppressed");

    let step_disp = mach.press_live_edge(0x40).expect("disp dismiss");
    assert_eq!(step_disp.am33_stop, "swallowed_by_gm_storm1");
    assert_eq!(step_disp.shell_active, 2);

    mach.arm
        .write_u32(ipc_layout::INPUT_MBOX_ARM_BASE as u64, 3)
        .expect("set splash again");
    mach.mark_mn103_write(ipc_layout::INPUT_MBOX_ARM_BASE, 4);
    let step_q = mach.press_live_edge(0x80).expect("qmenu dismiss");
    assert_eq!(step_q.am33_stop, "swallowed_by_gm_storm1");
    assert_eq!(step_q.shell_active, 1);
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn p6_p7_all_6_styles_fx_glitch_editor_and_fuzz_playback_escape_cosim() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");

    let banks: HashSet<Vec<u8>> = (0..6)
        .map(|i| mach.read_isp_bank(i).expect("read ISP bank"))
        .collect();
    assert_eq!(
        banks.len(),
        6,
        "All 6 built-in ISP LUT banks must be distinct"
    );

    assert_eq!(
        mach.press_gpio_button(GpioButton::QMenu)
            .unwrap()
            .shell_active,
        1
    );
    assert_eq!(
        mach.press_gpio_button(GpioButton::Set)
            .unwrap()
            .shell_active,
        1
    );
    assert_eq!(
        mach.press_gpio_button(GpioButton::Right)
            .unwrap()
            .shell_active,
        1
    );
    for _ in 0..6 {
        let step = mach.press_gpio_button(GpioButton::Down).expect("down");
        assert_eq!(step.shell_active, 1);
        assert!(step.arm_drawn > 10_000);
    }
    assert_eq!(
        mach.press_gpio_button(GpioButton::Set)
            .unwrap()
            .shell_active,
        1
    );
    assert!(
        mach.press_gpio_button(GpioButton::DialCw)
            .unwrap()
            .arm_drawn
            > 10_000
    );
    assert_eq!(
        mach.press_gpio_button(GpioButton::QMenu)
            .unwrap()
            .shell_active,
        1
    );

    for btn in [
        GpioButton::Down,
        GpioButton::Up,
        GpioButton::DialCw,
        GpioButton::DialCcw,
        GpioButton::Left,
        GpioButton::Right,
        GpioButton::QMenu,
        GpioButton::Disp,
        GpioButton::Right,
        GpioButton::Right,
    ] {
        mach.press_gpio_button(btn).expect("fuzz btn");
    }
    let esc = mach.press_raw_key(0x08).expect("playback escape");
    assert_eq!(esc.am33_stop, "stock_passthrough");
    assert_eq!(
        esc.shell_active, 0,
        "Playback (0x08) must ALWAYS escape to stock"
    );
    assert!(
        mach.read_osd_fb().unwrap().iter().all(|&b| b == 0),
        "OSD must clear on escape"
    );
    let idle = mach.tick_vsync_idle().expect("idle");
    assert_eq!(idle.draw_stop, "stock_draw");
    assert_eq!(idle.swap_stop, "stock_swap");
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn stage6_ui_save_publishes_storm1_cfg_and_save_request_cosim() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");

    assert_eq!(
        mach.press_gpio_button(GpioButton::QMenu)
            .unwrap()
            .shell_active,
        1
    );
    assert_eq!(
        mach.press_gpio_button(GpioButton::Set)
            .unwrap()
            .shell_active,
        1
    );
    for _ in 0..12 {
        assert_eq!(
            mach.press_gpio_button(GpioButton::Down)
                .unwrap()
                .shell_active,
            1
        );
    }
    assert_eq!(
        mach.press_gpio_button(GpioButton::Set)
            .unwrap()
            .shell_active,
        1
    );

    let mbox = u32_words(
        &mach
            .arm
            .mem_read(ipc_layout::INPUT_MBOX_ARM_BASE as u64, 64)
            .expect("read mbox"),
    );
    assert_eq!(
        mbox[13],
        ipc_layout::MAGIC_SV51,
        "ARM must post SV51 save request in mbox word 13"
    );
    let cfg_bytes = mach
        .arm
        .mem_read(ipc_layout::CFG_STAGING_ARM_BASE as u64, STORM_CFG_BYTES)
        .expect("read staged cfg");
    assert_eq!(&cfg_bytes[0..4], b"STM1");
    assert!(
        StormConfig::decode(&cfg_bytes).is_some(),
        "Staged STORM1.CFG must pass full CRC32 + StormConfig::decode validation"
    );
}

#[test]
fn stage4b_save_request_opens_cfg_wb_am33() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let am33 = patched_am33_runner(&paths);
    let swap_entry = MN103_OSD_HOOK_ADDR + (MN103_OSD_SWAP_OFF as u32);
    let mut mbox = vec![0u8; 64];
    mbox[13 * 4..14 * 4].copy_from_slice(&ipc_layout::MAGIC_SV51.to_le_bytes());

    let mut spec = Am33StepSpec::default();
    spec.regs.insert(REG_SP, 0x700F_0000);
    spec.regs.insert(REG_PC, swap_entry);
    spec.stops
        .insert(MN103_NATIVE_FILE_OPEN, "open_cfg".to_string());
    spec.mem_writes
        .insert(ipc_layout::INPUT_MBOX_MN103_BASE, mbox);
    spec.dumps
        .insert("stub".to_string(), (MN103_OSD_HOOK_ADDR, 0x400));
    let res = am33.run(&spec).expect("save request");
    assert_eq!(res.stop, "open_cfg");

    let stub = &res.dumps["stub"];
    let cstr = |addr: u32| -> &[u8] {
        let off = (addr - MN103_OSD_HOOK_ADDR) as usize;
        let end = stub[off..].iter().position(|&b| b == 0).unwrap() + off;
        &stub[off..end]
    };
    assert_eq!(cstr(res.registers[REG_A0]), b"A:\\STORM1.CFG");
    assert_eq!(cstr(res.registers[REG_A1]), b"wb");
}

#[test]
fn osd_swap_skip_bypasses_layer1_histogram() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let am33 = patched_am33_runner(&paths);

    for (shell_active, expected) in [
        (0u32, "stock_swap"),
        (1, "bypassed_layer1_histogram"),
        (2, "bypassed_layer1_histogram"),
        (3, "bypassed_layer1_histogram"),
    ] {
        let mut spec = Am33StepSpec::default();
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_OSD_SWAP_SITE);
        spec.stops
            .insert(MN103_OSD_SWAP_TARGET, "stock_swap".to_string());
        spec.stops.insert(
            MN103_OSD_SWAP_SKIP_RETURN,
            "bypassed_layer1_histogram".to_string(),
        );
        spec.stops
            .insert(0x7BD2_5FCB, "hit_layer1_histogram_draw".to_string());
        spec.mem_writes.insert(
            ipc_layout::INPUT_MBOX_MN103_BASE,
            shell_active.to_le_bytes().to_vec(),
        );
        let res = am33.run(&spec).expect("swap skip");
        assert_eq!(res.stop, expected, "shell_active={shell_active}");
    }
}

#[test]
fn p2_official_ec0c_lcd_histogram_hide_and_real_vsync_isr_am33() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let osd_blob = encode_osd_hook(MN103_OSD_HOOK_ADDR);
    assert!(
        !osd_blob.windows(2).any(|w| w == [0x01, 0x9C]),
        "encode_osd_hook must perform ZERO raw 0x9C01_xxxx AVIO MMIO pokes"
    );
    assert_ne!(
        ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR / 128,
        ipc_layout::INPUT_MBOX_MN103_BASE / 128
    );
    assert_ne!(
        ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR / 128,
        ipc_layout::STILL_DESC_MN103_BASE / 128
    );

    let am33 = patched_am33_runner(&paths);
    let swap_pc = MN103_OSD_HOOK_ADDR + (MN103_OSD_SWAP_OFF as u32);
    const OSD_TAIL_CALL_6A01: u32 = 0x7BD2_6029;
    const OSD_TAIL_AFTER_6A01: u32 = 0x7BD2_602E;
    const LCD_VSYNC_COMMIT_START: u32 = 0x7BC9_60E2;
    const LCD_VSYNC_COMMIT_END: u32 = 0x7BC9_61FA;
    const HDMI_VSYNC_COMMIT_START: u32 = 0x7BC9_7831;
    const HDMI_VSYNC_COMMIT_END: u32 = 0x7BC9_787B;

    let mut state_dca4: Vec<u8> = vec![
        0x00, 0x01, 0x01, 0x00, 0x80, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00,
        0x00, 0x80, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
    ];
    let mut sh_plane6_63c4 = vec![0x80, 0x00, 0xA1, 0x11];
    let mut sh_64c4 = vec![0x80, 0x00, 0x80, 0x00];
    let mut sh_652c = vec![0x80, 0x00, 0x80, 0x00];
    let (mut hw_6d96, mut hw_6e42, mut hw_6e82) = (0x0080u16, 0x0080u16, 0x0080u16);
    let (mut hw_7e42, mut hw_7e82) = (0x0080u16, 0x0080u16);
    let (mut dirty_c2e4, mut dirty_c2e8, mut dirty_c2f8) = (0u32, 0u32, 0u32);
    let (mut dirty_c3a0, mut dirty_c3a4) = (0u32, 0u32);
    let (mut ec0c, mut ec10, mut ec34, mut we_hid) = (0u32, 0u32, 0u32, 0u32);

    struct FrameOut {
        swap_stop: String,
        ec0c: u32,
        ec10: u32,
        ec34: u32,
        we_hid: u32,
        hw_6d96: u16,
        hw_6e42: u16,
        hw_6e82: u16,
        hw_7e42: u16,
        hw_7e82: u16,
        pre_vsync_dirty_lcd: (u32, u32),
        post_vsync_dirty_lcd: (u32, u32),
    }

    let mut step_frame =
        |shell: u32, pb: u32, stock_menu_hide: u8, force_ec: Option<(u32, u32)>| -> FrameOut {
            if let Some((c, t)) = force_ec {
                ec0c = c;
                ec10 = t;
            }
            let mut mbox = vec![0u8; 64];
            mbox[0..4].copy_from_slice(&shell.to_le_bytes());

            // 1. Swap gate
            let mut s_sw = Am33StepSpec::default();
            s_sw.regs.insert(REG_SP, 0x700F_0000);
            s_sw.regs.insert(REG_PC, swap_pc);
            s_sw.stops
                .insert(MN103_OSD_SWAP_TARGET, "swap_pass".to_string());
            s_sw.stops
                .insert(MN103_OSD_SWAP_SKIP_RETURN, "swap_skip".to_string());
            s_sw.mem_writes
                .insert(ipc_layout::INPUT_MBOX_MN103_BASE, mbox);
            s_sw.mem_writes.insert(
                ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR,
                we_hid.to_le_bytes().to_vec(),
            );
            s_sw.mem_writes
                .insert(MN103_OSD_PLAYBACK_FLAG, pb.to_le_bytes().to_vec());
            s_sw.mem_writes.insert(
                MN103_OSD_LAYER0_HIDE_FLAG,
                [ec0c.to_le_bytes(), ec10.to_le_bytes()].concat(),
            );
            s_sw.mem_writes
                .insert(MN103_STOCK_MENU_HIDE_BYTE, vec![stock_menu_hide]);
            s_sw.dumps
                .insert("ec".to_string(), (MN103_OSD_LAYER0_HIDE_FLAG, 8));
            s_sw.dumps.insert(
                "we_hid".to_string(),
                (ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR, 4),
            );
            let r_sw = am33.run(&s_sw).expect("swap gate");
            let ec_w = u32_words(&r_sw.dumps["ec"]);
            ec0c = ec_w[0];
            ec10 = ec_w[1];
            we_hid = u32_words(&r_sw.dumps["we_hid"])[0];

            // 2. Real 0x7bd26029 -> 0x7bd26a01 -> 0x7bce098f
            let mut s_tail = Am33StepSpec::default();
            s_tail.regs.insert(REG_SP, 0x700F_0000);
            s_tail.regs.insert(REG_PC, OSD_TAIL_CALL_6A01);
            s_tail
                .stops
                .insert(OSD_TAIL_AFTER_6A01, "tail_done".to_string());
            s_tail
                .mem_writes
                .insert(0x7092_63C4, sh_plane6_63c4.clone());
            s_tail.mem_writes.insert(0x7092_64C4, sh_64c4.clone());
            s_tail.mem_writes.insert(0x7092_652C, sh_652c.clone());
            s_tail.mem_writes.insert(
                0x7092_C2E4,
                [dirty_c2e4.to_le_bytes(), dirty_c2e8.to_le_bytes()].concat(),
            );
            s_tail
                .mem_writes
                .insert(0x7092_C2F8, dirty_c2f8.to_le_bytes().to_vec());
            s_tail.mem_writes.insert(
                0x7092_C3A0,
                [dirty_c3a0.to_le_bytes(), dirty_c3a4.to_le_bytes()].concat(),
            );
            s_tail.mem_writes.insert(0x7092_DCA4, state_dca4.clone());
            s_tail.mem_writes.insert(
                MN103_OSD_LAYER0_HIDE_FLAG,
                [ec0c.to_le_bytes(), ec10.to_le_bytes()].concat(),
            );
            s_tail
                .mem_writes
                .insert(0x7092_EC34, ec34.to_le_bytes().to_vec());
            s_tail.dumps.insert("sh_p6".to_string(), (0x7092_63C4, 4));
            s_tail.dumps.insert("sh0".to_string(), (0x7092_64C4, 4));
            s_tail.dumps.insert("sh1".to_string(), (0x7092_652C, 4));
            s_tail
                .dumps
                .insert("dirty_lcd".to_string(), (0x7092_C2E4, 8));
            s_tail
                .dumps
                .insert("dirty_p6".to_string(), (0x7092_C2F8, 4));
            s_tail
                .dumps
                .insert("dirty_hdmi".to_string(), (0x7092_C3A0, 8));
            s_tail
                .dumps
                .insert("dca4".to_string(), (0x7092_DCA4, state_dca4.len()));
            s_tail.dumps.insert("ec34".to_string(), (0x7092_EC34, 4));
            let r_tail = am33.run(&s_tail).expect("tail 6a01");
            assert_eq!(r_tail.stop, "tail_done");
            sh_plane6_63c4 = r_tail.dumps["sh_p6"].clone();
            sh_64c4 = r_tail.dumps["sh0"].clone();
            sh_652c = r_tail.dumps["sh1"].clone();
            state_dca4 = r_tail.dumps["dca4"].clone();
            ec34 = u32_words(&r_tail.dumps["ec34"])[0];
            let dl = u32_words(&r_tail.dumps["dirty_lcd"]);
            dirty_c2e4 = dl[0];
            dirty_c2e8 = dl[1];
            dirty_c2f8 = u32_words(&r_tail.dumps["dirty_p6"])[0];
            let dh = u32_words(&r_tail.dumps["dirty_hdmi"]);
            dirty_c3a0 = dh[0];
            dirty_c3a4 = dh[1];
            let pre_vsync_dirty_lcd = (dirty_c2e4, dirty_c2e8);

            // 3. Real LCD + HDMI VSYNC ISRs
            let vsync_sp = 0x700F_0000u32;
            let flag_one_ptr = 0x700F_0100u32;
            let sp_ptrs: Vec<u8> = [flag_one_ptr; 9]
                .iter()
                .flat_map(|w| w.to_le_bytes())
                .collect();
            let ones: Vec<u8> = [1u32; 6].iter().flat_map(|w| w.to_le_bytes()).collect();

            let mut s_vs = Am33StepSpec::default();
            s_vs.regs.insert(REG_SP, vsync_sp);
            s_vs.regs.insert(REG_PC, LCD_VSYNC_COMMIT_START);
            s_vs.stops
                .insert(LCD_VSYNC_COMMIT_END, "lcd_vsync_done".to_string());
            s_vs.mem_writes.insert(vsync_sp, sp_ptrs.clone());
            s_vs.mem_writes.insert(flag_one_ptr, ones.clone());
            s_vs.mem_writes.insert(0x7092_63C4, sh_plane6_63c4.clone());
            s_vs.mem_writes.insert(0x7092_64C4, sh_64c4.clone());
            s_vs.mem_writes.insert(0x7092_652C, sh_652c.clone());
            s_vs.mem_writes.insert(
                0x7092_C2E4,
                [dirty_c2e4.to_le_bytes(), dirty_c2e8.to_le_bytes()].concat(),
            );
            s_vs.mem_writes
                .insert(0x7092_C2F8, dirty_c2f8.to_le_bytes().to_vec());
            s_vs.mem_writes.insert(
                0x9C01_6D96,
                [hw_6d96.to_le_bytes(), 0x11A1u16.to_le_bytes()].concat(),
            );
            s_vs.mem_writes
                .insert(0x9C01_6E42, hw_6e42.to_le_bytes().to_vec());
            s_vs.mem_writes
                .insert(0x9C01_6E82, hw_6e82.to_le_bytes().to_vec());
            s_vs.dumps.insert("hw_6d96".to_string(), (0x9C01_6D96, 2));
            s_vs.dumps.insert("hw_6e42".to_string(), (0x9C01_6E42, 2));
            s_vs.dumps.insert("hw_6e82".to_string(), (0x9C01_6E82, 2));
            s_vs.dumps.insert("dirty_lcd".to_string(), (0x7092_C2E4, 8));
            s_vs.dumps.insert("dirty_p6".to_string(), (0x7092_C2F8, 4));
            let r_vs = am33.run(&s_vs).expect("LCD VSYNC");
            assert_eq!(r_vs.stop, "lcd_vsync_done");
            hw_6d96 = u16::from_le_bytes(r_vs.dumps["hw_6d96"][0..2].try_into().unwrap());
            hw_6e42 = u16::from_le_bytes(r_vs.dumps["hw_6e42"][0..2].try_into().unwrap());
            hw_6e82 = u16::from_le_bytes(r_vs.dumps["hw_6e82"][0..2].try_into().unwrap());
            let dl2 = u32_words(&r_vs.dumps["dirty_lcd"]);
            dirty_c2e4 = dl2[0];
            dirty_c2e8 = dl2[1];
            dirty_c2f8 = u32_words(&r_vs.dumps["dirty_p6"])[0];

            let mut s_hv = Am33StepSpec::default();
            s_hv.regs.insert(REG_SP, vsync_sp);
            s_hv.regs.insert(REG_PC, HDMI_VSYNC_COMMIT_START);
            s_hv.stops
                .insert(HDMI_VSYNC_COMMIT_END, "hdmi_vsync_done".to_string());
            s_hv.mem_writes.insert(vsync_sp, sp_ptrs);
            s_hv.mem_writes.insert(flag_one_ptr, ones);
            s_hv.mem_writes.insert(0x7092_64C4, sh_64c4.clone());
            s_hv.mem_writes.insert(0x7092_652C, sh_652c.clone());
            s_hv.mem_writes.insert(
                0x7092_C3A0,
                [dirty_c3a0.to_le_bytes(), dirty_c3a4.to_le_bytes()].concat(),
            );
            s_hv.mem_writes
                .insert(0x9C01_7E42, hw_7e42.to_le_bytes().to_vec());
            s_hv.mem_writes
                .insert(0x9C01_7E82, hw_7e82.to_le_bytes().to_vec());
            s_hv.dumps.insert("hw_7e42".to_string(), (0x9C01_7E42, 2));
            s_hv.dumps.insert("hw_7e82".to_string(), (0x9C01_7E82, 2));
            s_hv.dumps
                .insert("dirty_hdmi".to_string(), (0x7092_C3A0, 8));
            let r_hv = am33.run(&s_hv).expect("HDMI VSYNC");
            assert_eq!(r_hv.stop, "hdmi_vsync_done");
            hw_7e42 = u16::from_le_bytes(r_hv.dumps["hw_7e42"][0..2].try_into().unwrap());
            hw_7e82 = u16::from_le_bytes(r_hv.dumps["hw_7e82"][0..2].try_into().unwrap());
            let dh2 = u32_words(&r_hv.dumps["dirty_hdmi"]);
            dirty_c3a0 = dh2[0];
            dirty_c3a4 = dh2[1];

            FrameOut {
                swap_stop: r_sw.stop,
                ec0c,
                ec10,
                ec34,
                we_hid,
                hw_6d96,
                hw_6e42,
                hw_6e82,
                hw_7e42,
                hw_7e82,
                pre_vsync_dirty_lcd,
                post_vsync_dirty_lcd: (dirty_c2e4, dirty_c2e8),
            }
        };

    // 1..3. Splash (3) -> Quick HUD (2) -> Q.MENU (1)
    let f_splash = step_frame(3, 0xFFFF_FFFF, 0, None);
    assert_eq!(f_splash.swap_stop, "swap_skip");
    assert_eq!((f_splash.ec0c, f_splash.ec10, f_splash.we_hid), (1, 1, 1));
    assert_eq!(f_splash.pre_vsync_dirty_lcd, (1, 1));
    assert_eq!(f_splash.post_vsync_dirty_lcd, (0, 0));
    assert_eq!(
        (f_splash.hw_6d96, f_splash.hw_6e42, f_splash.hw_6e82),
        (0x0080, 0x0000, 0x0000)
    );
    assert_eq!((f_splash.hw_7e42, f_splash.hw_7e82), (0x0000, 0x0000));
    assert_eq!(f_splash.ec34, 0x0000_0101);

    for active_mode in [2u32, 1] {
        let f_ui = step_frame(active_mode, 0xFFFF_FFFF, 0, None);
        assert_eq!(f_ui.swap_stop, "swap_skip");
        assert_eq!((f_ui.ec0c, f_ui.ec10, f_ui.we_hid), (1, 1, 1));
        assert_eq!(
            (f_ui.hw_6d96, f_ui.hw_6e42, f_ui.hw_6e82),
            (0x0080, 0x0000, 0x0000)
        );
    }

    // 4. Close back to stock Live View (0)
    let f_live = step_frame(0, 0xFFFF_FFFF, 0, None);
    assert_eq!(f_live.swap_stop, "swap_pass");
    assert_eq!((f_live.ec0c, f_live.ec10, f_live.we_hid), (0, 0, 0));
    assert_eq!(f_live.pre_vsync_dirty_lcd, (1, 1));
    assert_eq!(
        (f_live.hw_6d96, f_live.hw_6e42, f_live.hw_6e82),
        (0x0080, 0x0080, 0x0080)
    );
    assert_eq!((f_live.hw_7e42, f_live.hw_7e82), (0x0080, 0x0080));
    assert_eq!(f_live.ec34, 0);

    // 5. Idle stock Live View frame -> zero redundant dirty commits
    let f_idle = step_frame(0, 0xFFFF_FFFF, 0, None);
    assert_eq!(f_idle.pre_vsync_dirty_lcd, (0, 0));
    assert_eq!(
        (f_idle.hw_6d96, f_idle.hw_6e42, f_idle.hw_6e82),
        (0x0080, 0x0080, 0x0080)
    );

    // 6. Direct Quick HUD (2) -> Stock Menu (0x7093_0224=1): clears we_hid without clearing Stock Menu's EC0C=1!
    let f_hud = step_frame(2, 0xFFFF_FFFF, 0, None);
    assert_eq!((f_hud.ec0c, f_hud.we_hid, f_hud.hw_6e42), (1, 1, 0x0000));
    let f_menu = step_frame(0, 0xFFFF_FFFF, 1, Some((1, 1)));
    assert_eq!(f_menu.we_hid, 0);
    assert_eq!((f_menu.ec0c, f_menu.ec10), (1, 1));
    assert_eq!((f_menu.hw_6d96, f_menu.hw_6e42), (0x0080, 0x0000));

    // 7. Playback guard (EBD4 == 1): never hides Plane 2 / Plane 3
    drop(step_frame);
    // Reset local state and verify playback guard via fresh frame call
    let mut pb_spec = Am33StepSpec::default();
    let mut mbox = vec![0u8; 64];
    mbox[0..4].copy_from_slice(&1u32.to_le_bytes());
    pb_spec.regs.insert(REG_SP, 0x700F_0000);
    pb_spec.regs.insert(REG_PC, swap_pc);
    pb_spec
        .stops
        .insert(MN103_OSD_SWAP_TARGET, "swap_pass".to_string());
    pb_spec
        .stops
        .insert(MN103_OSD_SWAP_SKIP_RETURN, "swap_skip".to_string());
    pb_spec
        .mem_writes
        .insert(ipc_layout::INPUT_MBOX_MN103_BASE, mbox);
    pb_spec.mem_writes.insert(
        ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR,
        0u32.to_le_bytes().to_vec(),
    );
    pb_spec
        .mem_writes
        .insert(MN103_OSD_PLAYBACK_FLAG, 1u32.to_le_bytes().to_vec());
    pb_spec
        .mem_writes
        .insert(MN103_OSD_LAYER0_HIDE_FLAG, [0u8; 8].to_vec());
    pb_spec
        .mem_writes
        .insert(MN103_STOCK_MENU_HIDE_BYTE, vec![0]);
    pb_spec
        .dumps
        .insert("ec".to_string(), (MN103_OSD_LAYER0_HIDE_FLAG, 8));
    pb_spec.dumps.insert(
        "we_hid".to_string(),
        (ipc_layout::INPUT_WE_HID_LAYER1_MN103_ADDR, 4),
    );
    let r_pb = am33.run(&pb_spec).expect("playback guard");
    assert_eq!(u32_words(&r_pb.dumps["ec"]), vec![0, 0]);
    assert_eq!(u32_words(&r_pb.dumps["we_hid"])[0], 0);
}
