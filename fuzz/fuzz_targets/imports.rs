#![no_main]
use gm1_lut::{
    neural::{Int8AffineNet, NEURAL_MODEL_BYTES},
    parse_any_lut_into_33, Q12_ONE, WORKING_LUT_ENTRIES,
};
use gm1_ui_core::{crc32_ieee, StormConfig};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if data.is_empty() {
        return;
    }
    if let Ok(text) = core::str::from_utf8(data) {
        let mut values = vec![[0xbeef; 3]; WORKING_LUT_ENTRIES + 2];
        for ext in ["cube", "vlt", "3dl"] {
            values.fill([0xbeef; 3]);
            match parse_any_lut_into_33(ext, text, &mut values[1..]) {
                Ok(lut) => assert!(lut.data.iter().flatten().all(|&v| v <= Q12_ONE)),
                Err(_) => assert!(values.iter().all(|v| *v == [0xbeef; 3])),
            }
            assert_eq!(values[0], [0xbeef; 3]);
            assert_eq!(values[WORKING_LUT_ENTRIES + 1], [0xbeef; 3]);
        }
    }
    let mut cfg = StormConfig::default().encode();
    let mut model = [0; NEURAL_MODEL_BYTES];
    model[..4].copy_from_slice(b"GMN1");
    for (i, &v) in data.iter().enumerate() {
        cfg[5 + i % 503] = v;
        model[4 + i % (NEURAL_MODEL_BYTES - 4)] = v;
    }
    let crc = crc32_ieee(&cfg[..508]);
    cfg[508..].copy_from_slice(&crc.to_le_bytes());
    let decoded = StormConfig::decode(&cfg).unwrap();
    let canonical = decoded.encode();
    assert!(StormConfig::decode(&canonical).is_some());
    assert_eq!(Int8AffineNet::from_bytes(&model).unwrap().to_bytes(), model);
    assert!(Int8AffineNet::from_bytes(&model[..data.len() % NEURAL_MODEL_BYTES]).is_none());
});
