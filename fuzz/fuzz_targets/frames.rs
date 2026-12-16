#![no_main]
use gm1_firmware::{gm1_preview_frame, CameraFrame, CPU_OWNED, YUYV};
use gm1_lut::lab::{Frame, History, Lab};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if data.len() < 4 {
        return;
    }
    let w = 2 * (1 + data[0] as usize % 32);
    let h = 1 + data[1] as usize % 64;
    let mut lab = Lab::default();
    for (d, s) in lab.0.iter_mut().zip(data.iter().cycle()) {
        *d = *s;
    }
    lab.normalize();
    let mut buf = vec![0; 2 * w * h + 2];
    for (d, s) in buf[1..].iter_mut().zip(data.iter().cycle()) {
        *d = *s;
    }
    let last = buf.len() - 1;
    buf[last] = 0x5a;
    let mut history = History::default();
    for seed in [0, u32::MAX] {
        lab.process(
            &mut buf[1..last],
            (w, h),
            true,
            Frame {
                seed,
                slot: 0,
                shot: u16::MAX,
            },
            Some(&mut history),
        );
    }
    let mut frame = CameraFrame {
        data: buf[1..].as_mut_ptr(),
        width: w,
        height: h,
        stride: 2 * w,
        bytes: 2 * w * h,
        format: YUYV,
        owner: CPU_OWNED,
    };
    match data[2] % 6 {
        0 => frame.stride += 1,
        1 => frame.bytes -= 1,
        2 => frame.width = usize::MAX,
        3 => frame.owner = 0,
        4 => frame.format = 0,
        _ => (),
    }
    // The allocation always covers the complete valid frame.
    let result = unsafe { gm1_preview_frame(&frame) };
    assert_eq!(result == u32::MAX, data[2] % 6 != 5 || w < 4 || h < 4);
    assert_eq!((buf[0], buf[last]), (0, 0x5a));
});
