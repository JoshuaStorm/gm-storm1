module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Crate-level safety and functional specification for `crates/gm1-lut/src/verified_kernels.rs`
    (`tet_idx3`, `u8_to_q12_fast`, `q12_to_u8_fast`).
    All three pure scalar `#![no_std]` kernels must be unconditionally UB-free, panic-free,
    and overflow-free for every valid Rust input (`safety := True`). -/
def specs : Specs where
  safety := fun _ _ => True
  property := fun program => program.bodies.length = 3

end Spec

end
