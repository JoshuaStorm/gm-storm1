//! Stage 5 still grading, ARMv7-A Y-plane instruction budget, hardware-grounded `hw_profiles`
//! (6 capture geometries, P/A/S/M AVIO, AF box, capacitive touch, video recording),
//! format==1 line-interleaved signed-i8 YUV422, Pass 1 pool10 protection, and RTOS preemption tests.

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;

use gm1_cosim::am33::{
    Am33Runner, Am33StepSpec, REG_A0, REG_A1, REG_A2, REG_D1, REG_D2, REG_D3, REG_PC, REG_SP,
};
use gm1_cosim::hw_profiles::{
    AF_BOX_SILICON_FIXTURE, AVIO_HISTO_ENABLE_BIT, AVIO_MMIO_PROFILES, AVIO_VIDEO_ENABLE_BIT,
    SHOOTING_MODE_PROFILES, STAGE5_CAPTURE_PROFILES,
};
use gm1_cosim::unicorn::{
    UC_ARM_REG_CPSR, UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R10,
    UC_ARM_REG_R11, UC_ARM_REG_R12, UC_ARM_REG_R2, UC_ARM_REG_R3, UC_ARM_REG_R4, UC_ARM_REG_R5,
    UC_ARM_REG_R6, UC_ARM_REG_R7, UC_ARM_REG_R8, UC_ARM_REG_R9, UC_ARM_REG_SP, UC_HOOK_CODE,
    UC_HOOK_MEM_WRITE,
};
use gm1_cosim::{ArtifactPaths, Gm1CosimMachine, Stage5FastJob};
use gm1_hal::ipc_layout;
use gm1_lut::{DateStampMode, GlitchLayer, GrainAlgorithm, GrainStrength, HalationMode};
use gm1_mn103::patch::{patch_mn103_firmware, Mn103PatchOptions, BANK_PRESERVING_PREFIX};
use gm1_mn103::{
    encode_still_hook, IPC_CLASS2_MASK_ADDR, IPC_SERVICE_0X8013_BIT, MN103_INPUT_HOOK_ADDR,
    MN103_INPUT_LIVE_KEYS_OFF, MN103_IPC_SEND, MN103_LIVE_KEYS_TARGET, MN103_STILL_HOOK_ADDR,
    MN103_TASK27_SEND_MSG, STILL_WAIT_BACKOFF, STILL_WAIT_OUTER,
};
use gm1_ui_core::{FixedName, StormConfig};

fn u32_words(bytes: &[u8]) -> Vec<u32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&c| u32::from_le_bytes(c))
        .collect()
}

fn enable_grain_glitch_stamp(mach: &mut Gm1CosimMachine) {
    mach.mutate_storm_config(|cfg| {
        let p = &mut cfg.slots[0].params;
        p.grain_algo = GrainAlgorithm::FastHashLuma;
        p.grain_strength = GrainStrength::Strong;
        p.glitch_rack.toggle_layer(GlitchLayer::PixelSort);
        p.date_stamp = DateStampMode::Quartz90s;
    })
    .expect("enable Stage 5 FX on slot 0");
}

#[test]
fn stage5_mn103_to_arm_nv16_format_u16_and_l2_isolation_am33() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let s5 = encode_still_hook(MN103_STILL_HOOK_ADDR);
    let yc51_bytes = ipc_layout::MAGIC_YC51.to_le_bytes();
    let yc51_pos = s5
        .windows(4)
        .position(|w| w == yc51_bytes)
        .expect("YC51 immediate in encode_still_hook");
    let stop_after_publish = MN103_STILL_HOOK_ADDR + (yc51_pos as u32) + 5;
    let msg_addr = 0x700F_3F00u32;
    let job_addr = 0x700F_4000u32;
    let stage6_sentinel: Vec<u8> = (0..16u32)
        .flat_map(|i| (0xA500_0000 + i).to_le_bytes())
        .collect();

    let mut prog = fs::read(&paths.prog_bin).expect("read 00_program");
    if prog.len() > BANK_PRESERVING_PREFIX {
        prog.truncate(BANK_PRESERVING_PREFIX);
    }
    let s5_off = (MN103_STILL_HOOK_ADDR - 0x4000_0000) as usize;
    prog[s5_off..s5_off + s5.len()].copy_from_slice(&s5);
    let prog2 = fs::read(&paths.prog2_bin).expect("read 02_program2");
    let am33 = Am33Runner::new(paths.sim_bin.clone(), &prog, &prog2).expect("init runner");

    let run_case = |msg_id: u32,
                    width: u32,
                    height: u32,
                    active_bank: u32,
                    stop_addr: u32,
                    stop_name: &str| {
        let msg: Vec<u8> = [0x001E_0016u32, msg_id, job_addr, 0]
            .iter()
            .flat_map(|w| w.to_le_bytes())
            .collect();
        let mut job = vec![0u8; 80];
        job[12..16].copy_from_slice(&0x9200_0040u32.to_le_bytes());
        job[16..20].copy_from_slice(&0x9580_0000u32.to_le_bytes());
        job[24..28].copy_from_slice(&width.to_le_bytes());
        job[28..32].copy_from_slice(&height.to_le_bytes());
        job[40..44].copy_from_slice(&4736u32.to_le_bytes());
        job[48..52].copy_from_slice(&3u32.to_le_bytes());
        job[52..56].copy_from_slice(&4736u32.to_le_bytes());

        let mut spec = Am33StepSpec {
            extra_maps: vec![
                (0x93F0_1000, 0x0000_1000),
                (0xB000_0000, 0x0100_0000),
                (0x9C02_A000, 0x0000_1000),
            ],
            budget: 40_000,
            ..Default::default()
        };
        spec.mem_writes.insert(
            IPC_CLASS2_MASK_ADDR,
            IPC_SERVICE_0X8013_BIT.to_le_bytes().to_vec(),
        );
        spec.mem_writes.insert(msg_addr, msg);
        spec.mem_writes.insert(job_addr, job);
        spec.mem_writes.insert(0x7010_1252, vec![0]);
        spec.mem_writes.insert(
            ipc_layout::ACTIVE_BANK_MN103_ADDR,
            active_bank.to_le_bytes().to_vec(),
        );
        spec.mem_writes.insert(
            ipc_layout::STILL_FX_ACTIVE_MN103_ADDR,
            1u32.to_le_bytes().to_vec(),
        );
        spec.mem_writes
            .insert(ipc_layout::INPUT_MBOX_MN103_BASE, stage6_sentinel.clone());
        spec.regs.insert(REG_A0, msg_addr);
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(REG_PC, MN103_STILL_HOOK_ADDR);
        spec.stops.insert(stop_addr, stop_name.to_string());
        spec.dumps
            .insert("s5".to_string(), (ipc_layout::STILL_DESC_MN103_BASE, 64));
        spec.dumps
            .insert("s6".to_string(), (ipc_layout::INPUT_MBOX_MN103_BASE, 64));
        let res = am33.run(&spec).expect("stage5 am33");
        let words = u32_words(&res.dumps["s5"]);
        let s6 = res.dumps["s6"].clone();
        (res, words, s6)
    };

    // 1. Full-res 4592x3448 0xF8060040 JPEG encode -> publishes YC51 cleanly & isolates Stage 6
    let (r1, w1, s6_bytes) = run_case(0xF806_0040, 4592, 3448, 1, stop_after_publish, "published");
    assert_eq!(r1.stop, "published");
    assert_eq!(w1[0], ipc_layout::MAGIC_YC51);
    assert_eq!(w1[1], 0x9200_0040);
    assert_eq!(w1[2], 4736);
    assert_eq!(w1[3], 4592);
    assert_eq!(w1[4], 3448);
    assert_eq!(w1[5], 3);
    assert_eq!(w1[6], 2);
    assert_eq!(w1[7], 0);
    assert_eq!(w1[8], 1);
    assert_eq!(w1[10], 1);
    assert_eq!(w1[12], 0x9580_0000);
    assert_eq!(w1[13], 4736);
    assert_eq!(s6_bytes, stage6_sentinel);

    let replay_call = MN103_STILL_HOOK_ADDR + 0x0B;

    // 2. 160x120 thumbnail -> skips YC51
    let (rt, wt, _) = run_case(0xF806_0040, 160, 120, 1, replay_call, "replayed");
    assert_eq!(rt.stop, "replayed");
    assert_eq!(wt[0], 0);
    assert_eq!(wt[8], 1);
    assert_eq!(wt[10], 0);

    // 3. 0xF8060043 JPEG decode -> skips YC51
    let (rd, wd, _) = run_case(0xF806_0043, 4592, 3448, 1, replay_call, "replayed");
    assert_eq!(rd.stop, "replayed");
    assert_eq!(wd[0], 0);
    assert_eq!(wd[8], 1);
    assert_eq!(wd[10], 0);

    // 4. StockFallbackMode (ACTIVE_BANK = 0xFF) -> skips YC51
    let (rs, ws, _) = run_case(0xF806_0042, 4592, 3448, 0xFF, replay_call, "replayed");
    assert_eq!(rs.stop, "replayed");
    assert_eq!(ws[0], 0);
    assert_eq!(ws[8], 1);
    assert_eq!(ws[10], 1);
}

#[test]
fn stage5_end_to_end_am33_to_arm_still_grading_cosim() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let s5 = encode_still_hook(MN103_STILL_HOOK_ADDR);
    let wait_off = s5
        .windows(3)
        .position(|w| w == [0xF8, 0x01, 0x1C])
        .expect("wait_loop marker");
    let wait_pc = MN103_STILL_HOOK_ADDR + (wait_off as u32);
    let replay_call = MN103_STILL_HOOK_ADDR + 0x0B;

    let (w, h, stride) = (1024u32, 64u32, 1024u32);
    let (y_mn103, uv_mn103) = (0x9380_0000u32, 0x9390_0000u32);
    let (y_arm, uv_arm) = (0x3380_0000u32, 0x3390_0000u32);
    let raw_y: Vec<u8> = (0..(stride * h) as usize)
        .map(|i| (((i * 17 + 53) ^ (i >> 3)) & 0xFF) as u8)
        .collect();
    let raw_uv: Vec<u8> = (0..(stride * h) as usize)
        .map(|i| (((i * 11 + 109) ^ (i >> 2)) & 0xFF) as u8)
        .collect();
    let msg_addr = 0x700F_3F00u32;
    let job_addr = 0x700F_4000u32;
    let msg: Vec<u8> = [0x001E_0016u32, 0xF806_0040, job_addr, 0]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let mut job = vec![0u8; 80];
    job[12..16].copy_from_slice(&y_mn103.to_le_bytes());
    job[16..20].copy_from_slice(&uv_mn103.to_le_bytes());
    job[24..28].copy_from_slice(&w.to_le_bytes());
    job[28..32].copy_from_slice(&h.to_le_bytes());
    job[40..44].copy_from_slice(&stride.to_le_bytes());
    job[48..52].copy_from_slice(&3u32.to_le_bytes());
    job[52..56].copy_from_slice(&stride.to_le_bytes());

    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");
    mach.arm.mem_write(y_arm as u64, &raw_y).expect("write Y");
    mach.arm
        .mem_write(uv_arm as u64, &raw_uv)
        .expect("write UV");
    enable_grain_glitch_stamp(&mut mach);

    // Phase 1: AM33-2 publishes YC51 & invokes MN103_IPC_SEND
    let mut p1 = Am33StepSpec {
        extra_maps: vec![
            (0x93F0_1000, 0x0000_1000),
            (0xB000_0000, 0x0100_0000),
            (0x9C02_A000, 0x0000_1000),
        ],
        ..Default::default()
    };
    p1.mem_writes.insert(
        IPC_CLASS2_MASK_ADDR,
        IPC_SERVICE_0X8013_BIT.to_le_bytes().to_vec(),
    );
    p1.mem_writes.insert(msg_addr, msg.clone());
    p1.mem_writes.insert(job_addr, job.clone());
    p1.mem_writes.insert(
        ipc_layout::ACTIVE_BANK_MN103_ADDR,
        0u32.to_le_bytes().to_vec(),
    );
    p1.mem_writes.insert(
        ipc_layout::STILL_FX_ACTIVE_MN103_ADDR,
        1u32.to_le_bytes().to_vec(),
    );
    p1.regs.insert(REG_A0, msg_addr);
    p1.regs.insert(REG_SP, 0x700F_0000);
    p1.regs.insert(REG_PC, MN103_STILL_HOOK_ADDR);
    p1.stops.insert(MN103_IPC_SEND, "ipc_send".to_string());
    p1.dumps
        .insert("desc".to_string(), (ipc_layout::STILL_DESC_MN103_BASE, 64));
    p1.dumps
        .insert("pkt".to_string(), (ipc_layout::IPC_PKT_MN103_BASE, 12));
    let r1 = mach.am33.run(&p1).expect("Phase 1");
    assert_eq!(r1.stop, "ipc_send");
    assert_eq!(u32_words(&r1.dumps["pkt"]), vec![11, 0, 0]);

    // Phase 2: ARM grades both Y and UV planes and replies "STR1"
    mach.arm
        .mem_write(ipc_layout::STILL_DESC_ARM_BASE as u64, &r1.dumps["desc"])
        .expect("write desc");
    mach.mark_mn103_write(ipc_layout::STILL_DESC_ARM_BASE, 64);
    mach.arm
        .mem_write(0x0041_E000, &r1.dumps["pkt"])
        .expect("write pkt");
    mach.mark_mn103_write(y_arm, raw_y.len() as u32);
    mach.mark_mn103_write(uv_arm, raw_uv.len() as u32);
    assert_eq!(
        mach.call_arm(mach.fn_ipc_native_cb, 0x0041_E000, 12, 0, 0)
            .expect("native cb"),
        0
    );
    let graded_y = mach
        .arm
        .mem_read(y_arm as u64, raw_y.len())
        .expect("read Y");
    let graded_uv = mach
        .arm
        .mem_read(uv_arm as u64, raw_uv.len())
        .expect("read UV");
    assert_ne!(graded_y, raw_y, "ARMv7-A must grade full Y plane");
    assert_ne!(graded_uv, raw_uv, "ARMv7-A must grade full UV plane");
    let reply_desc = mach
        .arm
        .mem_read(ipc_layout::STILL_DESC_ARM_BASE as u64, 64)
        .expect("read reply desc");
    assert_eq!(u32_words(&reply_desc)[7], ipc_layout::MAGIC_STR1);

    // Phase 3: AM33-2 sees STR1 in wait_loop and replays call 0x7bd30807 cleanly!
    let mut p2 = Am33StepSpec {
        extra_maps: vec![(0xB000_0000, 0x0100_0000), (0x9C02_A000, 0x0000_1000)],
        ..Default::default()
    };
    p2.mem_writes.insert(msg_addr, msg);
    p2.mem_writes.insert(job_addr, job);
    p2.mem_writes
        .insert(ipc_layout::STILL_DESC_MN103_BASE, reply_desc);
    p2.mem_writes.insert(
        ipc_layout::ACTIVE_BANK_MN103_ADDR,
        0u32.to_le_bytes().to_vec(),
    );
    p2.mem_writes.insert(
        ipc_layout::STILL_FX_ACTIVE_MN103_ADDR,
        1u32.to_le_bytes().to_vec(),
    );
    p2.mem_writes.insert(
        0x700E_FFFC,
        (MN103_STILL_HOOK_ADDR + 0x09).to_le_bytes().to_vec(),
    );
    p2.regs.insert(REG_D1, 4);
    p2.regs.insert(REG_A0, msg_addr);
    p2.regs.insert(REG_A1, ipc_layout::STILL_DESC_MN103_BASE);
    p2.regs.insert(REG_D2, y_mn103);
    p2.regs.insert(REG_D3, 0x0020_0000);
    p2.regs.insert(REG_A2, uv_mn103);
    p2.regs.insert(REG_PC, wait_pc);
    p2.regs.insert(REG_SP, 0x700E_FFF8);
    p2.stops.insert(replay_call, "replayed".to_string());
    let r2 = mach.am33.run(&p2).expect("Phase 3");
    assert_eq!(r2.stop, "replayed");
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn stage5_armv7_perf_budget_y_plane_fx() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");
    let insn_count = Rc::new(RefCell::new(0u64));
    let ic = Rc::clone(&insn_count);
    let h_code = mach
        .arm
        .add_code_or_block_hook(UC_HOOK_CODE, 0x002D_2000, 0x0034_0000, move |_, _, _| {
            *ic.borrow_mut() += 1;
        })
        .expect("add code hook");
    mach.arm
        .ctl_remove_cache(0x002D_2000, 0x0034_0000)
        .expect("clear TB cache");

    let (w, h, stride) = (1440u32, 128u32, 1472u32);
    mach.arm
        .mem_write(0x3380_0000, &vec![128u8; (stride * h) as usize])
        .expect("seed Y");

    let mut desc = vec![0u8; 64];
    for (i, word) in [ipc_layout::MAGIC_YC51, 0x9380_0000, stride, w, h, 3, 1]
        .into_iter()
        .enumerate()
    {
        desc[i * 4..(i + 1) * 4].copy_from_slice(&word.to_le_bytes());
    }

    // 1. Clean slot (all FX Off): < 2,000 ARM instructions
    mach.arm
        .mem_write(ipc_layout::STILL_DESC_ARM_BASE as u64, &desc)
        .expect("write desc");
    mach.mark_mn103_write(ipc_layout::STILL_DESC_ARM_BASE, 64);
    *insn_count.borrow_mut() = 0;
    assert_eq!(
        mach.call_arm(mach.fn_ipc_dispatch, 11, 0, 0, 0)
            .expect("clean still"),
        0
    );
    let clean_insns = *insn_count.borrow();
    assert!(
        clean_insns < 2_000,
        "clean slot pass-through too slow: {clean_insns} insns"
    );

    // 2. Date Stamp + GlitchRack + Strong Grain: <= 18.0 insns/px
    enable_grain_glitch_stamp(&mut mach);
    mach.arm
        .mem_write(ipc_layout::STILL_DESC_ARM_BASE as u64, &desc)
        .expect("write desc");
    mach.mark_mn103_write(ipc_layout::STILL_DESC_ARM_BASE, 64);
    *insn_count.borrow_mut() = 0;
    assert_eq!(
        mach.call_arm(mach.fn_ipc_dispatch, 11, 0, 0, 0)
            .expect("fx still"),
        0
    );
    let fx_insns = *insn_count.borrow();
    mach.arm.hook_del(h_code).expect("del code hook");
    let insns_per_px = (fx_insns as f64) / ((w * h) as f64);
    assert!(
        insns_per_px <= 18.0,
        "Stage 5 Y-plane FX exceeded perf budget: {insns_per_px:.2} insns/px ({fx_insns} total)"
    );
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn hw_profiles_stage5_all_6_capture_modes_cosim() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");
    enable_grain_glitch_stamp(&mut mach);

    for prof in STAGE5_CAPTURE_PROFILES {
        let rep = mach
            .capture_still_stage5_fast(&Stage5FastJob {
                src_y_mn103: prof.src_y_mn103,
                y_stride: prof.y_stride,
                width: prof.width,
                height: prof.cosim_height,
                fmt: prof.fmt,
                ..Default::default()
            })
            .expect(prof.name);
        assert_eq!(rep.arm_status, Some(0), "{}", prof.name);
        assert_eq!(rep.done_magic, ipc_layout::MAGIC_STR1, "{}", prof.name);
        assert_eq!(rep.phase3_stop, "reached_jpeg_dma", "{}", prof.name);
        assert!(
            rep.changed_bytes > 20_000,
            "{}: no pixels graded",
            prof.name
        );
        assert_eq!(mach.memprot_violations(), Vec::new(), "{}", prof.name);
    }
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn hw_profiles_pasm_modes_avio_histogram_and_playback_cosim() {
    // 1. Verify AVIO MMIO histogram (bit 29) and video (bit 26) contract from Service-USB captures
    let get_avio = |name: &str| {
        AVIO_MMIO_PROFILES
            .iter()
            .find(|p| p.name == name)
            .expect("AVIO profile")
            .plane_mask
    };
    assert_ne!(get_avio("mode_p_histo_on") & AVIO_HISTO_ENABLE_BIT, 0);
    assert_eq!(get_avio("mode_p_histo_off") & AVIO_HISTO_ENABLE_BIT, 0);
    assert_ne!(get_avio("mode_video") & AVIO_VIDEO_ENABLE_BIT, 0);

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
    let am33 = Am33Runner::new(paths.sim_bin.clone(), &prog, &prog2).expect("runner");

    // 2. Entry 3 across P/A/S/M profiles: Constant Preview enables ONLY in M mode (0x12)
    let btn_struct = 0x700F_3000u32;
    for name in ["P_histo_off", "A", "S", "M"] {
        let prof = SHOOTING_MODE_PROFILES
            .iter()
            .find(|p| p.name == name)
            .expect("shooting mode profile");
        let mut spec = Am33StepSpec::default();
        spec.regs.insert(REG_A0, btn_struct);
        spec.regs.insert(REG_SP, 0x700F_0000);
        spec.regs.insert(
            REG_PC,
            MN103_INPUT_HOOK_ADDR + (MN103_INPUT_LIVE_KEYS_OFF as u32),
        );
        spec.stops
            .insert(MN103_LIVE_KEYS_TARGET, "live_pass".to_string());
        spec.mem_writes.insert(btn_struct, vec![0u8; 8]);
        spec.mem_writes.insert(
            ipc_layout::INPUT_MBOX_MN103_BASE,
            2u32.to_le_bytes().to_vec(),
        );
        spec.mem_writes.insert(0x7010_1224, vec![prof.mode_byte]);
        spec.mem_writes.insert(0x7010_156C, vec![0]);
        spec.mem_writes.insert(0x700F_C960, vec![0]);
        spec.dumps.insert("cp".to_string(), (0x7010_156C, 1));
        spec.dumps.insert("apply".to_string(), (0x700F_C960, 1));
        let res = am33.run(&spec).expect(name);
        assert_eq!(res.stop, "live_pass", "{name}");
        let expected_cp = u8::from(prof.mode_byte == 0x12);
        assert_eq!(res.dumps["cp"][0], expected_cp, "{name}: CP mismatch");
        assert_eq!(
            res.dumps["apply"][0], expected_cp,
            "{name}: CP apply mismatch"
        );
    }
}

#[test]
fn hw_profiles_af_focus_box_cosim() {
    let (x0, y0, x1, y1) = AF_BOX_SILICON_FIXTURE.box_rect;
    let max_x = AF_BOX_SILICON_FIXTURE.lcd_bounds_val & 0xFFFF;
    let max_y = (AF_BOX_SILICON_FIXTURE.lcd_bounds_val >> 16) & 0xFFFF;
    assert_eq!((max_x, max_y), (639, 479));
    assert!(x0 < x1 && x1 <= max_x);
    assert!(y0 < y1 && y1 <= max_y);

    let cx_osd = ((x0 + x1) / 2) * 720 / (max_x + 1);
    let cy_osd = (y0 + y1) / 2;
    assert!(cx_osd < 720 && cy_osd < 480);

    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");
    let osd_buf = 0x3430_0000u32;
    let osd_nbytes = 720 * 480 * 4;
    mach.arm
        .mem_write(osd_buf as u64, &vec![0u8; osd_nbytes])
        .expect("zero OSD");
    mach.call_arm(mach.fn_on_input, 3, cx_osd, cy_osd, 0)
        .expect("TouchTap");
    let drawn = mach
        .call_arm(mach.fn_render_osd, osd_buf, 0, 0, 0)
        .expect("render OSD");
    assert!(drawn > 0);
    let osd_after = mach.arm.mem_read(osd_buf as u64, osd_nbytes).expect("read");
    assert!(osd_after.iter().any(|&b| b != 0));
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn hw_profiles_capacitive_touch_cosim() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");
    let osd_buf = 0x3430_0000u32;
    let osd_nbytes = 720 * 480 * 4;

    let render_snap = |m: &mut Gm1CosimMachine| -> Vec<u8> {
        m.arm
            .mem_write(osd_buf as u64, &vec![0u8; osd_nbytes])
            .expect("clear");
        assert!(m.call_arm(m.fn_render_osd, osd_buf, 0, 0, 0).unwrap() > 0);
        m.arm.mem_read(osd_buf as u64, osd_nbytes).expect("read")
    };

    let h_live = render_snap(&mut mach);
    // Non-interactive top-bar gap tap -> clean no-op
    mach.call_arm(mach.fn_on_input, 3, 470, 20, 0).unwrap();
    assert_eq!(
        render_snap(&mut mach),
        h_live,
        "Top-bar gap tap must be no-op"
    );

    // Tap [PEAK] pill
    mach.call_arm(mach.fn_on_input, 3, 548, 20, 0).unwrap();
    let h_peak = render_snap(&mut mach);
    assert_ne!(h_peak, h_live, "[PEAK] tap must update HUD");

    // Tap [ZEBRA] pill
    mach.call_arm(mach.fn_on_input, 3, 608, 20, 0).unwrap();
    let h_zebra = render_snap(&mut mach);
    assert_ne!(h_zebra, h_peak, "[ZEBRA] tap must update HUD");

    // Open Q.MENU, verify left-half no-op, tap row 1, close Q.MENU back to Live View
    mach.call_arm(mach.fn_on_input, 0, 8, 0, 0).unwrap();
    let h_qmenu = render_snap(&mut mach);
    assert_ne!(h_qmenu, h_zebra);
    mach.call_arm(mach.fn_on_input, 3, 120, 240, 0).unwrap();
    assert_eq!(
        render_snap(&mut mach),
        h_qmenu,
        "Left-half tap must be no-op"
    );
    mach.call_arm(mach.fn_on_input, 3, 540, 130, 0).unwrap();
    let h_selected = render_snap(&mut mach);
    assert_ne!(h_selected, h_qmenu);
    mach.call_arm(mach.fn_on_input, 0, 8, 0, 0).unwrap();
    let h_back = render_snap(&mut mach);
    assert_ne!(h_back, h_selected);
    assert_ne!(h_back, h_zebra);
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn hw_profiles_video_recording_cosim() {
    let vid = AVIO_MMIO_PROFILES
        .iter()
        .find(|p| p.name == "mode_video")
        .expect("mode_video profile");
    let reg_6eac = vid.plane_mask;
    assert_ne!(reg_6eac & AVIO_VIDEO_ENABLE_BIT, 0);
    assert_eq!(reg_6eac & AVIO_HISTO_ENABLE_BIT, 0);

    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");
    assert_ne!(mach.fn_video_hook, 0);

    let still_guard = vec![0x5Au8; 256];
    mach.arm
        .mem_write(0x3200_0040, &still_guard)
        .expect("seed still guard");
    let desc_addr = 0x3450_0000u32;
    let vid_buf = 0x3450_1000u32;
    let (w, h) = (32u32, 16u32);
    let mut frame_bytes = Vec::with_capacity((w * h * 2) as usize);
    for _ in 0..(w * h / 2) {
        frame_bytes.extend_from_slice(&[110, 128, 130, 128]);
    }
    mach.arm
        .mem_write(vid_buf as u64, &frame_bytes)
        .expect("write YUYV");
    let mut desc = Vec::with_capacity(28);
    desc.extend_from_slice(&vid_buf.to_le_bytes());
    desc.extend_from_slice(&(frame_bytes.len() as u32).to_le_bytes());
    desc.extend_from_slice(&w.to_le_bytes());
    desc.extend_from_slice(&h.to_le_bytes());
    desc.extend_from_slice(&(w * 2).to_le_bytes());
    desc.extend_from_slice(b"YUYV");
    desc.extend_from_slice(&1u32.to_le_bytes());
    mach.arm
        .mem_write(desc_addr as u64, &desc)
        .expect("write desc");

    assert_eq!(mach.call_arm(mach.fn_video_hook, 6, 0, 0, 0).unwrap(), 0);
    assert_eq!(mach.call_arm(mach.fn_video_hook, 1, 0, 0, 0).unwrap(), 0);
    let rc_frame = mach
        .call_arm(mach.fn_video_hook, 2, desc_addr, 0, 0)
        .unwrap();
    assert_ne!(rc_frame, 0xFFFF_FFFF);
    assert_eq!(mach.call_arm(mach.fn_video_hook, 3, 0, 0, 0).unwrap(), 0);
    assert_eq!(
        mach.arm.mem_read(0x3200_0040, still_guard.len()).unwrap(),
        still_guard,
        "Video recording hook must never touch Stage 5 still SDRAM buffer"
    );
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn p2_stage5_zero_lag_bypass_when_fx_off_and_active_when_fx_on_cosim() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");

    // 1. Default slot has all still FX Off -> STILL_FX_ACTIVE == 0
    assert_eq!(
        mach.arm
            .read_u32(ipc_layout::STILL_FX_ACTIVE_ARM_ADDR as u64)
            .unwrap(),
        0
    );

    let msg_ptr = 0x700F_4000u32;
    let job_ptr = 0x700F_4100u32;
    let mut job_bytes = vec![0u8; 64];
    job_bytes[12..16].copy_from_slice(&0x9200_0040u32.to_le_bytes());
    job_bytes[24..28].copy_from_slice(&4592u32.to_le_bytes());
    job_bytes[28..32].copy_from_slice(&3448u32.to_le_bytes());
    job_bytes[40..44].copy_from_slice(&4736u32.to_le_bytes());
    job_bytes[48..52].copy_from_slice(&3u32.to_le_bytes());
    let mut spec = Am33StepSpec::default();
    spec.regs.insert(REG_A0, msg_ptr);
    spec.regs.insert(REG_SP, 0x700F_0000);
    spec.regs.insert(REG_PC, MN103_STILL_HOOK_ADDR);
    spec.stops
        .insert(MN103_TASK27_SEND_MSG, "reached_jpeg_dma".to_string());
    spec.mem_writes.insert(
        msg_ptr,
        [0u32, 0xF806_0040, job_ptr]
            .iter()
            .flat_map(|x| x.to_le_bytes())
            .collect(),
    );
    spec.mem_writes.insert(job_ptr, job_bytes);
    spec.mem_writes.insert(
        ipc_layout::ACTIVE_BANK_MN103_ADDR,
        0u32.to_le_bytes().to_vec(),
    );
    spec.mem_writes
        .insert(ipc_layout::STILL_DESC_MN103_BASE, vec![0u8; 64]);
    spec.dumps
        .insert("desc".to_string(), (ipc_layout::STILL_DESC_MN103_BASE, 64));
    let res = mach.run_am33_with_sync(spec).expect("bypass");
    assert_eq!(res.stop, "reached_jpeg_dma");
    assert_eq!(u32_words(&res.dumps["desc"])[0], 0);
    assert!(
        res.steps < 60,
        "Bypass must exit in <60 steps (zero lag), took {}",
        res.steps
    );

    // 2. Enable Date Stamp -> STILL_FX_ACTIVE == 1 and grades still!
    mach.mutate_storm_config(|cfg| {
        cfg.slots[0].params.date_stamp = DateStampMode::Quartz90s;
    })
    .expect("enable date stamp");
    assert_eq!(
        mach.arm
            .read_u32(ipc_layout::STILL_FX_ACTIVE_ARM_ADDR as u64)
            .unwrap(),
        1
    );
    let st = mach
        .capture_still_stage5_fast(&Stage5FastJob {
            src_y_mn103: 0x9380_0000,
            y_stride: 1472,
            width: 1440,
            height: 128,
            fmt: 1,
            ..Default::default()
        })
        .expect("FX on");
    assert_eq!(st.arm_status, Some(0));
    assert_eq!(st.done_magic, ipc_layout::MAGIC_STR1);
    assert!(st.changed_bytes > 500);
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn p2_stage5_format1_line_interleaved_yuv422_and_signed_chroma_cosim() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");
    mach.mutate_storm_config(|cfg| {
        cfg.slots[0].params.date_stamp = DateStampMode::Quartz90s;
    })
    .expect("date stamp");

    let (w, h, stride) = (1024usize, 128usize, 1024usize);
    let mut y_init = vec![0u8; stride * h * 2];
    for r in 0..h {
        let y_off = (r * 2) * stride;
        y_init[y_off..y_off + w].fill(128);
    }

    let st1 = mach
        .capture_still_stage5_fast(&Stage5FastJob {
            src_y_mn103: 0x9380_0000,
            y_stride: stride as u32,
            width: w as u32,
            height: h as u32,
            fmt: 1,
            y_init: Some(y_init.clone()),
            ..Default::default()
        })
        .expect("format=1 DateStamp");
    assert_eq!(st1.arm_status, Some(0));
    assert_eq!(st1.stages, 1 << 8);
    assert_eq!(
        &st1.y_after[..32 * 2 * stride],
        &y_init[..32 * 2 * stride],
        "Top rows (Y + signed-i8 CbCr) must remain bit-exact after DateStamp round-trip"
    );
    let mut bot_y_changed = 0usize;
    let mut bot_uv_changed = 0usize;
    for r in (h - 32)..h {
        for x in 0..w {
            if st1.y_after[(r * 2) * stride + x] != y_init[(r * 2) * stride + x] {
                bot_y_changed += 1;
            }
            if st1.y_after[(r * 2 + 1) * stride + x] != y_init[(r * 2 + 1) * stride + x] {
                bot_uv_changed += 1;
            }
        }
    }
    assert!(bot_y_changed > 100);
    assert!(bot_uv_changed > 100);

    // Enable Halation + Grain + GlitchRack (DctCrush)
    mach.mutate_storm_config(|cfg| {
        let p = &mut cfg.slots[0].params;
        p.grain_strength = GrainStrength::Strong;
        p.halation = HalationMode::Subtle;
        p.glitch_rack = Default::default();
        p.glitch_rack.toggle_layer(GlitchLayer::DctCrush);
        p.date_stamp = DateStampMode::Quartz90s;
    })
    .expect("enable full format=1 FX");

    let st2 = mach
        .capture_still_stage5_fast(&Stage5FastJob {
            src_y_mn103: 0x9380_0000,
            y_stride: stride as u32,
            width: w as u32,
            height: h as u32,
            fmt: 1,
            ..Default::default()
        })
        .expect("format=1 full FX");
    assert_eq!(st2.arm_status, Some(0));
    let expected_mask = (1 << 0) | (1 << 5) | (1 << 7) | (1 << 8);
    assert_eq!(st2.stages & expected_mask, expected_mask);
    assert!(st2.changed_bytes > 20_000);
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn p2_stage5_pass1_4592_pool10_guard_and_no_blocking_rtos_calls_am33() {
    let blob = encode_still_hook(MN103_STILL_HOOK_ADDR);
    assert!(blob.len() <= 0x100, "encode_still_hook overflowed 256 B");
    let base = MN103_STILL_HOOK_ADDR;
    let mut call_targets: Vec<u32> = Vec::new();
    for off in 0..blob.len().saturating_sub(6) {
        if blob[off] == 0xDD && matches!(blob[off + 5], 0x00 | 0x80 | 0xF0) {
            let rel = i32::from_le_bytes(blob[off + 1..off + 5].try_into().unwrap());
            let tgt = (base + off as u32).wrapping_add(rel as u32);
            call_targets.push(tgt);
            assert!(
                !(0x7BDF_0000..0x7BE0_0000).contains(&tgt),
                "encode_still_hook must never call blocking uITRON kernel 0x{tgt:08x}"
            );
        }
    }
    assert!(
        call_targets.contains(&MN103_IPC_SEND),
        "encode_still_hook must call MN103_IPC_SEND"
    );
    let idx_outer = blob.iter().position(|&b| b == 0x2D).expect("mov imm16, d1");
    let outer_polls = u16::from_le_bytes([blob[idx_outer + 1], blob[idx_outer + 2]]);
    assert_eq!(outer_polls, STILL_WAIT_OUTER);
    assert!(outer_polls > 0 && outer_polls < 0x8000);
    let mut backoff_seq = vec![0x2Cu8];
    backoff_seq.extend_from_slice(&STILL_WAIT_BACKOFF.to_le_bytes());
    backoff_seq.extend_from_slice(&[0x28, 0xFF, 0xC9, 0xFE]);
    assert!(
        blob.windows(backoff_seq.len())
            .any(|w| w == backoff_seq.as_slice()),
        "Expected STILL_WAIT_BACKOFF pure-register backoff inside wait_loop"
    );

    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");

    // Execute wait_loop with d1=2 and magic="YC51" -> timeout cancels YC51 & increments +36
    let wait_pc = base
        + (blob
            .windows(3)
            .position(|w| w == [0xF8, 0x01, 0x1C])
            .unwrap() as u32);
    let done_pc = base + (blob.len() as u32) - 3;
    let mut desc_pending = vec![0u8; 64];
    desc_pending[0..4].copy_from_slice(&ipc_layout::MAGIC_YC51.to_le_bytes());
    let mut to_spec = Am33StepSpec {
        budget: 200_000,
        ..Default::default()
    };
    to_spec
        .regs
        .insert(REG_A1, ipc_layout::STILL_DESC_MN103_BASE);
    to_spec.regs.insert(REG_D1, 2);
    to_spec.regs.insert(REG_SP, 0x700E_FFFC);
    to_spec.regs.insert(REG_PC, wait_pc);
    to_spec.stops.insert(done_pc, "wait_done".to_string());
    to_spec.mem_writes.insert(base, blob.clone());
    to_spec
        .mem_writes
        .insert(ipc_layout::STILL_DESC_MN103_BASE, desc_pending);
    to_spec
        .dumps
        .insert("desc".to_string(), (ipc_layout::STILL_DESC_MN103_BASE, 64));
    let r_to = mach.am33.run(&to_spec).expect("timeout path");
    assert_eq!(r_to.stop, "wait_done");
    assert!(r_to.steps > 60_000);
    let w_to = u32_words(&r_to.dumps["desc"]);
    assert_eq!(w_to[0], 0, "Timeout MUST cancel YC51");
    assert_eq!(
        w_to[9], 1,
        "Timeout counter at STILL_DESC+36 must increment"
    );

    // Ready STR1 exits wait_loop in <10 steps, timeout counter stays 0
    let mut desc_ready = vec![0u8; 64];
    desc_ready[28..32].copy_from_slice(&ipc_layout::MAGIC_STR1.to_le_bytes());
    let mut ok_spec = Am33StepSpec::default();
    ok_spec
        .regs
        .insert(REG_A1, ipc_layout::STILL_DESC_MN103_BASE);
    ok_spec.regs.insert(REG_D1, 2);
    ok_spec.regs.insert(REG_SP, 0x700E_FFFC);
    ok_spec.regs.insert(REG_PC, wait_pc);
    ok_spec.stops.insert(done_pc, "wait_done".to_string());
    ok_spec.mem_writes.insert(base, blob);
    ok_spec
        .mem_writes
        .insert(ipc_layout::STILL_DESC_MN103_BASE, desc_ready);
    ok_spec
        .dumps
        .insert("desc".to_string(), (ipc_layout::STILL_DESC_MN103_BASE, 64));
    let r_ok = mach.am33.run(&ok_spec).expect("ready path");
    assert_eq!(r_ok.stop, "wait_done");
    assert!(r_ok.steps < 10);
    assert_eq!(u32_words(&r_ok.dumps["desc"])[9], 0);

    // 2. Live dual-CPU co-sim of Pass 1 (`src_y=0x9200_0040`, `src_uv=0x9300_0000`, `format=3`)
    mach.mutate_storm_config(|cfg| {
        cfg.slots[0].params.date_stamp = DateStampMode::Quartz90s;
    })
    .expect("enable stamp");
    let lut_arena_guard = mach.arm.mem_read(0x3310_0000, 4096).expect("guard");
    let st = mach
        .capture_still_stage5_fast(&Stage5FastJob {
            src_y_mn103: 0x9200_0040,
            src_uv_mn103: 0x9300_0000,
            y_stride: 4736,
            uv_stride: 4736,
            width: 4592,
            height: 64,
            fmt: 3,
            ..Default::default()
        })
        .expect("Pass 1 pool10 guard");
    assert_eq!(st.arm_status, Some(0));
    assert_eq!(st.done_magic, ipc_layout::MAGIC_STR1);
    assert_eq!(st.stages, 0xFE);
    assert!(st.changed_bytes > 500);
    assert_eq!(
        mach.arm.mem_read(0x3310_0000, 4096).unwrap(),
        lut_arena_guard,
        "LUT_ARENA (0x3310_0000) in pool10 must remain 100% untouched!"
    );
    assert_eq!(mach.cache_violations(), Vec::new());
}

#[test]
fn p2_stage5_hardware_ipi_preemption_reboot_cfg_and_multi_pass_shot_cosim() {
    let Some(paths) = ArtifactPaths::discover_or_skip() else {
        return;
    };
    let mut mach = Gm1CosimMachine::boot(&paths).expect("boot machine");

    // 1. Configure Slot 0 with GAMEBOY 1998 + Extra Grain + Halation + Trinitron + Quartz90s,
    //    REBOOT via gm1_cold_start(), and reload via Stage 4a IPC_CMD_RELOAD_STAGE3B_CONFIG (8)!
    let mut saved_cfg: StormConfig = mach.read_storm_config().expect("read cfg");
    saved_cfg.slots[0].lut_index = 14; // FilmRecipe::GameBoy1998
    saved_cfg.slots[0].lut_name = FixedName::new("GAMEBOY 1998");
    saved_cfg.slots[0].params.grain_algo = GrainAlgorithm::FastHashLuma;
    saved_cfg.slots[0].params.grain_strength = GrainStrength::Extra;
    saved_cfg.slots[0].params.halation = HalationMode::Subtle;
    saved_cfg.slots[0].params.glitch_rack = Default::default();
    saved_cfg.slots[0]
        .params
        .glitch_rack
        .toggle_layer(GlitchLayer::Trinitron);
    saved_cfg.slots[0].params.date_stamp = DateStampMode::Quartz90s;

    assert_eq!(
        mach.call_arm(mach.fn_cold_start, 0, 0, 0, 0).unwrap(),
        ipc_layout::MAGIC_STR1
    );
    assert_eq!(
        mach.arm
            .read_u32(ipc_layout::STILL_FX_ACTIVE_ARM_ADDR as u64)
            .unwrap(),
        0
    );
    assert_eq!(
        mach.load_storm1_cfg_via_stage4a(&saved_cfg)
            .expect("Stage 4a reload"),
        0
    );
    assert_eq!(
        mach.arm
            .read_u32(ipc_layout::STILL_FX_ACTIVE_ARM_ADDR as u64)
            .unwrap(),
        1,
        "Stage 4a boot reload must immediately set STILL_FX_ACTIVE=1"
    );
    mach.set_rtc_date(27, 1, 1, 16, 5).expect("sync RTC");

    // 2. Two back-to-back 5-call physical GM1 shots (`2x 160x120` + `1x 4592x64` + `2x 1440x64`)
    for _ in 0..2 {
        for _ in 0..2 {
            let th = mach
                .capture_still_stage5_fast(&Stage5FastJob {
                    width: 160,
                    height: 120,
                    y_stride: 160,
                    fmt: 1,
                    ..Default::default()
                })
                .expect("thumb");
            assert_eq!(th.am33_phase1_stop, "bypassed_arm");
        }
        let p1 = mach
            .capture_still_stage5_fast(&Stage5FastJob {
                src_y_mn103: 0x9200_0040,
                src_uv_mn103: 0x9300_0000,
                y_stride: 4736,
                uv_stride: 4736,
                width: 4592,
                height: 64,
                fmt: 3,
                ..Default::default()
            })
            .expect("Pass 1");
        assert_eq!(p1.arm_status, Some(0));
        assert_eq!(p1.stages, 0xFE);
        assert!(p1.changed_bytes > 100_000);
        for _ in 0..2 {
            let pn = mach
                .capture_still_stage5_fast(&Stage5FastJob {
                    src_y_mn103: 0x9380_0000,
                    y_stride: 1472,
                    width: 1440,
                    height: 64,
                    fmt: 1,
                    ..Default::default()
                })
                .expect("Pass 2/3");
            assert_eq!(pn.arm_status, Some(0));
            let exp_bits = (1 << 0) | (1 << 2) | (1 << 5) | (1 << 7) | (1 << 8);
            assert_eq!(pn.stages & exp_bits, exp_bits);
        }
    }

    let desc_words = u32_words(
        &mach
            .arm
            .mem_read(ipc_layout::STILL_DESC_ARM_BASE as u64, 64)
            .unwrap(),
    );
    assert_eq!(desc_words[8], 10, "cnt_90 across 2 full 5-pass shots");
    assert_eq!(desc_words[10], 6, "cnt_91 across 2 full 3-pass shots");
    assert_eq!(desc_words[9], 0, "cnt_21090 timeouts must be 0");

    // 3. Preemptive RTOS test: pause ARM mid-`gm1_render_osd_frame` while RuntimeLease is held!
    let arm_gpr = [
        UC_ARM_REG_R0,
        UC_ARM_REG_R1,
        UC_ARM_REG_R2,
        UC_ARM_REG_R3,
        UC_ARM_REG_R4,
        UC_ARM_REG_R5,
        UC_ARM_REG_R6,
        UC_ARM_REG_R7,
        UC_ARM_REG_R8,
        UC_ARM_REG_R9,
        UC_ARM_REG_R10,
        UC_ARM_REG_R11,
        UC_ARM_REG_R12,
        UC_ARM_REG_SP,
        UC_ARM_REG_LR,
        UC_ARM_REG_PC,
        UC_ARM_REG_CPSR,
    ];
    let preempted = Rc::new(RefCell::new(false));
    let pr = Rc::clone(&preempted);
    let osd_buf = 0x3430_0000u64;
    let h_pre = mach
        .arm
        .add_mem_hook(
            UC_HOOK_MEM_WRITE,
            osd_buf,
            osd_buf + 4096,
            move |ctx, _, _, _, _| {
                let mut flag = pr.borrow_mut();
                if !*flag {
                    *flag = true;
                    ctx.emu_stop();
                }
            },
        )
        .expect("preempt hook");
    let cpsr0 = mach.arm.reg_read_u32(UC_ARM_REG_CPSR).unwrap();
    mach.arm
        .reg_write_u32(UC_ARM_REG_CPSR, cpsr0 & !0x20)
        .unwrap();
    mach.arm.reg_write_u32(UC_ARM_REG_SP, 0x0041_F000).unwrap();
    mach.arm
        .reg_write_u32(UC_ARM_REG_LR, Gm1CosimMachine::SENTINEL_PC)
        .unwrap();
    mach.arm
        .reg_write_u32(UC_ARM_REG_R0, osd_buf as u32)
        .unwrap();
    mach.arm
        .emu_start(
            mach.fn_render_osd as u64,
            Gm1CosimMachine::SENTINEL_PC as u64,
            0,
        )
        .expect("start render OSD");
    mach.arm.hook_del(h_pre).expect("del preempt hook");
    assert!(*preempted.borrow(), "Must intercept OSD render mid-frame");
    let saved_task1: Vec<(i32, u32)> = arm_gpr
        .iter()
        .map(|&r| (r, mach.arm.reg_read_u32(r).unwrap()))
        .collect();

    // Prove RuntimeLease IS genuinely locked (gm1_on_input_event returns BUSY = 0xFFFFFFFE)!
    mach.arm.reg_write_u32(UC_ARM_REG_SP, 0x0041_8000).unwrap();
    mach.arm
        .reg_write_u32(UC_ARM_REG_LR, Gm1CosimMachine::SENTINEL_PC)
        .unwrap();
    mach.arm.reg_write_u32(UC_ARM_REG_R0, 2).unwrap();
    mach.arm.reg_write_u32(UC_ARM_REG_R1, 1).unwrap();
    mach.arm.reg_write_u32(UC_ARM_REG_R2, 0).unwrap();
    mach.arm
        .emu_start(
            mach.fn_on_input as u64,
            Gm1CosimMachine::SENTINEL_PC as u64,
            0,
        )
        .unwrap();
    assert_eq!(
        mach.arm.reg_read_u32(UC_ARM_REG_R0).unwrap(),
        0xFFFF_FFFE,
        "RuntimeLease must be locked!"
    );

    // Fire Stage 5 IPC callback on separate IPC stack (0x0041_4000) while RuntimeLease is locked!
    let pre_y_arm = 0x3380_0000u32;
    let pre_init = vec![128u8; 256 * 64 * 2];
    mach.arm.mem_write(pre_y_arm as u64, &pre_init).unwrap();
    mach.mark_mn103_write(pre_y_arm, pre_init.len() as u32);
    let mut pre_desc = vec![0u8; 64];
    for (i, w) in [ipc_layout::MAGIC_YC51, 0x9380_0000, 256, 256, 64, 1, 1]
        .into_iter()
        .enumerate()
    {
        pre_desc[i * 4..(i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }
    pre_desc[60..64].copy_from_slice(&1u32.to_le_bytes());
    mach.arm
        .mem_write(ipc_layout::STILL_DESC_ARM_BASE as u64, &pre_desc)
        .unwrap();
    mach.mark_mn103_write(ipc_layout::STILL_DESC_ARM_BASE, 64);
    let pkt: Vec<u8> = [11u32, 0, 0].iter().flat_map(|x| x.to_le_bytes()).collect();
    mach.arm.mem_write(0x0041_4100, &pkt).unwrap();
    mach.arm.reg_write_u32(UC_ARM_REG_SP, 0x0041_4000).unwrap();
    mach.arm
        .reg_write_u32(UC_ARM_REG_LR, Gm1CosimMachine::SENTINEL_PC)
        .unwrap();
    mach.arm.reg_write_u32(UC_ARM_REG_R0, 0x0041_4100).unwrap();
    mach.arm.reg_write_u32(UC_ARM_REG_R1, 12).unwrap();
    mach.arm
        .emu_start(
            mach.fn_ipc_native_cb as u64,
            Gm1CosimMachine::SENTINEL_PC as u64,
            0,
        )
        .unwrap();
    assert_eq!(mach.arm.reg_read_u32(UC_ARM_REG_R0).unwrap(), 0);
    assert_eq!(
        mach.arm.read_u32(0x331F_ED1C).unwrap(),
        ipc_layout::MAGIC_STR1
    );
    assert_ne!(
        mach.arm.mem_read(pre_y_arm as u64, pre_init.len()).unwrap(),
        pre_init
    );

    // Resume preempted Task 1 OSD render -> completes cleanly and releases RuntimeLease!
    let mut saved_pc = 0u32;
    let mut saved_cpsr = 0u32;
    for &(r, v) in &saved_task1 {
        if r == UC_ARM_REG_PC {
            saved_pc = v;
        } else {
            if r == UC_ARM_REG_CPSR {
                saved_cpsr = v;
            }
            mach.arm.reg_write_u32(r, v).unwrap();
        }
    }
    let resume_pc = if (saved_cpsr & 0x20) != 0 {
        saved_pc | 1
    } else {
        saved_pc
    };
    mach.arm
        .emu_start(resume_pc as u64, Gm1CosimMachine::SENTINEL_PC as u64, 0)
        .unwrap();
    assert!(mach.arm.reg_read_u32(UC_ARM_REG_R0).unwrap() > 0);
    assert_ne!(
        mach.call_arm(mach.fn_on_input, 2, 1, 0, 0).unwrap(),
        0xFFFF_FFFE,
        "RuntimeLease must be released after OSD render resumes!"
    );

    // 4. Fail-safe abort paths: unregistered 0x8013 & MN103_IPC_SEND returning -2
    let unreg = mach
        .capture_still_stage5_fast(&Stage5FastJob {
            width: 1440,
            height: 64,
            y_stride: 1472,
            fmt: 1,
            ipc_class2_mask: 0,
            ..Default::default()
        })
        .expect("unregistered 0x8013");
    assert_eq!(unreg.am33_phase1_stop, "bypassed_arm");
    assert!(unreg.am33_phase1_steps < 60);

    let rej = mach
        .capture_still_stage5_fast(&Stage5FastJob {
            width: 1440,
            height: 64,
            y_stride: 1472,
            fmt: 1,
            ipc_send_rc: -2,
            ..Default::default()
        })
        .expect("rejected IPC");
    assert_eq!(rej.arm_status, None);
    assert!(rej.phase3_steps < 30);
    assert_eq!(rej.desc_words[0], 0);
    assert_eq!(rej.desc_words[9], 1);
    assert_eq!(mach.cache_violations(), Vec::new());
}
