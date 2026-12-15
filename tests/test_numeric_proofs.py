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

    def test_tetrahedral_partial_sums(self):
        # Each product uses one Q12 vertex difference and one nonnegative weight.
        v, w = z3.Ints("delta weight")
        bound = 4096 * 4095
        self.prove([v >= -4096, v <= 4096, w >= 0, w <= 4095],
                   z3.And(v*w >= -bound, v*w <= bound))
        self.assertLess(3 * bound + 2048, 2**31)
