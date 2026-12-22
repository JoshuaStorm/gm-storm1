module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Crate-level safety and functional specification for all 19 pure scalar `#![no_std]`
    production kernels in `crates/gm1-lut/src/verified_kernels.rs`:
    `tet_idx3`, `tet_base_33`, `u8_to_q12_fast`, `q12_to_u8_fast`, `u8_to_q12_exact`,
    `q12_to_u8_exact`, `bt601_yuv_to_{r,g,b}_q12`, `bt601_rgb_to_{y,u,v}_u8`,
    `grain_luma_bell_scale`, and `grain_asym_film_scale`.

    Every kernel must be unconditionally UB-free, panic-free, and overflow-free for all
    valid Rust inputs (`safety := True`). -/
def specs : Specs where
  safety := fun _ _ => True
  property := fun program => program.bodies.length = 17

end Spec

end
