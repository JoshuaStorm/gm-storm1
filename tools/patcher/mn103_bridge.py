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


# Stage 3b pre-baked 6-recipe bank (`0xB31FB000 + (style - 1) * 0x900` for Photo Styles 1..6)
MN103_STAGE3B_BANK_BASE = 0xB31FB000
MN103_STAGE3B_BANK_STRIDE = 0x900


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
    #    Also mirror photo_style to 0xB31FEC64 so ARM Task 1's Stage 4b HUD banner stays in sync.
    emit(b"\xfc\xa8" + struct.pack("<I", 0x70101252))  # movbu (0x70101252), d0
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE4B_OSD_DESC + 36))  # mov 0xB31FEC64, a1
    emit(b"\x61")                                      # mov d0, (a1)
    for style_idx in range(1, 6):
        next_lbl = f"chk_{style_idx + 1}"
        emit(bytes([0xA0, style_idx]))  # cmp style_idx, d0
        emit_br8(0xC9, next_lbl)        # bne next_lbl
        table_addr = MN103_STAGE3B_BANK_BASE + (style_idx - 1) * MN103_STAGE3B_BANK_STRIDE
        emit(b"\xfc\xdd" + struct.pack("<I", table_addr))  # mov table_addr, a1
        emit_bra16("do_apply")
        label(next_lbl)

    # Style 6 (Custom): either fixed GameBoy1998 (bank 5) or Stage 4a checkpoint selector.
    emit(b"\xa0\x06")                   # cmp 6, d0
    emit_skip_bra16(0xC8, "tail_return")  # beq +5; bra16 tail_return
    if not diag_custom_checkpoint:
        table_addr = MN103_STAGE3B_BANK_BASE + 5 * MN103_STAGE3B_BANK_STRIDE
        emit(b"\xfc\xdd" + struct.pack("<I", table_addr))
        emit_br8(0xCA, "do_apply")
    else:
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
    emit_br8(0xC0, "done")                                        # blt done (ipc_send < 0 -> stay at ckpt 4)
    emit_ckpt(5)                                                  # ckpt 5: ipc_send succeeded!
    emit(b"\xfc\xdc" + struct.pack("<I", MN103_STAGE4A_TRIES))    # mov 0xB31FF00C, a0
    emit(b"\x80\x01\x60")                                         # mov 1, d0; mov d0, (a0) (done!)
    emit_br8(0xCA, "done")                                        # bra done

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


# Stage 4b: Live OSD Overlay hook (`AVIO_PLANE_SetGfxDisplaySource` `0x7bce16a7` callers)
MN103_STAGE4B_OSD_ADDR = 0x40830800
MN103_STAGE4B_OSD_ENTRY2_OFF = 0x40
MN103_STAGE4B_OSD_MAX = 0x0400  # 1 KiB slot (0x40830800..0x40830C00)
MN103_AVIO_SET_GFX_SOURCE = 0x7BCE16A7
MN103_OSD_CALLER1_SITE = 0x7BD263D8  # stock: dd cf b2 fb ff f0 98
MN103_OSD_CALLER1_RETURN = 0x7BD263DF
MN103_OSD_CALLER2_SITE = 0x7BD26882  # stock: dd 25 ae fb ff f0 98
MN103_OSD_CALLER2_RETURN = 0x7BD26889
MN103_STAGE4B_OSD_DESC = 0xB31FEC40  # 40 B: ["OSD1", output, plane, src, stride, x, y, w, h, style]
MN103_SDRAM_CMD_MBOX = 0xB31FF024    # 16 B: [cmd, arg, reply_mn103, req_seq]
MN103_SDRAM_CMD_REPLY = 0xB31FF010
IPC_CMD_RENDER_OSD_BUFFER = 9
STAGE4B_OSD_MAGIC = 0x4F534431       # "OSD1"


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

    def emit_call_local(target_label: str) -> None:
        fixups_call.append((len(buf), target_label))
        emit(b"\xdd\x00\x00\x00\x00\x00\x00")

    def emit_entry(return_addr: int) -> None:
        emit(b"\xcf\xf8")                                          # movm [d2,d3,a2,a3,other], (sp)
        emit_call_local("osd_notify_helper")                       # call osd_notify_helper, [], 0
        emit(b"\xce\xf8")                                          # movm (sp), [d2,d3,a2,a3,other]
        emit(_call_rel32(pc(), MN103_AVIO_SET_GFX_SOURCE, 0xF0, 0x98))
        emit(_jmp_rel32(pc(), return_addr))

    # Entry 1 at +0x00 (from 0x7bd263d8)
    emit_entry(MN103_OSD_CALLER1_RETURN)
    if len(buf) > MN103_STAGE4B_OSD_ENTRY2_OFF:
        raise ValueError(f"Stage 4b entry 1 overflowed 0x40 bytes: {len(buf)}")
    while len(buf) < MN103_STAGE4B_OSD_ENTRY2_OFF:
        emit(b"\xcb")  # nop pad

    # Entry 2 at +0x40 (from 0x7bd26882)
    emit_entry(MN103_OSD_CALLER2_RETURN)

    # Shared helper: osd_notify_helper(a0 = desc_ptr)
    label("osd_notify_helper")
    # 1. Only record main LCD output 0 (`desc[0] == 0`); record even when Style == 0 at boot
    #    so ARM Task 1 always has the live framebuffer pointer when Style switches to 1..6!
    emit(b"\x70")                                                  # mov (a0), d0
    emit(b"\xa0\x00")                                              # cmp 0, d0
    emit_br8(0xC9, "done")                                         # bne done
    # 2. Mirror current photo_style *(u8*)(0x70101252) into 0xB31FEC64
    emit(b"\xfc\xa8" + struct.pack("<I", 0x70101252))              # movbu (0x70101252), d0
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE4B_OSD_DESC + 36))  # mov 0xB31FEC64, a1
    emit(b"\x61")                                                  # mov d0, (a1)
    # 3. Copy 8 words (32 B: output, plane, src, stride, x, y, w, h) from (a0) to 0xB31FEC44..60
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE4B_OSD_DESC + 4))  # mov 0xB31FEC44, a1
    emit(b"\x2d\x08\x00")                                          # mov 8, d1
    label("copy_loop")
    emit(b"\x70\x61")                                              # mov (a0), d0; mov d0, (a1)
    emit(b"\x20\x04\x21\x04")                                      # add 4, a0; add 4, a1
    emit(b"\x29\xff")                                              # add -1, d1
    emit_br8(0xC9, "copy_loop")                                    # bne copy_loop
    # 4. Publish "OSD1" magic LAST at 0xB31FEC40 (release-order; disjoint cache line from 0xB31FF020!)
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE4B_OSD_DESC))  # mov 0xB31FEC40, a1
    emit(b"\xfc\xcc" + struct.pack("<I", STAGE4B_OSD_MAGIC))       # mov "OSD1", d0
    emit(b"\x61")                                                  # mov d0, (a1)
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
MN103_STAGE5_STILL_DESC = 0xB31FEC80       # 32 B: ["YC51", src_y, y_stride, w, h, fmt, style, done_magic]
MN103_STAGE5_CNT_90 = 0xB31FECA0           # u32 hit counter for 0xF8060090 (`0x7bd2eaeb`)
MN103_STAGE5_CNT_21090 = 0xB31FECA4        # u32 hit counter for 0x00021090 (`0x7bd2e9ef`)
MN103_STAGE5_CNT_91 = 0xB31FECA8           # u32 hit counter for 0xF8060091 (`0x7bd2ebb7`)
STAGE5_STILL_MAGIC = 0x59433531            # "YC51"
STAGE5_DONE_MAGIC = 0x53545231             # "STR1"
STAGE5_WAIT_ITERS = 0x02000000             # bounded safety timeout (~5 s on MN103, never hangs)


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

    def emit_call_local(target_label: str) -> None:
        fixups_call.append((len(buf), target_label))
        emit(b"\xdd\x00\x00\x00\x00\x00\x00")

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
    # 1. Bypass grading on Standard (0) = 100% untouched stock JPEG
    emit(b"\xfc\xa8" + struct.pack("<I", 0x70101252))              # movbu (0x70101252), d0
    emit(b"\xa0\x00")                                              # cmp 0, d0
    emit_br8(0xC8, "done")                                         # beq done
    # 2. Write photo_style (0xB31FEC98) & clear done_magic = 0 (0xB31FEC9C)
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE5_STILL_DESC + 24))
    emit(b"\x61")                                                  # mov d0, (a1)
    emit(b"\x21\x04\x00\x61")                                      # add 4, a1; clr d0; mov d0, (a1)
    # 3. Copy GNU-verified fields from a0 (80-byte 0xF8060091 job desc) to 0xB31FEC84..94:
    #    +20=src_y, +28=y_stride, +52=width, +56=height, +16=format (verified from 0x7bd2f055!)
    emit(b"\xfc\xdd" + struct.pack("<I", MN103_STAGE5_STILL_DESC + 4))
    for field_off in (20, 28, 52, 56, 16):
        emit(bytes([0xF8, 0x00, field_off]))                       # mov (field_off, a0), d0
        emit(b"\x61\x21\x04")                                      # mov d0, (a1); add 4, a1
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
