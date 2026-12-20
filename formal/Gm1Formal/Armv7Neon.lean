/-!
# ARMv7-A & NEON Exact Bit-Vector Semantics (`Gm1Formal.Armv7Neon`)

Formalizes the exact bit-vector semantics of the ~18 ARMv7-A and NEON SIMD instructions
used in `gm1-lut`'s inline `asm!` kernels (`pipeline.rs` and `grain.rs`).
All proofs in `Tetrahedron.lean` and `GrainNeon.lean` discharge against these definitions
via Lean 4's built-in `bv_decide` (CaDiCaL).
-/

namespace Gm1Formal.Armv7Neon

/-- ARMv7 `USAT Rd, #12, Rn`: unsigned saturating clamp of signed 32-bit integer to `[0, 4095]`. -/
def usat12 (x : BitVec 32) : BitVec 16 :=
  if BitVec.slt x 0#32 then 0#16
  else if BitVec.slt 4095#32 x then 4095#16
  else x.truncate 16

/-- NEON `VHADD.S8`: signed halving add `(sext9 a + sext9 b) >>> 1` (exact floor division by 2). -/
def vhaddS8 (a b : BitVec 8) : BitVec 8 :=
  let sum : BitVec 9 := a.signExtend 9 + b.signExtend 9
  (sum.sshiftRight 1).truncate 8

/-- NEON `VMULL.U8`: widening unsigned 8×8 -> 16-bit multiply. -/
def vmullU8 (a b : BitVec 8) : BitVec 16 :=
  a.zeroExtend 16 * b.zeroExtend 16

/-- NEON `VMULL.S8`: widening signed 8×8 -> 16-bit multiply. -/
def vmullS8 (a b : BitVec 8) : BitVec 16 :=
  a.signExtend 16 * b.signExtend 16

/-- NEON `VMULL.S16`: widening signed 16×16 -> 32-bit multiply. -/
def vmullS16 (a b : BitVec 16) : BitVec 32 :=
  a.signExtend 32 * b.signExtend 32

/-- NEON `VMLAL.S16`: widening signed 16×16 multiply-accumulate into 32-bit lane. -/
def vmlalS16 (acc : BitVec 32) (a b : BitVec 16) : BitVec 32 :=
  acc + vmullS16 a b

/-- NEON `VQDMULH.S16`: saturating signed doubling multiply returning high 16 bits.
    Exact ARMv7 semantics: `(2 * sext32(a) * sext32(b)) >>> 16`, saturating `-32768 * -32768` to `32767`. -/
def vqdmulhS16 (a b : BitVec 16) : BitVec 16 :=
  if a == BitVec.ofInt 16 (-32768) && b == BitVec.ofInt 16 (-32768) then
    32767#16
  else
    let prod : BitVec 32 := (a.signExtend 32 * b.signExtend 32) <<< 1
    (prod.sshiftRight 16).truncate 16

/-- NEON `VRSHR.S32 q, q, #12`: rounding signed arithmetic shift right by 12 (`(x + 2048) >>> 12`). -/
def vrshrS32_12 (x : BitVec 32) : BitVec 32 :=
  (x + 2048#32).sshiftRight 12

/-- NEON `VQMOVUN.S16`: signed 16-bit -> unsigned 8-bit saturating narrow (`clamp(x, 0, 255)`). -/
def vqmovunS16 (x : BitVec 16) : BitVec 8 :=
  if BitVec.slt x 0#16 then 0#8
  else if BitVec.slt 255#16 x then 255#8
  else x.truncate 8

/-- NEON `VQADD.U8`: unsigned saturating 8-bit add (`min(a + b, 255)`). -/
def vqaddU8 (a b : BitVec 8) : BitVec 8 :=
  let s : BitVec 9 := a.zeroExtend 9 + b.zeroExtend 9
  if BitVec.ult 255#9 s then 255#8 else s.truncate 8

/-- NEON `VQSUB.U8`: unsigned saturating 8-bit subtract (`max(a - b, 0)`). -/
def vqsubU8 (a b : BitVec 8) : BitVec 8 :=
  if BitVec.ult a b then 0#8 else a - b

/-- NEON `VQSUB.U16`: unsigned saturating 16-bit subtract (`max(a - b, 0)`). -/
def vqsubU16 (a b : BitVec 16) : BitVec 16 :=
  if BitVec.ult a b then 0#16 else a - b

/-- NEON `VQSHRN.U16 #6`: unsigned logical shift right by 6 with saturation to `u8`. -/
def vqshrnU16_6 (x : BitVec 16) : BitVec 8 :=
  let s : BitVec 16 := x >>> 6
  if BitVec.ult 255#16 s then 255#8 else s.truncate 8

/-- NEON `VMIN.U8`: unsigned 8-bit lane minimum. -/
def vminU8 (a b : BitVec 8) : BitVec 8 :=
  if BitVec.ule a b then a else b

end Gm1Formal.Armv7Neon
