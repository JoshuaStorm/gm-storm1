"""Compare complete matched frame matrices, including output hashes."""
import argparse
import json
from pathlib import Path


def read(path):
    with path.open() as stream:
        header = json.loads(next(stream))
        print(path, header["payload_sha256"])
        frames = {}
        for line in stream:
            row = json.loads(line)
            key = tuple(row[k] for k in ("recipe", "scene", "width", "height"))
            if key in frames:
                raise ValueError(f"duplicate workload {key}")
            frames[key] = row
        return frames


def compare(before, after):
    left, right = read(before), read(after)
    if not left or left.keys() != right.keys():
        raise ValueError(f"unmatched workloads {left.keys() ^ right.keys()}")
    for key, old in left.items():
        new = right[key]
        for state in ("cold", "warm"):
            if old[state + "_sha256"] != new[state + "_sha256"]:
                raise ValueError(f"image mismatch {key} {state}")
        if "incremental_ipp" in old:
            print(*key[:2], *(round(r["incremental_ipp"], 2) for r in (old, new)))
    print(f"{2 * len(left)} matching frame hashes")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    args = parser.parse_args()
    compare(args.before, args.after)
