"""Private inputs for local integration runs. Public CI runs portable fixtures."""
from __future__ import annotations

from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

#: Paths ``tools/patcher/build_fw.py`` and ``tools/bringup/gm1_bringup.py`` read at runtime.
REQUIRED_PATHS = (
    ROOT / "vendor/lumix-firmware-research/tools/lumix_lut_components.py",
    ROOT / "vendor/lumix-firmware-research/recipes/gm1-v11-luts.json",
    ROOT / "firmware" / "official-gm1-v11" / "GM1__V11.bin",
    *(ROOT / "build/gm1-v11-decoded" / f"{name}.decoded.bin"
      for name in ("00_program", "01_guires", "02_program2", "03_armcode")),
    ROOT / "build" / "gm1_v11_symbols.json",
    ROOT / "build" / "panasonic-aes5",
)


def missing_artifacts() -> list[str]:
    return [str(path.relative_to(ROOT)) for path in REQUIRED_PATHS if not path.is_file()]


def firmware_artifacts_available() -> bool:
    return not missing_artifacts()


SKIP_REASON = "missing local inputs " + ", ".join(missing_artifacts())

if __name__ == "__main__":
    missing = missing_artifacts()
    probe = Path("vendor/lumix-firmware-research/tools/run_gm1_usb_probe.sh")
    if not (ROOT / probe).is_file():
        missing.append(str(probe))
    if missing:
        raise SystemExit("Local qualification requires " + ", ".join(missing))
