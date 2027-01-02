"""Unit tests for the standalone Service-USB snapshot decoder/diff tool."""
from __future__ import annotations

import json
import struct
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class TestCaptureHwSnapshot(unittest.TestCase):
    def test_capture_hw_snapshot_decoders_and_diff(self) -> None:
        """Unit-tests `tools/cosim/capture_hw_snapshot.py` decoders & word diff on synthetic fixtures."""
        sys.path.insert(0, str(ROOT / "tools" / "cosim"))
        import capture_hw_snapshot as chs  # type: ignore

        mbox = bytearray(0x500)
        struct.pack_into("<II", mbox, 0x040, 0x4F534431, 0)
        struct.pack_into("<I", mbox, 0x0C0, 2)
        struct.pack_into("<8I", mbox, 0x100, 0, 0x93800000, 1472, 1440, 1080, 1, 1, 0x53545231)
        struct.pack_into("<2I", mbox, 0x400, 0, 0x53545231)
        dec = chs.decode_storm1_mbox(bytes(mbox))
        self.assertEqual(dec["still_desc_0xB31FED00"]["src_y"], "0x93800000")
        self.assertEqual(dec["still_desc_0xB31FED00"]["done_magic"], "0x53545231")

        mp = bytearray(0x400)
        struct.pack_into("<H", mp, 0, 0x0100)
        struct.pack_into("<H", mp, 28 * 2, 0x0012)
        struct.pack_into("<H", mp, 0x200, 7)
        dec_mp = chs.decode_memprot_table(bytes(mp))
        self.assertEqual(dec_mp["bank_sel_0x200"], 7)
        self.assertEqual(dec_mp["locked_pages_bit8"], [0])

        with tempfile.TemporaryDirectory(prefix="gm1-snap-test-") as td:
            da, db = Path(td) / "a", Path(td) / "b"
            da.mkdir()
            db.mkdir()
            manifest = {"regions": [{"name": "mmio_avio_9c016c00", "addr": "0x9c016c00", "ok": True}]}
            (da / "manifest.json").write_text(json.dumps(manifest))
            (db / "manifest.json").write_text(json.dumps(manifest))
            ba, bb = bytearray(0x400), bytearray(0x400)
            struct.pack_into("<I", ba, 0x2AC, 0x23930000)
            struct.pack_into("<I", bb, 0x2AC, 0x03930000)
            (da / "mmio_avio_9c016c00.bin").write_bytes(ba)
            (db / "mmio_avio_9c016c00.bin").write_bytes(bb)
            diffs = chs.diff_snapshots(da, db)
            self.assertEqual(diffs["mmio_avio_9c016c00"][0]["addr"], "0x9c016eac")
            self.assertEqual(diffs["mmio_avio_9c016c00"][0]["before"], "0x23930000")
            self.assertEqual(diffs["mmio_avio_9c016c00"][0]["after"], "0x03930000")


if __name__ == "__main__":
    unittest.main()
