"""Hardware-verified Panasonic MN103 (AM33/2.0) Stage 3a IPC -> ISP 3D LUT bridge.

Places a self-contained MN103 stub in the verified free 4 KiB NOR envelope
``0x40830000..0x40831000`` (100% ``0xFF`` in stock GM1 v1.1 ``00_program`` and
disjoint from ``gm1-v11-luts.json``), hooking ``0x7BD9BEAB`` (``02_program2``
Task 29 ISP color-record constructor tail).

On each Task 29 color-record construction:
1. Executes stock ``native_constructor_tail`` (``0x7BDA5482``) verbatim.
2. Validates normal task context (``*(0x8050) == 0``) and the 5,856-byte ISP
   parent struct using the exact guards from ``gm1_lut_record_apply.S``.
3. If the dedicated 4 KiB uncached IPC mailbox (``0x931FF000..0x93200000``,
   aliasing ARM WBWA ``0x331FF000..0x33200000`` at the top of ``LUT_ARENA``)
   does not yet hold ``STR1`` (``0x53545231``), sends a non-blocking 12-byte
   packet ``[IPC_CMD_EXPORT_GM1_ISP_LUT (7), 0x931FF040, 0x931FF000]`` to ARM
   service ``0x8013`` via stock ``0x7BC15CD5`` (``mn103_ipc_send``, timeout 0)
   and polls ``*(0x931FF004) == 0x53545231`` for at most 200,000 iterations.
4. When ARM has replied ``STR1`` with ``status == 0``, copies the 2,284-byte
   canonical 8-bank ``9x9x9`` table at ``0x931FF040`` into ``parent + 2736``
   via stock ``native_banked_copy`` (``0x7BD9A58A``) and enables ISP mode 7.
5. Restores all registers + PSW and jumps to ``0x7BD9BEB2``.
"""

from __future__ import annotations

import struct

MN103_BRIDGE_ADDR = 0x40830000
MN103_BRIDGE_ENVELOPE = 0x1000  # 4 KiB free 0xFF NOR window in 00_program

MN103_CONSTRUCTOR_TAIL_SITE = 0x7BD9BEAB  # offset 0x19BEAB in 02_program2
MN103_CONSTRUCTOR_TAIL_RETURN = 0x7BD9BEB2
MN103_NATIVE_CONSTRUCTOR_TAIL = 0x7BDA5482
MN103_NATIVE_BANKED_COPY = 0x7BD9A58A
MN103_IPC_SEND = 0x7BC15CD5

IPC_SERVICE_STORM1 = 0x00008013
IPC_CMD_SELECT_SLOT = 5
IPC_CMD_EXPORT_GM1_ISP_LUT = 7
IPC_MAGIC_STR1 = 0x53545231

# Uncached MN103 view of top 4 KiB of LUT_ARENA (`0xB3000000..0xB3200000`,
# matching `gm1_lut_pool10_backing.S` `LUT_IMAGE_UNCACHED_START = 0xB3000000`,
# aliasing ARM WBWA `0x331FF000..0x33200000`).
MN103_MBOX_REPLY = 0xB31FF000  # 8 B: [status, STR1]
MN103_MBOX_SENT = 0xB31FF008   # 4 B: 0=not yet requested, 1=sent (zeroed by ARM cold_start)
MN103_MBOX_PKT = 0xB31FF010    # 12 B: [cmd, arg, reply_ptr]
MN103_MBOX_SLOT = 0xB31FF020   # 8 B: optional [IPC_CMD_SELECT_SLOT, slot]
MN103_MBOX_LUT = 0xB31FF040    # 2,284 B canonical 8-bank 9x9x9 ISP LUT

# Shared MN103<->ARM IPC header class-2 service bitmask (ARM sets bit 19 on 0x8013 register).
IPC_CLASS2_MASK_ADDR = 0x93F0100C
IPC_SERVICE_0x8013_BIT = 1 << 19


def _call_rel32(pc: int, target: int, regs_mask: int, frame_bytes: int) -> bytes:
    rel = (target - pc) & 0xFFFFFFFF
    return b"\xdd" + struct.pack("<IBB", rel, regs_mask, frame_bytes)


def _jmp_rel32(pc: int, target: int) -> bytes:
    rel = (target - pc) & 0xFFFFFFFF
    return b"\xdc" + struct.pack("<I", rel)


def encode_mn103_jmp5(site_addr: int, target_addr: int) -> bytes:
    """Encode a 5-byte AM33 ``jmp rel32`` (``0xDC <i32>``)."""
    return _jmp_rel32(site_addr, target_addr)


def encode_mn103_isp_lut_bridge(
    base_addr: int = MN103_BRIDGE_ADDR, slot: int | None = None
) -> bytes:
    """Encode the Stage 3a MN103 -> ARM ``0x8013`` ISP LUT bridge stub."""
    if slot is not None and not (0 <= slot < 15):
        raise ValueError(f"slot must be in 0..14, got {slot}")
    buf = bytearray()
    fixups_bra16: list[tuple[int, str]] = []  # (offset of 0xCC, label)
    fixups_br8: list[tuple[int, str]] = []    # (offset of cond opcode, label)
    labels: dict[str, int] = {}

    def emit(b: bytes) -> None:
        buf.extend(b)

    def pc() -> int:
        return base_addr + len(buf)

    def label(name: str) -> None:
        labels[name] = len(buf)

    def emit_bra16(target_label: str) -> None:
        fixups_bra16.append((len(buf), target_label))
        emit(b"\xcc\x00\x00")

    def emit_skip_bra16(skip_cond_op: int, target_label: str) -> None:
        # Inverted short branch (+5 skips 2B cond + 3B bra16)
        emit(bytes([skip_cond_op, 5]))
        emit_bra16(target_label)

    def emit_br8(cond_op: int, target_label: str) -> None:
        fixups_br8.append((len(buf), target_label))
        emit(bytes([cond_op, 0]))

    # 1. Exact prologue from hardware-verified lut_gm1_constructor_tail_wrapper
    emit(b"\xf8\xfe\xe8")       # add -24, sp
    emit(b"\xcf\xf8")           # movm [d2,d3,a2,a3,other], (sp)
    emit(b"\xf2\xe7")           # mov psw, d3
    emit(b"\x4e\x34")           # mov d3, (52, sp)
    emit(b"\x43\x38")           # mov a0, (56, sp)  ; save 64B native ctx ptr
    emit(b"\x5b\x34")           # mov (52, sp), d3
    emit(b"\xf2\xff")           # mov d3, psw
    emit(b"\xce\xf8")           # movm (sp), [d2,d3,a2,a3,other]
    emit(b"\xcf\xf8")           # movm [d2,d3,a2,a3,other], (sp)
    emit(_call_rel32(pc(), MN103_NATIVE_CONSTRUCTOR_TAIL, 0xF0, 36))
    emit(b"\xf2\xe7")           # mov psw, d3
    emit(b"\xcf\x08")           # movm [other], (sp)
    emit(b"\x4e\x54")           # mov d3, (84, sp)  ; saved PSW; ctx is at (88, sp)

    # 2. Validate normal context (0x8050 == 0) and 5,856-byte ISP parent struct
    emit(b"\x30\x50\x80")       # mov (0x8050), d0
    emit(b"\xa0\x00")           # cmp 0, d0
    emit_skip_bra16(0xC8, "tail_return")  # beq +5; bra16 tail_return

    emit(b"\x5d\x58")           # mov (88, sp), a1  ; a1 = 64B ctx
    emit(b"\x94")               # mov a1, a0
    emit(b"\xf1\xd0")           # mov a0, d0
    emit(b"\xfc\xc8" + struct.pack("<I", 0x70000000))  # cmp 0x70000000, d0
    emit_skip_bra16(0xC6, "tail_return")  # bcc +5; bra16 tail_return
    emit(b"\xfc\xc8" + struct.pack("<I", 0x70FFFFC0))  # cmp 0x70FFFFC0, d0
    emit_skip_bra16(0xC7, "tail_return")  # bls +5; bra16 tail_return

    emit(b"\xf8\x25\x24")       # mov (36, a1), a1  ; a1 = 5856B parent
    emit(b"\x94")               # mov a1, a0        ; a0 = parent
    emit(b"\x92")               # mov a0, a2        ; a2 = parent (preserved across calls)
    emit(b"\xf1\xd0")           # mov a0, d0
    emit(b"\xf8\xe0\x03")       # and 3, d0
    emit_skip_bra16(0xC8, "tail_return")
    emit(b"\xf1\xd0")           # mov a0, d0
    emit(b"\xfc\xc8" + struct.pack("<I", 0x70000000))
    emit_skip_bra16(0xC6, "tail_return")
    emit(b"\xfc\xc8" + struct.pack("<I", 0x70FFE920))
    emit_skip_bra16(0xC7, "tail_return")

    emit(b"\xfa\x00\x88\x0a")   # mov (2696, a0), d0
    emit(b"\xa0\x01")           # cmp 1, d0
    emit_skip_bra16(0xC7, "tail_return")  # bls +5; bra16 tail_return
    emit(b"\xfa\x04\xa4\x0a")   # mov (2724, a0), d1
    emit(b"\xa1")               # cmp d0, d1
    emit_skip_bra16(0xC8, "tail_return")  # beq +5; bra16 tail_return
    emit(b"\xfa\x60\x8c\x0a")   # movhu (2700, a0), d0
    emit(b"\xfa\xc8\x80\x00")   # cmp 128, d0
    emit_br8(0xC8, "parent_valid")        # beq parent_valid
    emit(b"\xfa\xc8\x83\x00")   # cmp 131, d0
    emit_skip_bra16(0xC8, "tail_return")  # beq +5; bra16 tail_return

    label("parent_valid")
    # 3. Fast path: if ARM already populated STR1 at 0xB31FF004, reuse cached table immediately
    emit(b"\xfc\xa4" + struct.pack("<I", MN103_MBOX_REPLY + 4))  # mov (0xB31FF004), d0
    emit(b"\xfc\xc8" + struct.pack("<I", IPC_MAGIC_STR1))        # cmp STR1, d0
    emit_skip_bra16(0xC9, "have_lut")                            # bne +5; bra16 have_lut

    # 4. Zero-spin async handshake:
    #    - Wait until ARM Task 1 has registered 0x8013 (bit 19 set at 0x93F0100C).
    #    - Send the non-blocking request at most once (gated by 0xB31FF008 == 0), then
    #      return immediately to stock ISP with ZERO spinloop so Task 29 can never stall.
    emit(b"\xfc\xa4" + struct.pack("<I", IPC_CLASS2_MASK_ADDR))  # mov (0x93F0100C), d0
    emit(b"\xfc\xe0" + struct.pack("<I", IPC_SERVICE_0x8013_BIT))  # and (1<<19), d0
    emit_skip_bra16(0xC9, "tail_return")                         # bne +5; bra16 tail_return

    emit(b"\xfc\xa4" + struct.pack("<I", MN103_MBOX_SENT))       # mov (0xB31FF008), d0
    emit(b"\xa0\x00")                                            # cmp 0, d0
    emit_skip_bra16(0xC8, "tail_return")                         # beq +5; bra16 tail_return

    # Mark sent=1 and zero reply [0xB31FF000..0xB31FF008]
    emit(b"\xfc\xdc" + struct.pack("<I", MN103_MBOX_REPLY))      # mov 0xB31FF000, a0
    emit(b"\x00")                                                # clr d0
    emit(b"\x60\x50\x60\x50")                                    # reply[0]=0; reply[1]=0; a0=0xB31FF008
    emit(b"\x80\x01\x60")                                        # mov 1, d0; mov d0, (0xB31FF008)

    if slot is not None:
        # Optional fire-and-forget IPC_CMD_SELECT_SLOT (5) queued before EXPORT_GM1_ISP_LUT
        emit(b"\xfc\xdc" + struct.pack("<I", MN103_MBOX_SLOT))   # mov 0xB31FF020, a0
        emit(bytes([0x80, IPC_CMD_SELECT_SLOT]))                 # mov 5, d0
        emit(b"\x60\x50")                                        # mov d0,(a0); inc4 a0
        emit(bytes([0x80, slot]))                                # mov slot, d0
        emit(b"\x60")                                            # mov d0,(a0)
        emit(b"\xfc\xcc" + struct.pack("<I", IPC_SERVICE_STORM1))
        emit(b"\xfc\xdc" + struct.pack("<I", MN103_MBOX_SLOT))
        emit(b"\x85\x08")                                        # mov 8, d1
        emit(b"\x95\x00")                                        # mov 0, a1
        emit(_call_rel32(pc(), MN103_IPC_SEND, 0xF0, 24))

    # Write 12B EXPORT_GM1_ISP_LUT packet at 0xB31FF010
    emit(b"\xfc\xdc" + struct.pack("<I", MN103_MBOX_PKT))        # mov 0xB31FF010, a0
    emit(bytes([0x80, IPC_CMD_EXPORT_GM1_ISP_LUT]))              # mov 7, d0
    emit(b"\x60\x50")                                            # mov d0,(a0); inc4 a0
    emit(b"\xfc\xcc" + struct.pack("<I", MN103_MBOX_LUT))        # mov 0xB31FF040, d0
    emit(b"\x60\x50")                                            # mov d0,(a0); inc4 a0
    emit(b"\xfc\xcc" + struct.pack("<I", MN103_MBOX_REPLY))      # mov 0xB31FF000, d0
    emit(b"\x60")                                                # mov d0,(a0)

    # Call stock mn103_ipc_send(0x8013, 0xB31FF010, 12, timeout=0) and return immediately (no spin!).
    emit(b"\xfc\xcc" + struct.pack("<I", IPC_SERVICE_STORM1))    # mov 0x8013, d0
    emit(b"\xfc\xdc" + struct.pack("<I", MN103_MBOX_PKT))        # mov 0xB31FF010, a0
    emit(b"\x85\x0c")                                            # mov 12, d1
    emit(b"\x95\x00")                                            # mov 0, a1 (non-blocking)
    emit(_call_rel32(pc(), MN103_IPC_SEND, 0xF0, 24))
    emit_br8(0xCA, "tail_return")                                # bra tail_return (zero spin!)

    # 5. Check ARM status == 0, then upload 2,284B table via stock native_banked_copy
    label("have_lut")
    emit(b"\xfc\xa4" + struct.pack("<I", MN103_MBOX_REPLY))      # mov (0x931FF000), d0
    emit(b"\xa0\x00")                                            # cmp 0, d0
    emit_br8(0xC9, "tail_return")                                # bne tail_return

    emit(b"\x98")                                                # mov a2, a0 (parent)
    emit(b"\xfa\xd0\xb0\x0a")                                    # add 2736, a0
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_MBOX_LUT))        # mov 0x931FF040, a1
    emit(_call_rel32(pc(), MN103_NATIVE_BANKED_COPY, 0xF0, 124))
    emit(b"\x80\x07")                                            # mov 7, d0
    emit(b"\xfa\x52\xa8\x0a")                                    # movbu d0, (2728, a2)
    emit(b"\xfa\x12\xac\x0a")                                    # mov d0, (2732, a2)
    emit(b"\x00")                                                # clr d0
    emit(b"\xfa\x72\xaa\x0a")                                    # movhu d0, (2730, a2)
    emit(b"\x2c\x83\x00")                                        # mov 131, d0
    emit(b"\xfa\x72\x8c\x0a")                                    # movhu d0, (2700, a2)

    # 7. Exact epilogue from hardware-verified lut_gm1_constructor_tail_wrapper
    label("tail_return")
    emit(b"\x5b\x54")           # mov (84, sp), d3
    emit(b"\xf2\xff")           # mov d3, psw
    emit(b"\xce\x08")           # movm (sp), [other]
    emit(b"\xf8\xfe\x20")       # add 32, sp
    emit(b"\xce\xf0")           # movm (sp), [d2,d3,a2,a3]
    emit(b"\xf8\xfe\x18")       # add 24, sp
    emit(_jmp_rel32(pc(), MN103_CONSTRUCTOR_TAIL_RETURN))

    # Patch branch displacements
    for off, target_label in fixups_bra16:
        disp = labels[target_label] - off
        if not (-32768 <= disp <= 32767):
            raise ValueError(f"bra16 out of range for {target_label}: {disp}")
        struct.pack_into("<h", buf, off + 1, disp)

    for off, target_label in fixups_br8:
        disp = labels[target_label] - off
        if not (-128 <= disp <= 127):
            raise ValueError(f"br8 out of range for {target_label}: {disp}")
        struct.pack_into("<b", buf, off + 1, disp)

    if len(buf) > MN103_BRIDGE_ENVELOPE:
        raise ValueError(f"MN103 bridge exceeds 4 KiB envelope: {len(buf)} bytes")
    return bytes(buf)


# Stage 3b pre-baked 6-recipe bank (`0xB31FB000 + bank * 0x900`, `bank = *(u32*)(0xB31FF01C)`)
MN103_STAGE3B_BANK_BASE = 0xB31FB000
MN103_STAGE3B_BANK_STRIDE = 0x900
# ARM-published active GM-STORM1 slot bank (`0..=5` = apply bank, `>= 6` e.g. `0xFF` = Stock bypass).
# Decouples GM-STORM1 from Panasonic's stock Photo Style (`0x70101252`).
MN103_STAGE3B_ACTIVE_BANK = 0xB31FF01C


def encode_mn103_stage3b_photo_style_bridge(
    base_addr: int = MN103_BRIDGE_ADDR,
    diag_custom_checkpoint: bool = False,
) -> bytes:
    """Encode Stage 3b MN103 bridge: Photo Style 0 = Stock, 1..6 = ARM-baked GM-STORM1 recipes.

    When ``diag_custom_checkpoint`` is True (Stage 4a), Photo Style 6 (Custom) maps
    checkpoint byte ``*(0xB31FF020)`` (`0..5`) to a distinct pre-baked bank so any early
    stop in the SD->IPC chain is immediately identifiable in 1 look without guessing:
    0=Kodak2383 (rx never fired), 1=AcrosMono B&W (open failed), 2=Cinestill800T (size!=512),
    3=Portra400 (read!=512), 4=ClassicChrome (ipc_send<0), 5=GameBoy1998 green (ipc_send ok).
    """
    buf = bytearray()
    fixups_bra16: list[tuple[int, str]] = []
    fixups_br8: list[tuple[int, str]] = []
    labels: dict[str, int] = {}

    def emit(b: bytes) -> None:
        buf.extend(b)

    def pc() -> int:
        return base_addr + len(buf)

    def label(name: str) -> None:
        labels[name] = len(buf)

    def emit_bra16(target_label: str) -> None:
        fixups_bra16.append((len(buf), target_label))
        emit(b"\xcc\x00\x00")

    def emit_skip_bra16(skip_cond_op: int, target_label: str) -> None:
        emit(bytes([skip_cond_op, 5]))
        emit_bra16(target_label)

    def emit_br8(cond_op: int, target_label: str) -> None:
        fixups_br8.append((len(buf), target_label))
        emit(bytes([cond_op, 0]))

    # 1. Exact prologue from hardware-verified lut_gm1_constructor_tail_wrapper
    emit(b"\xf8\xfe\xe8\xcf\xf8\xf2\xe7\x4e\x34\x43\x38\x5b\x34\xf2\xff\xce\xf8\xcf\xf8")
    emit(_call_rel32(pc(), MN103_NATIVE_CONSTRUCTOR_TAIL, 0xF0, 36))
    emit(b"\xf2\xe7\xcf\x08\x4e\x54")

    # 2. Validate normal context (0x8050 == 0), 64B ctx, and 5,856B ISP parent
    emit(b"\x30\x50\x80\xa0\x00")
    emit_skip_bra16(0xC8, "tail_return")

    emit(b"\x5d\x58\x94\xf1\xd0")  # a1 = ctx, a0 = ctx, d0 = ctx
    emit(b"\xfc\xc8" + struct.pack("<I", 0x70000000))
    emit_skip_bra16(0xC6, "tail_return")
    emit(b"\xfc\xc8" + struct.pack("<I", 0x70FFFFC0))
    emit_skip_bra16(0xC7, "tail_return")

    # Verify ARM finished pre-baking the 6-recipe bank (STR1 at 0xB31FF004 and status == 0)
    emit(b"\xfc\xa4" + struct.pack("<I", MN103_MBOX_REPLY + 4))
    emit(b"\xfc\xc8" + struct.pack("<I", IPC_MAGIC_STR1))
    emit_skip_bra16(0xC8, "tail_return")
    emit(b"\xfc\xa4" + struct.pack("<I", MN103_MBOX_REPLY))
    emit(b"\xa0\x00")
    emit_skip_bra16(0xC8, "tail_return")

    # Validate 5,856B ISP parent = *(36, ctx) -> a2
    emit(b"\x5d\x58\xf8\x25\x24\x94\x92")  # a1 = parent, a0 = parent, a2 = parent
    emit(b"\xf1\xd0\xf8\xe0\x03")
    emit_skip_bra16(0xC8, "tail_return")
    emit(b"\xf1\xd0\xfc\xc8" + struct.pack("<I", 0x70000000))
    emit_skip_bra16(0xC6, "tail_return")
    emit(b"\xfc\xc8" + struct.pack("<I", 0x70FFE920))
    emit_skip_bra16(0xC7, "tail_return")
    emit(b"\xfa\x00\x88\x0a\xa0\x01")
    emit_skip_bra16(0xC7, "tail_return")
    emit(b"\xfa\x04\xa4\x0a\xa1")
    emit_skip_bra16(0xC8, "tail_return")
    emit(b"\xfa\x60\x8c\x0a\xfa\xc8\x80\x00")
    emit_br8(0xC8, "parent_valid")
    emit(b"\xfa\xc8\x83\x00")
    emit_skip_bra16(0xC8, "tail_return")

    label("parent_valid")
    # 3. Read global GM1 Photo Style byte *(u8*)(0x70101252) (verified from 0x4020F4EB &
    #    gm1_lut_fixed_style.S: 0=Standard -> stock, 1..6 -> ARM-baked GM-STORM1 recipes!)
    #    Mirror photo_style to 0xB31FEC64 and real live AE telemetry from 00_program's
    #    0x700fc70c AE packet (0x700fc710=TV, 0x700fc70e=AV, 0x700fc724=ISO, 0x700fc718=M-meter,
    #    0x70264f00=lens_AV, 0x70102afa=EV) to 0xB31FEC68..0xB31FEC74 (same 128B L2 line!).
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE4B_OSD_DESC + 36))  # mov 0xB31FEC64, a1
    emit(b"\xfc\xac" + struct.pack("<I", 0x700FC710))                   # movhu (0x700fc710), d0 [live TV]
    emit(b"\xf8\x71\x04")                                               # movhu d0, (4, a1) [0xB31FEC68]
    emit(b"\xfc\xac" + struct.pack("<I", 0x700FC70E))                   # movhu (0x700fc70e), d0 [live AV]
    emit(b"\xf8\x71\x06")                                               # movhu d0, (6, a1) [0xB31FEC6A]
    emit(b"\xfc\xac" + struct.pack("<I", 0x700FC724))                   # movhu (0x700fc724), d0 [live ISO]
    emit(b"\xf8\x71\x08")                                               # movhu d0, (8, a1) [0xB31FEC6C]
    emit(b"\xfc\xac" + struct.pack("<I", 0x700FC718))                   # movhu (0x700fc718), d0 [M-meter i16]
    emit(b"\xf8\x71\x0a")                                               # movhu d0, (10, a1) [0xB31FEC6E]
    emit(b"\xfc\xac" + struct.pack("<I", 0x70264F00))                   # movhu (0x70264f00), d0 [lens AV]
    emit(b"\xf8\x11\x0c")                                               # mov d0, (12, a1) [0xB31FEC70]
    emit(b"\xfc\xa8" + struct.pack("<I", 0x70102AFA))                   # movbu (0x70102afa), d0 [EV 0..30]
    emit(b"\x28\x01")                                                   # add 1, d0        [1..31, 16=0.0EV]
    emit(b"\xf8\x51\x10")                                               # movbu d0, (16, a1) [0xB31FEC74 — preserve iso_idx/mode/level_ready!]
    emit(b"\xfc\xa8" + struct.pack("<I", 0x70101252))                   # movbu (0x70101252), d0
    emit(b"\x61")                                                       # mov d0, (a1)     [0xB31FEC64]
    if not diag_custom_checkpoint:
        # Select ISP LUT bank directly from ARM's active GM-STORM1 slot (`0xB31FF01C`: 0..5, >=6 = Stock bypass)
        # so Panasonic's stock Photo Style menu (`0x70101252`) never silently disables GM-STORM1!
        emit(b"\xfc\xa4" + struct.pack("<I", MN103_STAGE3B_ACTIVE_BANK))  # mov (0xB31FF01C), d0
        for bank_idx in range(6):
            next_lbl = f"chk_bank_{bank_idx + 1}"
            emit(bytes([0xA0, bank_idx]))  # cmp bank_idx, d0
            emit_br8(0xC9, next_lbl)       # bne next_lbl
            table_addr = MN103_STAGE3B_BANK_BASE + bank_idx * MN103_STAGE3B_BANK_STRIDE
            emit(b"\xfc\xdd" + struct.pack("<I", table_addr))  # mov table_addr, a1
            emit_bra16("do_apply")
            label(next_lbl)
        emit_bra16("tail_return")
    else:
        for style_idx in range(1, 6):
            next_lbl = f"chk_{style_idx + 1}"
            emit(bytes([0xA0, style_idx]))  # cmp style_idx, d0
            emit_br8(0xC9, next_lbl)        # bne next_lbl
            table_addr = MN103_STAGE3B_BANK_BASE + (style_idx - 1) * MN103_STAGE3B_BANK_STRIDE
            emit(b"\xfc\xdd" + struct.pack("<I", table_addr))  # mov table_addr, a1
            emit_bra16("do_apply")
            label(next_lbl)

        # Style 6 (Custom): Stage 4a checkpoint selector.
        emit(b"\xa0\x06")                   # cmp 6, d0
        emit_skip_bra16(0xC8, "tail_return")  # beq +5; bra16 tail_return
        # Map *(0xB31FF020) = 0..5 -> banks (0=Kodak2383, 2=AcrosMono B&W, 3=Cinestill800T,
        # 4=Portra400, 1=ClassicChrome, 5=GameBoy1998 green).
        ckpt_banks = (0, 2, 3, 4, 1, 5)
        emit(b"\xfc\xa4" + struct.pack("<I", MN103_STAGE4A_CKPT))  # mov (0xB31FF020), d0
        for ckpt_val, bank_idx in enumerate(ckpt_banks):
            next_c = f"ckpt_{ckpt_val + 1}" if ckpt_val < 5 else "do_apply"
            emit(bytes([0xA0, ckpt_val]))
            if ckpt_val < 5:
                emit_br8(0xC9, next_c)
            table_addr = MN103_STAGE3B_BANK_BASE + bank_idx * MN103_STAGE3B_BANK_STRIDE
            emit(b"\xfc\xdd" + struct.pack("<I", table_addr))
            emit_br8(0xCA, "do_apply")
            if ckpt_val < 5:
                label(next_c)

    label("do_apply")
    emit(b"\x98\xfa\xd0\xb0\x0a")  # mov a2, a0; add 2736, a0
    emit(_call_rel32(pc(), MN103_NATIVE_BANKED_COPY, 0xF0, 124))
    emit(b"\x80\x07\xfa\x52\xa8\x0a\xfa\x12\xac\x0a\x00\xfa\x72\xaa\x0a\x2c\x83\x00\xfa\x72\x8c\x0a")

    label("tail_return")
    emit(b"\x5b\x54\xf2\xff\xce\x08\xf8\xfe\x20\xce\xf0\xf8\xfe\x18")
    emit(_jmp_rel32(pc(), MN103_CONSTRUCTOR_TAIL_RETURN))

    for off, target_label in fixups_bra16:
        disp = labels[target_label] - off
        if not (-32768 <= disp <= 32767):
            raise ValueError(f"bra16 out of range for {target_label}: {disp}")
        struct.pack_into("<h", buf, off + 1, disp)

    for off, target_label in fixups_br8:
        disp = labels[target_label] - off
        if not (-128 <= disp <= 127):
            raise ValueError(f"br8 out of range for {target_label}: {disp}")
        struct.pack_into("<b", buf, off + 1, disp)

    if len(buf) > MN103_BRIDGE_ENVELOPE:
        raise ValueError(f"MN103 Stage 3b bridge exceeds 4 KiB envelope: {len(buf)} bytes")
    return bytes(buf)


# Stage 4a: Post-UI SD persistence (`A:\STORM1.CFG` 8.3 -> ARM `0x8013` cmd 8)
MN103_STAGE4A_LOADER_ADDR = 0x40830400
MN103_STAGE4A_LOADER_MAX = 0x0400  # 1 KiB slot (0x40830400..0x40830800) inside verified 4 KiB envelope
MN103_UI_STARTUP_SITE = 0x402458C3       # stock: dd d0 7b ff ff 00 04 (`call 0x4023d493, [], 4`)
MN103_LUTS_STARTUP_TAIL = 0x407F200C     # gm1-v11-luts tail: dc be 38 a5 ff (`jmp 0x402458ca`)
MN103_UI_STARTUP_RETURN = 0x402458CA
MN103_NATIVE_UI_STARTUP = 0x4023D493
MN103_TASK9_RECEIVE_SITE = 0x402458D0    # stock: dd 6f 1a a4 3b a0 10 (`call 0x7bc8733f, [d2,a2], 16`)
MN103_TASK9_RECEIVE_RETURN = 0x402458D7
MN103_NATIVE_TASK9_RECEIVE = 0x7BC8733F
MN103_NATIVE_FILE_OPEN = 0x40246E3A      # a0=path, a1=mode, call [d2,d3]=0xC0, 32 -> a0=handle
MN103_NATIVE_FILE_CLOSE = 0x40246EAC     # a0=handle, call [d2]=0x80, 8 -> d0=status
MN103_NATIVE_FILE_READ = 0x40246EC8      # a0=dst, a1=handle, d0=len, call [a2]=0x20, 20 -> d0=read
MN103_NATIVE_FILE_SIZE = 0x40246F28      # a0=handle, call []=0x00, 8 -> d0=size
MN103_NATIVE_FS_WRITE = 0x7BDB0618       # a0=handle, a1=src, d0=len, d1=0, (4,sp)=&written, (8,sp)=0, call [d2,a2],84

IPC_CMD_RELOAD_STAGE3B_CONFIG = 8
MN103_STAGE4A_CFG_BUF = 0xB31FEA00       # 512 B (disjoint from 0xB31FB000..E600 & 0xB31FF000)
MN103_STAGE4A_IPC_PKT = 0xB31FEC00       # 12 B [cmd=8, 0xB31FEA00, 0xB31FF000]
MN103_STAGE4A_TRIES = 0xB31FF00C         # 4 B done flag (zeroed by ARM gm1_cold_start; 1 = done)
MN103_STAGE4A_CKPT = 0xB31FF020          # 4 B stage checkpoint (0..5, zeroed by ARM gm1_cold_start)
STORM_CFG_BYTES = 512


def encode_mn103_jmp7_nop2(site_addr: int, target_addr: int) -> bytes:
    """Encode a 7-byte AM33 ``jmp rel32; nop; nop`` replacing a 7-byte ``call rel32``."""
    return _jmp_rel32(site_addr, target_addr) + b"\xcb\xcb"


def encode_mn103_stage4a_sd_config_loader(
    base_addr: int = MN103_STAGE4A_LOADER_ADDR,
    dump_osd_telemetry: bool = False,
) -> bytes:
    """Encode Stage 4a MN103 Task 9 Receive hook (``0x402458D0``): after stock Receive
    returns, retries loading 8.3 ``A:\\STORM1.CFG`` (512 B) into ``0xB31FEA00`` up to 16
    times once ARM ``0x8013`` is registered, then dispatches non-blocking
    ``IPC_CMD_RELOAD_STAGE3B_CONFIG (8)`` so Photo Styles 1..5 re-bake from SD."""
    buf = bytearray()
    fixups_bra16: list[tuple[int, str]] = []
    fixups_br8: list[tuple[int, str]] = []
    fixups_abs32: list[tuple[int, str]] = []
    labels: dict[str, int] = {}

    def emit(b: bytes) -> None:
        buf.extend(b)

    def pc() -> int:
        return base_addr + len(buf)

    def label(name: str) -> None:
        labels[name] = len(buf)

    def emit_bra16(target_label: str) -> None:
        fixups_bra16.append((len(buf), target_label))
        emit(b"\xcc\x00\x00")

    def emit_skip_bra16(skip_cond_op: int, target_label: str) -> None:
        emit(bytes([skip_cond_op, 5]))
        emit_bra16(target_label)

    def emit_br8(cond_op: int, target_label: str) -> None:
        fixups_br8.append((len(buf), target_label))
        emit(bytes([cond_op, 0]))

    def emit_mov_abs32_a(prefix: bytes, target_label: str) -> None:
        emit(prefix)
        fixups_abs32.append((len(buf), target_label))
        emit(b"\x00\x00\x00\x00")

    # Entry jumped from 0x402458D0: replay exact stock Task 9 Receive call, preserve all regs,
    # and run load_cfg_helper on the first Photo Style change after boot (guaranteeing SD mount
    # and ARM 0x8013 are both 100% ready, with zero SD calls during boot or normal UI).
    emit(_call_rel32(pc(), MN103_NATIVE_TASK9_RECEIVE, 0xA0, 16))
    emit(b"\xcf\xf8")                                             # movm [d2,d3,a2,a3,other], (sp)
    emit(b"\xfc\xa4" + struct.pack("<I", MN103_STAGE4A_TRIES))    # mov (0xB31FF00C), d0 (1 = loaded)
    emit(b"\xa0\x00")                                             # cmp 0, d0
    emit_br8(0xC9, "rx_done")                                     # bne rx_done
    emit(b"\xfc\xa8" + struct.pack("<I", 0x70101252))             # movbu (0x70101252), d0
    emit(b"\x28\x01")                                             # add 1, d0 (1..17, never 0)
    emit(b"\xfc\xa5" + struct.pack("<I", MN103_MBOX_SENT))        # mov (0xB31FF008), d1 (last style+1)
    emit(b"\xa1")                                                 # cmp d0, d1
    emit_br8(0xC8, "rx_done")                                     # beq rx_done (style unchanged)
    emit(b"\xfc\xdc" + struct.pack("<I", MN103_MBOX_SENT))        # mov 0xB31FF008, a0
    emit(b"\x60")                                                 # mov d0, (a0)
    emit(b"\xa5\x00")                                             # cmp 0, d1 (first boot msg?)
    emit_br8(0xC8, "rx_done")                                     # beq rx_done (arm edge trigger)
    call_helper_off = len(buf)
    emit(b"\xdd\x00\x00\x00\x00\xf0\x14")                         # call load_cfg_helper, [d2,d3,a2,a3], 20
    label("rx_done")
    emit(b"\xce\xf8")                                             # movm (sp), [d2,d3,a2,a3,other]
    emit(_jmp_rel32(pc(), MN103_TASK9_RECEIVE_RETURN))

    label("load_cfg_helper")
    struct.pack_into(
        "<I",
        buf,
        call_helper_off + 1,
        (labels["load_cfg_helper"] - call_helper_off) & 0xFFFFFFFF,
    )

    # 1. Allocate 160 B on Task 9's 0x70xxxxxx stack with a full 64 B lower cache-line guard
    #    band (`sp + 0..63`) so SD DMA cache invalidation on `sp + 64..127` can NEVER wipe out
    #    `call`'s saved return address at `sp - 4`! IPC packet lives at `sp + 128..139`.
    emit(b"\xfa\xfe" + struct.pack("<h", -160))                   # add -160, sp
    emit(b"\xfc\xa4" + struct.pack("<I", IPC_CLASS2_MASK_ADDR))   # mov (0x93F0100C), d0
    emit(b"\xfc\xe0" + struct.pack("<I", IPC_SERVICE_0x8013_BIT)) # and (1<<19), d0
    emit_skip_bra16(0xC9, "done")                                 # bne +5; bra16 done

    def emit_ckpt(val: int) -> None:
        emit(b"\xfc\xdc" + struct.pack("<I", MN103_STAGE4A_CKPT))
        emit(bytes([0x80, val, 0x60]))                            # mov val, d0; mov d0, (a0)

    emit_ckpt(1)                                                  # ckpt 1: entered + bit 19 set

    # 2. Open strict 8.3 "A:\STORM1.CFG" ("rb") via verified native_file_open (0x40246E3A)
    emit_mov_abs32_a(b"\xfc\xdc", "str_cfg_path")                 # mov str_cfg_path, a0
    emit_mov_abs32_a(b"\xfc\xdd", "str_rb")                       # mov str_rb, a1
    emit(_call_rel32(pc(), MN103_NATIVE_FILE_OPEN, 0xC0, 32))
    emit(b"\xf1\xd3")                                             # mov a0, d3 (save handle)
    emit(b"\xaf\x00")                                             # cmp 0, d3
    emit_skip_bra16(0xC9, "done")                                 # bne +5; bra16 done
    emit_ckpt(2)                                                  # ckpt 2: open succeeded!

    # 3. Verify exact 512-byte size via native_file_size (0x40246F28; reload handle into a0)
    emit(b"\xf1\xec")                                             # mov d3, a0
    emit(_call_rel32(pc(), MN103_NATIVE_FILE_SIZE, 0x00, 8))
    emit(b"\xfa\xc8" + struct.pack("<H", STORM_CFG_BYTES))        # cmp 512, d0
    emit_skip_bra16(0xC8, "close_only")                           # beq +5; bra16 close_only
    emit_ckpt(3)                                                  # ckpt 3: size == 512!

    # 4. Read 512 B in 8 x 64 B chunks into guarded stack buffer `sp + 64` and CPU-copy each
    #    chunk into uncached 0xB31FEA00..0xB31FEC00 (a2 = dst cursor, d2 = chunks remaining = 8).
    emit(b"\xfc\xde" + struct.pack("<I", MN103_STAGE4A_CFG_BUF))  # mov 0xB31FEA00, a2
    emit(b"\x8a\x08")                                             # mov 8, d2
    label("chunk_loop")
    emit(b"\x3c\x20\x40")                                         # mov sp, a0; add 64, a0 (64 B guard!)
    emit(b"\xf1\xed")                                             # mov d3, a1 (handle)
    emit(b"\x80\x40")                                             # mov 64, d0
    emit(_call_rel32(pc(), MN103_NATIVE_FILE_READ, 0x20, 20))
    emit(b"\xa0\x40")                                             # cmp 64, d0
    emit_skip_bra16(0xC8, "close_only")                           # beq +5; bra16 close_only

    # Copy 16 words (64 B) from sp + 64 -> a2 (updating a2 += 64)
    emit(b"\x3c\x20\x40")                                         # mov sp, a0; add 64, a0 (src)
    emit(b"\x99")                                                 # mov a2, a1 (dst)
    emit(b"\x85\x10")                                             # mov 16, d1
    label("copy_loop")
    emit(b"\x70\x61\x50\x51")                                     # mov (a0),d0; mov d0,(a1); inc4 a0; inc4 a1
    emit(b"\x29\xff")                                             # add -1, d1
    emit_br8(0xC9, "copy_loop")                                   # bne copy_loop
    emit(b"\x96")                                                 # mov a1, a2 (save advanced dst)
    emit(b"\x2a\xff")                                             # add -1, d2
    emit_br8(0xC9, "chunk_loop")                                  # bne chunk_loop

    # Close handle
    emit(b"\xf1\xec")                                             # mov d3, a0
    emit(_call_rel32(pc(), MN103_NATIVE_FILE_CLOSE, 0x80, 8))
    emit_ckpt(4)                                                  # ckpt 4: read + copied to 0xB31FEA00!

    # 5. Build 12B IPC packet [8, 0xB31FEA00, 0xB31FF000] at sp + 128
    emit(b"\x3c\xfa\xd0" + struct.pack("<h", 128))                # mov sp, a0; add 128, a0
    emit(bytes([0x80, IPC_CMD_RELOAD_STAGE3B_CONFIG]))            # mov 8, d0
    emit(b"\x60\x50")                                             # mov d0,(a0); inc4 a0
    emit(b"\xfc\xcc" + struct.pack("<I", MN103_STAGE4A_CFG_BUF))  # mov 0xB31FEA00, d0
    emit(b"\x60\x50")                                             # mov d0,(a0); inc4 a0
    emit(b"\xfc\xcc" + struct.pack("<I", MN103_MBOX_REPLY))       # mov 0xB31FF000, d0
    emit(b"\x60")                                                 # mov d0,(a0)

    # Send non-blocking IPC to ARM 0x8013 via stock 0x7BC15CD5 with stack payload & timeout=0
    emit(b"\xfc\xcc" + struct.pack("<I", IPC_SERVICE_STORM1))     # mov 0x8013, d0
    emit(b"\x3c\xfa\xd0" + struct.pack("<h", 128))                # mov sp, a0; add 128, a0
    emit(b"\x85\x0c")                                             # mov 12, d1
    emit(b"\x95\x00")                                             # mov 0, a1 (non-blocking)
    emit(_call_rel32(pc(), MN103_IPC_SEND, 0xF0, 24))
    emit(b"\xa0\x00")                                             # cmp 0, d0
    emit_skip_bra16(0xC2, "done")                                 # bge +5; bra16 done (if ipc_send < 0)
    emit_ckpt(5)                                                  # ckpt 5: ipc_send succeeded!
    emit(b"\xfc\xdc" + struct.pack("<I", MN103_STAGE4A_TRIES))    # mov 0xB31FF00C, a0
    emit(b"\x80\x01\x60")                                         # mov 1, d0; mov d0, (a0) (done!)
    if dump_osd_telemetry:
        # One-shot hardware telemetry dump to A:\STORM1.DMP (64 B header + 4,096 B live stock OSD pixels):
        # 1. Copy 10 words (40 B) of OSD1 (0xB31FEC40..67) into sp + 64..103
        emit(b"\xfc\xdc" + struct.pack("<I", MN103_STAGE4B_OSD_DESC))  # mov 0xB31FEC40, a0
        emit(b"\x3d\x21\x40")                                     # mov sp, a1; add 64, a1
        emit(b"\x85\x0a")                                         # mov 10, d1
        label("dmp_copy_osd1")
        emit(b"\x70\x61\x50\x51")                                 # mov (a0),d0; mov d0,(a1); inc4 a0; inc4 a1
        emit(b"\x29\xff")                                         # add -1, d1
        emit_br8(0xC9, "dmp_copy_osd1")                           # bne dmp_copy_osd1
        # 2. Append live display globals: *(u16*)(0x7092ebec) [bpp], *(0x7092dc7c), *(0x7092dcb8),
        #    and 3 words of Stage 6 mbox (0xB31FECC0..CB) into sp + 104..127 (total 64 B!)
        emit(b"\xfc\xac" + struct.pack("<I", 0x7092EBEC))         # movhu (0x7092ebec), d0
        emit(b"\x61\x51")                                         # mov d0, (a1); inc4 a1
        emit(b"\xfc\xa4" + struct.pack("<I", 0x7092DC7C))         # mov (0x7092dc7c), d0
        emit(b"\x61\x51")                                         # mov d0, (a1); inc4 a1
        emit(b"\xfc\xa4" + struct.pack("<I", 0x7092DCB8))         # mov (0x7092dcb8), d0
        emit(b"\x61\x51")                                         # mov d0, (a1); inc4 a1
        emit(b"\xfc\xdc" + struct.pack("<I", MN103_STAGE6_INPUT_MBOX))
        emit(b"\x70\x61\x50\x51\x70\x61\x50\x51\x70\x61")         # copy 3 words of mbox
        # 3. Open A:\STORM1.DMP ("wb") via native_file_open (0x40246E3A)
        emit_mov_abs32_a(b"\xfc\xdc", "str_dmp_path")
        emit_mov_abs32_a(b"\xfc\xdd", "str_wb")
        emit(_call_rel32(pc(), MN103_NATIVE_FILE_OPEN, 0xC0, 32))
        emit(b"\xf1\xd3")                                         # mov a0, d3 (handle)
        emit(b"\xaf\x00")                                         # cmp 0, d3
        emit_skip_bra16(0xC9, "done")                             # if handle == 0 -> done
        # 4. Write 64 B header via GNU-verified FS_Write (0x7BDB0618)
        emit(b"\x3c\xfa\xd0" + struct.pack("<h", 128))            # a0 = sp + 128 (&written)
        emit(b"\x43\x04")                                         # mov a0, (4, sp)
        emit(b"\x00\x42\x08")                                     # clr d0; mov d0, (8, sp)
        emit(b"\xf1\xec")                                         # mov d3, a0 (handle)
        emit(b"\x3d\x21\x40")                                     # mov sp, a1; add 64, a1 (src)
        emit(b"\x80\x40\x04")                                     # mov 64, d0; clr d1
        emit(_call_rel32(pc(), MN103_NATIVE_FS_WRITE, 0xA0, 84))
        # 5. If OSD1.src_addr (0xB31FEC4C) != 0, write 4,096 B from row 440 (+0x13C800 = bottom
        #    stock exposure bar!) so STORM1.DMP captures Panasonic's real opaque white/amber/grey pixels!
        emit(b"\xfc\xa4" + struct.pack("<I", MN103_STAGE4B_OSD_DESC + 12))
        emit(b"\xa0\x00")                                         # cmp 0, d0
        emit_br8(0xC8, "dmp_close")                               # beq dmp_close
        emit(b"\xfc\xc0" + struct.pack("<I", 440 * 2944))         # add 440*2944 (0x13C800), d0
        emit(b"\xf1\xe1")                                         # mov d0, a1 (src_addr + row 440)
        emit(b"\x3c\xfa\xd0" + struct.pack("<h", 128))            # a0 = sp + 128 (&written)
        emit(b"\x43\x04")                                         # mov a0, (4, sp)
        emit(b"\x00\x42\x08")                                     # clr d0; mov d0, (8, sp)
        emit(b"\xf1\xec")                                         # mov d3, a0 (handle)
        emit(b"\x2c\x00\x10\x04")                                 # mov 4096, d0; clr d1
        emit(_call_rel32(pc(), MN103_NATIVE_FS_WRITE, 0xA0, 84))
        label("dmp_close")
        emit(b"\xf1\xec")                                         # mov d3, a0
        emit(_call_rel32(pc(), MN103_NATIVE_FILE_CLOSE, 0x80, 8))
    emit_bra16("done")                                            # bra16 done

    label("close_only")
    emit(b"\xf1\xec")                                             # mov d3, a0
    emit(_call_rel32(pc(), MN103_NATIVE_FILE_CLOSE, 0x80, 8))

    label("done")
    emit(b"\xfa\xfe" + struct.pack("<h", 160))                    # add 160, sp
    emit(b"\xdf\xf0\x14")                                         # ret [d2,d3,a2,a3], 20

    # 4-byte aligned string table (strict 8.3 DOS filename for native_file_open)
    while len(buf) & 3:
        emit(b"\x00")
    label("str_cfg_path")
    emit(b"A:\\STORM1.CFG\x00")
    while len(buf) & 3:
        emit(b"\x00")
    label("str_rb")
    emit(b"rb\x00")
    if dump_osd_telemetry:
        while len(buf) & 3:
            emit(b"\x00")
        label("str_dmp_path")
        emit(b"A:\\STORM1.DMP\x00")
        while len(buf) & 3:
            emit(b"\x00")
        label("str_wb")
        emit(b"wb\x00")

    for off, target_label in fixups_bra16:
        disp = labels[target_label] - off
        if not (-32768 <= disp <= 32767):
            raise ValueError(f"bra16 out of range for {target_label}: {disp}")
        struct.pack_into("<h", buf, off + 1, disp)

    for off, target_label in fixups_br8:
        disp = labels[target_label] - off
        if not (-128 <= disp <= 127):
            raise ValueError(f"br8 out of range for {target_label}: {disp}")
        struct.pack_into("<b", buf, off + 1, disp)

    for off, target_label in fixups_abs32:
        struct.pack_into("<I", buf, off, base_addr + labels[target_label])

    if len(buf) > MN103_STAGE4A_LOADER_MAX:
        raise ValueError(f"MN103 Stage 4a loader exceeds envelope: {len(buf)} bytes")
    return bytes(buf)


# Stage 4b: Live OSD Overlay hook (`AVIO_PLANE_SetGfxDisplaySource` `0x7bce16a7` +
# `AVIO_PLANE_ChangeGfxDisplayAddress` `0x7bce19c2` callers)
MN103_STAGE4B_OSD_ADDR = 0x40830800
MN103_STAGE4B_OSD_ENTRY2_OFF = 0x40
MN103_STAGE4B_OSD_FLIP1_OFF = 0xB0
MN103_STAGE4B_OSD_FLIP2_OFF = 0xF0
MN103_STAGE4B_OSD_DRAW_OFF = 0x180
MN103_STAGE4B_OSD_SWAP_OFF = 0x1C0
MN103_STAGE4B_OSD_MAX = 0x0400  # 1 KiB slot (0x40830800..0x40830C00)
MN103_AVIO_SET_GFX_SOURCE = 0x7BCE16A7
MN103_OSD_CALLER1_SITE = 0x7BD263D8  # stock: dd cf b2 fb ff f0 98
MN103_OSD_CALLER1_RETURN = 0x7BD263DF
MN103_OSD_CALLER2_SITE = 0x7BD26882  # stock: dd 25 ae fb ff f0 98
MN103_OSD_CALLER2_RETURN = 0x7BD26889
MN103_AVIO_CHANGE_GFX_ADDR = 0x7BCE19C2
MN103_OSD_FLIP1_SITE = 0x7BD26E9F    # stock: dd 23 ab fb ff f0 18
MN103_OSD_FLIP1_RETURN = 0x7BD26EA6
MN103_OSD_FLIP2_SITE = 0x7BD26F21    # stock: dd a1 aa fb ff f0 18
MN103_OSD_FLIP2_RETURN = 0x7BD26F28
MN103_OSD_DRAW_TARGET = 0x7BD26058
MN103_OSD_DRAW_SITE = 0x7BD25F9A     # stock: cd be 00 f0 24 (`call 0x7bd26058,[d2,d3,a2,a3],36`)
MN103_OSD_DRAW_RETURN = 0x7BD25F9F
MN103_OSD_SWAP_TARGET = 0x7BD26E17
MN103_OSD_SWAP_SITE = 0x7BD25FB3     # stock: cd 64 0e f0 44 (`call 0x7bd26e17,[d2,d3,a2,a3],68`)
MN103_OSD_SWAP_RETURN = 0x7BD25FB8
MN103_STAGE4B_OSD_DESC = 0xB31FEC40  # 40 B: ["OSD1", output, plane, src, stride, x, y, w, h, style]
MN103_STAGE6_SAVE_REQ_MAGIC = 0x31355653  # "SV51" at Stage 6 mbox word 13
MN103_STAGE6_SAVE_ACK_OK = 0x4B4F5653     # "SVOK" at Stage 6 mbox word 14
MN103_STAGE6_SAVE_ACK_ERR = 0x52455653    # "SVER"
MN103_SDRAM_CMD_MBOX = 0xB31FF024    # 16 B: [cmd, arg, reply_mn103, req_seq]
MN103_SDRAM_CMD_REPLY = 0xB31FF010
IPC_CMD_RENDER_OSD_BUFFER = 9
STAGE4B_OSD_MAGIC = 0x4F534431       # "OSD1"


def _emit_mirror_hud_telemetry(emit) -> None:
    """Emit the leaf MN103 -> shared SDRAM HUD telemetry copy (clobbers only d0 and a1).

    Copies real 00_program live AE telemetry (`0x700fc710` TV, `0x700fc70e` AV, `0x700fc724` ISO,
    `0x700fc718` signed M-mode exposure meter delta in 1/3-stop steps), lens AV, EV thirds, ISO
    index, shooting mode, manual TV/AV, and the electronic level roll/pitch + ready flag into
    `0xB31FEC68..0xB31FEC7F`.
    """
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE4B_OSD_DESC + 36))  # mov 0xB31FEC64, a1
    emit(b"\xfc\xac" + struct.pack("<I", 0x700FC710))               # movhu (0x700fc710), d0 [live TV]
    emit(b"\xf8\x71\x04")                                           # movhu d0, (4, a1)  [0xB31FEC68]
    emit(b"\xfc\xac" + struct.pack("<I", 0x700FC70E))               # movhu (0x700fc70e), d0 [live AV]
    emit(b"\xf8\x71\x06")                                           # movhu d0, (6, a1)  [0xB31FEC6A]
    emit(b"\xfc\xac" + struct.pack("<I", 0x700FC724))               # movhu (0x700fc724), d0 [live ISO]
    emit(b"\xf8\x71\x08")                                           # movhu d0, (8, a1)  [0xB31FEC6C]
    emit(b"\xfc\xac" + struct.pack("<I", 0x700FC718))               # movhu (0x700fc718), d0 [M-meter i16]
    emit(b"\xf8\x71\x0a")                                           # movhu d0, (10, a1) [0xB31FEC6E]
    emit(b"\xfc\xac" + struct.pack("<I", 0x70264F00))               # movhu (0x70264f00), d0 [lens AV]
    emit(b"\xf8\x11\x0c")                                           # mov d0, (12, a1) [0xB31FEC70]
    emit(b"\xfc\xa8" + struct.pack("<I", 0x70102AFA))               # movbu (0x70102afa), d0 [EV 0..30]
    emit(b"\x28\x01")                                               # add 1, d0        [1..31, 16=0.0EV]
    emit(b"\xf8\x51\x10")                                           # movbu d0, (16, a1) [0xB31FEC74]
    emit(b"\xfc\xa8" + struct.pack("<I", 0x70102B1C))               # movbu (0x70102b1c), d0 [ISO idx]
    emit(b"\xf8\x51\x11")                                           # movbu d0, (17, a1) [0xB31FEC75]
    emit(b"\xfc\xa8" + struct.pack("<I", MN103_HW_MODE_ADDR))       # movbu (0x70101224), d0 [mode]
    emit(b"\xf8\x51\x12")                                           # movbu d0, (18, a1) [0xB31FEC76]
    emit(b"\xfc\xa8" + struct.pack("<I", 0x7092DAC8))               # movbu (0x7092dac8), d0 [level ready]
    emit(b"\xf8\x51\x13")                                           # movbu d0, (19, a1) [0xB31FEC77]
    emit(b"\xfc\xac" + struct.pack("<I", 0x70102CE2))               # movhu (0x70102ce2), d0 [manual TV]
    emit(b"\xf8\x71\x14")                                           # movhu d0, (20, a1) [0xB31FEC78]
    emit(b"\xfc\xac" + struct.pack("<I", 0x70102CE0))               # movhu (0x70102ce0), d0 [manual AV]
    emit(b"\xf8\x71\x16")                                           # movhu d0, (22, a1) [0xB31FEC7A]
    emit(b"\xfc\xa4" + struct.pack("<I", 0x7092DAA0))               # mov (0x7092daa0), d0 [roll_i16|pitch_i16]
    emit(b"\xf8\x11\x18")                                           # mov d0, (24, a1) [0xB31FEC7C]


def encode_mn103_stage4b_osd_hook(
    base_addr: int = MN103_STAGE4B_OSD_ADDR,
) -> bytes:
    """Encode Stage 4b MN103 OSD display hook at `0x40830800`:
    - Entry 1 (`+0x00`, jumped from `0x7bd263d8`) and Entry 2 (`+0x40`, jumped from `0x7bd26882`)
      preserve `d0, d1, a0, a1`, call `osd_notify_helper(a0)`, restore registers, replay the
      exact stock `call 0x7bce16a7, [d2,d3,a2,a3]=0xF0, 0x98`, and jump back.
    - When Photo Style != 0 and `desc[0] == 0` (main LCD), `osd_notify_helper` copies the live
      32-byte descriptor + Photo Style into `0xB31FEC40` (`"OSD1"`) and bumps the ARM Task 1
      100 Hz SDRAM mailbox at `0xB31FF024` (non-blocking, zero stall, 100% stock fallback on Style 0)."""
    buf = bytearray()
    fixups_br8: list[tuple[int, str]] = []
    fixups_call: list[tuple[int, str]] = []
    fixups_abs32: list[tuple[int, str]] = []
    labels: dict[str, int] = {}

    def emit(b: bytes) -> None:
        buf.extend(b)

    def pc() -> int:
        return base_addr + len(buf)

    def label(name: str) -> None:
        labels[name] = len(buf)

    def emit_br8(cond_op: int, target_label: str) -> None:
        fixups_br8.append((len(buf), target_label))
        emit(bytes([cond_op, 0]))

    def emit_call_local(target_label: str, frame_sz: int = 0) -> None:
        fixups_call.append((len(buf), target_label))
        emit(bytes([0xDD, 0, 0, 0, 0, 0, frame_sz]))

    def emit_mov_abs32_a(prefix: bytes, target_label: str) -> None:
        emit(prefix)
        fixups_abs32.append((len(buf), target_label))
        emit(b"\x00\x00\x00\x00")

    def emit_entry(idx: int, return_addr: int) -> None:
        skip_lbl = f"skip_avio_{idx}"
        emit(b"\xcf\xf8")                                          # movm [d2,d3,a2,a3,other], (sp)
        emit_call_local("osd_notify_helper")                       # call osd_notify_helper -> d0 (1=suppress)
        emit(b"\xa0\x00")                                          # cmp 0, d0
        emit_br8(0xC9, skip_lbl)                                   # bne skip_avio_i (Stage 6 shell owns LCD!)
        emit(b"\xce\xf8")                                          # movm (sp), [d2,d3,a2,a3,other]
        emit(_call_rel32(pc(), MN103_AVIO_SET_GFX_SOURCE, 0xF0, 0x98))
        emit(_jmp_rel32(pc(), return_addr))
        label(skip_lbl)
        emit(b"\xce\xf8")                                          # movm (sp), [d2,d3,a2,a3,other]
        emit(b"\x00")                                              # clr d0
        emit(_jmp_rel32(pc(), return_addr))

    # Entry 1 at +0x00 (from 0x7bd263d8)
    emit_entry(1, MN103_OSD_CALLER1_RETURN)
    if len(buf) > MN103_STAGE4B_OSD_ENTRY2_OFF:
        raise ValueError(f"Stage 4b entry 1 overflowed 0x40 bytes: {len(buf)}")
    while len(buf) < MN103_STAGE4B_OSD_ENTRY2_OFF:
        emit(b"\xcb")  # nop pad

    # Entry 2 at +0x40 (from 0x7bd26882)
    emit_entry(2, MN103_OSD_CALLER2_RETURN)

    # Shared helper: osd_notify_helper(a0 = desc_ptr) -> d0 (1 = suppress AVIO flip while Stage 6 shell open)
    label("osd_notify_helper")
    # 1. Only intercept main LCD output 0 (`desc[0] == 0`)
    emit(b"\x70")                                                  # mov (a0), d0
    emit(b"\xa0\x00")                                              # cmp 0, d0
    emit_br8(0xC9, "pass_through")                                 # bne pass_through
    # 2. If Stage 6 shell is active (`*(0xB31FECC0) != 0`), suppress Panasonic's AVIO flip so
    #    the LCD stays pinned to the front buffer owned by GM-STORM1 (zero flashing!).
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE6_INPUT_MBOX))  # mov 0xB31FECC0, a1
    emit(b"\x71")                                                  # mov (a1), d0
    emit(b"\xa0\x00")                                              # cmp 0, d0
    emit_br8(0xC9, "suppress")                                     # bne suppress
    # 3. Mirror current photo_style *(u8*)(0x70101252) into 0xB31FEC64
    emit(b"\xfc\xa8" + struct.pack("<I", 0x70101252))              # movbu (0x70101252), d0
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE4B_OSD_DESC + 36))  # mov 0xB31FEC64, a1
    emit(b"\x61")                                                  # mov d0, (a1)
    # 4. Copy 8 words (32 B: output, plane, src, stride, x, y, w, h) from (a0) to 0xB31FEC44..60
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE4B_OSD_DESC + 4))  # mov 0xB31FEC44, a1
    emit(b"\x2d\x08\x00")                                          # mov 8, d1
    label("copy_loop")
    emit(b"\x70\x61")                                              # mov (a0), d0; mov d0, (a1)
    emit(b"\x20\x04\x21\x04")                                      # add 4, a0; add 4, a1
    emit(b"\x29\xff")                                              # add -1, d1
    emit_br8(0xC9, "copy_loop")                                    # bne copy_loop
    # 5. Publish "OSD1" magic LAST at 0xB31FEC40 (release-order; disjoint cache line from 0xB31FF020!)
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE4B_OSD_DESC))  # mov 0xB31FEC40, a1
    emit(b"\xfc\xcc" + struct.pack("<I", STAGE4B_OSD_MAGIC))       # mov "OSD1", d0
    emit(b"\x61")                                                  # mov d0, (a1)
    label("pass_through")
    emit(b"\x00")                                                  # clr d0 (pass-through)
    emit(b"\xdf\x00\x00")                                          # ret [], 0
    label("suppress")
    emit(b"\x80\x01")                                              # mov 1, d0 (suppress AVIO flip!)
    emit(b"\xdf\x00\x00")                                          # ret [], 0

    # Pad to +0xB0 for Entry 3 (from 0x7bd26e9f) and +0xF0 for Entry 4 (from 0x7bd26f21)
    if len(buf) > MN103_STAGE4B_OSD_FLIP1_OFF:
        raise ValueError(f"Stage 4b helper overflowed 0xB0 bytes: {len(buf)}")
    while len(buf) < MN103_STAGE4B_OSD_FLIP1_OFF:
        emit(b"\xcb")

    def emit_flip_entry(idx: int, return_addr: int) -> None:
        skip_lbl = f"skip_flip_{idx}"
        emit(b"\xcf\xf8")                                          # movm [d2,d3,a2,a3,other], (sp)
        emit_call_local("osd_flip_helper")                         # call osd_flip_helper -> d0 (1=suppress)
        emit(b"\xa0\x00")                                          # cmp 0, d0
        emit_br8(0xC9, skip_lbl)                                   # bne skip_flip_i
        emit(b"\xce\xf8")                                          # movm (sp), [d2,d3,a2,a3,other]
        emit(_call_rel32(pc(), MN103_AVIO_CHANGE_GFX_ADDR, 0xF0, 24))
        emit(_jmp_rel32(pc(), return_addr))
        label(skip_lbl)
        emit(b"\xce\xf8")                                          # movm (sp), [d2,d3,a2,a3,other]
        emit(b"\x00")                                              # clr d0
        emit(_jmp_rel32(pc(), return_addr))

    emit_flip_entry(1, MN103_OSD_FLIP1_RETURN)
    if len(buf) > MN103_STAGE4B_OSD_FLIP2_OFF:
        raise ValueError(f"Stage 4b flip 1 overflowed 0xF0 bytes: {len(buf)}")
    while len(buf) < MN103_STAGE4B_OSD_FLIP2_OFF:
        emit(b"\xcb")

    emit_flip_entry(2, MN103_OSD_FLIP2_RETURN)

    # Shared helper: osd_flip_helper(d0 = output, d1 = plane, a1 = fb_addr) -> d0 (1 = suppress per-frame flip)
    label("osd_flip_helper")
    emit(b"\xa0\x00")                                              # cmp 0, d0 (main LCD only)
    emit_br8(0xC9, "flip_pass")                                    # bne flip_pass
    emit(b"\xfc\xdc" + struct.pack("<I", MN103_STAGE6_INPUT_MBOX)) # mov 0xB31FECC0, a0
    emit(b"\x70")                                                  # mov (a0), d0 (shell_active)
    emit(b"\xa0\x00")                                              # cmp 0, d0
    emit_br8(0xC9, "flip_suppress")                                # bne flip_suppress
    # Shell closed: only update 0xB31FEC4C (OSD1.src_addr) for main OSD plane 6 (not sub-planes 18/19/20)!
    # Also self-heal OSD1 defaults (722x480, stride=2944, magic="OSD1") if SetGfxDisplaySource hasn't
    # fired since ARM cold boot, so Q.MENU works immediately in Live Shooting!
    emit(b"\xa5\x06")                                              # cmp 6, d1
    emit_br8(0xC9, "flip_pass")                                    # bne flip_pass
    emit(b"\xfc\xdc" + struct.pack("<I", MN103_STAGE4B_OSD_DESC))  # mov 0xB31FEC40, a0
    emit(b"\xf1\xd4")                                              # mov a1, d0
    emit(b"\xf8\x10\x0c")                                          # mov d0, (12, a0) [src_addr]
    emit(b"\x70")                                                  # mov (a0), d0 [magic]
    emit(b"\xfc\xc8" + struct.pack("<I", STAGE4B_OSD_MAGIC))       # cmp "OSD1", d0
    emit_br8(0xC8, "flip_pass")                                    # beq flip_pass
    emit(b"\x00\xf8\x10\x04")                                      # clr d0; mov d0, (4, a0) [output=0]
    emit(b"\x80\x06\xf8\x10\x08")                                  # mov 6, d0; mov d0, (8, a0) [plane=6]
    emit(b"\x2c\x80\x0b\xf8\x10\x10")                              # mov 2944, d0; mov d0, (16, a0) [stride]
    emit(b"\x2c\xd2\x02\xf8\x10\x1c")                              # mov 722, d0; mov d0, (28, a0) [w]
    emit(b"\x2c\xe0\x01\xf8\x10\x20")                              # mov 480, d0; mov d0, (32, a0) [h]
    emit(b"\xfc\xcc" + struct.pack("<I", STAGE4B_OSD_MAGIC))       # mov "OSD1", d0
    emit(b"\x60")                                                  # mov d0, (a0) [magic LAST!]
    label("flip_pass")
    emit(b"\x00")                                                  # clr d0
    emit(b"\xdf\x00\x00")                                          # ret [], 0
    label("flip_suppress")
    emit(b"\x80\x01")                                              # mov 1, d0
    emit(b"\xdf\x00\x00")                                          # ret [], 0

    # Pad to +0x140 for Entry 5 (0x7bd25f9a stock dirty-rect UI draw) & +0x180 for Entry 6 (0x7bd25fb3 swap+flip)
    if len(buf) > MN103_STAGE4B_OSD_DRAW_OFF:
        raise ValueError(f"Stage 4b flip helper overflowed 0x140 bytes: {len(buf)}")
    while len(buf) < MN103_STAGE4B_OSD_DRAW_OFF:
        emit(b"\xcb")

    def emit_shell_gate(
        name: str,
        target_addr: int,
        regs_mask: int,
        frame_sz: int,
        return_addr: int,
        mirror_telemetry: bool = False,
    ) -> None:
        skip_lbl = f"skip_{name}"
        emit(b"\xcf\xf8")                                          # movm [d2,d3,a2,a3,other], (sp)
        emit(b"\xfc\xdc" + struct.pack("<I", MN103_STAGE6_INPUT_MBOX))  # mov 0xB31FECC0, a0
        if mirror_telemetry:
            no_mirror_lbl = f"no_mirror_{name}"
            # Service Stage 6 UI save request (mbox word 13) from any open shell (Quick Menu/Editor/HUD).
            emit(b"\xf8\x00\x34")                                     # mov (52,a0), d0 [save_req]
            emit(b"\xfc\xc8" + struct.pack("<I", MN103_STAGE6_SAVE_REQ_MAGIC))
            emit_br8(0xC9, "no_save_req")                          # bne no_save_req
            emit_call_local("save_storm1_cfg", frame_sz=4)          # write A:\STORM1.CFG to SD
            label("no_save_req")
            emit(b"\xfc\xdc" + struct.pack("<I", MN103_STAGE6_INPUT_MBOX))  # restore a0 = mbox
            emit(b"\x70")                                         # mov (a0), d0 [shell_active]
            emit(b"\xa0\x02")                                     # cmp 2, d0 (Live View HUD?)
            emit_br8(0xC9, no_mirror_lbl)                          # bne no_mirror
            emit_call_local("mirror_hud_telemetry")                # refresh AE + level continuously
            emit_br8(0xCA, skip_lbl)                               # HUD owns LCD -> skip stock swap
            label(no_mirror_lbl)
            emit(b"\x70")                                         # mov (a0), d0 [shell_active]
        else:
            emit(b"\x70")                                         # mov (a0), d0 [shell_active]
        emit(b"\xa0\x00")                                         # cmp 0, d0
        emit_br8(0xC9, skip_lbl)                                   # bne skip_name
        emit(b"\xce\xf8")                                          # movm (sp), [d2,d3,a2,a3,other]
        emit(_call_rel32(pc(), target_addr, regs_mask, frame_sz))
        emit(_jmp_rel32(pc(), return_addr))
        label(skip_lbl)
        emit(b"\xce\xf8")                                          # movm (sp), [d2,d3,a2,a3,other]
        emit(_jmp_rel32(pc(), return_addr))

    emit_shell_gate("draw", MN103_OSD_DRAW_TARGET, 0xF0, 36, MN103_OSD_DRAW_RETURN)
    if len(buf) > MN103_STAGE4B_OSD_SWAP_OFF:
        raise ValueError(f"Stage 4b draw gate overflowed 0x180 bytes: {len(buf)}")
    while len(buf) < MN103_STAGE4B_OSD_SWAP_OFF:
        emit(b"\xcb")

    emit_shell_gate(
        "swap", MN103_OSD_SWAP_TARGET, 0xF0, 68, MN103_OSD_SWAP_RETURN, mirror_telemetry=True
    )

    # Shared leaf helper: mirror live AE/EV/mode/level telemetry into OSD1+0x28..0x3F every
    # Live View frame so the ARM HUD updates continuously without waiting for a key event.
    label("mirror_hud_telemetry")
    _emit_mirror_hud_telemetry(emit)
    emit(b"\xdf\x00\x00")                                       # ret [], 0

    # SD writer for STORM1_CFG.BIN (save request from Stage 6 UI via mbox word 13 -> ack word 14).
    label("save_storm1_cfg")
    emit(b"\xfa\xfe" + struct.pack("<h", -32))                    # add -32, sp (locals for FS_Write)
    emit_mov_abs32_a(b"\xfc\xdc", "str_cfg_path")
    emit_mov_abs32_a(b"\xfc\xdd", "str_wb")
    emit(_call_rel32(pc(), MN103_NATIVE_FILE_OPEN, 0xC0, 32))
    emit(b"\xf1\xd3")                                             # mov a0, d3 (handle)
    emit(b"\xaf\x00")                                             # cmp 0, d3
    emit_br8(0xC8, "save_fail")                                    # beq save_fail (handle == 0)
    emit(b"\x3c\xfa\xd0" + struct.pack("<h", 24))                # a0 = sp + 24 (&written)
    emit(b"\x43\x04")                                             # mov a0, (4, sp)
    emit(b"\x00\x42\x08")                                         # clr d0; mov d0, (8, sp)
    emit(b"\xf1\xec")                                             # mov d3, a0 (handle)
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE4A_CFG_BUF))  # mov 0xB31FEA00, a1 (src)
    emit(b"\x2c\x00\x02\x04")                                    # mov 512, d0; clr d1
    emit(_call_rel32(pc(), MN103_NATIVE_FS_WRITE, 0xA0, 84))
    emit(b"\xf1\xec")                                             # mov d3, a0
    emit(_call_rel32(pc(), MN103_NATIVE_FILE_CLOSE, 0x80, 8))
    emit(b"\xfc\xdc" + struct.pack("<I", MN103_STAGE6_INPUT_MBOX))
    emit(b"\x00")                                                 # clr d0
    emit(b"\xf8\x10\x34")                                        # mov d0,(52,a0) [save_req=0]
    emit(b"\xfc\xcc" + struct.pack("<I", MN103_STAGE6_SAVE_ACK_OK))
    emit(b"\xf8\x10\x38")                                        # mov d0,(56,a0) [ack=SVOK]
    emit_br8(0xCA, "save_done")
    label("save_fail")
    emit(b"\xfc\xdc" + struct.pack("<I", MN103_STAGE6_INPUT_MBOX))
    emit(b"\x00\xf8\x10\x34")                                    # clr d0; mov d0,(52,a0)
    emit(b"\xfc\xcc" + struct.pack("<I", MN103_STAGE6_SAVE_ACK_ERR))
    emit(b"\xf8\x10\x38")                                        # mov d0,(56,a0) [ack=SVER]
    label("save_done")
    emit(b"\xfa\xfe" + struct.pack("<h", 32))                     # add 32, sp
    emit(b"\xdf\x00\x04")                                       # ret [], 4

    # 8.3 string table for persistent STORM1.CFG writes
    while len(buf) & 3:
        emit(b"\x00")
    label("str_cfg_path")
    emit(b"A:\\STORM1.CFG\x00")
    while len(buf) & 3:
        emit(b"\x00")
    label("str_wb")
    emit(b"wb\x00")
    while len(buf) & 3:
        emit(b"\x00")

    for off, target_label in fixups_abs32:
        struct.pack_into("<I", buf, off, base_addr + labels[target_label])

    for off, target_label in fixups_br8:
        disp = labels[target_label] - off
        if not (-128 <= disp <= 127):
            raise ValueError(f"br8 out of range for {target_label}: {disp}")
        struct.pack_into("<b", buf, off + 1, disp)

    for off, target_label in fixups_call:
        disp = labels[target_label] - off
        struct.pack_into("<i", buf, off + 1, disp)

    if len(buf) > MN103_STAGE4B_OSD_MAX:
        raise ValueError(f"MN103 Stage 4b OSD hook exceeds envelope: {len(buf)} bytes")
    return bytes(buf)


# Stage 5: Pre-JPEG Full-Res Still Grading + 3-path Task 27 live telemetry hook
MN103_STAGE5_STILL_ADDR = 0x40830C00
MN103_STAGE5_ENTRY_B_OFF = 0x30            # 0x7bd2e9ef (`0x00021090` 200-byte capture/JPEG)
MN103_STAGE5_ENTRY_C_OFF = 0x60            # 0x7bd2ebb7 (`0xF8060091` 1-slot JPEG)
MN103_STAGE5_STILL_MAX = 0x0400  # 1 KiB slot (0x40830C00..0x40831000)
MN103_NATIVE_JPEG_UNPACK_4SLOT = 0x7BD2EEE0
MN103_STILL_JPEG_CALL_SITE = 0x7BD2EAEB    # stock: cd f5 03 f0 18 (`call 0x7bd2eee0, [d2,d3,a2,a3], 24`)
MN103_STILL_JPEG_CALL_RETURN = 0x7BD2EAF0
MN103_NATIVE_JPEG_UNPACK_21090 = 0x7BD2EC15
MN103_STILL_21090_CALL_SITE = 0x7BD2E9EF   # stock: cd 26 02 f0 38 (`call 0x7bd2ec15, [d2,d3,a2,a3], 56`)
MN103_STILL_21090_CALL_RETURN = 0x7BD2E9F4
MN103_NATIVE_JPEG_UNPACK_1SLOT = 0x7BD2F055
MN103_STILL_1SLOT_CALL_SITE = 0x7BD2EBB7   # stock: cd 9e 04 f0 14 (`call 0x7bd2f055, [d2,d3,a2,a3], 20`)
MN103_STILL_1SLOT_CALL_RETURN = 0x7BD2EBBC
MN103_STAGE5_STILL_DESC = 0xB31FED00       # own 128 B L2 line (disjoint from Stage 6 0xB31FECC0!): ["YC51", src_y, y_stride, w, h, fmt, style, done_magic]
MN103_STAGE5_CNT_90 = 0xB31FED20           # u32 hit counter for 0xF8060090 (`0x7bd2eaeb`)
MN103_STAGE5_CNT_21090 = 0xB31FED24        # u32 hit counter for 0x00021090 (`0x7bd2e9ef`)
MN103_STAGE5_CNT_91 = 0xB31FED28           # u32 hit counter for 0xF8060091 (`0x7bd2ebb7`)
STAGE5_STILL_MAGIC = 0x59433531            # "YC51"
STAGE5_DONE_MAGIC = 0x53545231             # "STR1"
STAGE5_WAIT_ITERS = 0x08000000             # bounded safety timeout for 16MP full-res FX (never hangs)


def encode_mn103_stage5_still_hook(
    base_addr: int = MN103_STAGE5_STILL_ADDR,
) -> bytes:
    """Encode Stage 5 MN103 pre-JPEG still + 3-path Task 27 telemetry hook at `0x40830C00`:
    - Entry A (`+0x00`, `0x7bd2eaeb`): increments `cnt_90` (`0xB31FECA0`), runs Stage 5 still
      grading on Photo Styles `1..6`, and replays `call 0x7bd2eee0,[d2,d3,a2,a3],24`.
    - Entry B (`+0x30`, `0x7bd2e9ef`): increments `cnt_21090` (`0xB31FECA4`) and replays
      `call 0x7bd2ec15,[d2,d3,a2,a3],56`.
    - Entry C (`+0x60`, `0x7bd2ebb7`): increments `cnt_91` (`0xB31FECA8`) and replays
      `call 0x7bd2f055,[d2,d3,a2,a3],20`."""
    buf = bytearray()
    fixups_br8: list[tuple[int, str]] = []
    fixups_call: list[tuple[int, str]] = []
    labels: dict[str, int] = {}

    def emit(b: bytes) -> None:
        buf.extend(b)

    def pc() -> int:
        return base_addr + len(buf)

    def label(name: str) -> None:
        labels[name] = len(buf)

    def emit_br8(cond_op: int, target_label: str) -> None:
        fixups_br8.append((len(buf), target_label))
        emit(bytes([cond_op, 0]))

    def emit_call_local(target_label: str, frame_sz: int = 0) -> None:
        fixups_call.append((len(buf), target_label))
        emit(bytes([0xDD, 0, 0, 0, 0, 0, frame_sz]))

    def emit_inc_counter(addr: int) -> None:
        emit(b"\xfc\xdd" + struct.pack("<I", addr))                # mov addr, a1
        emit(b"\x71\x28\x01\x61")                                  # mov (a1), d0; add 1, d0; mov d0, (a1)

    # Entry A (+0x00): jumped from 0x7bd2eaeb (0xF8060090 4-slot JPEG — count only)
    emit(b"\xcf\xf8")                                              # movm [d2,d3,a2,a3,other], (sp)
    emit_inc_counter(MN103_STAGE5_CNT_90)
    emit(b"\xce\xf8")                                              # movm (sp), [d2,d3,a2,a3,other]
    emit(_call_rel32(pc(), MN103_NATIVE_JPEG_UNPACK_4SLOT, 0xF0, 24))
    emit(_jmp_rel32(pc(), MN103_STILL_JPEG_CALL_RETURN))
    if len(buf) > MN103_STAGE5_ENTRY_B_OFF:
        raise ValueError(f"Stage 5 Entry A overflowed 0x30: {len(buf)}")
    while len(buf) < MN103_STAGE5_ENTRY_B_OFF:
        emit(b"\xcb")

    # Entry B (+0x30): jumped from 0x7bd2e9ef (0x00021090 200-byte capture/JPEG — count only)
    emit(b"\xcf\xf8")
    emit_inc_counter(MN103_STAGE5_CNT_21090)
    emit(b"\xce\xf8")
    emit(_call_rel32(pc(), MN103_NATIVE_JPEG_UNPACK_21090, 0xF0, 56))
    emit(_jmp_rel32(pc(), MN103_STILL_21090_CALL_RETURN))
    if len(buf) > MN103_STAGE5_ENTRY_C_OFF:
        raise ValueError(f"Stage 5 Entry B overflowed 0x60: {len(buf)}")
    while len(buf) < MN103_STAGE5_ENTRY_C_OFF:
        emit(b"\xcb")

    # Entry C (+0x60): jumped from 0x7bd2ebb7 (0xF8060091 — HW-CONFIRMED 4x/shot JPEG encoder!)
    emit(b"\xcf\xf8")
    emit_call_local("stage5_grade_helper")
    emit(b"\xce\xf8")
    emit(_call_rel32(pc(), MN103_NATIVE_JPEG_UNPACK_1SLOT, 0xF0, 20))
    emit(_jmp_rel32(pc(), MN103_STILL_1SLOT_CALL_RETURN))

    label("stage5_grade_helper")
    # 0. Always count Entry C hits in cnt_91 (0xB31FECA8)
    emit_inc_counter(MN103_STAGE5_CNT_91)
    # 1. Gate ONLY on GM-STORM1's own active bank (`0xB31FF01C`: 0..5 = active, >=6 = StockFallbackMode),
    #    completely decoupled from Panasonic's stock Photo Style (`0x70101252`).
    emit(b"\xfc\xa4" + struct.pack("<I", MN103_STAGE3B_ACTIVE_BANK))  # mov (0xB31FF01C), d0
    emit(b"\xa0\x06")                                                 # cmp 6, d0
    emit_br8(0xC6, "done")                                            # bcc done (unsigned >= 6 -> Stock bypass)
    emit(b"\x28\x01")                                                 # add 1, d0 (1..6 for ARM descriptor word 6)
    # 2. Write active_slot+1 (0xB31FED18) & clear done_magic = 0 (0xB31FED1C)
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE5_STILL_DESC + 24))
    emit(b"\x61")                                                  # mov d0, (a1)
    emit(b"\x21\x04\x00\x61")                                      # add 4, a1; clr d0; mov d0, (a1)
    # 3. Copy GNU-verified fields from a0 (80-byte 0xF8060091 job desc) to 0xB31FED04..14:
    #    +36=src_y, +28=y_stride, +52=width, +56=height (u32), +16=format (u16! verified at 0x7bd2f0aa!)
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE5_STILL_DESC + 4))
    for field_off in (36, 28, 52, 56):
        emit(bytes([0xF8, 0x00, field_off]))                       # mov (field_off, a0), d0
        emit(b"\x61\x21\x04")                                      # mov d0, (a1); add 4, a1
    emit(b"\xf8\x60\x10")                                          # movhu (16, a0), d0 [u16 format]
    emit(b"\x61\x21\x04")                                          # mov d0, (a1); add 4, a1
    # 3b. Copy NV16 UV plane pointer (+40) & UV stride (+28) into free words 12/13
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE5_STILL_DESC + 48))
    emit(b"\xf8\x00\x28")                                          # mov (40,a0), d0 [src_uv]
    emit(b"\x61\x21\x04")
    emit(b"\xf8\x00\x1c")                                          # mov (28,a0), d0 [uv_stride]
    emit(b"\x61")
    # 4. Publish "YC51" magic LAST at 0xB31FEC80 (release-order!)
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE5_STILL_DESC))
    emit(b"\xfc\xcc" + struct.pack("<I", STAGE5_STILL_MAGIC))      # mov "YC51", d0
    emit(b"\x61")                                                  # mov d0, (a1)
    # 5. Bounded wait for ARM Task 1 to write "STR1" into 0xB31FEC9C
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE5_STILL_DESC + 28))
    emit(b"\xfc\xcd" + struct.pack("<I", STAGE5_WAIT_ITERS))       # mov STAGE5_WAIT_ITERS, d1
    label("wait_loop")
    emit(b"\x71")                                                  # mov (a1), d0
    emit(b"\xfc\xc8" + struct.pack("<I", STAGE5_DONE_MAGIC))       # cmp "STR1", d0
    emit_br8(0xC8, "done")                                         # beq done
    emit(b"\x29\xff")                                              # add -1, d1
    emit_br8(0xC9, "wait_loop")                                    # bne wait_loop
    label("done")
    emit(b"\xdf\x00\x00")                                          # ret [], 0

    for off, target_label in fixups_br8:
        disp = labels[target_label] - off
        if not (-128 <= disp <= 127):
            raise ValueError(f"br8 out of range for {target_label}: {disp}")
        struct.pack_into("<b", buf, off + 1, disp)

    for off, target_label in fixups_call:
        disp = labels[target_label] - off
        struct.pack_into("<i", buf, off + 1, disp)

    if len(buf) > MN103_STAGE5_STILL_MAX:
        raise ValueError(f"MN103 Stage 5 still hook exceeds envelope: {len(buf)} bytes")
    return bytes(buf)


# Stage 6: Physical Button & Rear-Dial Input Hook (`0x4014e707` menu keys + `0x40212957` Live View keys -> `0x40830D00`)
MN103_STAGE6_INPUT_ADDR = 0x40830D00
MN103_STAGE6_ENTRY2_OFF = 0x40
MN103_STAGE6_LIVE_KEYS_OFF = 0x80
MN103_STAGE6_INPUT_MAX = 0x0300  # 768 B slot (0x40830D00..0x40831000)
MN103_KEY_DISPATCH_TARGET = 0x400FA5CB
MN103_KEY_SITE1 = 0x4014E707         # stock: dd c4 be fa ff e0 14 (`call 0x400fa5cb,[d2,d3,a2],20`, d0=0x0F000002 raw keys)
MN103_KEY_SITE1_RETURN = 0x4014E70E
MN103_KEY_SITE2 = 0x4014E71A         # stock switches/sensors (left unhooked)
MN103_KEY_SITE2_RETURN = 0x4014E721
MN103_LIVE_KEYS_SITE = 0x40212957    # stock: cd 5e 0b f0 2c (`call 0x402134b5,[d2,d3,a2,a3],44`, a0 = button struct)
MN103_LIVE_KEYS_RETURN = 0x4021295C
MN103_LIVE_KEYS_TARGET = 0x402134B5  # stock Live View shooting button dispatcher
MN103_MENU_KEYS_TARGET = 0x4021566C  # stock Menu button dispatcher (feeds 0x4014e707)
MN103_STAGE6_INPUT_MBOX = 0xB31FECC0  # 64 B cache line: [shell_active, key_code, key_seq, ring[8], probe_magic, hud_focus]
MN103_STAGE6_HUD_FOCUS_ADDR = MN103_STAGE6_INPUT_MBOX + 48  # 0xB31FECF0: 0=Shutter, 1=Aperture, 2=ISO, 3=EV
# Verified Panasonic DMC-GM1 v1.1 hardware exposure setters (00_program.decoded.bin):
MN103_HW_DIAL_DISPATCH = 0x4022FF95   # (d0=mode, d1=submode, a0=target{14=TV,12=AV,4=EV}, a1=delta)
# Stock direct Live-View ISO step (GNU-verified from 00_program 0x401026ab):
# reads current id from 0x70102b1c, steps 0x708f3a68 with Next(prev, d1=1), commits via 0x4020e36e.
MN103_HW_ISO_NEXT = 0x4014D972        # ret [d2,d3,a2],16  (d0=current id, d1=wrap=1, a0=option list -> next id)
MN103_HW_ISO_PREV = 0x4014D9B4        # ret [d2,d3,a2,a3],20 (d0=current id, d1=wrap=1, a0=option list -> prev id)
MN103_HW_ISO_COMMIT = 0x4020E36E      # ret [d2],8 (d0=new ISO id -> writes 0x70102b1c & 0x7000d570)
MN103_HW_ISO_TABLE = 0x708F3A68       # live ISO option list (ID 0=AUTO,1=iISO,6=125..31=25600)
MN103_HW_ISO_IDX = 0x70102B1C         # current ISO option-list id (u8)
MN103_HW_AE_FLUSH = 0x4020AC23        # flushes dirty exposure/ISO flags to 02_program2 (0x7bc7c69c)
MN103_HW_AE_RECALC = 0x4020DBC5       # recalculates AE metering/sensor state (called by EV/AV/TV setters)
MN103_HW_UI_NOTIFY = 0x402262DC       # notifies AE/UI task of setting change (called by stock ISO & EV)
MN103_HW_MODE_ADDR = 0x70101224
MN103_HW_SUBMODE_ADDR = 0x70101225
MN103_LUMIX_KEY_DISP = 0x0A           # Silicon-verified GM1 Q.MENU/Return key at 0x4014e707 (`bit 0x80`)
MN103_LUMIX_KEY_QMENU_PHYS = 0x25     # Silicon-verified GM1 physical Q.MENU key at 0x40215a0c (`bit 0x02000000`)
MN103_LUMIX_KEY_DISP_HUD = 0x09       # Silicon-verified GM1 DISP. button at 0x4014e707 (`bit 0x40`, Live View HUD)
MN103_LUMIX_KEY_PLAY = 0x08           # Hardware-guaranteed MN103-side instant escape (Playback)
MN103_LUMIX_KEY_QMENU = MN103_LUMIX_KEY_DISP

# Stock-firmware yield policy while Live View HUD (`shell_active == 2`) is active.
# D-pad (`0x01..0x08`, keys `3..6`) stays inside GM-STORM1's HUD exposure cursor (never opening
# stock WB/AF/Drive pickers); only `MENU/SET` (`0x10` / `0x07`) and `Playback` (`0x08`) yield to
# stock when `MN103_HUD_YIELD_TO_STOCK` is True.
MN103_HUD_YIELD_TO_STOCK = True
MN103_HUD_DPAD_EDGE_MASK = 0x0F       # Entry 3 (`0x40212957`): D-pad -> GM-STORM1 HUD cursor
MN103_HUD_YIELD_EDGE_MASK = 0x10      # Entry 3 (`0x40212957`): MENU/SET -> yield to stock menu
MN103_HUD_YIELD_KEY_MIN = 0x07        # Entry 1 (`0x4014e707`): MENU/SET(7), PLAY(8)
MN103_HUD_YIELD_KEY_MAX = 0x08        # inclusive upper bound (`bhi` skips `> 8`)


def encode_mn103_stage6_input_hook(
    base_addr: int = MN103_STAGE6_INPUT_ADDR,
    key_probe: bool = False,
) -> bytes:
    """Encode Stage 6 MN103 physical button & rear-dial input hook at `0x40830D00`:
    - Entry 1 (`+0x00`, jumped from `0x4014e707`) and Entry 2 (`+0x40`, reserved)
      save all registers, call `stage6_key_filter(d1 = key_code)`, and:
      - If `d0 == 0` (pass-through): restore all registers, replay `call 0x400fa5cb,[d2,d3,a2],20`,
        and jump back to `0x4014e70e` / `0x4014e721`.
      - If `d0 != 0` (swallow): restore all registers, `clr d0`, and jump directly to
        `0x4014e70e` / `0x4014e721` so Panasonic's stock UI never sees the event.
    - Entry 3 (`+0x80`, jumped from `0x40212957`, Live View shooting button dispatcher):
      - When `shell_active == 1`: routes edges to `0x4021566c` (Menu decoder -> Entry 1).
      - When `shell_active != 1`: intercepts Q.MENU (`0x80`) and DISP. (`0x40`) on Press #1;
        when `shell_active == 2` and `MN103_HUD_YIELD_TO_STOCK`, clears `shell_active = 0` on
        D-pad/MENU/SET (`0x1F`) before passing through to stock `0x402134b5` so stock menus are visible.
    - `stage6_key_filter`:
      - `shell_active == 0` (Stock): `DISP.` (`0x09`) opens Live View HUD (`shell_active = 2`);
        `Q.MENU` (`0x0A`/`0x25`) opens Quick Menu (`shell_active = 1`).
      - `shell_active == 1` (Quick Menu): swallows navigation keys into the ring buffer, passes
        Shutter Half/Full (`0`/`1`), and instantly escapes on Playback (`0x08`).
      - `shell_active == 2` (Live View HUD): forwards `DISP.` (`0x09`) to ARM (cycles density ->
        Stock), opens Quick Menu on `Q.MENU`, yields `shell_active = 0` on D-pad/MENU/SET/Playback
        (`3..8`) when `MN103_HUD_YIELD_TO_STOCK`, and passes Rear Dial/Shutter to stock."""
    buf = bytearray()
    fixups_bra16: list[tuple[int, str]] = []
    fixups_br8: list[tuple[int, str]] = []
    fixups_call: list[tuple[int, str]] = []
    labels: dict[str, int] = {}

    def emit(b: bytes) -> None:
        buf.extend(b)

    def pc() -> int:
        return base_addr + len(buf)

    def label(name: str) -> None:
        labels[name] = len(buf)

    def emit_bra16(target_label: str) -> None:
        fixups_bra16.append((len(buf), target_label))
        emit(b"\xcc\x00\x00")

    def emit_skip_bra16(skip_cond_op: int, target_label: str) -> None:
        emit(bytes([skip_cond_op, 5]))
        emit_bra16(target_label)

    def emit_br8(cond_op: int, target_label: str) -> None:
        fixups_br8.append((len(buf), target_label))
        emit(bytes([cond_op, 0]))

    def emit_call_local(target_label: str, frame_sz: int = 0) -> None:
        fixups_call.append((len(buf), target_label))
        emit(bytes([0xDD, 0, 0, 0, 0, 0, frame_sz]))

    def emit_entry(idx: int, return_addr: int, helper_lbl: str) -> None:
        swallow_lbl = f"swallow_{idx}"
        emit(b"\xcf\xf8")                                          # movm [d2,d3,a2,a3,other], (sp)
        emit_call_local(helper_lbl)                                # call helper_lbl, [], 0
        emit(b"\xa0\x00")                                          # cmp 0, d0
        emit_br8(0xC9, swallow_lbl)                                # bne swallow_i
        emit(b"\xce\xf8")                                          # movm (sp), [d2,d3,a2,a3,other]
        emit(_call_rel32(pc(), MN103_KEY_DISPATCH_TARGET, 0xE0, 20))
        emit(_jmp_rel32(pc(), return_addr))
        label(swallow_lbl)
        emit(b"\xce\xf8")                                          # movm (sp), [d2,d3,a2,a3,other]
        emit(b"\x00")                                              # clr d0
        emit(_jmp_rel32(pc(), return_addr))

    # Entry 1 (+0x00, from 0x4014e707: 0x0F000002 raw physical keys ONLY — zero UI transition hooks!)
    emit_entry(1, MN103_KEY_SITE1_RETURN, "stage6_key_filter")
    if len(buf) > MN103_STAGE6_ENTRY2_OFF:
        raise ValueError(f"Stage 6 entry 1 overflowed 0x40 bytes: {len(buf)}")
    while len(buf) < MN103_STAGE6_ENTRY2_OFF:
        emit(b"\xcb")

    # Entry 2 (+0x40, unused on target; kept for backward-compat layout)
    emit_entry(2, MN103_KEY_SITE2_RETURN, "stage6_key_filter")
    if len(buf) > MN103_STAGE6_LIVE_KEYS_OFF:
        raise ValueError(f"Stage 6 entry 2 overflowed 0x80 bytes: {len(buf)}")
    while len(buf) < MN103_STAGE6_LIVE_KEYS_OFF:
        emit(b"\xcb")

    # Entry 3 (+0x80, jumped from 0x40212957: Live View shooting button dispatcher!):
    # `a0` points to Panasonic's button struct where `*(a0 + 4)` is the 32-bit edge bitmask
    # (`0x80` = Q.MENU/Return, `0x40` = DISP., `0x01..0x10` = D-pad/SET, `0x04000000/0x08000000` = Dial).
    # - When `shell_active == 1` and `*(a0 + 4) != 0`: route to `0x4021566c` (Menu key decoder -> 0x4014e707)!
    # - When `shell_active != 1` and `*(a0 + 4) & 0x80`: open GM-STORM1 Quick Menu on Press #1 (skip stock Q.MENU!)
    # - When `shell_active != 1` and `*(a0 + 4) & 0x40`: enter/cycle GM-STORM1 Live View HUD on Press #1!
    # - When `shell_active == 2` and `*(a0 + 4) & 0x1F` (`MN103_HUD_YIELD_TO_STOCK`): yield `shell_active = 0`
    #   before passing to stock `0x402134b5` so stock MENU/D-pad pickers are visible!
    # - Otherwise (including Shutter Half/Full and Rear Dial): replay stock `0x402134b5`!
    emit(b"\xcf\xf8")                                          # movm [d2,d3,a2,a3,other], (sp)
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE6_INPUT_MBOX))  # mov 0xB31FECC0, a1
    emit(b"\x75")                                              # mov (a1), d1      [shell_active]
    emit(b"\xa5\x02")                                          # cmp 2, d1         [HUD active?]
    emit_br8(0xC9, "live_chk_edge")                            # bne live_chk_edge
    emit_call_local("mirror_hud_ae")                           # mirror live TV/AV/SV/EV @ 60 fps (preserves a0, d1)
    label("live_chk_edge")
    emit(b"\xf8\x00\x04")                                      # mov (4, a0), d0   [edge bitmask]
    emit(b"\xa0\x00")                                          # cmp 0, d0
    emit_skip_bra16(0xC9, "live_pass")                         # beq live_pass     (shutter/empty -> stock!)
    emit(b"\xa5\x01")                                          # cmp 1, d1
    emit_skip_bra16(0xC9, "live_route_menu")                   # beq live_route_menu
    # Shell closed (0), HUD (2), or Boot Splash (3): check Q.MENU (bit 0x80) and DISP. (bit 0x40).
    # Rear Dial & Shutter pass through to stock 0x402134b5 so exposure edits affect real captures.
    emit(b"\xf8\xec\x80")                                      # btst 0x80, d0
    emit_br8(0xC8, "live_chk_disp")                            # beq live_chk_disp
    emit(bytes([0x85, MN103_LUMIX_KEY_QMENU]))                 # mov 0x0A, d1
    emit_call_local("stage6_key_filter")                       # open GM-STORM1 Quick Menu!
    emit_br8(0xCA, "live_swallow")                             # bra live_swallow
    label("live_chk_disp")
    emit(b"\xf8\xec\x40")                                      # btst 0x40, d0
    emit_br8(0xC8, "live_chk_hud_keys")                        # beq live_chk_hud_keys
    emit(bytes([0x85, MN103_LUMIX_KEY_DISP_HUD]))              # mov 0x09, d1
    emit_call_local("stage6_key_filter")                       # enter/cycle GM-STORM1 Live View HUD!
    emit_br8(0xCA, "live_swallow")                             # bra live_swallow
    label("live_chk_hud_keys")
    emit(b"\xa5\x02")                                          # cmp 2, d1         [shell_active == 2?]
    emit_skip_bra16(0xC8, "live_pass")                         # bne live_pass
    # In Live View HUD (`shell_active == 2`):
    # - D-pad Left/Right (0x01 / 0x02): enqueue key 3/4 directly to ARM to cycle the
    #   Shutter/Aperture/ISO/EV highlight. Never call stock menu dispatcher (it can emit
    #   duplicate/extra key events and side effects on real hardware).
    emit(b"\xf8\xec\x03")                                      # btst 0x03, d0
    emit_br8(0xC8, "live_chk_hud_up")                          # beq live_chk_hud_up
    emit(b"\xf8\xec\x01")                                      # btst 0x01, d0 [Left?]
    emit_br8(0xC8, "live_hud_right")                           # beq live_hud_right
    emit(b"\x85\x03")                                          # mov 3, d1 (D-pad Left)
    emit_call_local("stage6_key_filter")                       # enqueue focus cycle -1
    emit_br8(0xCA, "live_swallow")                             # bra live_swallow
    label("live_hud_right")
    emit(b"\x85\x04")                                          # mov 4, d1 (D-pad Right)
    emit_call_local("stage6_key_filter")                       # enqueue focus cycle +1
    emit_br8(0xCA, "live_swallow")                             # bra live_swallow
    label("live_chk_hud_up")
    # - D-pad Up (0x04) or Rear Dial CW (0x08000000): step selected hardware exposure parameter +1
    emit(b"\xfc\xec" + struct.pack("<I", 0x08000004))          # btst 0x08000004, d0
    emit_br8(0xC8, "live_chk_hud_dec")                         # beq live_chk_hud_dec
    emit(b"\x80\x01")                                          # mov 1, d0         [delta = +1]
    emit_call_local("stage6_hud_adjust_hw", frame_sz=4)        # non-leaf: frame=4 saves return PC!
    emit_br8(0xCA, "live_swallow")                             # bra live_swallow
    label("live_chk_hud_dec")
    # - D-pad Down (0x08) or Rear Dial CCW (0x04000000): step selected hardware exposure parameter -1
    emit(b"\xfc\xec" + struct.pack("<I", 0x04000008))          # btst 0x04000008, d0
    emit_br8(0xC8, "live_chk_hud_menu")                        # beq live_chk_hud_menu
    emit(b"\x80\xff")                                          # mov -1, d0        [delta = -1]
    emit_call_local("stage6_hud_adjust_hw", frame_sz=4)        # non-leaf: frame=4 saves return PC!
    emit_br8(0xCA, "live_swallow")                             # bra live_swallow
    label("live_chk_hud_menu")
    if MN103_HUD_YIELD_TO_STOCK:
        # - MENU/SET (0x10) yields shell_active=0 so stock Settings menu opens visibly.
        emit(bytes([0xF8, 0xEC, MN103_HUD_YIELD_EDGE_MASK]))   # btst 0x10, d0
        emit_skip_bra16(0xC9, "live_pass")                     # if zero -> live_pass (near rel32)
        emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE6_INPUT_MBOX))  # mov 0xB31FECC0, a1
        emit(b"\x00\x61")                                      # clr d0; mov d0, (a1) [shell_active = 0]
    emit_bra16("live_pass")                                    # bra live_pass
    label("live_swallow")
    emit(b"\xce\xf8")                                          # movm (sp), [d2,d3,a2,a3,other]
    emit(_jmp_rel32(pc(), MN103_LIVE_KEYS_RETURN))
    label("live_route_menu")
    emit(b"\xce\xf8")                                          # movm (sp), [d2,d3,a2,a3,other]
    emit(_call_rel32(pc(), MN103_MENU_KEYS_TARGET, 0xF0, 28))  # call 0x4021566c,[d2,d3,a2,a3],28
    emit(_jmp_rel32(pc(), MN103_LIVE_KEYS_RETURN))
    label("live_pass")
    emit(b"\xce\xf8")                                          # movm (sp), [d2,d3,a2,a3,other]
    emit(_call_rel32(pc(), MN103_LIVE_KEYS_TARGET, 0xF0, 44))  # call 0x402134b5,[d2,d3,a2,a3],44
    emit(_jmp_rel32(pc(), MN103_LIVE_KEYS_RETURN))

    # Shared helper: stage6_key_filter(d1 = raw_key_code from 0x4014e707) -> d0 (1=swallow, 0=pass)
    # Silicon-verified DMC-GM1 raw physical key codes:
    #   LEFT=0x03, RIGHT=0x04, UP=0x05, DOWN=0x06, MENU/SET=0x07, PLAY=0x08, DISP=0x09,
    #   Q.MENU/RETURN=0x0A, REAR DIAL CCW=0x0E, REAR DIAL CW=0x0F, Q.MENU_PHYS=0x25.
    label("stage6_key_filter")
    emit(b"\xfc\xdc" + struct.pack("<I", MN103_STAGE6_INPUT_MBOX))  # mov 0xB31FECC0, a0
    if key_probe:
        # 100% pass-through hardware key-code probe: NEVER sets shell_active=1 and NEVER swallows!
        emit(b"\xfc\xcc" + struct.pack("<I", 0x50524F42))           # mov "PROB", d0
        emit(b"\xf8\x10\x2c")                                       # mov d0, (44, a0) [probe_magic]
        emit(b"\x84")                                               # mov d1, d0
        emit(b"\xf8\xc4\x10")                                       # lsr 16, d0
        emit(b"\xa0\x02")                                           # cmp 2, d0 (release?)
        emit_br8(0xC8, "pass_through")                              # beq pass_through
        emit(b"\xf8\x14\x04")                                       # mov d1, (4, a0) [key_code]
        emit(b"\xf8\x00\x08")                                       # mov (8, a0), d0 [key_seq]
        emit(b"\x82")                                               # mov d0, d2
        emit(b"\xf8\xe2\x07")                                       # and 7, d2
        emit(b"\xf8\xc2\x02")                                       # asl 2, d2
        emit(b"\x91\x21\x0c")                                       # mov a0, a1; add 12, a1
        emit(b"\xf1\x69\x65")                                       # add d2, a1; mov d1, (a1)
        emit(b"\x28\x01")                                           # add 1, d0
        emit(b"\xf8\x10\x08")                                       # mov d0, (8, a0) [key_seq++]
        emit_br8(0xCA, "pass_through")                              # bra pass_through
    else:
        emit(b"\x70")                                               # mov (a0), d0 (shell_active: 0=stock, 1=menu, 2=hud)
        emit(b"\xa0\x01")                                           # cmp 1, d0
        emit_br8(0xC8, "shell_open")                                # beq shell_open
        emit(b"\xa0\x02")                                           # cmp 2, d0
        emit_br8(0xC8, "hud_mode")                                  # beq hud_mode
        # Stock Live View (shell_active == 0):
        # - DISP. (0x09) -> toggle GM-STORM1 Live View HUD (shell_active = 2)
        emit(bytes([0xA5, MN103_LUMIX_KEY_DISP_HUD]))               # cmp 0x09, d1
        emit_br8(0xC8, "open_hud")                                  # beq open_hud
        # - Q.MENU physical (0x25) or Q.MENU/Return (0x0A) -> open GM-STORM1 Quick Menu (shell_active = 1)
        emit(bytes([0xA5, MN103_LUMIX_KEY_QMENU_PHYS]))             # cmp 0x25, d1
        emit_br8(0xC8, "open_shell")                                # beq open_shell
        emit(bytes([0xA5, MN103_LUMIX_KEY_DISP]))                   # cmp 0x0A, d1
        emit_br8(0xC8, "open_shell")                                # beq open_shell
        # Swallow orphaned Q.MENU/DISP. release/repeat (low16 == 0x25, 0x0A, or 0x09) after closing
        emit(b"\x84\x1c")                                           # mov d1, d0; exthu d0
        emit(bytes([0xA0, MN103_LUMIX_KEY_QMENU_PHYS]))             # cmp 0x25, d0
        emit_br8(0xC8, "swallow_only")                              # beq swallow_only
        emit(bytes([0xA0, MN103_LUMIX_KEY_DISP]))                   # cmp 0x0A, d0
        emit_br8(0xC8, "swallow_only")                              # beq swallow_only
        emit(bytes([0xA0, MN103_LUMIX_KEY_DISP_HUD]))               # cmp 0x09, d0
        emit_br8(0xC8, "swallow_only")                              # beq swallow_only
        emit_br8(0xCA, "pass_through")                              # bra pass_through

        label("open_hud")
        emit(b"\x80\x02\x60")                                       # mov 2, d0; mov d0, (a0) (shell_active=2)
        emit_br8(0xCA, "swallow_only")                              # bra swallow_only

        label("hud_mode")
        # Live View HUD active (shell_active == 2):
        # - DISP. (0x09) -> stay in shell_active=2 and enqueue 0x09 so ARM cycles GM-STORM1 HUD
        #   density (Full -> Minimal -> Clean -> Stock, controlled by `stage6_hud::DISP_EXITS_TO_STOCK`).
        emit(bytes([0xA5, MN103_LUMIX_KEY_DISP_HUD]))               # cmp 0x09, d1
        emit_br8(0xC8, "enqueue_key")                               # beq enqueue_key
        # - Q.MENU (0x25, 0x0A) -> open GM-STORM1 Quick Menu (shell_active = 1)
        emit(bytes([0xA5, MN103_LUMIX_KEY_QMENU_PHYS]))             # cmp 0x25, d1
        emit_br8(0xC8, "open_shell")                                # beq open_shell
        emit(bytes([0xA5, MN103_LUMIX_KEY_DISP]))                   # cmp 0x0A, d1
        emit_br8(0xC8, "open_shell")                                # beq open_shell
        if MN103_HUD_YIELD_TO_STOCK:
            # - MENU/SET (7), Playback (8) -> yield shell_active=0 and pass through so stock
            #   Settings menu & Playback/updater open visibly.
            emit(bytes([0xA5, MN103_HUD_YIELD_KEY_MIN]))            # cmp 7, d1
            emit_br8(0xC4, "hud_chk_dpad")                          # bcs hud_chk_dpad (unsigned < 7)
            emit(bytes([0xA5, MN103_HUD_YIELD_KEY_MAX]))            # cmp 8, d1
            emit_br8(0xC5, "hud_chk_dpad")                          # bhi hud_chk_dpad (unsigned > 8)
            emit(b"\x00\x60")                                       # clr d0; mov d0, (a0) (shell_active=0)
            emit_br8(0xCA, "pass_through")                          # bra pass_through
        else:
            # - Playback (0x08) -> clear HUD and pass through so Playback opens immediately
            emit(bytes([0xA5, MN103_LUMIX_KEY_PLAY]))               # cmp 0x08, d1
            emit_br8(0xC9, "hud_chk_dpad")                          # bne hud_chk_dpad
            emit(b"\x00\x60")                                       # clr d0; mov d0, (a0) (shell_active=0)
            emit_br8(0xCA, "pass_through")                          # bra pass_through
        label("hud_chk_dpad")
        # - HUD keys: only Left/Right (3/4) enqueue to ARM focus cursor. Up/Down (5/6) and
        #   Rear Dial (14/15) are hardware-adjusted directly in Entry 3 — swallow them here so
        #   the ARM never applies a second simulated edit that flickers/overrides hardware state.
        emit(b"\x84\x1c")                                           # mov d1, d0; exthu d0
        emit(bytes([0xA0, MN103_LUMIX_KEY_DISP_HUD]))               # cmp 0x09, d0 (swallow DISP. release)
        emit_br8(0xC8, "swallow_only")                              # beq swallow_only
        emit(b"\xa0\x03")                                           # cmp 3, d0
        emit_br8(0xC4, "pass_through")                              # bcs pass_through (< 3 -> Shutter!)
        emit(b"\xa0\x06")                                           # cmp 6, d0
        emit_br8(0xC5, "swallow_only")                              # bhi swallow_only (> 6 -> Rear Dial!)
        emit(b"\xa0\x04")                                           # cmp 4, d0
        emit_br8(0xC5, "swallow_only")                              # bhi swallow_only (5/6 -> Up/Down!)
        emit(b"\x84\xf8\xc4\x10\xa0\x02")                           # mov d1,d0; lsr 16,d0; cmp 2,d0 (release?)
        emit_br8(0xC8, "swallow_only")                              # beq swallow_only
        emit_br8(0xCA, "enqueue_key")                               # bra enqueue_key (Left/Right -> ARM HUD!)

        label("open_shell")
        emit(b"\x80\x01\x60")                                       # mov 1, d0; mov d0, (a0) (shell_active=1)
        emit_br8(0xCA, "enqueue_key")                               # bra enqueue_key

        label("shell_open")
        # Always pass through Shutter Half (0) and Shutter Full (1) so photographer can ALWAYS take shots!
        emit(b"\x84\x1c")                                           # mov d1, d0; exthu d0
        emit(b"\xa0\x02")                                           # cmp 2, d0 (key < 2 -> 0 or 1)
        emit_br8(0xC4, "pass_through")                              # bcs pass_through (unsigned < 2)
        # Shell open: swallow release events ((d1 >> 16) == 2) without clobbering ring buffer
        emit(b"\x84")                                               # mov d1, d0
        emit(b"\xf8\xc4\x10")                                       # lsr 16, d0
        emit(b"\xa0\x02")                                           # cmp 2, d0
        emit_br8(0xC8, "swallow_only")                              # beq swallow_only
        # Hardware-guaranteed MN103-side instant escape on Playback (0x08): clear shell_active=0 immediately!
        emit(bytes([0xA5, MN103_LUMIX_KEY_PLAY]))                   # cmp 0x08, d1
        emit_br8(0xC9, "enqueue_key")                               # bne enqueue_key
        emit(b"\x00\x60")                                           # clr d0; mov d0, (a0) (shell_active=0)

        label("enqueue_key")
        emit(b"\xf8\x14\x04")                                       # mov d1, (4, a0)   [key_code]
        emit(b"\xf8\x00\x08")                                       # mov (8, a0), d0   [key_seq]
        emit(b"\x82")                                               # mov d0, d2        (saved by movm)
        emit(b"\xf8\xe2\x07")                                       # and 7, d2         [seq & 7]
        emit(b"\xf8\xc2\x02")                                       # asl 2, d2         [(seq & 7) * 4]
        emit(b"\x91\x21\x0c")                                       # mov a0, a1; add 12, a1 [&ring[0]]
        emit(b"\xf1\x69\x65")                                       # add d2, a1; mov d1, (a1) [ring[seq & 7] = d1]
        emit(b"\x28\x01")                                           # add 1, d0
        emit(b"\xf8\x10\x08")                                       # mov d0, (8, a0)   [key_seq++ release]

    label("swallow_only")
    emit(b"\x80\x01")                                               # mov 1, d0 (swallow!)
    emit(b"\xdf\x00\x00")                                           # ret [], 0
    label("pass_through")
    emit(b"\x00")                                                   # clr d0 (pass-through)
    emit(b"\xdf\x00\x00")                                           # ret [], 0

    # Helper: stage6_hud_adjust_hw(d0 = signed delta +1 / -1)
    # Reads ARM-published HUD focus at 0xB31FECF0 (0=Shutter, 1=Aperture, 2=ISO, 3=EV Comp) and
    # invokes Panasonic's native hardware exposure/ISO steppers in-place (zero stock popups!).
    label("stage6_hud_adjust_hw")
    emit(b"\x82")                                                   # mov d0, d2 (save delta; saved by Entry 3 movm)
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE6_HUD_FOCUS_ADDR))  # mov 0xB31FECF0, a1
    emit(b"\x71")                                                   # mov (a1), d0 [hud_focus]
    emit(b"\xa0\x02")                                               # cmp 2, d0 (ISO?)
    emit_br8(0xC8, "hw_adj_iso")                                    # beq hw_adj_iso
    emit(b"\xa0\x01")                                               # cmp 1, d0 (Aperture?)
    emit_br8(0xC8, "hw_adj_av")                                     # beq hw_adj_av
    emit(b"\xa0\x03")                                               # cmp 3, d0 (EV Comp?)
    emit_br8(0xC8, "hw_adj_ev")                                     # beq hw_adj_ev
    emit(b"\x90\x0e")                                               # mov 14, a0 (Shutter TV)
    emit_br8(0xCA, "hw_adj_dial")                                   # bra hw_adj_dial
    label("hw_adj_av")
    emit(b"\x90\x0c")                                               # mov 12, a0 (Aperture AV)
    emit_br8(0xCA, "hw_adj_dial")                                   # bra hw_adj_dial
    label("hw_adj_ev")
    emit(b"\x90\x04")                                               # mov 4, a0  (EV Comp)
    emit_br8(0xCA, "hw_adj_dial_go")                                # bra hw_adj_dial_go
    label("hw_adj_dial")
    emit(b"\xfc\xa8" + struct.pack("<I", MN103_HW_MODE_ADDR))       # movbu (0x70101224), d0 [mode]
    emit(b"\xa0\x0b")                                               # cmp 11, d0 (P mode?)
    emit_br8(0xC9, "hw_adj_dial_go_d0")                             # bne hw_adj_dial_go_d0
    emit(b"\x90\x0f")                                               # mov 15, a0 (Program Shift in P mode!)
    emit_br8(0xCA, "hw_adj_dial_go_d0")                             # bra hw_adj_dial_go_d0
    label("hw_adj_dial_go")
    emit(b"\xfc\xa8" + struct.pack("<I", MN103_HW_MODE_ADDR))       # movbu (0x70101224), d0 [mode]
    label("hw_adj_dial_go_d0")
    emit(b"\xfc\xa9" + struct.pack("<I", MN103_HW_SUBMODE_ADDR))    # movbu (0x70101225), d1 [submode]
    emit(b"\xf1\xe9")                                               # mov d2, a1 [delta]
    emit(_call_rel32(pc(), MN103_HW_DIAL_DISPATCH, 0xF0, 20))       # call 0x4022ff95,[d2,d3,a2,a3],20
    emit(_call_rel32(pc(), MN103_HW_AE_FLUSH, 0x80, 8))             # call 0x4020ac23,[d2],8
    emit_call_local("mirror_hud_ae")                                # refresh 0xB31FEC68..74 immediately!
    emit(b"\xdf\x00\x04")                                           # ret [], 4 (pops saved return PC!)
    label("hw_adj_iso")
    # Match stock direct Live-View ISO path (0x401026ab): no list rebuild, d1=1 wrap, no AE recalc.
    emit(b"\xfc\xa8" + struct.pack("<I", MN103_HW_ISO_IDX))       # movbu (0x70102b1c), d0 [current ISO id]
    emit(b"\xfc\xdc" + struct.pack("<I", MN103_HW_ISO_TABLE))     # mov 0x708f3a68, a0 [ISO option list]
    emit(b"\x85\x01")                                             # mov 1, d1 (wrap/search enabled)
    emit(b"\xaa\x00")                                             # cmp 0, d2 [delta +1/-1]
    emit_br8(0xC3, "hw_iso_down")                                   # ble hw_iso_down
    emit(_call_rel32(pc(), MN103_HW_ISO_NEXT, 0xE0, 16))            # call 0x4014d972,[d2,d3,a2],16 -> next id
    emit_br8(0xCA, "hw_iso_commit")                                 # bra hw_iso_commit
    label("hw_iso_down")
    emit(_call_rel32(pc(), MN103_HW_ISO_PREV, 0xF0, 20))            # call 0x4014d9b4,[d2,d3,a2,a3],20 -> prev id
    label("hw_iso_commit")
    emit(_call_rel32(pc(), MN103_HW_ISO_COMMIT, 0x80, 8))           # call 0x4020e36e,[d2],8 (commit ISO id)
    emit(_call_rel32(pc(), MN103_HW_AE_FLUSH, 0x80, 8))             # call 0x4020ac23,[d2],8
    emit(_call_rel32(pc(), MN103_HW_UI_NOTIFY, 0x80, 8))            # call 0x402262dc,[d2],8
    emit_call_local("mirror_hud_ae")                                # refresh 0xB31FEC68..74 immediately!
    emit(b"\xdf\x00\x04")                                           # ret [], 4 (pops saved return PC!)

    # Leaf helper: mirror_hud_ae() — copies live AE (TV/AV/SV/lens_AV), user settings
    # (EV, ISO idx, mode dial, manual TV/AV), and electronic level sensor (roll/pitch/ready)
    # to 0xB31FEC68..0xB31FEC7F (inside OSD1 64B line!).
    # Clobbers ONLY d0 and a1 (preserves a0, d1, d2, d3, a2, a3).
    label("mirror_hud_ae")
    _emit_mirror_hud_telemetry(emit)
    emit(b"\xdf\x00\x00")                                           # ret [], 0

    for off, target_label in fixups_bra16:
        disp = labels[target_label] - off
        if not (-32768 <= disp <= 32767):
            raise ValueError(f"bra16 out of range for {target_label}: {disp}")
        struct.pack_into("<h", buf, off + 1, disp)

    for off, target_label in fixups_br8:
        disp = labels[target_label] - off
        if not (-128 <= disp <= 127):
            raise ValueError(f"br8 out of range for {target_label}: {disp}")
        struct.pack_into("<b", buf, off + 1, disp)

    for off, target_label in fixups_call:
        disp = labels[target_label] - off
        struct.pack_into("<i", buf, off + 1, disp)

    if len(buf) > MN103_STAGE6_INPUT_MAX:
        raise ValueError(f"MN103 Stage 6 input hook exceeds envelope: {len(buf)} bytes")
    return bytes(buf)


def encode_mn103_router_probe(
    base_addr: int = MN103_STAGE6_INPUT_ADDR,
) -> bytes:
    """Encode a 100% pass-through central UI router probe at `0x40830D00` hooked from
    `0x400fa5cb` (`92 46 04 83 08`: `mov a0,a2; mov d1,(4,sp); mov d0,d3; clr d2`).
    Logs every `0x0F000000..0x0F00001F` event (excluding sensor keys >= 100) as
    `K = ((d0 & 0xFF) << 8) | (d1 & 0xFF)` into `0xB31FECC0` without swallowing anything."""
    buf = bytearray()
    fixups_br8: list[tuple[int, str]] = []
    labels: dict[str, int] = {}

    def emit(b: bytes) -> None:
        buf.extend(b)

    def pc() -> int:
        return base_addr + len(buf)

    def label(name: str) -> None:
        labels[name] = len(buf)

    def emit_br8(cond_op: int, target_label: str) -> None:
        fixups_br8.append((len(buf), target_label))
        emit(bytes([cond_op, 0]))

    emit(b"\xcf\xf8")                                              # movm [d2,d3,a2,a3,other], (sp)
    emit(b"\xfc\xdc" + struct.pack("<I", MN103_STAGE6_INPUT_MBOX)) # mov 0xB31FECC0, a0
    emit(b"\xfc\xce" + struct.pack("<I", 0x50524F42))              # mov "PROB", d2
    emit(b"\xf8\x18\x2c")                                          # mov d2, (44, a0) [probe_magic]
    # Check (d0 & 0xFFFFFFE0) == 0x0F000000
    emit(b"\x82")                                                  # mov d0, d2
    emit(b"\xfc\xe2" + struct.pack("<I", 0xFFFFFFE0))              # and 0xFFFFFFE0, d2
    emit(b"\xfc\xca" + struct.pack("<I", 0x0F000000))              # cmp 0x0F000000, d2
    emit_br8(0xC9, "done")                                         # bne done
    # If d0 == 0x0F000002 and (d1 & 0xFFFF) >= 100, skip sensor spam (e.g. d1=106)
    emit(b"\xfc\xc8" + struct.pack("<I", 0x0F000002))              # cmp 0x0F000002, d0
    emit_br8(0xC9, "record")                                       # bne record
    emit(b"\x87")                                                  # mov d1, d3
    emit(b"\x1f")                                                  # exthu d3
    emit(b"\xaf\x64")                                              # cmp 100, d3
    emit_br8(0xC6, "done")                                         # bcc done (unsigned >= 100)
    label("record")
    # Pack d3 = ((d0 & 0xFF) << 8) | (d1 & 0xFF)
    emit(b"\x83\x17\xf8\xc3\x08")                                  # mov d0, d3; extbu d3; asl 8, d3
    emit(b"\x86\x16\xf2\x1b")                                      # mov d1, d2; extbu d2; or d2, d3
    emit(b"\xf8\x1c\x04")                                          # mov d3, (4, a0) [key_code]
    emit(b"\xf8\x00\x08")                                          # mov (8, a0), d0 [key_seq]
    emit(b"\x82\xf8\xe2\x07\xf8\xc2\x02")                          # mov d0,d2; and 7,d2; asl 2,d2
    emit(b"\x91\x21\x0c\xf1\x69\x6d")                              # mov a0,a1; add 12,a1; add d2,a1; mov d3,(a1)
    emit(b"\x28\x01\xf8\x10\x08")                                  # add 1, d0; mov d0, (8, a0)
    label("done")
    emit(b"\xce\xf8")                                              # movm (sp), [d2,d3,a2,a3,other]
    emit(bytes.fromhex("9246048308"))                              # replay 0x400fa5cb..0x400fa5d0
    emit(_jmp_rel32(pc(), MN103_KEY_DISPATCH_TARGET + 5))          # jmp 0x400fa5d0

    for off, target_label in fixups_br8:
        disp = labels[target_label] - off
        if not (-128 <= disp <= 127):
            raise ValueError(f"br8 out of range for {target_label}: {disp}")
        struct.pack_into("<b", buf, off + 1, disp)
    if len(buf) > MN103_STAGE6_INPUT_MAX:
        raise ValueError(f"MN103 router probe exceeds envelope: {len(buf)} bytes")
    return bytes(buf)


# Stage 6 Electronic Shutter custom sound replacement (16 kHz 16-bit signed LE MONO PCM)
# Silicon-verified 2026-12-30:
# - 16 kHz stereo (L == R, 64,000 B/s) played 2x too slow on physical GM1 -> e-shutter DAC clock is
#   16 kHz MONO (32,000 B/s, 2 B/sample), matching stock eshut20 (`3,840 B` = 120 ms, `L != R`).
# - Stock eshut20..22 have 0 ms leading silence (40 ms pre-roll cut off clip on silicon).
# - Stock boot `.data` copy (`0x400030ce`) copies `0x405f2e1c..0x406019fc` -> `0x70930af0..0x7093f6d0`.
# - All 9 electronic shutter sound IDs (`14..22`) live contiguously at `0x709386d0..0x7093f6d0` (28,672 B).
MN103_AUDIO_BANK_ROM_BASE = 0x5F2E1C
MN103_AUDIO_BANK_RAM_BASE = 0x70930AF0
MN103_ESHUTTER_PCM_RAM_ADDR = 0x709386D0
MN103_ESHUTTER_PCM_ROM_OFF = MN103_AUDIO_BANK_ROM_BASE + (
    MN103_ESHUTTER_PCM_RAM_ADDR - MN103_AUDIO_BANK_RAM_BASE
)  # 0x5FA9FC
MN103_ESHUTTER_PCM_MAX_BYTES = 28672  # full 0x709386d0..0x7093f6d0 bank
# Stock sound table max is 6,700 B (`sound_id=22`); cap at 6,656 B (64-byte aligned, 208.0 ms @ 16 kHz mono)
# so the GM1 audio DMA buffer never rejects oversized clips (9,024 B fell back to stock on silicon).
MN103_ESHUTTER_DMA_MAX_BYTES = 6656
MN103_ESHUTTER_SAMPLE_RATE = 32000    # 32 kHz mono: silicon bracketed (24 kHz too fast ~1.33x, 48 kHz too low ~0.67x)
MN103_ESHUTTER_CHANNELS = 1           # mono (0x40166565 a0=1)
MN103_ESHUTTER_PREROLL_FRAMES = 0     # stock eshut20..22 have 0 ms pre-roll (40 ms pre-roll cut off clip on silicon)

# (sound_id, len_imm16_vma, stock_len_u16, ptr_imm32_vma, stock_ptr_u32)
MN103_ESHUTTER_TABLE_PATCHES: tuple[tuple[int, int, int, int, int], ...] = (
    (20, 0x40355383, 3840, 0x4035538B, 0x709386D0),
    (21, 0x4035539B, 3838, 0x403553A3, 0x709395D0),
    (22, 0x403553B4, 6700, 0x403553BC, 0x7093A4CE),
    (14, 0x403553CD, 1280, 0x403553D5, 0x7093BEFA),
    (15, 0x403553E6, 1522, 0x403553EE, 0x7093C3FA),
    (16, 0x403553FF, 2880, 0x40355407, 0x7093C9EC),
    (17, 0x40355418, 2358, 0x40355420, 0x7093D52C),
    (18, 0x40355431, 2342, 0x40355439, 0x7093DE62),
    (19, 0x4035544A, 3912, 0x40355452, 0x7093E788),
)


def resample_wav_to_gm1_pcm(
    wav_path: str | bytes,
    target_rate: int = MN103_ESHUTTER_SAMPLE_RATE,
    max_bytes: int = MN103_ESHUTTER_DMA_MAX_BYTES,
    preroll_frames: int = MN103_ESHUTTER_PREROLL_FRAMES,
) -> bytes:
    """Load a 16-bit PCM WAV file, downmix to mono, apply 3-tap anti-alias smoothing when
    downsampling, trim leading silence, prepend `preroll_frames` of speaker-amp wake-up silence
    (matching stock beepA/beepB's 40 ms pre-roll), and emit `target_rate` Hz 16-bit signed LE
    stereo dual-mono (`L == R`, 4 B/frame, 64-byte aligned)."""
    import wave

    with wave.open(str(wav_path), "rb") as wf:
        ch = wf.getnchannels()
        sw = wf.getsampwidth()
        sr = wf.getframerate()
        nf = wf.getnframes()
        if sw != 2:
            raise ValueError(f"Expected 16-bit PCM WAV, got {sw * 8}-bit")
        raw = wf.readframes(nf)

    interleaved = struct.unpack(f"<{nf * ch}h", raw)
    if ch == 1:
        mono = list(interleaved)
    else:
        mono = [sum(interleaved[i * ch : (i + 1) * ch]) // ch for i in range(nf)]

    # Trim leading silence (keep 16 samples ~0.36ms pre-roll before transient attack)
    first_nz = next((i for i, x in enumerate(mono) if abs(x) > 500), 0)
    start = max(0, first_nz - 16)
    mono = mono[start:]
    if not mono:
        raise ValueError("WAV file contains no audio samples")

    # Normalize peak to 0 dBFS (32,767) for maximum loudness on the GM1 body speaker
    peak = max(abs(x) for x in mono)
    gain = (32767.0 / peak) if peak > 0 else 1.0

    # Linear resample to target_rate (16 kHz mono, 2 bytes/frame = 32,000 B/s, no low-pass muffling)
    frame_bytes = MN103_ESHUTTER_CHANNELS * 2
    align_frames = 64 // frame_bytes
    ratio = sr / float(target_rate)
    max_frames = min(max_bytes, MN103_ESHUTTER_PCM_MAX_BYTES) // frame_bytes
    preroll = min(max(0, preroll_frames), max(0, max_frames - align_frames))
    avail_frames = max_frames - preroll
    active_frames = min(int(len(mono) / ratio), avail_frames)
    total_frames = preroll + active_frames
    # Round down to 64-byte DMA cache alignment
    total_frames = max(align_frames, (total_frames // align_frames) * align_frames)
    active_frames = max(0, total_frames - preroll)

    out = bytearray(total_frames * frame_bytes)  # pre-roll region is already zero-filled
    last_idx = len(mono) - 1
    for i in range(active_frames):
        pos = i * ratio
        idx = int(pos)
        frac = pos - idx
        if idx >= last_idx:
            s = int(round(mono[last_idx] * gain))
        else:
            s = int(round((mono[idx] * (1.0 - frac) + mono[idx + 1] * frac) * gain))
        if s > 32767:
            s = 32767
        elif s < -32768:
            s = -32768
        if MN103_ESHUTTER_CHANNELS == 2:
            struct.pack_into("<hh", out, (preroll + i) * 4, s, s)
        else:
            struct.pack_into("<h", out, (preroll + i) * 2, s)
    return bytes(out)


def patch_eshutter_sound(prog_mut: bytearray, wav_path: str) -> dict[str, object]:
    """Replace all 9 stock electronic shutter sound entries (`sound_id = 14..22`) in
    `00_program.decoded.bin` with resampled 16 kHz 16-bit LE stereo PCM from `wav_path`."""
    pcm = resample_wav_to_gm1_pcm(wav_path)
    pcm_len = len(pcm)
    if pcm_len > 32767 or pcm_len > MN103_ESHUTTER_PCM_MAX_BYTES:
        raise ValueError(f"Resampled e-shutter PCM too large: {pcm_len} bytes")

    # Write PCM into ROM .data bank (copied to 0x709386d0 at boot by 0x400030ce)
    rom_off = MN103_ESHUTTER_PCM_ROM_OFF
    prog_mut[rom_off : rom_off + pcm_len] = pcm

    # Patch all 9 electronic shutter descriptor builders in 0x4035537b..0x40355458
    for snd_id, len_vma, stock_len, ptr_vma, stock_ptr in MN103_ESHUTTER_TABLE_PATCHES:
        len_off = len_vma - 0x40000000
        expected_len_op = b"\x2d" + struct.pack("<H", stock_len)
        if bytes(prog_mut[len_off : len_off + 3]) != expected_len_op:
            raise ValueError(
                f"Unexpected e-shutter len opcode for sound_id={snd_id} at 0x{len_vma:08x}: "
                f"{bytes(prog_mut[len_off : len_off + 3]).hex()}"
            )
        ptr_off = ptr_vma - 0x40000000
        expected_ptr_op = b"\xfc\xcd" + struct.pack("<I", stock_ptr)
        if bytes(prog_mut[ptr_off : ptr_off + 6]) != expected_ptr_op:
            raise ValueError(
                f"Unexpected e-shutter ptr opcode for sound_id={snd_id} at 0x{ptr_vma:08x}: "
                f"{bytes(prog_mut[ptr_off : ptr_off + 6]).hex()}"
            )
        prog_mut[len_off : len_off + 3] = b"\x2d" + struct.pack("<H", pcm_len)
        prog_mut[ptr_off : ptr_off + 6] = b"\xfc\xcd" + struct.pack("<I", MN103_ESHUTTER_PCM_RAM_ADDR)

    return {
        "wav": str(wav_path),
        "ram_addr": f"0x{MN103_ESHUTTER_PCM_RAM_ADDR:08x}",
        "rom_off": f"0x{rom_off:06x}",
        "pcm_bytes": pcm_len,
        "duration_ms": round(
            pcm_len / (MN103_ESHUTTER_SAMPLE_RATE * MN103_ESHUTTER_CHANNELS * 2) * 1000.0, 1
        ),
        "sound_ids": [e[0] for e in MN103_ESHUTTER_TABLE_PATCHES],
    }
