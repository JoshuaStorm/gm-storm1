"""Measure complete shutter paths at two sizes, or directly at 16 MP with --full."""
import argparse
import hashlib
import json
import struct

from frame_matrix import _workflow_profiler
from perf_bench import GM1_STILL_16MP_PIXELS, PAYLOAD_BIN, native_counter

# Slot 0 in STORM1_CFG v2, matching StormConfig::encode. Assert the resulting
# stage mask so an encoding change cannot silently turn a recipe into bypass.
RECIPES = {
    # name: (engine, grain, halation, expected mask)
    "isp": (0, 0, 0, 0),
    "organic": (0, 2, 0, 32),
    "halide": (0, 4, 0, 32),
    "dye": (0, 5, 0, 32),
    "halo": (0, 0, 2, 1),
    "film": (0, 2, 2, 33),
    "lut17": (3, 0, 0, 2),
    "lut33": (1, 0, 0, 4),
    "darkroom": (2, 5, 2, 37),
}


def capture(name, width, height, counter, payload=PAYLOAD_BIN):
    engine, grain, halo, expected = RECIPES[name]
    p, hook, base, _, _, source = _workflow_profiler(
        payload, counter, label=name, studio={}, lab_settings={}, engine=engine,
        width=width, height=height,
        slot_bytes={54: grain, 55: int(bool(grain)), 56: halo, 78: halo},
    )
    p.mu.hook_del(hook)
    entry = struct.unpack_from("<I", p.payload, 33 * 4)[0]
    desc, data = base + 4096, 0x35000000
    p.mu.mem_map(data, (len(source) + 4095) // 4096 * 4096)
    p.mu.mem_write(desc, struct.pack("<5I4sI", data, len(source), width, height, width*2, b"YUYV", 1))
    result = dict(recipe=name, width=width, height=height, stage_mask=expected)
    for state in ("cold", "warm"):
        p.mu.mem_write(data, source)
        rc, count, _ = p.profile_call(entry, desc)
        if rc != expected:
            raise RuntimeError(f"{name} returned {rc:#x}, expected {expected:#x}")
        result[state] = count
        result[state + "_sha256"] = hashlib.sha256(p.mu.mem_read(data, len(source))).hexdigest()
    if (halo or grain) and result["warm_sha256"] == hashlib.sha256(source).hexdigest():
        raise RuntimeError(f"{name} produced an unchanged frame")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--full", action="store_true")
    parser.add_argument("--recipes", nargs="+", choices=list(RECIPES), default=list(RECIPES))
    args = parser.parse_args()
    counter = native_counter()
    print(json.dumps(dict(payload_sha256=hashlib.sha256(PAYLOAD_BIN.read_bytes()).hexdigest())))
    for name in args.recipes:
        a = capture(name, 360, 240, counter)
        b = capture(name, 720, 480, counter)
        slope = (b["warm"] - a["warm"]) / (720*480 - 360*240)
        insns = b["warm"] + slope * (GM1_STILL_16MP_PIXELS - 720*480)
        row = dict(recipe=name, samples=[a,b], warm_ipp=slope, projected_16mp_ms=insns/220000)
        if args.full:
            actual = capture(name, 4592, 3448, counter)
            row["samples"].append(actual)
            row["counted_16mp_insns"] = actual["warm"]
        ms = row.get("counted_16mp_insns", insns) / 220000
        row["processing_budget"] = "Street" if ms < 250 else "Film" if ms < 1000 else "Darkroom"
        print(json.dumps(row), flush=True)


if __name__ == "__main__":
    main()
