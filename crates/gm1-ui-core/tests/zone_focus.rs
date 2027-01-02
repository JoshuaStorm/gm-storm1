use gm1_ui_core::ZoneFocusState;

#[test]
fn focal_cycle_preserves_existing_behavior() {
    let mut state = ZoneFocusState {
        focal_len_mm: 42,
        ..Default::default()
    };
    state.cycle_focal(1);
    assert_eq!(state.focal_len_mm, 12);

    state.cycle_focal(-1);
    assert_eq!(state.focal_len_mm, 42);

    state.focal_len_mm = 7;
    state.cycle_focal(1);
    assert_eq!(state.focal_len_mm, 25);
}

#[test]
fn distance_cycle_preserves_existing_behavior() {
    let mut state = ZoneFocusState {
        focus_dist_dm: 0,
        ..Default::default()
    };
    state.cycle_distance(1);
    assert_eq!(state.focus_dist_dm, 10);

    state.cycle_distance(-1);
    assert_eq!(state.focus_dist_dm, 0);

    state.focus_dist_dm = 7;
    state.cycle_distance(1);
    assert_eq!(state.focus_dist_dm, 30);
}

#[test]
fn cycles_preserve_large_delta_wrapping() {
    let mut state = ZoneFocusState {
        focal_len_mm: 12,
        ..Default::default()
    };
    state.cycle_focal(i8::MAX);
    assert_eq!(state.focal_len_mm, 20);

    state.focus_dist_dm = 10;
    state.cycle_distance(i8::MIN);
    assert_eq!(state.focus_dist_dm, 50);
}
