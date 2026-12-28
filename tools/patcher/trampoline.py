"""Thumb-2 <-> ARMv7-A interworking trampoline encoder & verifier for GM1 `03_armcode.decoded.bin`."""
from __future__ import annotations

import struct


def encode_thumb2_abs_jump_to_arm(patch_addr: int, target_arm_addr: int) -> bytes:
    """Encodes a Thumb-2 -> ARMv7-A absolute interworking jump (`LDR.W PC, [PC, #0]`).

    - 4-byte aligned `patch_addr`: emits 8 bytes (`LDR.W PC, [PC, #0]` + 32-bit ARM target).
    - 2-byte aligned `patch_addr`: prepends a 2-byte `NOP` (`0xBF00`) so the literal pool
      is 4-byte aligned (10 bytes total).
    - `target_arm_addr` must be 4-byte aligned (bit 0 = 0 selects ARM mode).
    """
    if (patch_addr & 1) != 0:
        raise ValueError(f"Thumb-2 jump patch_addr 0x{patch_addr:08x} must be 2-byte aligned")
    if (target_arm_addr & 3) != 0:
        raise ValueError(f"ARM target 0x{target_arm_addr:08x} must be 4-byte aligned")
    # Thumb-2 LDR.W PC, [PC, #0]: halfwords 0xF8DF, 0xF000
    body = struct.pack("<HHI", 0xF8DF, 0xF000, target_arm_addr)
    if (patch_addr & 3) == 2:
        return struct.pack("<H", 0xBF00) + body
    return body


def encode_arm_abs_jump(target_addr: int) -> bytes:
    """Encodes an 8-byte ARM -> ARM/Thumb absolute interworking jump (`LDR PC, [PC, #-4]`)."""
    # ARM LDR PC, [PC, #-4] = 0xE51FF004
    return struct.pack("<II", 0xE51FF004, target_addr)


CODE_CAVE_BASE = 0x002D2000
COLD_BOOT_STUB_ADDR = 0x0033FE00  # 512 B below stock .bss (0x00340000), above payload end
STOCK_MAIN_ADDR = 0x00005D68
STOCK_MAIN_ORIG_HEX = "10b500f0f8f80849"  # push {r4, lr}; bl 0x5f5e; ldr r1, [pc, #0x20]
STOCK_MAIN_CALLEE_THUMB = 0x00005F5E | 1
STOCK_MAIN_LITERAL_R1 = 0x00199FA8
STOCK_MAIN_RESUME_THUMB = 0x00005D70 | 1


def encode_cold_boot_bridge(call_arm_fn: int | None = None) -> bytes:
    """Encodes an ARMv7-A cold-boot bridge for stock `main()` (`0x00005d68`).

    Replays the displaced 8-byte Thumb-2 prologue (`push {r4, lr}; bl 0x5f5e; ldr r1, =0x199fa8`)
    and resumes stock `main()` at `0x00005d70 | 1`.

    - `call_arm_fn is None` (Stage 0 `cold_boot_passthrough`, 32 B): zero `LUT_ARENA` access.
    - `call_arm_fn` set (Stage 1 `cold_boot_init`, 44 B): calls `call_arm_fn()` in ARM mode
      before `blx 0x5f5f`, then resumes stock `main()` at `0x5d71`.
    """
    if call_arm_fn is None:
        return struct.pack(
            "<8I",
            0xE92D4010,  # push {r4, lr}
            0xE59FC008,  # ldr  ip, [pc, #8]   ; STOCK_MAIN_CALLEE_THUMB
            0xE12FFF3C,  # blx  ip
            0xE59F1004,  # ldr  r1, [pc, #4]   ; STOCK_MAIN_LITERAL_R1
            0xE59FF004,  # ldr  pc, [pc, #4]   ; STOCK_MAIN_RESUME_THUMB
            STOCK_MAIN_CALLEE_THUMB,
            STOCK_MAIN_LITERAL_R1,
            STOCK_MAIN_RESUME_THUMB,
        )
    if (call_arm_fn & 3) != 0:
        raise ValueError(f"ARM cold-boot target 0x{call_arm_fn:08x} must be 4-byte aligned")
    return struct.pack(
        "<11I",
        0xE92D4010,  # push {r4, lr}
        0xE59FC010,  # ldr  ip, [pc, #16]  ; call_arm_fn
        0xE12FFF3C,  # blx  ip
        0xE59FC00C,  # ldr  ip, [pc, #12]  ; STOCK_MAIN_CALLEE_THUMB
        0xE12FFF3C,  # blx  ip
        0xE59F1008,  # ldr  r1, [pc, #8]   ; STOCK_MAIN_LITERAL_R1
        0xE59FF008,  # ldr  pc, [pc, #8]   ; STOCK_MAIN_RESUME_THUMB
        call_arm_fn,
        STOCK_MAIN_CALLEE_THUMB,
        STOCK_MAIN_LITERAL_R1,
        STOCK_MAIN_RESUME_THUMB,
    )


DEFAULT_HOOKS: tuple[str, ...] = ("touch_hitbox",)

# Confirmed stock `03_armcode.decoded.bin` (GM1 v1.1) Thumb-2 hook sites with prologue fingerprints.
# `dispatch_word_idx` indexes into `GM1_DISPATCH` (`DispatchTable`, 4-byte little-endian words).
HOOK_TABLE: dict[str, dict] = {
    "touch_hitbox": {
        "patch_addr": 0x0001371C,
        "expected_orig_hex": "8438b0f5bd7f07d2",
        "dispatch_word_idx": 10,  # hook_touch_hitbox
        "description": "Stock FUN_0001371c Thumb-2 touch hitbox -> gm1_hook_touch_hitbox",
    },
    "cold_boot_passthrough": {
        "patch_addr": STOCK_MAIN_ADDR,
        "expected_orig_hex": STOCK_MAIN_ORIG_HEX,
        "kind": "cold_boot_bridge",
        "stub_addr": COLD_BOOT_STUB_ADDR,
        "dispatch_word_idx": None,
        "description": "Stage 0 opt-in main() passthrough bridge (0x00005d68 -> 0x0033fe00, zero LUT_ARENA touch)",
    },
    "cold_boot_init": {
        "patch_addr": STOCK_MAIN_ADDR,
        "expected_orig_hex": STOCK_MAIN_ORIG_HEX,
        "kind": "cold_boot_bridge",
        "stub_addr": COLD_BOOT_STUB_ADDR,
        "dispatch_word_idx": 30,  # gm1_cold_start
        "description": "Stage 1 opt-in main() cold-start bridge (0x00005d68 -> gm1_cold_start -> stock 0x5f5e -> 0x5d70)",
    },
    # Stock 0x26b1a initializes tables. Its caller supplies no verified frame
    # arguments. Never replace it with a pointer/length or frame callback.
}


def apply_hook_trampolines(
    armcode: bytes,
    payload: bytes,
    hook_names: list[str] | None = None,
) -> tuple[bytes, list[dict]]:
    """Patches verified Thumb-2 -> ARMv7-A trampolines into `03_armcode.decoded.bin`.

    Aborts if `DISPATCH_MAGIC` is missing or if stock prologue bytes at any hook site do not
    match `GM1__V11.bin` bit-for-bit.
    """
    if len(payload) < 48:
        raise ValueError("Payload too short for GM1_DISPATCH table")
    word_count = min(len(payload) // 4, 45)
    words = struct.unpack_from(f"<{word_count}I", payload, 0)
    if words[0] != 0x53545231:
        raise ValueError(f"Invalid GM1_DISPATCH magic: 0x{words[0]:08x}")

    selected = list(DEFAULT_HOOKS) if hook_names is None else list(hook_names)
    patched = bytearray(armcode)
    records: list[dict] = []
    used_patch_addrs: set[int] = set()
    for name in selected:
        if name not in HOOK_TABLE:
            raise ValueError(f"Unknown hook name: {name}")
        spec = HOOK_TABLE[name]
        addr = spec["patch_addr"]
        if addr in used_patch_addrs:
            raise ValueError(f"Conflicting hooks targeting 0x{addr:08x}: {selected}")
        used_patch_addrs.add(addr)

        expected = bytes.fromhex(spec["expected_orig_hex"])
        actual = bytes(patched[addr : addr + len(expected)])
        if actual != expected:
            raise ValueError(
                f"Stock prologue mismatch at {name} (0x{addr:08x}): "
                f"expected={expected.hex()} actual={actual.hex()}"
            )

        record: dict = {
            "name": name,
            "patch_addr": f"0x{addr:08x}",
            "orig_hex": expected.hex(),
            "description": spec["description"],
        }

        if spec.get("kind") == "cold_boot_bridge":
            stub_addr = int(spec["stub_addr"])
            if CODE_CAVE_BASE + len(payload) > stub_addr:
                raise ValueError(
                    f"Payload end 0x{CODE_CAVE_BASE + len(payload):08x} overlaps bridge stub 0x{stub_addr:08x}"
                )
            idx = spec["dispatch_word_idx"]
            call_arm_fn = None
            if idx is not None:
                if idx >= len(words):
                    raise ValueError(f"Payload too short for dispatch word {idx}")
                call_arm_fn = words[idx]
            stub = encode_cold_boot_bridge(call_arm_fn)
            stub_end = stub_addr + len(stub)
            if stub_end > 0x00340000:
                raise ValueError(f"Bridge stub end 0x{stub_end:08x} exceeds CODE_CAVE limit 0x00340000")
            if any(patched[stub_addr:stub_end]):
                raise ValueError(f"Bridge stub region 0x{stub_addr:08x}..0x{stub_end:08x} is not zero-filled")
            patched[stub_addr:stub_end] = stub
            target_arm = stub_addr
            record["stub_addr"] = f"0x{stub_addr:08x}"
            record["stub_bytes"] = len(stub)
            record["stub_end"] = stub_end
            if call_arm_fn is not None:
                record["call_arm_fn"] = f"0x{call_arm_fn:08x}"
        else:
            idx = spec["dispatch_word_idx"]
            if idx >= len(words):
                raise ValueError(f"Payload too short for dispatch word {idx}")
            target_arm = words[idx]

        tramp = encode_thumb2_abs_jump_to_arm(addr, target_arm)
        if len(tramp) != len(expected):
            raise ValueError(
                f"Trampoline length mismatch for {name}: {len(tramp)} != {len(expected)}"
            )
        patched[addr : addr + len(tramp)] = tramp
        record["target_arm_addr"] = f"0x{target_arm:08x}"
        record["trampoline_hex"] = tramp.hex()
        records.append(record)
    return bytes(patched), records
