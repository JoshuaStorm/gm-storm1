"""Check tone ordering and neutral output separately for Tri-X 400."""

import numpy as np

from film_lab import RAMP, render, sk_lab


def check(mode):
    levels = np.linspace(0, 255, 33).round().astype("u1")
    grid = np.stack(np.meshgrid(levels, levels, levels, indexing="ij"), axis=-1)
    colors = render(grid.reshape(33, -1, 3), "color", "trix", mode)
    spread = np.ptp(colors, axis=2)
    # Repeated gray output codes have identical chroma. Convert each once.
    lab = sk_lab(np.unique(colors.reshape(-1, 3), axis=0))
    chroma = np.hypot(lab[..., 1], lab[..., 2])
    neutral = render(RAMP, "color", "trix", mode)
    lightness = sk_lab(neutral)[0, :, 0]
    step = np.diff(lightness)
    return {
        "non_gray": int(np.count_nonzero(spread)),
        "max_rgb_spread": int(spread.max()),
        "max_chroma": round(float(chroma.max()), 4),
        "reversals": int((step < 0).sum()),
        "flat_steps": int((step == 0).sum()),
        "L*": lightness[[0, 64, 128, 192, 255]].round(2).tolist(),
    }


if __name__ == "__main__":
    for path in ("full", "a", "b"):
        print(path, check(path))
