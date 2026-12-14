#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

// Re-export dispatch table and C-ABI hooks so the linked payload retains them.
pub use gm1_firmware::{
    gm1_apply_date_stamp_yuyv, gm1_apply_glitch_rack_yuyv, gm1_apply_glitch_yuyv,
    gm1_apply_grain_yuyv, gm1_apply_halation_yuyv, gm1_apply_light_leak_yuyv,
    gm1_apply_mode_b17_yuyv, gm1_apply_neural_look_yuyv, gm1_apply_retro_dither_yuyv,
    gm1_benchmark_slider_rebake, gm1_clean_dcache_range, gm1_clone_look_from_yuyv,
    gm1_load_config_bytes, gm1_load_lut_file_bytes, gm1_load_neural_model_bytes,
    gm1_on_input_event, gm1_process_still_frame_yuyv, gm1_process_yuv_capture,
    gm1_render_focus_peaking_osd, gm1_render_osd_frame, gm1_save_config_bytes,
    gm1_slider_preview_10, gm1_storm1_entry, gm1_sync_camera_telemetry, gm1_sync_hud_sensors,
    gm1_tick_live_view, gm1_update_histogram_yuyv, gm1_upload_identity_isp_lut, GM1_DISPATCH,
};

#[cfg(not(target_os = "none"))]
fn main() {
    println!("gm1-payload host stub: magic=0x{:08x}", gm1_storm1_entry());
}
