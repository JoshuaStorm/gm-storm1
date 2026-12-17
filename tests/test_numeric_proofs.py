"""Arithmetic invariants for the production coefficients, with exact integer bounds."""
import ast
from pathlib import Path
import re
import unittest

import z3

SRC = Path(__file__).resolve().parents[1] / "crates/gm1-lut/src"


def table(name):
    text = (SRC / "glitch.rs").read_text()
    matrix = ast.literal_eval(re.search(rf"const {name}: .*? = (\[.*?\n\]);", text, re.S)[1])
    if len(matrix) != 8 or any(len(row) != 8 for row in matrix):
        raise ValueError(name)
    return matrix


class NumericProofs(unittest.TestCase):
    def prove(self, assumptions, conclusion):
        solver = z3.Solver()
        solver.set(timeout=15000)
        solver.add(*assumptions, z3.Not(conclusion))
        result = solver.check()
        self.assertEqual(result, z3.unsat, str(solver.model()) if result == z3.sat else solver.reason_unknown())

    def test_lut17_weight_scaling_and_indices(self):
        a, b, c, accum = z3.Ints("a b c accum")
        self.prove([0 <= c, c <= b, b <= a, a <= 255],
                   z3.And(256 - a >= 0, a - b >= 0, b - c >= 0,
                          (256 - a) + (a - b) + (b - c) + c == 256))
        self.prove([0 <= accum, accum <= 256 * 4096],
                   (accum + 128) / 256 == (16 * accum + 2048) / 4096)
        self.prove([z3.And(0 <= q, q <= 4095) for q in (a, b, c)],
                   (a / 256 * 17 + b / 256) * 17 + c / 256 + 307 < 4913)

    def test_dct_intermediate_bounds(self):
        # Triangle inequality bounds every partial sum in each eight-term dot product.
        basis = table("DCT8_Q8")
        quant = table("JPEG_Q_LUMA")
        row_norm = max(sum(map(abs, row)) for row in basis)
        col_norm = max(sum(map(abs, col)) for col in zip(*basis))
        def stage(limit, norm):
            self.assertLess(limit * norm, 2**31)
            return (limit * norm + 255) // 256  # floor shift of a negative accumulator
        coeff = stage(stage(128, row_norm), row_norm)
        q_values = {max(4, factor * (16 + amount * 82 // 100) // 16)
                    for row in quant for factor in row for amount in range(101)}
        self.assertGreater(min(q_values), 0)
        self.assertLess(max(max(row) for row in quant) * 98, 2**31)
        # Rust division truncates toward zero. Use the magnitude in both sign cases.
        mag, q = z3.Ints("mag q")
        self.prove([mag >= 0, mag <= coeff, q >= min(q_values), q <= max(q_values)],
                   z3.And((mag / q) * q >= 0, (mag / q) * q <= mag))
        rotated = coeff + max(q_values)
        self.assertLess(rotated, 2**31)
        stage(stage(rotated, col_norm), col_norm)  # inverse, before final clamp

    def test_clone_float_quantization(self):
        # Every finite binary32 value after the channel clamp. Model the actual
        # two round-to-nearest operations preceding Rust's truncating cast.
        f = z3.Float32()
        x = z3.FP("channel", f)
        v = lambda n: z3.FPVal(n, f)
        rounded = z3.fpAdd(z3.RNE(), z3.fpMul(z3.RNE(), x, v(4095)), v(0.5))
        self.prove([x >= v(0), x <= v(1)], z3.And(rounded >= v(0), rounded < v(4096)))

    def test_dct_reaction_and_selective_fixed_point_bounds(self):
        signal = (SRC / "signal.rs").read_text()
        basis = ast.literal_eval(re.search(r"const BASIS: \[\[i32; 8\]; 4\] = (\[.*?\n\]);", signal, re.S)[1])
        self.assertEqual(len(basis), 4)
        self.assertLessEqual(max(abs(v) for row in basis for v in row), 126)
        limit = max(sum(abs(v) for v in row) for row in basis) * 255 * 8
        self.assertEqual(limit, 1485120)
        dot, k, amount = z3.Ints("dot k amount")
        self.prove([dot >= -limit, dot <= limit, k >= -126, k <= 126,
                    amount >= 0, amount <= 15],
                   z3.And(-187125120 <= dot * k, dot * k <= 187125120,
                          -5355 <= ((dot * k) / 65536) * amount / 8,
                          ((dot * k) / 65536) * amount / 8 <= 5355))
        a, b, lap, feed = z3.Ints("a b lap feed")
        reaction = a * b * b / 65536
        next_a = a + lap / 6 - reaction + (255 - a) * (5 + feed) / 256
        next_b = b + lap / 12 + reaction - b * (21 + feed) / 256
        self.prove([a >= 0, a <= 255, b >= 0, b <= 255,
                    lap >= -1020, lap <= 1020, feed >= 0, feed <= 15],
                   z3.And(next_a >= -600, next_a <= 600,
                          next_b >= -600, next_b <= 600))
        hue_a, hue_b, t = z3.Ints("hue_a hue_b t")
        mix = hue_a * (192 - t) + hue_b * t
        self.prove([hue_a >= -8, hue_a <= 7, hue_b >= -8, hue_b <= 7,
                    t >= 0, t <= 192],
                   z3.And(mix >= -3072, mix <= 3072,
                          mix / 16 >= -192, mix / 16 <= 192))

    def test_tetrahedral_partial_sums(self):
        # Each product uses one Q12 vertex difference and one nonnegative weight.
        v, w = z3.Ints("delta weight")
        bound = 4096 * 4095
        self.prove([v >= -4096, v <= 4096, w >= 0, w <= 4095],
                   z3.And(v*w >= -bound, v*w <= bound))
        self.assertLess(3 * bound + 2048, 2**31)
