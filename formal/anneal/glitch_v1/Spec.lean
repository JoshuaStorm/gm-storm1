module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Crate-level safety specification for the 3 pure scalar `#![no_std]` glitch
    kernels in `crates/gm1-lut/src/verified_kernels.rs`:
    `glitch_short_bus_byte`, `glitch_triangle_fold_u8`, and `glitch_lerp_u8`.

    Every kernel must be unconditionally UB-free, panic-free, underflow-free,
    and overflow-free for all valid Rust inputs (`safety := True`). -/
def specs : Specs where
  safety := fun _ _ => True
  property := fun program => program.bodies.length = 3

end Spec

end
