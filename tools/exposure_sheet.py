"""Summarize PhotoVision exposure guide JPEGs locally, without extracting portraits."""

import argparse
import hashlib
from io import BytesIO
from pathlib import Path
from statistics import median

from PIL import Image


def summarize(image, boxes):
    """Return display luma p05, median and p95, in eight-bit JPEG codes."""
    gray = image.convert("L")
    for ev, (x, y, w, h) in boxes:
        if min(x, y) < 0 or min(w, h) <= 0 or x + w > gray.width or y + h > gray.height:
            raise ValueError("Crop outside guide")
        pixels = sorted(gray.crop((x, y, x + w, y + h)).getdata())
        yield ev, pixels[len(pixels) // 20], median(pixels), pixels[len(pixels) * 19 // 20]


def portra():
    # Center crops of the positive thumbnails in the 2560 × 648 guide.
    return [(9 - i, (62 + i * 177, 352, 120, 170)) for i in range(14)]


def trix():
    # The Tri-X guide starts one stop later and has wider thumbnails.
    return [(8 - i, (78 + 189 * i, 382, 126, 175)) for i in range(13)]


GUIDES = {
    "trix": ("bd7de128a4d8bff85dadf2060735b75d5329a3b04f550bd0d81b31e3ae8928a0", trix),
    "portra": ("93a356bf939225d07f09cd471f9d7cf19df34f47d2ec1237ffbd7ab4c6de97e5", portra),
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("guide", choices=GUIDES)
    parser.add_argument("file", type=Path)
    args = parser.parse_args()
    expected, boxes = GUIDES[args.guide]
    data = args.file.read_bytes()
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError("Unknown exposure guide revision. Review crop coordinates.")
    with Image.open(BytesIO(data)) as image:
        print("EV,p05,median,p95,span")
        for ev, lo, mid, hi in summarize(image, boxes()):
            print(f"{ev:+d},{lo},{mid},{hi},{hi-lo}")


if __name__ == "__main__":
    main()
