"""Neutral, white-balanced exposure bracket for the CineStill 800T host recipe."""

import numpy as np

from film_lab import deltaE_ciede2000, render, sk_lab


def bracket(ei):
    # Fixed lighting, aperture and processing. Vary exposure time as 800 / EI.
    scene = np.array([0.005, 0.01, 0.02, 0.04, 0.09, 0.18, 0.36, 0.72, 0.90])
    exposed = scene * 800 / ei
    linear = exposed.clip(0, 1)
    srgb = np.where(linear <= 0.0031308, 12.92 * linear, 1.055 * linear ** (1 / 2.4) - 0.055)
    codes = (srgb * 255).round().astype("u1")
    rgb = np.repeat(codes[None, :, None], 3, axis=2)
    full = render(rgb, "color", "cine800t", "full")
    isp = render(rgb, "color", "cine800t", "a")
    keep = codes < 255
    error = deltaE_ciede2000(sk_lab(full), sk_lab(isp))[0, keep]
    lightness = sk_lab(isp)[0, :, 0]
    return {
        "input": codes.tolist(),
        "excluded": int((~keep).sum()),
        "lightness": lightness.round(2).tolist(),
        "mean_de00": round(float(error.mean()), 3),
        "max_de00": round(float(error.max()), 3),
    }


if __name__ == "__main__":
    for rating in (100, 200, 400, 800, 1600, 2000):
        print(rating, bracket(rating))
