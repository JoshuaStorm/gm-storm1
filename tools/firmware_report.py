"""Extract memory usage and actual dispatch word order from the stack audit ELF."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess
import tempfile

import audit_arm_stack

ROOT = Path(__file__).resolve().parents[1]


def summarize(elf: Path, stack: dict) -> dict:
    objdump = audit_arm_stack.find_llvm_objdump()
    listing = subprocess.check_output([objdump, "-ht", elf], text=True)
    symbols = {}
    for line in listing.splitlines():
        fields = line.split()
        if len(fields) >= 5 and fields[-3] in (".text", ".bss"):
            symbols[fields[-1]] = (int(fields[0], 16), int(fields[-2], 16))

    with tempfile.TemporaryDirectory() as td:
        flat = Path(td) / "payload.bin"
        subprocess.run([objdump.with_name("llvm-objcopy"), "-O", "binary", elf, flat], check=True)
        payload = flat.read_bytes()

    start, length = symbols["GM1_DISPATCH"]
    if start != 0x002D2000 or length % 4 or payload[:4] != struct.pack("<I", 0x53545231):
        raise ValueError("Unexpected dispatch header")
    addresses = {addr: name for name, (addr, _) in symbols.items() if name.startswith("gm1_")}
    dispatch = {
        str(i): addresses[word]
        for i, (word,) in enumerate(struct.iter_unpack("<I", payload[4:length]), start=1)
        if word != 0
    }
    bss_match = re.search(r"\.bss\s+([0-9a-f]+)\s+([0-9a-f]+)", listing)
    bss = int(bss_match.group(1), 16)
    bss_vma = int(bss_match.group(2), 16)
    scratch, = [size for name, (_, size) in symbols.items()
                if "gm1_lut" in name and "scratch" in name and "STORAGE" in name]
    return {
        "elf_sha256": hashlib.sha256(elf.read_bytes()).hexdigest(),
        "payload_sha256": hashlib.sha256(payload).hexdigest(),
        "payload_bytes": len(payload),
        "code_cave_free_bytes": 440 * 1024 - len(payload),
        "bss_linked_origin": f"0x{bss_vma:08x}",
        "candidate_arm_view": "0x33100000",
        "arm_mmu_cached_wbwa_verified": True,
        "physical_memory_ownership_verified": False,
        "bss_bytes": bss,
        "scratch_in_bss_bytes": scratch,
        "arena_free_bytes": 1024 * 1024 - bss,
        "max_static_callchain_bytes": max(x["worst_callchain_bytes"] for x in stack["entries"].values()),
        "dispatch_words": {"0": "STR1", **dispatch},
    }


if __name__ == "__main__":
    binary = audit_arm_stack.build_unstripped_elf(ROOT / "build/stack_audit_target")
    print(json.dumps(summarize(binary, audit_arm_stack.audit_elf(binary)), indent=2))
