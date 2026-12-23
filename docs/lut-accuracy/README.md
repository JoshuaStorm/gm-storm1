# LUT Accuracy & Post-Shot Latency Analysis (`ModeA` vs `17³` L1-Cache vs `33³`)

Empirical comparison of three LUT evaluation tiers on `2160×1440` linear Sony `.ARW` RAW photos, explaining why GM-STORM1 defaults to **`AutoHybrid`** (`0 ms` hardware ISP `ModeA` for smooth film recipes, with automatic promotion to **`17³` L1-cache software** for selective-hue LUTs).

---

## 1. Strong Film Recipe — Pushed CineStill 800T (`+20 contrast`, `+25 sat`, `-15 hi`, `+20 sh`, `-12 WB` + `Cine800T` halation)

![CineStill 800T Accuracy Comparison](cinestill_accuracy_compare.png)

| Mode | Post-Shot LUT Latency (16 MP) | Mean Error vs `33³` | Max Error | Visual Verdict |
| :--- | :--- | :--- | :--- | :--- |
| **`ModeA` (`1D + 10³` ISP)** | **`0 ms`** | **`0.55 LSB`** (`0.2%`) | `11 LSB` | Visually indistinguishable from `33³` even at 1:1 crop |
| **`ModeB 17³` (`29.5 KiB` L1)** | `~1.5–3.0 s` | **`0.14 LSB`** (`0.05%`) | `5 LSB` | Identical to `33³` |
| **`ModeB 33³` (`215 KiB` Ref)** | `~4.4–9.4 s` | `0.00 LSB` (ref) | `0 LSB` | Ground truth (thrashes 32 KiB L1 D-cache) |

---

## 2. Realistic Hard Case — Kodak Aerochrome III 1443 (Selective Green → Crimson Infrared Twist)

![Aerochrome III Accuracy Comparison](aerochrome_3photos_compare.png)

| Scene (`2160×1440`) | `ModeA` (`1D + 10³` ISP, **`0 ms`**) | `ModeB 17³` (`29.5 KiB` L1-Cache) |
| :--- | :--- | :--- |
| **Castle (`_DSC3228`)** | mean `4.26 LSB`, max `36 LSB` (**visible pink banding in neutral clouds**) | mean **`0.11 LSB`**, max `7 LSB` (clean clouds) |
| **Street (`_DSC2828`)** | mean `1.50 LSB`, max `43 LSB` | mean **`0.18 LSB`**, max `8 LSB` |
| **Forest (`_DSC3489`)** | mean `2.11 LSB`, max `55 LSB` | mean **`0.28 LSB`**, max `13 LSB` |

**Why `ModeA` fails on Aerochrome:** A coarse `10³` tetrahedral cell straddles the neutral gray diagonal (`R = G = B`) and the adjacent green-to-crimson corner (`G > R, B`), leaking visible pink halos into neutral gray clouds. Increasing the lattice to **`17³` (`29,478 B`)** isolates the boundary cleanly (`0.11–0.28 LSB` mean error) while still fitting entirely inside the Cortex-A9's **32 KiB L1 D-cache**.

---

## 3. Extreme Stress Test — Non-Separable Torture LUT (`+55 contrast`, `+50 sat`, `+28° hue`, split-tone + steep S-curve)

![Worst-Case LUT Torture Comparison](worst_case_3photos_compare.png)

| Scene (`2160×1440`) | `ModeA` (`1D + 10³` ISP, **`0 ms`**) | `ModeB 17³` (`29.5 KiB` L1-Cache) |
| :--- | :--- | :--- |
| **Castle (`_DSC3228`)** | mean `6.06 LSB`, max `57 LSB` | mean **`0.37 LSB`**, max `12 LSB` |
| **Street (`_DSC2828`)** | mean `7.20 LSB`, max `74 LSB` | mean **`0.30 LSB`**, max `13 LSB` |
| **Forest (`_DSC3489`)** | mean `7.67 LSB`, max `201 LSB` | mean **`0.49 LSB`**, max `27 LSB` |

---

Live preview never runs software `ModeB` (`17³` or `33³`): every slot mode uses the `ModeA_HybridIsp` hardware-ISP fit for preview, while `ModeB`/`ModeC` software tetrahedral evaluation runs only on capture.

## Architecture Decision (`AutoHybrid`)

1. **Deterministic `< 0.3 ms` Off-Lattice Probe (`HybridIspLut::measure_fit_error_vs_33`):** Whenever a LUT is loaded or re-baked, `ModeA` is probed against `working_lut_33` across a fixed `9³ = 729`-point grid specifically positioned off the `10³` knot boundaries (including mid-gray).
2. **Automatic Selection:**
   - **Smooth film recipes** (`max_err <= 14 LSB` and `mean_err <= 2.0 LSB` — true for all 12 built-in film stocks and standard `.cube` LUTs) stay on **`ModeA` (`0 ms` CPU)**, keeping total post-shot latency at `~0.2–0.6 s` even with film grain and halation.
   - **Selective-hue / high-curvature LUTs** (such as Aerochrome) automatically promote to **`ModeB17_L1Cache` (`17³`, `29.5 KiB`)**, eliminating cloud banding at `0.11–0.49 LSB` mean error without paying `33³`'s L1-cache thrashing penalty.
3. **Full Transparency in the Camera UI:** The LUT Editor displays the resolved engine (`AUTO (ISP)` vs `AUTO (17^3)`), allows manual override (`MODE A`, `17^3 L1-FAST`, `33^3 DUAL HQ`, `33^3 SW FULL`), and shows a live color-coded `SHOT ~X.Xs` post-shot latency badge in the header.

## Packed 9³ reference

Run from the repository root. Set `GM1_REFERENCE_CUBE` to the absolute path of a custom cube to add it to the built-ins and synthetic crossover import.

```sh
mkdir -p build/isp
GM1_ISP_STRIPS="$PWD/build/isp" cargo test -p gm1-lut packed_recipe_report -- --nocapture > build/isp/run.log
grep '^[A-Z_a-z0-9]*,' build/isp/run.log > build/isp/errors.csv
```

Each PPM shows six groups in order — ColorChecker, two skin patches, neutral ramp, shadows, highlights and saturated colors. Each group stacks 33³ reference, hybrid fit, decoded six-bit table and an experimental joint fit from top to bottom. The CSV reports mean, nearest-rank p95 and peak ΔE₀₀ plus the worst input RGB. The fit and packing columns compare adjacent stages. Total compares the first and last stages directly.

The model checks the byte checksum, assumes RGB triplets with red varying fastest, expands six-bit values to Q12 and uses floating-point tetrahedral interpolation. The packer samples the complete hybrid grade, so the decoder omits a second shaper pass. Color metrics assume sRGB. Actual channel order, transfer, quantization, shaper location and interpolation still need physical validation. The chart limits in the test guard current modeled performance only.

### Joint rounding experiment

![Velvia reference, fit, packed output and joint fit in six groups](packed-velvia.png)

The fourth strip uses the exact 33³ vertices at the 9³ knots and selects the lowest ΔE₀₀ of the eight floor/ceiling RGB combinations at each knot. It uses no chart or scene training data. Under the assumed interpolation, the change reduces the Velvia neutral ramp peak from 3.33 to 1.55. The low-gray tint around input 33 diminishes. The saturated ramps still need validation against actual ISP clipping.

| Samples | Mean across 15 built-ins, current | Mean, joint | Worst current | Worst joint |
| --- | ---: | ---: | ---: | ---: |
| ColorChecker | 0.498 | 0.420 | 2.558 | 1.853 |
| Skin patches | 0.500 | 0.356 | 1.501 | 0.734 |
| Neutral | 0.858 | 0.665 | 3.329 | 2.371 |
| Shadows | 0.884 | 0.643 | 3.152 | 1.684 |
| Highlights | 0.788 | 0.684 | 2.366 | 2.371 |
| Saturated | 0.282 | 0.253 | 2.570 | 1.815 |

Chart means improved on 13 of 15 recipes. The worst highlight increased slightly. Keep the experiment host-only pending paired camera patches and validation of hardware channel order and shaper behavior.
