"""Source identities and Linux proof receipt validation for the no_std workspace."""
from __future__ import annotations

from collections import Counter
from hashlib import sha256
import json
import re
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
CRATES = ("gm1-hal", "gm1-lut", "gm1-ui-core", "gm1-ui-theme", "gm1-firmware")
RECEIPTS = {"glitch_v1": "glitch", "lut_v1": "v1", "ptr_v2": "v2", "ui_v1": "ui"}


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def requests():
    paths = sorted((ROOT / "formal/anneal").glob("*/request.json"))
    if {p.parent.name for p in paths} != set(RECEIPTS):
        raise ValueError("Every Anneal request needs a receipt job")
    for path in paths:
        req = json.loads(path.read_text())
        comp = req["compilation"]
        source = (path.parent / comp["source_root"] / comp["crate_root"]).resolve()
        yield path, req, source


def validate_receipt(path, req, receipt):
    pins = json.loads((ROOT / "formal/anneal/requests.json").read_text())[path.parent.name]
    if pins != {"request_file": digest(path), "normalized_request": receipt["request_sha256"]}:
        raise ValueError(f"{path}: request identity changed")
    comp = req["compilation"]
    scope = dict(req["scope"], roots=sorted(req["scope"]["roots"]))
    sources = {name: digest(path.parent / comp["source_root"] / name)
               for name in comp["source_files"]}
    proof = {(item["module"], item["role"]): digest(path.parent / item["path"])
             for item in req["proof"]["sources"]}
    audit = receipt["audit"]
    actual = {(s["module"], s["role"]): s["sourceSha256"] for s in audit["sources"]}
    if (receipt["schema_version"] != 3 or receipt["status"] != "selected_unit_verified"
            or receipt["taint_reasons"] or audit["sorryDeclarations"] or not audit["kernelsPassed"]
            or receipt["scope"] != scope
            or sorted(s["path"] for s in receipt["selected"]) != scope["roots"]
            or any(receipt["configuration"][k] != comp[k] for k in ("crate_root", "crate_name"))
            or sources != {s["relative_path"]: s["sha256"] for s in receipt["sources"]}
            or any(actual.get(key) != h for key, h in proof.items())):
        raise ValueError(f"{path}: stale or mismatched verification evidence")


def verify_receipts(folder):
    evidence = {}
    for path, req, _ in requests():
        name = path.parent.name
        receipt = folder / f"anneal_receipt_{RECEIPTS[name]}.json"
        subprocess.run(["cargo", "anneal", "inspect", str(receipt), "--quiet",
                        "--require-untainted", "--unknown-fields", "deny",
                        "--allow-anneal-unstable", "capture_alpha,mir_ast,mir_semantics"],
                       check=True, stdout=subprocess.DEVNULL)
        data = json.loads(receipt.read_text())
        validate_receipt(path, req, data)
        evidence[name] = {"receipt": digest(receipt), "request_file": digest(path),
                          "normalized_request": data["request_sha256"], "sources": data["sources"],
                          "selected": data["selected"]}
    return evidence


def inventory():
    files = [str(p.relative_to(ROOT)) for crate in CRATES
             for p in sorted((ROOT / "crates" / crate / "src").rglob("*.rs"))]
    out = subprocess.check_output(["cargo", "run", "--locked", "--quiet", "-p",
                                   "gm1-source-inventory", "--", *files], cwd=ROOT, text=True)
    return {row["file"]: row["records"] for row in map(json.loads, out.splitlines())}


def assembly(files):
    ordinal = Counter()
    for path, records in files.items():
        for row in records:
            if row["kind"] != "asm":
                continue
            owner = f"{path}::{row['name']}"
            ordinal[owner] += 1
            yield f"{owner}#{ordinal[owner]}", dict(row, file=path,
                    digest=sha256(row["tokens"].encode()).hexdigest())


def lean_declarations():
    formal = ROOT / "formal"
    imports = (formal / "Gm1Formal.lean").read_text().splitlines()
    for file in sorted((formal / "Gm1Formal").glob("*.lean")):
        module = f"Gm1Formal.{file.stem}"
        if f"import {module}" not in imports:
            raise ValueError(f"{module} missing from Lean build")
        for name in re.findall(r"^theorem\s+([A-Za-z0-9_']+)", file.read_text(), re.M):
            yield {"file":file.name, "theorem":f"{module}.{name}", "sha256":digest(file)}


def check_lean(lake):
    names = [d["theorem"] for d in lean_declarations()]
    script = "import Gm1Formal\n" + "".join(f"#print axioms {n}\n" for n in names)
    result = subprocess.run([lake,"env","lean","--stdin"], input=script, text=True,
                            cwd=ROOT / "formal", stdout=subprocess.PIPE, check=True)
    # bv_decide uses a native LRAT checker in this toolchain. Admit only
    # generated axioms of known declarations, including private helper lemmas.
    native = set(names)
    for src in (ROOT / "formal/Gm1Formal").glob("*.lean"):
        for helper in re.findall(r"^private theorem (\w+)", src.read_text(), re.M):
            native.add(f"Gm1Formal.{src.stem}.{helper}")
    for name in names:
        verdict = re.search(rf"'{re.escape(name)}' (?:does not depend on any axioms|depends on axioms: \[([^\]]*)\])", result.stdout, re.S)
        if not verdict:
            raise ValueError(f"Missing Lean declaration {name}")
        for dep in re.split(r",\s*", (verdict.group(1) or "").strip()):
            if dep in {"", "propext", "Classical.choice", "Quot.sound"}:
                continue
            origin = re.fullmatch(r"(.+)\._native\.bv_decide\.ax_\d+_\d+✝?", dep)
            if not origin or origin.group(1) not in native:
                raise ValueError(f"{name}: unexpected axiom {dep}")
    print(f"Checked {len(names)} Lean declarations and their axiom dependencies")


if __name__ == "__main__":
    if sys.argv[1] == "--lean":
        check_lean(sys.argv[2])
        sys.exit(0)
    print(json.dumps(verify_receipts(Path(sys.argv[1])), indent=2))
