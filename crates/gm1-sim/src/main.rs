//! Desktop GUI simulator and headless Playwright-style E2E test runner for GM-STORM1.

fn main() {
    println!(
        "gm1-sim initialized ({}x{} OSD, arena budget {} bytes)",
        gm1_ui_theme::OSD_WIDTH,
        gm1_ui_theme::OSD_HEIGHT,
        gm1_lut::MAX_LUT_ARENA_BYTES
    );
}
