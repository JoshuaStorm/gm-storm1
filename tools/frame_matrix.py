"""Matched ARM frame workloads. Cold/warm refer to software state only."""

import argparse
from pathlib import Path
import hashlib
import json
import struct
import zlib
from unicorn import UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3
from perf_bench import ArmProfiler, PAYLOAD_BIN, native_counter

CENTERED = set(
    list(range(10, 30)) + list(range(33, 36)) + [38, 39, 40]
    + list(range(42, 47)) + list(range(50, 74)) + [80, 90, 91, 95, 97]
)
CHOICES = {}
for indices, count in [
    ([0], 5), ([3], 2), ([8], 2), ([9], 7), ([150, 153, 154, 155], 7),
    ([151, 159, 161, 162, 165], 2), ([152], 3), ([158, 163, 164], 1),
    ([160], 5), ([166], 7), ([167, 168, 169], 6), ([100], 4), ([101], 4),
    ([121], 5), ([136, 137, 138], 5), ([124], 3), ([125], 4), ([134], 4),
    ([147], 2), ([149], 3), ([81], 4), ([89], 2),
]:
    for i in indices:
        CHOICES[i] = count


def studio_max(i: int) -> int:
    if i == 157:
        return 7
    return CHOICES.get(i, 16) - 1


def studio_default(i: int) -> int:
    if i in (4, 5, 82, 83) or 174 <= i <= 178:
        return 8
    if i == 84:
        return 5
    if i == 153:
        return 1
    if i in (154, 157):
        return 3
    if i == 155:
        return 4
    return 8 if i in CENTERED else 0


def tools_sector(settings: dict[int, int]) -> bytes:
    buf = bytearray(512)
    buf[:5] = b"STTL\x01"
    for slot in range(5):
        for i in range(180):
            value = studio_default(i)
            if slot == 0 and i in settings:
                value = settings[i]
            value = min(value, studio_max(i), 15)
            code = (value + 8) % 16 if i in CENTERED else value
            byte = 8 + slot * 90 + i // 2
            if i % 2 == 0:
                buf[byte] = (buf[byte] & 0xF0) | code
            else:
                buf[byte] = (buf[byte] & 0x0F) | (code << 4)
    struct.pack_into("<I", buf, 508, zlib.crc32(buf[:508]))
    return bytes(buf)


MODES = {
    "lut17": (3, {}, {}),
    "lut33": (1, {}, {}),
    "vignette": (0, {43: 8}, {}),
    "sensor": (0, {34: 5}, {}),
    "echo": (0, {50: 1, 51: 8}, {}),
    "vhs": (0, {10: 3}, {}),
    "stack": (0, {10: 3, 34: 5, 43: 8, 50: 1, 51: 8}, {}),
    "graduated": (0, {}, {80: 12}),
    "masks": (0, {}, {85: 15, 86: 3, 90: 12}),
    "grain_only": (0, {}, {110: 7}),
    "delay_taps": (0, {}, {136: 1, 137: 2, 138: 3, 121: 2}),
    "reaction": (0, {}, {142: 6, 143: 3}),
    "sort": (0, {}, {139: 8, 140: 2, 141: 3}),
}
SIZES = [(64, 32), (180, 120), (360, 240), (720, 480), (4592, 16)]


def measure(name, size, scene, counter, payload):
    width, height = size
    p = ArmProfiler(payload, native_counter=counter)
    load, save = struct.unpack_from("<2I", p.payload, 84)
    preview = struct.unpack_from("<I", p.payload, 144)[0]
    tools_io = struct.unpack_from("<I", p.payload, 37 * 4)[0]
    desc, buf, sector = 0x34000000, 0x34001000, 0x34000100
    p.mu.mem_map(desc, 0x100000)
    service = desc + 0x80000
    p.mu.mem_write(service, bytes.fromhex("1eff2fe1"))
    files = {}

    def service_hook(uc, address, size, unused):
        write = uc.reg_read(UC_ARM_REG_R0)
        name = bytes(uc.mem_read(uc.reg_read(UC_ARM_REG_R1), 48)).split(b"\0")[0]
        key = ("config" if name.endswith(b"STORM1_CFG.BIN")
               else "tools" if name.endswith(b"STORM1_TOOLS.BIN") else None)
        ptr, length = uc.reg_read(UC_ARM_REG_R2), uc.reg_read(UC_ARM_REG_R3)
        if write:
            files[key] = bytes(uc.mem_read(ptr, length))
            uc.reg_write(UC_ARM_REG_R0, length)
            return
        data = files.get(key, b"")
        uc.mem_write(ptr, data[:length])
        uc.reg_write(UC_ARM_REG_R0, len(data))

    hook = p.mu.hook_add(UC_HOOK_CODE, service_hook, begin=service, end=service)
    if p.profile_call(save, sector, 512)[0] != 512:
        raise RuntimeError("Config save failed")
    cfg = bytearray(p.mu.mem_read(sector, 512))
    cfg[5] = 0
    cfg[52], settings, studio = MODES[name]
    for i, value in settings.items():
        index = 84 + i // 2 if i < 24 else 416 + i // 2 - 12
        cfg[index] |= value << (4 * (i % 2))
    struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]))
    p.mu.mem_write(sector, bytes(cfg))
    if p.profile_call(load, sector, 512)[0] != 0:
        raise RuntimeError("Config load failed")
    files["tools"] = tools_sector(studio)
    if p.profile_call(tools_io, service, 0)[0] != 0:
        raise RuntimeError("Studio load failed")
    count = width * height
    source = (
        bytes([128]) * count * 2
        if scene == "flat"
        else bytes((i * 37 + i // 13) % 256 for i in range(count * 2))
    )
    p.mu.mem_write(
        desc,
        struct.pack("<5I4sI", buf, len(source), width, height, width * 2, b"YUYV", 1),
    )
    row = dict(recipe=name, width=width, height=height, scene=scene)
    for state in ("cold", "warm"):
        p.mu.mem_write(buf, source)
        rc, total, _ = p.profile_call(preview, desc)
        assert rc != 0xffffffff, (name, rc)
        expected_lut = {1: 4, 3: 2}.get(cfg[52])
        if expected_lut:
            assert rc & expected_lut, (name, rc)
        if name in ("graduated", "masks"):
            assert rc & 2048, (name, rc)
        if name in ("grain_only", "delay_taps", "reaction", "sort"):
            assert rc & 4096, (name, rc)
        row[state] = total
        row[state + "_sha256"] = hashlib.sha256(
            p.mu.mem_read(buf, len(source))
        ).hexdigest()
    p.mu.hook_del(hook)
    return row


def _workflow_profiler(payload, counter, *, label, studio, lab_settings, engine, width, height, slot_bytes=None):
    p = ArmProfiler(payload, native_counter=counter)
    load, save = struct.unpack_from("<2I", p.payload, 84)
    tools_io = struct.unpack_from("<I", p.payload, 37 * 4)[0]
    base = 0x34000000
    p.mu.mem_map(base, 0x400000)
    service = base + 0x8000
    p.mu.mem_write(service, bytes.fromhex("1eff2fe1"))
    sector = base + 0x100
    files = {}

    def service_hook(uc, address, size, unused):
        name = bytes(uc.mem_read(uc.reg_read(UC_ARM_REG_R1), 48)).split(b"\0")[0]
        key = ("config" if name.endswith(b"STORM1_CFG.BIN")
               else "tools" if name.endswith(b"STORM1_TOOLS.BIN") else None)
        ptr, length = uc.reg_read(UC_ARM_REG_R2), uc.reg_read(UC_ARM_REG_R3)
        if uc.reg_read(UC_ARM_REG_R0):
            if key:
                files[key] = bytes(uc.mem_read(ptr, length))
                uc.reg_write(UC_ARM_REG_R0, length)
            else:
                uc.reg_write(UC_ARM_REG_R0, 0)
            return
        content = files.get(key, b"")
        uc.mem_write(ptr, content[:length])
        uc.reg_write(UC_ARM_REG_R0, len(content))

    hook = p.mu.hook_add(UC_HOOK_CODE, service_hook, begin=service, end=service)
    if p.profile_call(save, sector, 512)[0] != 512:
        raise RuntimeError("Config save failed")
    cfg = bytearray(p.mu.mem_read(sector, 512))
    cfg[5] = 0
    cfg[52] = engine
    for offset, value in (slot_bytes or {}).items():
        cfg[offset] = value
    for i, value in lab_settings.items():
        index = 84 + i // 2 if i < 24 else 416 + i // 2 - 12
        cfg[index] |= value << (4 * (i % 2))
    struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]))
    p.mu.mem_write(sector, bytes(cfg))
    if p.profile_call(load, sector, 512)[0] != 0:
        raise RuntimeError("Config load failed")
    files["tools"] = tools_sector(studio)
    if p.profile_call(tools_io, service, 0)[0] != 0:
        raise RuntimeError("Studio load failed")
    count = width * height
    source = bytes((i * 37 + i // 13) % 256 for i in range(count * 2))
    return p, hook, base, service, sector, source


def measure_workflows(payload, counter):
    rows = []
    osd_bytes = 720 * 480 * 4
    yuyv = int.from_bytes(b"YUYV", "little")
    from unicorn import UC_HOOK_CODE as _hook_code  # noqa: F401
    # Scope overlays use gm1_live_frame (word 31) on a 64x32 source.
    for mode, name in [(1, "scope_false_color"), (2, "scope_zones"),
                       (3, "scope_waveform"), (4, "scope_parade")]:
        width, height = 64, 32
        p, hook, base, _, _, source = _workflow_profiler(
            payload, counter, label=name, studio={0: mode}, lab_settings={}, engine=0,
            width=width, height=height,
        )
        live = struct.unpack_from("<I", p.payload, 31 * 4)[0]
        desc, data, overlay = base + 0x1000, base + 0x10000, base + 0x100000
        p.mu.mem_write(data, source)
        p.mu.mem_write(desc, struct.pack(
            "<18I", data, len(source), width, height, width * 2, yuyv, 1,
            overlay, osd_bytes, 250, 800, 0, 80, 120, 0, 0xFFFFFFFF, 0, 0,
        ))
        row = dict(recipe=name, width=width, height=height, scene="detail")
        for state in ("cold", "warm"):
            rc, total, _ = p.profile_call(live, desc)
            assert rc not in (0xFFFFFFFE, 0xFFFFFFFF), (name, rc)
            row[state] = total
            row[state + "_sha256"] = hashlib.sha256(p.mu.mem_read(overlay, osd_bytes)).hexdigest()
        rows.append(row)
        p.mu.hook_del(hook)

    # Bracket rendering uses gm1_bracket (word 39) with three profiles configured.
    width, height = 360, 240
    p, hook, base, _, _, source = _workflow_profiler(
        payload, counter, label="bracket", studio={152: 2}, lab_settings={}, engine=0,
        width=width, height=height,
    )
    bracket = struct.unpack_from("<I", p.payload, 39 * 4)[0]
    src_desc, dst_desc = base + 0x1000, base + 0x1100
    src, dst = base + 0x10000, base + 0x40000
    p.mu.mem_write(src, source)
    p.mu.mem_write(src_desc, struct.pack("<7I", src, len(source), width, height, width * 2, yuyv, 1))
    p.mu.mem_write(dst_desc, struct.pack("<7I", dst, len(source), width, height, width * 2, yuyv, 1))
    row = dict(recipe="bracket", width=width, height=height, scene="detail")
    for state in ("cold", "warm"):
        rc, total, _ = p.profile_call(bracket, src_desc, dst_desc, 1)
        assert rc == len(source), (rc, len(source))
        row[state] = total
        row[state + "_sha256"] = hashlib.sha256(p.mu.mem_read(dst, len(source))).hexdigest()
    rows.append(row)
    p.mu.hook_del(hook)

    # Full shutter capture uses gm1_capture_frame (word 33) with the mixed Lab stack.
    p, hook, base, _, _, source = _workflow_profiler(
        payload, counter, label="shutter", studio={},
        lab_settings={10: 3, 34: 5, 43: 8, 50: 1, 51: 8}, engine=0,
        width=width, height=height,
    )
    capture = struct.unpack_from("<I", p.payload, 33 * 4)[0]
    desc, data = base + 0x1000, base + 0x10000
    p.mu.mem_write(desc, struct.pack("<7I", data, len(source), width, height, width * 2, yuyv, 1))
    row = dict(recipe="shutter", width=width, height=height, scene="detail")
    for state in ("cold", "warm"):
        p.mu.mem_write(data, source)
        rc, total, _ = p.profile_call(capture, desc)
        assert rc not in (0xFFFFFFFE, 0xFFFFFFFF, 0xFFFFFFFC), (rc,)
        row[state] = total
        row[state + "_sha256"] = hashlib.sha256(p.mu.mem_read(data, len(source))).hexdigest()
    rows.append(row)
    p.mu.hook_del(hook)
    return rows


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--full", action="store_true")
    ap.add_argument("--workflows", action="store_true",
                    help="Also measure live scopes, brackets and shutter capture separately")
    ap.add_argument("--recipes", nargs="+", choices=list(MODES), default=None)
    ap.add_argument("--payload", type=Path, default=PAYLOAD_BIN)
    args = ap.parse_args()
    payload = args.payload
    counter = native_counter()
    print(
        json.dumps(
            dict(payload_sha256=hashlib.sha256(payload.read_bytes()).hexdigest())
        )
    )
    recipes = args.recipes if args.recipes is not None else ([] if args.workflows else list(MODES))
    if args.workflows:
        for row in measure_workflows(payload, counter):
            print(json.dumps(row), flush=True)
    for mode in recipes:
        for scene in ["flat", "detail"] if args.full else ["detail"]:
            small, large, *rest = SIZES
            a = measure(mode, small, scene, counter, payload)
            b = measure(mode, large, scene, counter, payload)
            slope = (b["warm"] - a["warm"]) / (
                large[0] * large[1] - small[0] * small[1]
            )
            print(
                json.dumps(
                    dict(
                        a,
                        incremental_ipp=slope,
                        intercept=a["warm"] - small[0] * small[1] * slope,
                    )
                ),
                flush=True,
            )
            print(json.dumps(b), flush=True)
            if args.full:
                for size in rest:
                    print(json.dumps(measure(mode, size, scene, counter, payload)), flush=True)


if __name__ == "__main__":
    main()
