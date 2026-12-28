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
# Hardware-proven 92-byte zero pad in stock .rodata (0x00293674..0x002936d0, zero refs):
# already copied by stock 0x020c and evicted to unified L2 before main(), so it can safely
# execute DCCMVAU+ICIALLU+DSB+ISB over CODE_CAVE (0x002d2000..0x00340000) before any cave code runs.
COLD_BOOT_STUB_ADDR = 0x00293674
IPC_REG_STUB_ADDR = 0x0033FE40    # Inside CODE_CAVE; made I-cache coherent by COLD_BOOT_STUB_ADDR flush
STOCK_MAIN_ADDR = 0x00005D68
STOCK_MAIN_ORIG_HEX = "10b500f0f8f80849"  # push {r4, lr}; bl 0x5f5e; ldr r1, [pc, #0x20]
STOCK_MAIN_CALLEE_THUMB = 0x00005F5E | 1
STOCK_MAIN_LITERAL_R1 = 0x00199FA8
STOCK_MAIN_RESUME_THUMB = 0x00005D70 | 1
STOCK_TASK1_TAIL_ADDR = 0x00007FB0
STOCK_TASK1_TAIL_ORIG_HEX = "bde8104002f044b8"  # pop.w {r4, lr}; b.w 0xa040
STOCK_IPC_REGISTER_THUMB = 0x000154AC | 1
STOCK_TASK1_LOOP_THUMB = 0x0000A040 | 1
IPC_SERVICE_ID_GM1_STORM1 = 0x8013


def encode_ipc_register_bridge(
    callback_arm_fn: int,
    service_id: int = IPC_SERVICE_ID_GM1_STORM1,
    enable_mailbox_loop: bool = False,
) -> bytes:
    """Encodes an ARMv7-A bridge for stock uITRON Task 1 tail (`0x00007fb0`).

    Runs right after Task 1's stock `register_ipc_handler(0x8012, 0x00030b4f)`:
    calls stock `0x000154ac(service_id, callback_arm_fn)` (Thumb), and either:
    - `enable_mailbox_loop=False` (40 B): replays `pop {r4, lr}` and jumps to `0x0000a041`
      (`act_tsk(47)` + exit).
    - `enable_mailbox_loop=True` (68 B, Stage 4a+): calls `0x0000a041` (`act_tsk(47)`) FIRST
      so boot completes normally, then calls `callback_arm_fn(NULL, 0x53545231)` to enter the
      20 Hz `os_sleep_ms(50)` SDRAM mailbox poller on Task 1's 8 KiB stack.
    """
    if (callback_arm_fn & 3) != 0:
        raise ValueError(f"ARM IPC callback 0x{callback_arm_fn:08x} must be 4-byte aligned")
    if not (0x8001 <= service_id <= 0x8013):
        raise ValueError(f"IPC class-2 service_id 0x{service_id:04x} outside 0x8001..=0x8013")
    if not enable_mailbox_loop:
        return struct.pack(
            "<10I",
            0xE59F0010,  # ldr  r0, [pc, #16]  ; service_id (0x8013)
            0xE59F1010,  # ldr  r1, [pc, #16]  ; callback_arm_fn (word 45)
            0xE59FC010,  # ldr  ip, [pc, #16]  ; STOCK_IPC_REGISTER_THUMB (0x000154ad)
            0xE12FFF3C,  # blx  ip             ; register_ipc_handler(0x8013, callback)
            0xE8BD4010,  # pop  {r4, lr}       ; displaced 0x7fb0
            0xE59FF008,  # ldr  pc, [pc, #8]   ; STOCK_TASK1_LOOP_THUMB (0x0000a041)
            service_id,
            callback_arm_fn,
            STOCK_IPC_REGISTER_THUMB,
            STOCK_TASK1_LOOP_THUMB,
        )
    return struct.pack(
        "<17I",
        0xE59F0028,  # +0x00: ldr  r0, [pc, #0x28]  -> +0x30 (service_id)
        0xE59F1028,  # +0x04: ldr  r1, [pc, #0x28]  -> +0x34 (callback_arm_fn)
        0xE59FC028,  # +0x08: ldr  ip, [pc, #0x28]  -> +0x38 (STOCK_IPC_REGISTER_THUMB)
        0xE12FFF3C,  # +0x0c: blx  ip               ; register_ipc_handler(0x8013, callback)
        0xE59FC024,  # +0x10: ldr  ip, [pc, #0x24]  -> +0x3c (STOCK_TASK1_LOOP_THUMB)
        0xE12FFF3C,  # +0x14: blx  ip               ; stock 0x0000a040 (act_tsk(47))
        0xE3A00000,  # +0x18: mov  r0, #0           ; payload_ptr = NULL
        0xE59F101C,  # +0x1c: ldr  r1, [pc, #0x1c]  -> +0x40 (DISPATCH_MAGIC)
        0xE59FC00C,  # +0x20: ldr  ip, [pc, #0x0c]  -> +0x34 (callback_arm_fn)
        0xE12FFF3C,  # +0x24: blx  ip               ; task1_mailbox_loop()
        0xE8BD4010,  # +0x28: pop  {r4, lr}         ; displaced 0x7fb0
        0xE12FFF1E,  # +0x2c: bx   lr               ; return
        service_id,
        callback_arm_fn,
        STOCK_IPC_REGISTER_THUMB,
        STOCK_TASK1_LOOP_THUMB,
        0x53545231,
    )


def encode_cold_boot_bridge(call_arm_fn: int | None = None) -> bytes:
    """Encodes a cache-coherent ARMv7-A cold-boot bridge for stock `main()` (`0x00005d68`).

    Cleans D-cache to PoU (`DCCMVAU`) over all 440 KiB of `CODE_CAVE` (`0x002d2000..0x00340000`)
    and invalidates I-cache (`ICIALLU` + `DSB` + `ISB`) so code copied by stock `0x020c` is
    100% instruction-fetch coherent on physical Cortex-A9 silicon, then replays the displaced
    8-byte Thumb-2 prologue (`push {r4, lr}; bl 0x5f5e; ldr r1, =0x199fa8`) and resumes `0x5d70 | 1`.

    - `call_arm_fn is None` (Stage 0 `cold_boot_passthrough`, 80 B): zero `LUT_ARENA` access.
    - `call_arm_fn` set (Stage 1 `cold_boot_init`, 92 B): calls `call_arm_fn()` in ARM mode
      after cache sync and before `blx 0x5f5f`, then resumes stock `main()` at `0x5d71`.
    """
    cache_sync = (
        0xE92D4010,  # push {r4, lr}
        0xE3A0082D,  # mov  r0, #0x2d0000
        0xE3800A02,  # orr  r0, r0, #0x2000  -> 0x002d2000
        0xE3A01834,  # mov  r1, #0x340000
        0xEE070F3B,  # mcr  p15, 0, r0, c7, c11, 1  (DCCMVAU)
        0xE2800020,  # add  r0, r0, #32
        0xE1500001,  # cmp  r0, r1
        0x3AFFFFFB,  # blo  -5
        0xF57FF04F,  # dsb  sy
        0xE3A00000,  # mov  r0, #0
        0xEE070F15,  # mcr  p15, 0, r0, c7, c5, 0   (ICIALLU)
        0xF57FF04F,  # dsb  sy
        0xF57FF06F,  # isb  sy
    )
    if call_arm_fn is None:
        return struct.pack(
            "<20I",
            *cache_sync,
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
        "<23I",
        *cache_sync,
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
    "ipc_register_0x8013": {
        "patch_addr": STOCK_TASK1_TAIL_ADDR,
        "expected_orig_hex": STOCK_TASK1_TAIL_ORIG_HEX,
        "kind": "ipc_register_bridge",
        "stub_addr": IPC_REG_STUB_ADDR,
        "dispatch_word_idx": 45,  # gm1_ipc_native_callback
        "description": "Opt-in uITRON Task 1 tail bridge (0x00007fb0 -> register_ipc_handler(0x8013, gm1_ipc_native_callback) -> 0xa040)",
    },
    "ipc_register_0x8013_poller": {
        "patch_addr": STOCK_TASK1_TAIL_ADDR,
        "expected_orig_hex": STOCK_TASK1_TAIL_ORIG_HEX,
        "kind": "ipc_register_bridge",
        "enable_mailbox_loop": True,
        "stub_addr": IPC_REG_STUB_ADDR,
        "dispatch_word_idx": 45,  # gm1_ipc_native_callback(NULL, DISPATCH_MAGIC) -> task1_mailbox_loop
        "description": "Stage 4a+ uITRON Task 1 tail bridge (0x00007fb0 -> register 0x8013 -> 0xa040 act_tsk(47) -> 20 Hz SDRAM mailbox poller)",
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
    word_count = min(len(payload) // 4, 46)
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

        if spec.get("kind") in ("cold_boot_bridge", "ipc_register_bridge"):
            stub_addr = int(spec["stub_addr"])
            if stub_addr >= CODE_CAVE_BASE and CODE_CAVE_BASE + len(payload) > stub_addr:
                raise ValueError(
                    f"Payload end 0x{CODE_CAVE_BASE + len(payload):08x} overlaps bridge stub 0x{stub_addr:08x}"
                )
            idx = spec["dispatch_word_idx"]
            call_arm_fn = None
            if idx is not None:
                if idx >= len(words):
                    raise ValueError(f"Payload too short for dispatch word {idx}")
                call_arm_fn = words[idx]
            if spec["kind"] == "cold_boot_bridge":
                stub = encode_cold_boot_bridge(call_arm_fn)
            else:
                assert call_arm_fn is not None
                stub = encode_ipc_register_bridge(
                    call_arm_fn,
                    enable_mailbox_loop=bool(spec.get("enable_mailbox_loop", False)),
                )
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
