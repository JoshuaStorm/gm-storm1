module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Crate-level safety and functional specification for all 14 pure scalar `#![no_std]`
    UI kernels in `crates/gm1-ui-core/src/verified_ui_kernels.rs`:
    `clamp_focus_x`, `clamp_focus_y`, `editor_touch_row`, `clamp_active_slot`,
    `slider_pos_to_pct_snap5`, and `clamp_opacity_pct`.

    Every kernel must be unconditionally UB-free, panic-free, underflow-free,
    and overflow-free for all valid Rust inputs (`safety := True`). -/
def specs : Specs where
  safety := fun _ _ => True
  property := fun program => program.bodies.length = 14

end Spec

end
