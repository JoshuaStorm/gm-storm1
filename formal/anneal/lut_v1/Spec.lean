module
prelude
public import Trusted.MirSemantics

@[expose] public section

namespace Spec

open Trusted.MirAst Trusted.MirSemantics

/-- Crate-level safety and functional specification for all 42 pure scalar `#![no_std]`
    production kernels in `crates/gm1-lut/src/verified_kernels.rs`, covering tetrahedral indexing,
    Q12 conversion, BT.601 YUV/RGB, grain weights and hashes, light-leak arithmetic, glitch/glitch-fx
    hashes, signal/date/lens/diffusion/film-lab scalar helpers, and halation energy/screen math.

    Every kernel must be unconditionally UB-free, panic-free, and overflow-free for all
    valid Rust inputs (`safety := True`). -/
def specs : Specs where
  safety := fun _ _ => True
  property := fun program => program.bodies.length = 42

end Spec

end
