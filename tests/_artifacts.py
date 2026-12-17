"""Detect whether the gitignored, locally-provisioned firmware research artifacts exist.

The hardware-facing suites (``test_patcher``, ``test_bringup``, ``test_symbols`` and the
stock-firmware trampoline E2E tests) exercise the
Panasonic v2 container packager and the Ghidra symbol manifest. Those depend on the private
``vendor/`` research tree, the stock ``firmware/`` image, the decoded component dump and the
compiled ``panasonic-aes5`` tool, none of which are committed. On a fresh checkout (e.g. a CI
runner) they are absent, so those suites must skip with a clear reason instead of erroring on a
missing file. ``tools/ci.sh`` and the GitHub workflow both run the full discovery, so a skipped
suite is visible in the run output rather than silently omitted.
"""
from __future__ import annotations

from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

#: Paths ``tools/patcher/build_fw.py`` and ``tools/bringup/gm1_bringup.py`` read at runtime.
REQUIRED_PATHS = (
    ROOT / "vendor" / "lumix-firmware-research",
    ROOT / "firmware" / "official-gm1-v11" / "GM1__V11.bin",
    ROOT / "build" / "gm1-v11-decoded",
    ROOT / "build" / "gm1_v11_symbols.json",
    ROOT / "build" / "panasonic-aes5",
)

SKIP_REASON = (
    "requires local firmware research artifacts "
    "(vendor/lumix-firmware-research, firmware/official-gm1-v11, "
    "build/panasonic-aes5 and build/gm1_v11_symbols.json)"
)


def firmware_artifacts_available() -> bool:
    """True only when every local-only artifact the hardware suites need is present."""
    return all(path.exists() for path in REQUIRED_PATHS)


def missing_artifacts() -> list[str]:
    """Human-readable list of the required artifacts that are absent (for diagnostics)."""
    return [str(path.relative_to(ROOT)) for path in REQUIRED_PATHS if not path.exists()]