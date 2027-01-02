//! Exposure control (P/A/S/M), real Panasonic exposure setters (`.data` loaded),
//! Constant Preview auto-enable, `0x700FC718` M-mode meter, electronic level sensor,
//! and e-shutter 32 kHz PCM WAV DMA-cap dual-CPU co-simulation tests.

use std::collections::BTreeMap;
use std::fs;

use gm1_cosim::am33::{Am33Runner, Am33StepSpec, REG_A0, REG_PC, REG_SP};
use gm1_cosim::{ArtifactPaths, Gm1CosimMachine, GpioButton};
use gm1_hal::ipc_layout;
use gm1_mn103::patch::{
    patch_mn103_firmware, resample_wav_bytes_to_gm1_pcm, Mn103PatchOptions, BANK_PRESERVING_PREFIX,
    MN103_ESHUTTER_DMA_MAX_BYTES,
};
use gm1_mn103::{
    encode_input_hook, encode_jmp5, encode_osd_hook, MN103_HW_AE_FLUSH, MN103_HW_DIAL_DISPATCH,
    MN103_HW_ISO_COMMIT, MN103_HW_ISO_NEXT, MN103_HW_ISO_PREV, MN103_HW_UI_NOTIFY,
    MN103_INPUT_HOOK_ADDR, MN103_INPUT_LIVE_KEYS_OFF, MN103_LIVE_KEYS_RETURN, MN103_LIVE_KEYS_SITE,
    MN103_OSD_HOOK_ADDR, MN103_OSD_SWAP_SITE, MN103_OSD_SWAP_SKIP_RETURN,
};

const MN103_HW_AE_RECALC: u32 = 0x4020_DBC5;

fn u32_words(bytes: &[u8]) -> Vec<u32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&c| u32::from_le_bytes(c))
        .collect()
}

fn build_real_setter_prog_and_data(paths: &ArtifactPaths) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut prog = fs::read(&paths.prog_bin).expect("read 00_program");
    if prog.len() > BANK_PRESERVING_PREFIX {
        prog.truncate(BANK_PRESERVING_PREFIX);
    }
    let data_sec = prog[0x5AB54C..0x5F2D6C].to_vec();
    let mut prog2 = fs::read(&paths.prog2_bin).expect("read 02_program2");
    patch_mn103_firmware(&mut prog, &mut prog2, &Mn103PatchOptions::cosim_stage6())
        .expect("patch MN103");

    // Stub ONLY leaf RTOS/IPC notification calls (keep all Panasonic exposure/ISO stepping logic real!)
    for (addr, op) in [
        (0x4020_AC23u32, &[0xDFu8, 0x80, 0x08][..]), // AE IPC flush to 02_program2
        (0x4020_DBC5, &[0xDF, 0xF0, 0x38]),          // AE redraw/RTOS notify
        (0x4022_62DC, &[0xDF, 0x80, 0x08]),          // stock UI dirty flag notify
        (0x4022_FDFC, &[0xDF, 0x00, 0x04]),          // stock popup timer
        (0x4022_FD8E, &[0xDF, 0x00, 0x04]),          // stock popup flag
        (0x4020_ACC7, &[0xDF, 0x00, 0x04]),          // TV/AV IPC flush
        (0x4022_6C85, &[0xDF, 0x00, 0x04]),          // TV post-hook
        (0x4023_2312, &[0xDF, 0x00, 0x04]),          // TV post-hook
    ] {
        let o = (addr - 0x4000_0000) as usize;
        prog[o..o + op.len()].copy_from_slice(op);
    }
    (prog, prog2, data_sec)
}

#[test]
fn p0_live_ae_ev_telemetry_roundtrip_and_eshutter_dma_cap_cosim() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");
    mach.photo_style = 1;
    mach.publish_osd_descriptor().expect("publish OSD");
    assert_eq!(
        mach.press_gpio_button(GpioButton::Disp)
            .unwrap()
            .shell_active,
        2
    );

    let mut snapshots: Vec<Vec<u8>> = Vec::new();
    for (tv, av, sv, ev) in [
        (0x0600u16, 0x0300u16, 0x0600u16, 15u8), // 1/60, f/2.8, ISO 200, EV 0.0
        (0x0800, 0x0300, 0x0600, 15),            // TV -> 1/250
        (0x0800, 0x0500, 0x0600, 15),            // AV -> f/5.6
        (0x0800, 0x0500, 0x0800, 15),            // SV -> ISO 800
        (0x0800, 0x0500, 0x0800, 18),            // EV -> +1.0 EV
    ] {
        let ae = mach
            .publish_ae_telemetry(tv, av, sv, ev, 0, 0)
            .expect("publish AE");
        assert_eq!(ae.ev_encoded, (ev as u32) + 1);
        mach.advance_idle_ticks(8).expect("idle ticks");
        let fb = mach.read_osd_fb().expect("read OSD");
        if let Some(prev) = snapshots.last() {
            assert_ne!(
                &fb, prev,
                "HUD framebuffer did not visibly update for TV={tv:#x} AV={av:#x} SV={sv:#x} EV={ev}"
            );
        }
        snapshots.push(fb);
    }
    assert_eq!(mach.cache_violations(), Vec::new());

    // Verify tracked assets/audio/codHitmarker.wav resamples cleanly within stock DMA max
    let wav_path = paths
        .repo_root
        .join("assets")
        .join("audio")
        .join("codHitmarker.wav");
    let wav_bytes = fs::read(&wav_path).expect("read codHitmarker.wav");
    let pcm = resample_wav_bytes_to_gm1_pcm(&wav_bytes, 32_000, MN103_ESHUTTER_DMA_MAX_BYTES)
        .expect("resample WAV");
    assert!(pcm.len() > 3840);
    assert_eq!(pcm.len() % 64, 0);
    assert!(pcm.len() <= MN103_ESHUTTER_DMA_MAX_BYTES);
    assert!(pcm.len() <= 6700);
    let peak = pcm
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| i16::from_le_bytes(c).unsigned_abs())
        .max()
        .unwrap_or(0);
    assert!(peak > 5000, "Resampled PCM must have strong hitmarker peak");
}

#[test]
fn stage6_hud_adjust_hw_non_leaf_return_and_stack_balance_am33() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut prog = fs::read(&paths.prog_bin).expect("read 00_program");
    if prog.len() > BANK_PRESERVING_PREFIX {
        prog.truncate(BANK_PRESERVING_PREFIX);
    }
    let mut prog2 = fs::read(&paths.prog2_bin).expect("read 02_program2");
    patch_mn103_firmware(&mut prog, &mut prog2, &Mn103PatchOptions::cosim_stage6())
        .expect("patch MN103");

    let lv_off = (MN103_LIVE_KEYS_SITE - 0x4000_0000) as usize;
    prog[lv_off..lv_off + 5].copy_from_slice(&encode_jmp5(
        MN103_LIVE_KEYS_SITE,
        MN103_INPUT_HOOK_ADDR + (MN103_INPUT_LIVE_KEYS_OFF as u32),
    ));
    for (addr, ret_op) in [
        (MN103_HW_DIAL_DISPATCH, [0xDFu8, 0xF0, 0x14]),
        (MN103_HW_ISO_NEXT, [0xDF, 0xE0, 0x10]),
        (MN103_HW_ISO_PREV, [0xDF, 0xF0, 0x14]),
        (MN103_HW_ISO_COMMIT, [0xDF, 0x80, 0x08]),
        (MN103_HW_AE_FLUSH, [0xDF, 0x80, 0x08]),
        (MN103_HW_AE_RECALC, [0xDF, 0xF0, 0x38]),
        (MN103_HW_UI_NOTIFY, [0xDF, 0x80, 0x08]),
    ] {
        let off = (addr - 0x4000_0000) as usize;
        prog[off..off + 3].copy_from_slice(&ret_op);
    }

    let am33 = Am33Runner::new(paths.sim_bin.clone(), &prog, &prog2).expect("init runner");
    let btn = 0x700F_3000u32;
    for (focus, edge) in [
        (0u32, 0x0800_0000u32), // Shutter +1
        (1, 0x0000_0004),       // Aperture +1
        (2, 0x0800_0000),       // ISO +1
        (2, 0x0400_0000),       // ISO -1
        (3, 0x0000_0008),       // EV -1
    ] {
        let mut spec = Am33StepSpec {
            budget: 5_000,
            ..Default::default()
        };
        spec.regs.insert(REG_A0, btn);
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_LIVE_KEYS_SITE);
        spec.stops
            .insert(MN103_LIVE_KEYS_RETURN, "returned_cleanly".to_string());
        spec.mem_writes
            .insert(btn, [0u32.to_le_bytes(), edge.to_le_bytes()].concat());
        spec.mem_writes.insert(
            ipc_layout::INPUT_MBOX_MN103_BASE,
            2u32.to_le_bytes().to_vec(),
        );
        spec.mem_writes.insert(
            ipc_layout::INPUT_HUD_FOCUS_MN103_ADDR,
            focus.to_le_bytes().to_vec(),
        );
        let res = am33.run(&spec).expect("non-leaf return");
        assert_eq!(
            res.stop, "returned_cleanly",
            "Non-leaf return failed for focus={focus} edge={edge:#x}"
        );
        assert_eq!(
            res.registers[REG_SP], 0x700F_0000,
            "Stack imbalance on return for focus={focus} edge={edge:#x}"
        );
    }
}

#[test]
fn stage6_hud_real_panasonic_exposure_setters_am33() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let (prog, prog2, data_sec) = build_real_setter_prog_and_data(&paths);
    let td = tempfile::Builder::new()
        .prefix("gm1-am33-real-setters-")
        .tempdir()
        .expect("tempdir");
    let data_path = td.path().join("data.bin");
    fs::write(&data_path, &data_sec).expect("write data.bin");
    let am33 = Am33Runner::new(paths.sim_bin.clone(), &prog, &prog2).expect("init runner");
    let btn = 0x700F_3000u32;

    let run_case = |tag: &str, focus: u32, edge: u32, extra_mem: BTreeMap<u32, Vec<u8>>| {
        let mut spec = Am33StepSpec {
            extra_loads: vec![(0x708E_9220, data_path.clone())],
            budget: 20_000,
            ..Default::default()
        };
        spec.mem_writes
            .insert(btn, [0u32.to_le_bytes(), edge.to_le_bytes()].concat());
        spec.mem_writes.insert(
            ipc_layout::INPUT_MBOX_MN103_BASE,
            2u32.to_le_bytes().to_vec(),
        );
        spec.mem_writes.insert(
            ipc_layout::INPUT_HUD_FOCUS_MN103_ADDR,
            focus.to_le_bytes().to_vec(),
        );
        for (a, b) in extra_mem {
            spec.mem_writes.insert(a, b);
        }
        spec.regs.insert(REG_A0, btn);
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_LIVE_KEYS_SITE);
        spec.stops
            .insert(MN103_LIVE_KEYS_RETURN, "returned_cleanly".to_string());
        spec.dumps.insert("ev".to_string(), (0x7010_2AFA, 4));
        spec.dumps.insert("tv".to_string(), (0x7010_12BE, 4));
        spec.dumps.insert("av".to_string(), (0x7010_2CE0, 4));
        spec.dumps.insert("iso".to_string(), (0x7010_2B1C, 4));
        spec.dumps.insert("ae_mbox".to_string(), (0xB31F_EC68, 20));
        let res = am33.run(&spec).expect(tag);
        assert_eq!(res.stop, "returned_cleanly", "{tag}: stop={}", res.stop);
        assert_eq!(res.registers[REG_SP], 0x700F_0000, "{tag}: stack imbalance");
        res.dumps
    };

    // 1. Shutter TV +1 in M mode (18): 1/125 = 1792 -> 1/160 = 1878
    let d_tv = run_case(
        "tv_up",
        0,
        0x0800_0000,
        BTreeMap::from([
            (0x7010_1224, vec![18, 0]),
            (0x7010_12BE, 1792u16.to_le_bytes().to_vec()),
            (0x7010_2CE2, 1792u16.to_le_bytes().to_vec()),
        ]),
    );
    assert_eq!(u16::from_le_bytes([d_tv["tv"][0], d_tv["tv"][1]]), 1878);
    let ae_tv = u32_words(&d_tv["ae_mbox"]);
    assert_eq!((ae_tv[3] >> 16) & 0xFF, 18);
    assert_eq!(ae_tv[4] & 0xFFFF, 1878);

    // 2. Aperture AV +1 / -1 in A mode (16): f/4.0 = 1024 -> 1110 / 938
    let av_base = BTreeMap::from([
        (0x7010_1224, vec![16, 0]),
        (0x7090_2684, vec![1, 0]),
        (
            0x7090_2688,
            [768u16.to_le_bytes(), 2283u16.to_le_bytes()].concat(),
        ),
        (
            0x7092_13F0,
            [2283u16.to_le_bytes(), 768u16.to_le_bytes()].concat(),
        ),
        (0x7010_12B8, 1024u16.to_le_bytes().to_vec()),
        (0x7010_2CE0, 1024u16.to_le_bytes().to_vec()),
    ]);
    let d_av_up = run_case("av_up", 1, 0x0800_0000, av_base.clone());
    let d_av_dn = run_case("av_dn", 1, 0x0400_0000, av_base);
    assert_eq!(
        u16::from_le_bytes([d_av_up["av"][0], d_av_up["av"][1]]),
        1110
    );
    assert_eq!(
        u16::from_le_bytes([d_av_dn["av"][0], d_av_dn["av"][1]]),
        938
    );
    assert_eq!((u32_words(&d_av_up["ae_mbox"])[4] >> 16) & 0xFFFF, 1110);

    // 3. ISO +1 / -1 in M mode (18): ISO 400 idx=11 -> 12 / 10
    let iso_base = BTreeMap::from([
        (0x7010_1224, vec![18, 0]),
        (0x7010_2B1C, vec![11]),
        (
            0x700F_D4B0,
            [1u32.to_le_bytes(), 0u32.to_le_bytes()].concat(),
        ),
    ]);
    let d_iso_up = run_case("iso_up", 2, 0x0800_0000, iso_base.clone());
    let d_iso_dn = run_case("iso_dn", 2, 0x0400_0000, iso_base);
    assert_eq!(d_iso_up["iso"][0], 12);
    assert_eq!(d_iso_dn["iso"][0], 10);
    assert_eq!((u32_words(&d_iso_up["ae_mbox"])[3] >> 8) & 0xFF, 12);

    // 4. EV Comp +1 / -1 in P mode (11): 15 -> 16 / 14
    let ev_base = BTreeMap::from([
        (0x7010_1224, vec![11, 0]),
        (0x7010_2AFA, vec![15]),
        (0x700F_D48E, vec![0x10]),
    ]);
    let d_ev_up = run_case("ev_up", 3, 0x0800_0000, ev_base.clone());
    let d_ev_dn = run_case("ev_dn", 3, 0x0400_0000, ev_base);
    assert_eq!(d_ev_up["ev"][0], 16);
    assert_eq!(u32_words(&d_ev_up["ae_mbox"])[3] & 0xFF, 17);
    assert_eq!(d_ev_dn["ev"][0], 14);
    assert_eq!(u32_words(&d_ev_dn["ae_mbox"])[3] & 0xFF, 15);
}

#[test]
fn stage6_hud_full_dual_cpu_pasm_exposure_edit_loop_cosim() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let (prog, prog2, data_sec) = build_real_setter_prog_and_data(&paths);
    let td = tempfile::Builder::new()
        .prefix("gm1-dual-pasm-")
        .tempdir()
        .expect("tempdir");
    let data_path = td.path().join("data.bin");
    fs::write(&data_path, &data_sec).expect("write data.bin");
    let setter_am33 = Am33Runner::new(paths.sim_bin.clone(), &prog, &prog2).expect("setter runner");

    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");
    let disp = mach.press_gpio_button(GpioButton::Disp).expect("open HUD");
    assert_eq!(disp.shell_active, 2);

    // Verify unhooked static histogram & battery region (x=560..706, y=54..130) is 100% transparent!
    let fb = mach
        .arm
        .mem_read(mach.active_fb_arm as u64, 480 * 2944)
        .expect("read OSD");
    for y in 54..130usize {
        let row_slice = &fb[y * 2944 + 560 * 4..y * 2944 + 706 * 4];
        assert!(
            row_slice.iter().all(|&b| b == 0),
            "Unhooked histogram/battery area must be transparent at y={y}"
        );
    }

    let btn = 0x700F_3000u32;
    let run_real_edit = |mach: &mut Gm1CosimMachine,
                         tag: &str,
                         focus_expected: u32,
                         extra_mem: BTreeMap<u32, Vec<u8>>| {
        let arm_focus = mach
            .arm
            .read_u32((ipc_layout::INPUT_MBOX_ARM_BASE + 48) as u64)
            .expect("read arm focus");
        assert_eq!(arm_focus, focus_expected, "{tag}: ARM focus mismatch");

        let mut spec = Am33StepSpec {
            extra_loads: vec![(0x708E_9220, data_path.clone())],
            budget: 20_000,
            ..Default::default()
        };
        spec.mem_writes
            .insert(btn, [0u32.to_le_bytes(), 0x04u32.to_le_bytes()].concat());
        spec.mem_writes.insert(
            ipc_layout::INPUT_MBOX_MN103_BASE,
            2u32.to_le_bytes().to_vec(),
        );
        spec.mem_writes.insert(
            ipc_layout::INPUT_HUD_FOCUS_MN103_ADDR,
            arm_focus.to_le_bytes().to_vec(),
        );
        for (a, b) in extra_mem {
            spec.mem_writes.insert(a, b);
        }
        spec.regs.insert(REG_A0, btn);
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_LIVE_KEYS_SITE);
        spec.stops.insert(MN103_LIVE_KEYS_RETURN, "ok".to_string());
        spec.dumps.insert("ae".to_string(), (0xB31F_EC68, 20));
        let res = setter_am33.run(&spec).expect(tag);
        assert_eq!(res.stop, "ok", "{tag}");

        let ae_bytes = &res.dumps["ae"];
        mach.arm.mem_write(0x331F_EC68, ae_bytes).expect("write ae");
        mach.mark_mn103_write(0x331F_EC68, ae_bytes.len() as u32);
        let before = mach
            .arm
            .mem_read(mach.active_fb_arm as u64, 480 * 2944)
            .expect("before");
        let drawn = mach
            .call_arm(mach.fn_ipc_dispatch, 10, 0, 0, 0)
            .expect("poll");
        let after = mach
            .arm
            .mem_read(mach.active_fb_arm as u64, 480 * 2944)
            .expect("after");
        assert!(drawn > 0, "{tag}: ARM must redraw HUD immediately on edit");
        assert_ne!(
            after, before,
            "{tag}: HUD framebuffer pixels must visibly change"
        );
    };

    // 1. M Shutter
    run_real_edit(
        &mut mach,
        "m_shutter",
        0,
        BTreeMap::from([
            (0x7010_1224, vec![18, 0]),
            (0x7010_12BE, 1792u16.to_le_bytes().to_vec()),
            (0x7010_2CE2, 1792u16.to_le_bytes().to_vec()),
        ]),
    );
    // 2. M Aperture
    mach.press_gpio_button(GpioButton::Right).expect("right");
    run_real_edit(
        &mut mach,
        "m_aperture",
        1,
        BTreeMap::from([
            (0x7010_1224, vec![18, 0]),
            (0x7090_2684, vec![1, 0]),
            (
                0x7090_2688,
                [768u16.to_le_bytes(), 2283u16.to_le_bytes()].concat(),
            ),
            (
                0x7092_13F0,
                [2283u16.to_le_bytes(), 768u16.to_le_bytes()].concat(),
            ),
            (0x7010_12B8, 1024u16.to_le_bytes().to_vec()),
            (0x7010_2CE0, 1024u16.to_le_bytes().to_vec()),
        ]),
    );
    // 3. M ISO
    mach.press_gpio_button(GpioButton::Right).expect("right");
    run_real_edit(
        &mut mach,
        "m_iso",
        2,
        BTreeMap::from([
            (0x7010_1224, vec![18, 0]),
            (0x7010_2B1C, vec![11]),
            (
                0x700F_D4B0,
                [1u32.to_le_bytes(), 0u32.to_le_bytes()].concat(),
            ),
        ]),
    );
    // 4. P EV Comp
    mach.press_gpio_button(GpioButton::Right).expect("right");
    run_real_edit(
        &mut mach,
        "p_ev",
        3,
        BTreeMap::from([
            (0x7010_1224, vec![11, 0]),
            (0x7010_2AFA, vec![15]),
            (0x700F_D48E, vec![0x10]),
        ]),
    );
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn stage6_hud_real_electronic_level_sensor_cosim() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");
    let disp = mach.press_gpio_button(GpioButton::Disp).expect("open HUD");
    assert_eq!(disp.shell_active, 2);

    let btn = 0x700F_3000u32;
    let mut step_level = |tag: &str, ready: u8, roll_tenths: i16, pitch_tenths: i16| -> Vec<u8> {
        let mut spec = Am33StepSpec {
            budget: 5_000,
            ..Default::default()
        };
        spec.mem_writes.insert(btn, vec![0u8; 8]);
        spec.mem_writes.insert(
            ipc_layout::INPUT_MBOX_MN103_BASE,
            2u32.to_le_bytes().to_vec(),
        );
        spec.mem_writes.insert(0x7092_DAC8, vec![ready]);
        spec.mem_writes.insert(
            0x7092_DAA0,
            [roll_tenths.to_le_bytes(), pitch_tenths.to_le_bytes()].concat(),
        );
        spec.regs.insert(REG_A0, btn);
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_LIVE_KEYS_SITE);
        spec.stops.insert(MN103_LIVE_KEYS_RETURN, "ok".to_string());
        spec.dumps.insert("ae".to_string(), (0xB31F_EC68, 0x18));
        let res = mach.am33.run(&spec).expect(tag);
        assert_eq!(res.stop, "ok", "{tag}");
        let ae_bytes = &res.dumps["ae"];
        mach.arm.mem_write(0x331F_EC68, ae_bytes).expect("write ae");
        mach.mark_mn103_write(0x331F_EC68, ae_bytes.len() as u32);
        mach.call_arm(mach.fn_ipc_dispatch, 10, 0, 0, 0)
            .expect("poll");
        mach.arm
            .mem_read(mach.active_fb_arm as u64, 480 * 2944)
            .expect("read OSD")
    };

    // 1. Sensor not ready -> gauge hidden
    let off_fb = step_level("level_off", 0, 0, 0);
    // 2. Ready at 0.0 deg -> gauge appears
    let level_fb = step_level("level_0", 1, 0, 0);
    assert_ne!(level_fb, off_fb, "ready sensor must draw horizon gauge");
    // 3. Tilt +15.0 deg -> bar changes
    let tilt_fb = step_level("level_15", 1, 150, 50);
    assert_ne!(tilt_fb, level_fb);
    // 4. Return to 0.0 deg -> zero ghosting
    let back_fb = step_level("level_back", 1, 0, 0);
    assert_eq!(
        back_fb, level_fb,
        "returning to 0.0 deg must erase tilted bar"
    );
    // 5. Portrait +90.0 deg normalizes to 0.0 deg
    let port_fb = step_level("level_90", 1, 900, 0);
    assert_eq!(
        port_fb, level_fb,
        "portrait +90.0 deg must match 0.0 deg gauge"
    );

    // 6. Per-frame OSD swap tick alone (no key press) continuously mirrors 0x7092DAA0/DAC8!
    let current = mach.arm.mem_read(0x331F_EC40, 64).expect("read current");
    let mut tick = Am33StepSpec {
        budget: 5_000,
        ..Default::default()
    };
    tick.mem_writes.insert(
        ipc_layout::INPUT_MBOX_MN103_BASE,
        2u32.to_le_bytes().to_vec(),
    );
    tick.mem_writes.insert(0xB31F_EC40, current);
    tick.mem_writes.insert(0x7092_DAC8, vec![1]);
    tick.mem_writes.insert(
        0x7092_DAA0,
        [180i16.to_le_bytes(), (-40i16).to_le_bytes()].concat(),
    );
    tick.regs.insert(REG_SP, 0x700F_0000);
    tick.regs.insert(REG_PC, MN103_OSD_SWAP_SITE);
    tick.stops
        .insert(MN103_OSD_SWAP_SKIP_RETURN, "ok".to_string());
    tick.dumps.insert("ae".to_string(), (0xB31F_EC40, 0x40));
    let tick_res = mach.am33.run(&tick).expect("vsync tick");
    assert_eq!(tick_res.stop, "ok");
    let vsync_bytes = &tick_res.dumps["ae"];
    assert_eq!(
        vsync_bytes[0x37], 1,
        "swap tick must mirror level-ready flag"
    );
    assert_eq!(
        i16::from_le_bytes([vsync_bytes[0x3C], vsync_bytes[0x3D]]),
        180
    );
    mach.arm
        .mem_write(0x331F_EC40, vsync_bytes)
        .expect("write vsync ae");
    mach.mark_mn103_write(0x331F_EC40, vsync_bytes.len() as u32);
    assert!(mach.call_arm(mach.fn_ipc_dispatch, 10, 0, 0, 0).unwrap() > 0);
    let vsync_fb = mach
        .arm
        .mem_read(mach.active_fb_arm as u64, 480 * 2944)
        .expect("read vsync fb");
    assert_ne!(
        vsync_fb, port_fb,
        "level change on OSD tick must redraw HUD"
    );
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn m_mode_constant_preview_default_on_am33() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let inp = encode_input_hook(MN103_INPUT_HOOK_ADDR, false);
    let mut cp_pat = vec![0xFCu8, 0xA8];
    cp_pat.extend_from_slice(&0x7010_156Cu32.to_le_bytes());
    let cp_idx = inp
        .windows(cp_pat.len())
        .position(|w| w == cp_pat.as_slice())
        .expect("locate Constant Preview block");
    let start_pc = MN103_INPUT_HOOK_ADDR + (cp_idx as u32) - 10;
    let ret_pc = MN103_INPUT_HOOK_ADDR + (inp.len() as u32) - 3;

    let mut prog = fs::read(&paths.prog_bin).expect("read 00_program");
    if prog.len() > BANK_PRESERVING_PREFIX {
        prog.truncate(BANK_PRESERVING_PREFIX);
    }
    let s6_off = (MN103_INPUT_HOOK_ADDR - 0x4000_0000) as usize;
    prog[s6_off..s6_off + inp.len()].copy_from_slice(&inp);
    let prog2 = fs::read(&paths.prog2_bin).expect("read 02_program2");
    let am33 = Am33Runner::new(paths.sim_bin.clone(), &prog, &prog2).expect("runner");

    let run_mode = |mode_byte: u8, init_cp: u8| -> (u8, u8) {
        let mut spec = Am33StepSpec {
            budget: 200,
            ..Default::default()
        };
        spec.mem_writes.insert(0x7010_1224, vec![mode_byte]);
        spec.mem_writes.insert(0x7010_156C, vec![init_cp]);
        spec.mem_writes.insert(0x700F_C960, vec![0]);
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, start_pc);
        spec.stops.insert(ret_pc, "done".to_string());
        spec.dumps.insert("cp".to_string(), (0x7010_156C, 1));
        spec.dumps.insert("apply".to_string(), (0x700F_C960, 1));
        let res = am33.run(&spec).expect("cp block");
        assert_eq!(res.stop, "done");
        (res.dumps["cp"][0], res.dumps["apply"][0])
    };

    assert_eq!(
        run_mode(18, 0),
        (1, 1),
        "M mode must auto-enable Constant Preview + apply"
    );
    assert_eq!(
        run_mode(18, 1),
        (1, 0),
        "M mode with CP already ON must not re-dirty apply"
    );
    assert_eq!(
        run_mode(11, 0),
        (0, 0),
        "P mode must leave Constant Preview untouched"
    );
}

#[test]
fn stage6_m_mode_real_0x700fc718_exposure_preview_tint_cosim() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");
    assert_eq!(
        mach.press_gpio_button(GpioButton::Disp)
            .unwrap()
            .shell_active,
        2
    );

    // Ensure Stage 4b OSD hook bytes are present (already patched into mach.am33, verify mirror_hud_ae)
    let _ = encode_osd_hook(MN103_OSD_HOOK_ADDR);
    let step_meter = |mach: &mut Gm1CosimMachine, tag: &str, meter_thirds: i16| -> u32 {
        let current = mach.arm.mem_read(0x331F_EC40, 64).expect("read current");
        let mut spec = Am33StepSpec {
            budget: 5_000,
            ..Default::default()
        };
        spec.mem_writes.insert(
            ipc_layout::INPUT_MBOX_MN103_BASE,
            2u32.to_le_bytes().to_vec(),
        );
        spec.mem_writes.insert(0xB31F_EC40, current);
        spec.mem_writes.insert(0x7010_1224, vec![18]); // M mode
        spec.mem_writes.insert(0x7010_2B1C, vec![0]); // AUTO ISO
        spec.mem_writes.insert(
            0x700F_C70E,
            [1024u16.to_le_bytes(), 1792u16.to_le_bytes()].concat(),
        );
        spec.mem_writes
            .insert(0x700F_C718, meter_thirds.to_le_bytes().to_vec());
        spec.mem_writes
            .insert(0x700F_C724, 400u16.to_le_bytes().to_vec());
        spec.mem_writes.insert(
            0x7010_2CE0,
            [1024u16.to_le_bytes(), 1792u16.to_le_bytes()].concat(),
        );
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_OSD_SWAP_SITE);
        spec.stops
            .insert(MN103_OSD_SWAP_SKIP_RETURN, "ok".to_string());
        spec.dumps.insert("osd".to_string(), (0xB31F_EC40, 0x40));
        let res = mach.am33.run(&spec).expect(tag);
        assert_eq!(res.stop, "ok", "{tag}");
        let osd_bytes = &res.dumps["osd"];
        mach.arm
            .mem_write(0x331F_EC40, osd_bytes)
            .expect("write osd");
        mach.mark_mn103_write(0x331F_EC40, osd_bytes.len() as u32);
        mach.call_arm(mach.fn_ipc_dispatch, 10, 0, 0, 0)
            .expect("poll");
        let off = 120 * 2944 + 360 * 4;
        mach.arm
            .read_u32((mach.active_fb_arm + off) as u64)
            .expect("sample center px")
    };

    assert_eq!(step_meter(&mut mach, "dark_3ev", -9), 0x0000_0000);
    let fb_dark_bar = mach
        .arm
        .mem_read((mach.active_fb_arm + 412 * 2944) as u64, 68 * 2944)
        .expect("dark bar");
    assert_eq!(step_meter(&mut mach, "bright_2ev", 6), 0x0000_0000);
    let fb_bright_bar = mach
        .arm
        .mem_read((mach.active_fb_arm + 412 * 2944) as u64, 68 * 2944)
        .expect("bright bar");
    assert_ne!(
        fb_dark_bar, fb_bright_bar,
        "M-mode bottom HUD bar (EV pill + analog needle) must visibly update with 0x700FC718"
    );
    assert_eq!(step_meter(&mut mach, "matched_0ev", 0), 0x0000_0000);
    assert_eq!(mach.cache_violations(), Vec::new());
}
