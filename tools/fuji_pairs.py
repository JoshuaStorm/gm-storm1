"""Compare FUJISTYLE same-capture conversions as display images, locally."""

import hashlib
from io import BytesIO
from pathlib import Path

import numpy as np
from PIL import Image
from scipy.fft import irfft2, rfft2

from skimage.color import deltaE_ciede2000, xyz2lab

from film_lab import render

DIGESTS = {
    "provia": "7bc1d7ea306d02431f5a8d9b3949fce20a0566d717d24c1243784bd9cf1225ef",
    "classic-chrome": "0e108288d3446de4bf6d91ce81512a233803e2d21bb76dc1e6cbf4e6018704b0",
    "velvia": "382b241ce7253cdae175bac7d333b05312c5c9ea2fd2bd50d48ddb888102e1e1",
}


def load(name):
    data = Path(f"build/{name}.webp").read_bytes()
    if hashlib.sha256(data).hexdigest() != DIGESTS[name]:
        raise ValueError(f"Check {name} source revision")
    with Image.open(BytesIO(data)) as image:
        if image.mode != "RGB" or image.size != (1600, 1067):
            raise ValueError(f"Unexpected {name} format")
        return np.asarray(image)


def check_alignment(a, b):
    # Cross-power phase on green. Reject a peak outside zero integer shift.
    power = rfft2(a[..., 1]) * rfft2(b[..., 1]).conj()
    correlation = irfft2(power / np.maximum(np.abs(power), 1e-10), s=a.shape[:2])
    if correlation.argmax() != 0:
        raise ValueError("Nonzero displacement")


def blocks(rgb):
    return rgb[:1064].reshape(133, 8, 200, 8, 3)


def lab(rgb, keep):
    means = blocks(rgb).mean(axis=(1, 3))[keep] / 255
    # Explicit sRGB to XYZ, avoiding platform BLAS variance on tall RGB matrices.
    linear = np.where(means <= 0.04045, means / 12.92, ((means + 0.055) / 1.055) ** 2.4)
    matrix = [[0.412453, 0.357580, 0.180423],
              [0.212671, 0.715160, 0.072169],
              [0.019334, 0.119193, 0.950227]]
    return xyz2lab(np.einsum("ij,kj->ik", linear, matrix))


def report(name, source, target):
    diff = deltaE_ciede2000(source, target)
    luma = target[:, 0] - source[:, 0]
    chroma = np.hypot(target[:, 1], target[:, 2]) - np.hypot(source[:, 1], source[:, 2])
    values = [diff.mean(), np.median(diff), np.percentile(diff, 95), luma.mean(), chroma.mean()]
    print(name, *(round(float(v), 3) for v in values))


if __name__ == "__main__":
    provia, chrome, velvia = [load(name) for name in ("provia", "classic-chrome", "velvia")]
    check_alignment(provia, chrome)
    check_alignment(provia, velvia)
    keep = np.ones((133, 200), bool)
    for frame in (provia, chrome, velvia):
        pixels = blocks(frame)
        keep &= ((pixels > 0) & (pixels < 255)).all(axis=(1, 3, 4))
    if not keep.any():
        raise ValueError("All blocks clipped")
    print("Kept", keep.sum(), "of", keep.size, "blocks")
    base, cc, vivid = [lab(frame, keep) for frame in (provia, chrome, velvia)]
    full, isp = [lab(render(provia, "color", "classic-chrome", mode), keep)
                 for mode in ("full", "a")]
    print("source-to-target mean median p95 mean_dL mean_dC")
    report("Provia-to-Chrome", base, cc)
    report("Provia-to-Velvia", base, vivid)
    report("full-to-Chrome", full, cc)
    report("ISP-to-Chrome", isp, cc)
    report("ISP-to-full", isp, full)
