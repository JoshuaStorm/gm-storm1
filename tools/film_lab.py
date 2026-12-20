"""Offline December 19 experiments. Run from the repo root per notes/20261219.md."""

import hashlib
import json
import os
import subprocess
import sys
from pathlib import Path

import numpy as np
import tifffile
from PIL import Image
from scipy.ndimage import gaussian_filter
from skimage.color import deltaE_ciede2000
from skimage.color import rgb2lab as sk_lab

OUT = Path("build/20261219")
SPEC = Path("build/spectral")
REV = "9dd59b0380194b93686aaa230a8bb9680aa270a4"
PARAMS = {
    "camera": {"auto_exposure": False, "exposure_compensation_ev": 0},
    "scanner": {"unsharp_mask": [0, 0]},
    "film_render": {
        "grain": {"active": False},
        "halation": {"active": False},
        "glare": {"active": False},
        "dir_couplers": {
            "active": True,
            "diffusion_size_um": 0,
            "diffusion_tail_um": 0,
            "diffusion_tail_weight": 0,
        },
    },
    "print_render": {"glare": {"active": False}},
    "io": {
        "input_color_space": "sRGB",
        "input_cctf_decoding": False,
        "output_color_space": "sRGB",
        "output_cctf_encoding": True,
    },
}
CHART = np.array(
    [
        [115, 82, 68],
        [194, 150, 130],
        [98, 122, 157],
        [87, 108, 67],
        [133, 128, 177],
        [103, 189, 170],
        [214, 126, 44],
        [80, 91, 166],
        [193, 90, 99],
        [94, 60, 108],
        [157, 188, 64],
        [224, 163, 46],
        [56, 61, 150],
        [70, 148, 73],
        [175, 54, 60],
        [231, 199, 31],
        [187, 86, 149],
        [8, 133, 161],
        [243, 243, 242],
        [200, 200, 200],
        [160, 160, 160],
        [122, 122, 121],
        [85, 85, 85],
        [52, 52, 52],
    ],
    dtype="u1",
).reshape(4, 6, 3)
RAMP = np.repeat(np.arange(256, dtype="u1")[None, :, None], 3, axis=2)


def save(name, data):
    Image.fromarray(np.clip(np.rint(data), 0, 255).astype("u1")).save(
        OUT / f"{name}.png"
    )


def render(rgb, *args):
    h, w, _ = rgb.shape
    cmd = ["target/release/examples/film_lab", str(w), str(h), *args]
    return np.frombuffer(
        subprocess.check_output(cmd, input=rgb.tobytes()), "u1"
    ).reshape(rgb.shape)


def spectral(stock, name, rgb):
    src = OUT / f"{name}.tif"
    dest = OUT / f"{stock}-{name}-ref.tif"
    if rgb.dtype == np.uint8:
        # The pinned CLI decodes PNG to linear sRGB, but treats TIFF as linear.
        src = src.with_suffix(".png")
        save(name, rgb)
    else:
        v = rgb.astype(float) / 65535
        linear = np.where(v <= 0.04045, v / 12.92, ((v + 0.055) / 1.055) ** 2.4)
        tifffile.imwrite(
            src, linear.astype("float32"), photometric="rgb", metadata=None
        )
    cmd = [
        SPEC / "target/release/spektrafilm-f64",
        "process",
        src,
        "-o",
        dest,
        "--film",
        {"portra": "kodak_portra_400", "gold": "kodak_gold_200"}[stock],
        "--paper",
        "kodak_portra_endura",
        "--data-dir",
        SPEC / "data",
        "--params",
        OUT / "params.json",
    ]
    p = subprocess.run(
        cmd,
        check=False,
        env=dict(os.environ, SPEKTRAFILM_BACKEND="cpu"),
        capture_output=True,
        text=True,
    )
    if p.returncode or "simplified" in p.stderr or "cpu" not in p.stderr.lower():
        raise RuntimeError(p.stderr)
    result = tifffile.imread(dest)
    assert result.shape == rgb.shape and result.dtype == np.uint16 and result.max()
    return result


def rgb2lab(rgb):
    # Apple Accelerate may set spurious floating-point flags in matmul.
    with np.errstate(all="ignore"):
        lab = sk_lab(rgb)
    if not np.isfinite(lab).all():
        raise ValueError("nonfinite Lab")
    return lab


def metrics(ref, out, mask):
    x, y = rgb2lab(ref), rgb2lab(out)
    de = deltaE_ciede2000(x, y)
    a, b = x[mask], y[mask]
    ca, cb = [np.linalg.norm(t[:, 1:], axis=1) for t in (a, b)]
    hue = np.angle((b[:, 1] + 1j * b[:, 2]) * (a[:, 1] - 1j * a[:, 2]), deg=True)
    valid = (ca > 3) & (cb > 3)
    return dict(
        mean=de[mask].mean(),
        median=np.median(de[mask]),
        p95=np.percentile(de[mask], 95),
        maximum=de[mask].max(),
        hue_deg=hue[valid].mean() if valid.any() else None,
        chroma=(cb - ca).mean(),
        **tone(out, mask),
    ), de


def tone(rgb, mask):
    light = rgb2lab(rgb)[..., 0][mask]
    return {
        "rails": int(
            ((rgb == 0) | (rgb == np.iinfo(rgb.dtype).max)).any(2)[mask].sum()
        ),
        "shadow_L05": np.percentile(light, 5),
        "shoulder_L99_L90": np.percentile(light, 99) - np.percentile(light, 90),
    }


def scene():
    rgb = np.full((256, 512, 3), 24, "u1")
    rgb[128:, 256:] = 224
    rgb[60:65, 126:131] = 255
    rgb[60:65, 382:387] = [255, 210, 140]
    return rgb


def color():
    assert (
        subprocess.check_output(
            ["git", "-C", SPEC, "rev-parse", "HEAD"], text=True
        ).strip()
        == REV
    )
    (OUT / "params.json").write_text(json.dumps(PARAMS))
    grid = np.indices((33, 33, 33))[::-1].transpose(1, 2, 3, 0).reshape(1089, 33, 3)
    grid = np.rint(grid * (65535 / 32)).astype("<u2")
    photo = np.asarray(Image.open("tests/testImage.jpeg").convert("RGB"))
    report = {}
    for stock in ("portra", "gold"):
        lut = OUT / f"{stock}.rgb16"
        samples = spectral(stock, "cube", grid)
        samples.astype("<u2").tofile(lut)
        # Equal samples in different neighborhoods must agree without spatial effects.
        np.testing.assert_array_equal(
            samples[::-1], spectral(stock, "reverse", grid[::-1])
        )
        for name, src in [
            ("chart", CHART),
            ("ramp", RAMP),
            ("lights", scene()),
            ("photo", photo),
        ]:
            tag = f"{stock}-{name}"
            mask = np.ones(src.shape[:2], bool)
            if name == "photo":
                mask = ((src > 0) & (src < 255)).all(2)
            ref = spectral(stock, name, src)
            if name == "chart":
                check = spectral(stock, "linear-check", src.astype("uint16") * 257)
                np.testing.assert_allclose(ref.astype(float), check, rtol=0, atol=1)
            images = {
                "ref": ref,
                "current": render(src, "color", stock, "a"),
                "recipe": render(src, "color", stock, "full"),
                "candidate": render(src, "color", lut, "a"),
                "full": render(src, "color", lut, "full"),
                "control": render(src, "color", lut, "b"),
            }
            row = report[tag] = {
                "excluded": int((~mask).sum()),
                "reference": tone(ref, mask),
            }
            for key, out in images.items():
                if key == "ref":
                    continue
                save(f"{tag}-{key}", out)
                row[key], error = metrics(ref, out, mask)
                if name == "chart":
                    row[key]["skin"] = error[0, :2].mean()
                if key in ("candidate", "current"):
                    target = images["full" if key == "candidate" else "recipe"]
                    row[key + "_isp"] = metrics(target, out, mask)[0]
                if key == "candidate":
                    heat = np.clip(error / 5, 0, 1)
                    diff = np.stack([heat, heat**3, np.zeros_like(heat)], 2) * 255
                    save(tag + "-error", diff)
                    sheet = np.hstack([ref / 257, images["current"], out, diff])
                    zoom = {"chart": 40, "ramp": 1}.get(name, 1)
                    save(
                        tag + "-sheet",
                        sheet.repeat(zoom, 1).repeat(64 if name == "ramp" else zoom, 0),
                    )
            if name == "ramp":
                for key, out in images.items():
                    step = np.diff(
                        np.rint(out.astype(float) / (257 if key == "ref" else 1)),
                        axis=1,
                    )
                    row.setdefault("steps", {})[key] = {
                        "flat": int((step == 0).all(2).sum()),
                        "max_jump": float(abs(step).max()),
                    }
    mono = render(RAMP, "color", "trix", "a")
    save("tri-x", mono)
    lab = rgb2lab(mono)[0]
    report["trix"] = {
        "L": lab[::32, 0].tolist(),
        "max_chroma": np.linalg.norm(lab[:, 1:], axis=1).max(),
        "reversals": int((np.diff(lab[:, 0]) < 0).sum()),
    }
    return report


def run(fn):
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / f"{fn.__name__}.json").write_text(
        json.dumps(fn(), indent=2, allow_nan=False) + "\n"
    )


SEEDS = (7, 42, 101)
PAIRS = {
    "weak-small": (3757, 3763),
    "strong-small": (3754, 3761),
    "weak-large": (3755, 3762),
    "strong-large": (3756, 3760),
}
LUMA = [0.299, 0.587, 0.114]


def patches(number, right):
    path = Path(f"tests/raw/fuji/grain_cal/DSCF{number}.JPG")
    with Image.open(path) as im:
        assert im.size == (6240, 4160)
        return {
            (x, y): np.asarray(im.crop((x, y, x + 128, y + 128)), float)
            for y in range(64, 4000, 384)
            for x in range(64 + 3120 * right, 3000 + 3120 * right, 384)
        }


def corr(a, b):
    return np.corrcoef(a.ravel(), b.ravel())[0, 1]


def power(y):
    h, w = y.shape
    radius = np.hypot(np.fft.fftfreq(h)[:, None], np.fft.fftfreq(w))
    return radius, abs(np.fft.fft2(y - y.mean())) ** 2


def signature(diff, mask):
    y = np.einsum("ijk,k->ij", diff, LUMA)
    valid = y[mask]
    y = np.where(mask, y - valid.mean(), 0)
    r, p = power(y)
    bands = np.histogram(r, [0, 1 / 6, 1 / 3, 1], weights=p)[0] / p.sum()
    chroma = np.sqrt(np.mean((diff[mask] - valid[:, None]) ** 2))
    return np.array(
        [
            valid.std(),
            corr(y[:, 1:], y[:, :-1]),
            corr(y[1:], y[:-1]),
            chroma / valid.std(),
            *bands,
            p.max() / p.mean(),
        ]
    )


def ar_model(pairs):
    from scipy.signal import lfilter

    # Fit a separable causal two-lag predictor by Yule-Walker, sharing axes.
    moments = []
    zones = [[] for _ in range(3)]
    for src, diff, mask in pairs:
        y = np.einsum("ijk,k->ij", diff, LUMA)
        y = np.where(mask, y - y[mask].mean(), 0)
        moments.extend([[corr(a[:, k:], a[:, :-k]) for k in (1, 2)] for a in (y, y.T)])
        for index, bucket in enumerate(zones):
            samples = y[mask & (np.digitize(src.mean(2), [85, 170]) == index)]
            if samples.size >= 256:
                bucket.append(samples.std())
    sigma = np.array([np.median(z) for z in zones])
    r1, r2 = np.mean(moments, 0)
    a, b = np.linalg.solve([[1, r1], [r1, 1]], [r1, r2])

    def synth(src, seed):
        noise = np.random.default_rng(seed).standard_normal((160, 160))
        for axis in (0, 1):
            noise = lfilter([1], [1, -a, -b], noise, axis=axis)
        y = noise[32:, 32:]
        amp = np.interp(src.mean(2), [42, 128, 213], sigma)
        return np.clip(np.rint(src + (amp * y / y.std())[..., None]), 0, 255) - src

    return synth, {"coeff": [a, b], "sigma": sigma.tolist()}


def grain():
    report = {}
    for setting, nums in PAIRS.items():
        row = report[setting] = {}
        for split, number in enumerate(nums):
            off = patches(3758 + split, split)
            on = patches(number, split)
            pairs = {}
            for xy, src in off.items():
                # Same-RAW grid. Check low-pass structure to reject misregistration.
                dst = on[xy]
                mask = ((src > 0) & (src < 255) & (dst > 0) & (dst < 255)).all(2)
                if mask.mean() < 0.90:
                    continue
                if (
                    corr(
                        gaussian_filter(src.mean(2), 4), gaussian_filter(dst.mean(2), 4)
                    )
                    < 0.90
                ):
                    continue
                pairs[xy] = src, dst - src, mask
            row[("train", "test")[split]] = {
                "coords": list(pairs),
                "masked": sum(int((~m).sum()) for _, _, m in pairs.values()),
                "excluded": len(off) - len(pairs),
            }
            if not split:
                synth, row["fit"] = ar_model(pairs.values())
        values = {"ref": [], "fuji": [], "ar": []}
        zones = {key: [[], [], []] for key in values}
        for i, (src, ref, mask) in enumerate(pairs.values()):
            for seed in SEEDS:
                fuji = (
                    render(src.astype("u1"), "grain", *setting.split("-"), str(seed))
                    - src
                )
                ar = synth(src, seed)
                for key, diff in zip(values, (ref, fuji, ar)):
                    values[key].append(signature(diff, mask))
                    y = np.einsum("ijk,k->ij", diff, LUMA)
                    for zone in range(3):
                        subset = y[mask & (np.digitize(src.mean(2), [85, 170]) == zone)]
                        if subset.size >= 256:
                            zones[key][zone].append(subset.std())
                    if i == 0 and seed == 42:
                        save(f"{setting}-{key}", src + diff)
                        save(f"{setting}-{key}-residual", 128 + diff * 2)
                        save(f"{setting}-source", src)
        for key, v in values.items():
            data = np.array(v)
            err = abs(data - values["ref"]) / [16, 1, 1, 1, 1, 1, 1, 100]
            row[key] = {
                "zone_rms": [np.mean(z) for z in zones[key]],
                "signature": data.mean(0).tolist(),
                "score": err.mean(),
                "seeds": err.reshape(-1, 3, 8).mean((0, 2)).tolist(),
            }
    return report


def display_metrics(pixels):
    y = pixels[..., 0].astype(float) - 128
    radius, p = power(y)
    # Dominant 0.025 cycle/px annulus by integrated energy.
    hist = np.histogram(radius, np.arange(30) / 40, weights=p)[0]
    return [y.std(), (int(hist.argmax()) + 0.5) / 40 if y.std() else 0]


def scale():
    report = {}
    for seed in SEEDS:
        for strength in ("off", "strong"):
            tag = f"{strength}-{seed}"

            def flat(w, h, strength=strength, seed=seed):
                return render(
                    np.full((h, w, 3), 128, "u1"), "grain", strength, "small", str(seed)
                )

            preview = flat(720, 480)
            full = flat(4592, 3064)[2:-2]
            # One cell per 1/720 of the uncropped width. Interpolate only
            # the grain plane. In this neutral fixture the base is constant.
            scaled = np.asarray(
                Image.fromarray(preview).resize((4592, 3060), Image.Resampling.LANCZOS)
            )
            row = report[tag] = {"preview": display_metrics(preview)}
            save(tag + "-preview", preview)
            for key, capture in (("native", full), ("relative", scaled)):
                display = np.asarray(
                    Image.fromarray(capture).resize(
                        (720, 480), Image.Resampling.LANCZOS
                    )
                )
                save(tag + key + "-1x", capture[1290:1770, 1936:2656])
                save(tag + key, display)
                save(tag + key + "-diff", 128 + display.astype(float) - preview)
                row[key] = display_metrics(display)
                if strength == "off":
                    assert (capture == 128).all() and np.array_equal(display, preview)
            if strength == "strong":
                # Exploratory pitch ratios only, with 35 mm as the base case.
                for label, width in [("super8", 165), ("16mm", 330), ("35mm", 720)]:
                    plane = Image.fromarray(flat(width, 2 * width // 3))

                    def resized(img, size):
                        return img.resize(size, Image.Resampling.LANCZOS)

                    small = np.asarray(resized(plane, (720, 480)))
                    big = resized(plane, (4592, 3060))
                    reduced = np.asarray(resized(big, (720, 480)))
                    save(
                        tag + label + "-1x",
                        np.asarray(big.crop((1936, 1290, 2656, 1770))),
                    )
                    save(tag + label + "-display", reduced)
                    row[label] = [display_metrics(small), display_metrics(reduced)]
    return report


def effects():
    src = scene()
    report = {}
    for name, bloom, halo in [
        ("off", "off", "off"),
        ("bloom", "on", "off"),
        ("halo", "off", "on"),
        ("both", "on", "on"),
        ("adjacency", "off", "off"),
    ]:
        img = render(src, "effects", bloom, halo)
        if name == "off":
            np.testing.assert_array_equal(img, src)
        if name == "adjacency":
            f = src.astype(float)
            img = np.clip(
                np.rint(f + 0.25 * (f - gaussian_filter(f, (3, 3, 0)))), 0, 255
            ).astype("u1")
        delta = img.astype(float) - src
        save(name, img)
        save(name + "-diff", 128 + delta * 4)
        y, x = np.indices(src.shape[:2])
        r = np.maximum(abs(x - 128), abs(y - 62)) - 2
        ring = (r > 0) & (r <= 32) & (delta.max(2) >= 1)
        lab = rgb2lab(img[ring]).mean(0) if ring.any() else np.zeros(3)
        report[name] = {
            "radius": int(r[ring].max(initial=0)),
            "hue": float(np.degrees(np.arctan2(lab[2], lab[1])))
            if np.linalg.norm(lab[1:]) > 1
            else None,
            "overshoot": delta[192, 256:288].max(),
            "shadow_lift": delta[192, 248:256].mean(),
        }
    return report


def quantization():
    # Rank a high-passed random field to approximate blue-noise thresholds.
    field = np.random.default_rng(42).normal(size=(128, 256))
    ranks = (field - gaussian_filter(field, 1, mode="wrap")).ravel().argsort().argsort()
    threshold = (ranks.reshape(128, 256, 1) + 0.5) / field.size
    report = {}
    for stock in ("portra", "gold"):
        data = subprocess.check_output(
            ["target/release/examples/film_lab", "ramp", OUT / f"{stock}.rgb16"]
        )
        code = np.frombuffer(data, "<u2").reshape(1, 256, 3).astype(float) * 255 / 4095
        ordinary = np.rint(code)
        np.testing.assert_array_equal(
            ordinary, np.asarray(Image.open(OUT / f"{stock}-ramp-candidate.png"))
        )
        dither = np.floor(code + threshold)
        save(stock + "-dither", dither)
        report[stock] = {
            "flat": np.all(np.diff(dither, axis=1) == 0, axis=2).sum(1).mean(),
            "ordinary_rms": np.mean((ordinary - code) ** 2) ** 0.5,
            "dither_rms": np.mean((dither - code) ** 2) ** 0.5,
        }
    return report


def manifest():
    return {
        p.name: hashlib.sha256(p.read_bytes()).hexdigest()
        for p in sorted(OUT.iterdir())
        if p.suffix in {".png", ".tif", ".rgb16", ".json"} and p.name != "manifest.json"
    }


if __name__ == "__main__":
    steps = [color, quantization, grain, scale, effects]
    if "--skip-grain" in sys.argv:
        steps.remove(grain)
    first = {}
    for attempt in range(2):
        for fn in steps:
            print(fn.__name__, attempt + 1, flush=True)
            run(fn)
        files = manifest()
        if attempt and files != first:
            raise RuntimeError(
                [name for name in files if first.get(name) != files[name]]
            )
        first = files
    (OUT / "manifest.json").write_text(json.dumps(files, indent=2))
