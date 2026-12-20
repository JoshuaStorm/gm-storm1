"""Local-only geometric and tone-order checks for DhaliwalX Gold 200 v1.0."""

import hashlib
import json
from pathlib import Path
from zipfile import ZipFile

import cv2
import numpy as np
import rawpy
from scipy.stats import spearmanr

from film_lab import render

ARCHIVE = Path("build/gold200.zip")
SHA256 = "07b2ab7e81cb2e4397cde501cff4ec18652a67210829a24fa149d40e5b773684"
ROOT = Path("build/gold200-dataset-2026-10-14")
SIZE = (1400, 960)


def verify():
    digest = hashlib.sha256()
    with ARCHIVE.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            digest.update(chunk)
    if digest.hexdigest() != SHA256:
        raise ValueError("Expected the Gold 200 v1.0 archive")
    with ZipFile(ARCHIVE) as archive:
        archive.extractall("build")


def plane(folder, led):
    path, = folder.glob(f"*-{led}-*.ARW")
    with rawpy.imread(str(path)) as raw:
        if raw.raw_pattern.tolist() != [[0, 1], [3, 2]]:
            raise ValueError("Unexpected CFA")
        positions = {"red": [0], "green": [1, 3], "blue": [2]}
        samples = []
        for index in positions[led]:
            y, x = np.argwhere(raw.raw_pattern == index)[0]
            pixels = raw.raw_image_visible[y::2, x::2].astype("float32")
            samples.append(pixels - raw.black_level_per_channel[index])
        return cv2.resize(np.mean(samples, axis=0), SIZE, interpolation=cv2.INTER_AREA)


def density(frame, led, flat):
    data = plane(ROOT / "film-scans" / f"frame{frame}", led)
    normalized = data / np.maximum(flat, 1)
    # Unexposed border strips, away from perforations and image content.
    border = np.hstack([normalized[80:840, 6:20], normalized[80:840, 1356:1368]])
    ratio = normalized / np.median(border)
    return -np.log10(np.maximum(ratio, 1e-5))[:, ::-1].copy()


def align(scan, rgb):
    sift = cv2.SIFT_create()
    gray = cv2.cvtColor(rgb, cv2.COLOR_RGB2GRAY)
    contrast = cv2.createCLAHE(clipLimit=2)
    a, src = sift.detectAndCompute(contrast.apply(gray), None)
    b, dst = sift.detectAndCompute(contrast.apply(scan), None)
    if src is None or dst is None or len(dst) < 2:
        return None, {"matches": 0}
    pairs = cv2.BFMatcher().knnMatch(src, dst, k=2)
    good = [m for m, n in pairs if m.distance < 0.78 * n.distance]
    if len(good) < 12:
        return None, {"matches": len(good)}
    x = np.float32([a[m.queryIdx].pt for m in good])
    y = np.float32([b[m.trainIdx].pt for m in good])
    matrix, mask = cv2.findHomography(x, y, cv2.RANSAC, 3)
    if matrix is None:
        return None, {"matches": len(good)}
    count = int(mask.sum())
    area = cv2.contourArea(cv2.convexHull(y[mask.ravel() == 1])) / scan.size
    stats = dict(matches=len(good), inliers=count, coverage=round(area, 4))
    if count < 12 or area < 0.05:
        return None, stats
    region = np.zeros_like(scan)
    cv2.fillConvexPoly(region, cv2.convexHull(y[mask.ravel() == 1]).astype("int32"), 1)
    return (matrix, region), stats


def evaluate(frame, flats):
    path, = (ROOT / "digital").glob(f"frame{frame}-*.ARW")
    with rawpy.imread(str(path)) as raw:
        image = raw.postprocess(user_flip=0, half_size=True, use_camera_wb=True,
                                no_auto_bright=True, gamma=(2.4, 12.92))
    rgb = cv2.resize(image, SIZE, interpolation=cv2.INTER_AREA)
    densities = np.stack([density(frame, led, flat) for led, flat in flats.items()], axis=2)
    green = densities[:, :, 1]
    low, high = np.percentile(green[60:830, 100:1320], [1, 99])
    if high <= low:
        raise ValueError("No scan contrast")
    scan = np.clip((green - low) * 255 / (high - low), 0, 255).astype("u1")
    fit, stats = align(scan, rgb)
    if fit is None:
        return stats
    matrix, region = fit
    stats["homography"] = matrix.tolist()
    # Evaluate only low-gradient patches surrounding matched scene content.
    def warp(array):
        return cv2.warpPerspective(array, matrix, SIZE)

    valid = warp(np.all((rgb > 2) & (rgb < 253), axis=2).astype("u1")) > 0
    valid &= (scan > 0) & (scan < 255)
    interior = np.zeros_like(valid)
    interior[60:830, 100:1320] = True
    valid &= interior & (region > 0)
    for gray in (scan, warp(cv2.cvtColor(rgb, cv2.COLOR_RGB2GRAY))):
        kernel = np.ones((7, 7), "u1")
        valid &= cv2.dilate(gray, kernel) - cv2.erode(gray, kernel) < 24
    stats["retained"] = int(valid.sum())
    if valid.sum() < 1000:
        return stats
    for key, lut in (("current", "gold"), ("bake", "build/gold.rgb16")):
        output = warp(render(rgb, "color", lut, "a"))
        stats[key] = [round(float(spearmanr(density_channel[valid], channel[valid]).statistic), 4)
                      for density_channel, channel in zip(np.moveaxis(densities, 2, 0),
                                                         np.moveaxis(output, 2, 0))]
    return stats


if __name__ == "__main__":
    cv2.setNumThreads(1)
    cv2.setRNGSeed(42)
    cube = Path("build/gold.rgb16")
    if hashlib.sha256(cube.read_bytes()).hexdigest() != (
        "8adcc21b4d96ce6111ee4e358cd5329d947d0722ddb32f71e00f0af1d2d0367d"
    ):
        raise ValueError("Expected the December 19 Gold 200 cube")
    verify()
    flats = {led: cv2.GaussianBlur(plane(ROOT / "clear-base", led), (0, 0), 8)
             for led in ("red", "green", "blue")}
    results = {n: evaluate(n, flats) for n in (13, 17, 18)}
    print(json.dumps(results, indent=2))
