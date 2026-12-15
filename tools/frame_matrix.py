"""Matched ARM frame workloads. Cold/warm refer to software state only."""

import argparse
from pathlib import Path
import hashlib
import json
import struct
import zlib
from perf_bench import ArmProfiler, PAYLOAD_BIN, native_counter

MODES = {
    "lut17": (3, {}),
    "lut33": (1, {}),
    "vignette": (0, {43: 8}),
    "sensor": (0, {34: 5}),
    "echo": (0, {50: 1, 51: 8}),
    "vhs": (0, {10: 3}),
    "stack": (0, {10: 3, 34: 5, 43: 8, 50: 1, 51: 8}),
}
SIZES = [(64, 32), (180, 120), (360, 240), (720, 480), (4592, 16)]


def measure(name, size, scene, counter, payload):
    width, height = size
    p = ArmProfiler(payload, native_counter=counter)
    load, save = struct.unpack_from("<2I", p.payload, 84)
    preview = struct.unpack_from("<I", p.payload, 144)[0]
    desc, buf, sector = 0x34000000, 0x34001000, 0x34000100
    p.mu.mem_map(desc, 0x100000)
    if p.profile_call(save, sector, 512)[0] != 512:
        raise RuntimeError("Config save failed")
    cfg = bytearray(p.mu.mem_read(sector, 512))
    cfg[5] = 0
    cfg[52], settings = MODES[name]
    for i, value in settings.items():
        index = 84 + i // 2 if i < 24 else 416 + i // 2 - 12
        cfg[index] |= value << (4 * (i % 2))
    struct.pack_into("<I", cfg, 508, zlib.crc32(cfg[:508]))
    p.mu.mem_write(sector, bytes(cfg))
    if p.profile_call(load, sector, 512)[0] != 0:
        raise RuntimeError("Config load failed")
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
        assert rc == {1: 4, 3: 2, 0: 512}[cfg[52]], (name, rc)
        row[state] = total
        row[state + "_sha256"] = hashlib.sha256(
            p.mu.mem_read(buf, len(source))
        ).hexdigest()
    return row


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--full", action="store_true")
    ap.add_argument("--recipes", nargs="+", choices=list(MODES), default=list(MODES))
    ap.add_argument("--payload", type=Path, default=PAYLOAD_BIN)
    args = ap.parse_args()
    payload = args.payload
    counter = native_counter()
    print(
        json.dumps(
            dict(payload_sha256=hashlib.sha256(payload.read_bytes()).hexdigest())
        )
    )
    for mode in args.recipes:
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
