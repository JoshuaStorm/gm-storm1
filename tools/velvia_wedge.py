"""Compare neutral tone spacing to approximate RVP50 red-density intervals."""

import math

from film_lab import RAMP, render

# Visual readings from Fujifilm AF3-0221E2, page 8, figure 19, daylight.
# No absolute exposure correspondence is known. Anchor 18% at log H = -0.5.
WEDGE = [(-1.5, 2.78), (-1.0, 1.55), (-0.5, 0.80), (0.0, 0.30)]


def code(log_h):
    linear = 0.18 * 10 ** (log_h + 0.5)
    return round(255 * (1.055 * linear ** (1 / 2.4) - 0.055))


def density(red):
    value = red / 255
    linear = value / 12.92 if value <= 0.04045 else ((value + 0.055) / 1.055) ** 2.4
    return -math.log10(linear) if linear else math.inf


if __name__ == "__main__":
    levels = [code(h) for h, _ in WEDGE]
    print("sRGB inputs", levels)
    print("RVP50 approximate density drops",
          [round(a - b, 2) for (_, a), (_, b) in zip(WEDGE, WEDGE[1:])])
    for mode in ("full", "a", "b"):
        red = render(RAMP, "color", "velvia50", mode)[0, levels, 0].tolist()
        drops = [round(density(a) - density(b), 2) for a, b in zip(red, red[1:])]
        print(mode, "red codes", red, "display density drops", drops)
