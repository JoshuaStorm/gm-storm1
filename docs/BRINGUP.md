# DMC-GM1 recovery and staged validation

**Stop before installation.** The upstream [GM1 findings](../vendor/lumix-firmware-research/docs/gm1-reproduction.md) establish reads of two plaintext components. They leave recovery from an unbootable GM1 and acceptance of modified updates unproven. The UI fallback needs working code and physical inputs. It cannot recover a boot failure.

## Establish a baseline

0. Download Panasonic's official **DMC-GM1 v1.1** firmware (`GM1__V11.bin`, not GM1S) from Panasonic's official support page (or extract it from the official updater archive) and place it at `firmware/official-gm1-v11/GM1__V11.bin` (gitignored).
1. Record the exact DMC-GM1 body, region, installed version 1.1, service state and battery condition. Exclude GM1S. Keep the original card and personal files separate. Record stock boot, playback, autofocus, single shot, burst and video behavior. Capture the stock measurement run below.
2. Run the following offline first. The dry runs list commands without contacting a device.

   ```sh
   python3 tools/patcher/build_fw.py
   python3 tools/bringup/gm1_bringup.py preflight
   python3 tools/bringup/gm1_bringup.py probe --dry-run
   python3 tools/bringup/gm1_bringup.py backup --dry-run
   ```

3. With an identified, awake Service-USB body on stable power, run the vendor steps individually from `vendor/lumix-firmware-research`. Start with `sh tools/run_gm1_usb_probe.sh inspect`. Confirm USB 04da:2370 and the body identity before running the same script with `settings` and then `window`. Stop on any mismatch, unexpected response, sleep or disconnect. The window is the first 8 KiB of program memory. It cannot identify live display buffers.
4. Only after stable controls, run the paced `program` and `secondary` steps separately. Keep the full capture directories, packet logs and any resume ancestors together. Never resume across a firmware change. From the project root run

   ```sh
   python3 tools/bringup/gm1_bringup.py verify-backup "$MAIN_CAPTURE" "$SECONDARY_CAPTURE"
   ```

   Use absolute capture directory paths. Archive the JSON, captures and official image in two independent locations. Verify both copies. These reads omit other flash contents, including device-specific state.
5. **Recovery gate & `GM1.upd` startup recovery.** Before a write, keep a known-good stock `GM1__V11.bin` (or verified 4-component exact-body stock restore) copied to the root of the SD card as **`GM1.upd`** (exact filename — not `GM1.upd.bin`).
   - **How to trigger `GM1.upd` recovery on a DMC-GM1:** with a near-full battery (3/3 bars), **hold `Q.MENU/DELETE (trash) + UP + PLAYBACK (▶)` while switching power ON**. The green status LED blinks while stock firmware is written back, and the camera reboots automatically when finished.
   - **Scope & limits:** Startup `GM1.upd` recovery has been verified on physical hardware to recover stalled ARM `CODE_CAVE` builds and hung MN103 tasks, provided the primary startup bank (`0x40000000`), SD reader, and unsigned-update policy remain intact. It **cannot** recover a corrupted primary startup bank; full bare-flash recovery still requires an external NOR programmer or service support.

## Incremental integration

Retain the last known-good image and evidence for each stage. Require a separate installation decision for each write. Use the [adapter contract](DAY1_HOOK_MAP.md) and stop on unexplained changes.

1. Trace stock call sites, register arguments, displaced instructions and return paths. Demonstrate stack bounds, exclusive arena ownership and physical mapping. Test a pass-through build that preserves stock behavior before enabling callbacks.
2. Enable cold start alone. Check canaries, watchdog, restarts, standby and wake. Then observe input and telemetry without consuming stock events. Verify all keys, dial directions, touch coordinates, RTC and lens values.
3. Verify a separate transparent overlay, stride, pixel order and buffer swaps. Confirm stock visibility on fallback, busy returns and errors. Check histogram, peaking and stale pixels with alternating bright/dark scenes.
4. Mount a scratch card read-only first. Confirm valid and corrupt config, LUT and model loads. Test saves on disposable media, short writes, card removal and reboot. Require the previous valid config to survive an interrupted save.
5. Verify YUYV order, stride, ownership, ISP state and cache handoff before any still processing. Compare bypass frames byte-for-byte before JPEG, then enable one stage at a time. Check encoder completion, burst, playback and return to live view. Repeat baseline measurements after each change.

On a hang, corruption, unexpected write or failed boot, stop further trials. Preserve logs and media. If an update is active, maintain power and follow the verified service procedure. Use only the previously demonstrated recovery route, then repeat the stock readback and behavioral checks before resuming.

## Measurement protocol

Use the same lens, exposure, fixed white balance, focus, lighting, card, image size and capture mode for each run. Record stock, bypass and each enabled recipe separately. Retain original JPEGs, reference images, timing traces and the image hash. Use one monotonic microsecond clock per run. Count unique displayed frames from presentation timestamps or a high-speed recording of a moving target. Record at least 30 seconds after warmup and 30 single shots from shutter actuation to the next accepted exposure. Document the timing resolution and reject ambiguous samples.

For color, use the central half of each of the 24 ColorChecker patches in chart order. Decode the reference and photographed JPEG with their color profiles, average in linear light and convert to CIELAB under the same white point. Use the intended grade as reference for stylized shots. Inspect crops separately for clipping, banding and chroma misalignment.

Save one JSON object per run with these fields.

| Field | Contents |
| --- | --- |
| model | DMC-GM1 |
| setup | Body ID, settings, grade, clock source, white point and evidence paths |
| firmware_sha256 | Lowercase SHA-256 of the tested image |
| presented_us | Strictly increasing integer presentation timestamps |
| shots_us | Array of [shutter, ready] timestamp pairs |
| patches_lab | 24 pairs of [reference Lab, measured Lab], each Lab a three-number array |

Run `python3 tools/bringup/gm1_bringup.py measure run.json`. Compare presented fps, median and p95 frame intervals, shutter-to-ready times and per-patch ΔE76 across runs. The simulator's ΔE00 threshold uses a different metric. The tool summarizes supplied observations and cannot authenticate their physical origin.

### Matched comparisons

Add a nonempty string `setup_id` to each run identifying the same body, lens, card, scene, exposure, timing and color reference conditions. Leave the grade and firmware details in `setup` and `firmware_sha256`. Run `python3 tools/bringup/gm1_bringup.py compare stock.json candidate.json` for candidate-minus-stock deltas. This requires at least 30 seconds of presentations and 30 non-overlapping shot intervals per log. A shorter diagnostic run can still use `measure`. Review raw traces and evidence separately. A matching label cannot establish that the setups were physically identical.

For serialized pipelines only, optionally add `completed_us` with one triple of absolute timestamps per shot, in order of processing completion, JPEG completion and card completion. Use the same monotonic clock as the shutter and ready times. The report separates shutter-to-processing, JPEG, card and remaining intervals. Leave this field out if these steps overlap or the card flush finishes after the next shutter becomes available.

### Image re-development feasibility

For an offline desktop trial, use a fresh destination and an existing RAW or display image.

```sh
mkdir -p build/develop
cargo run -p gm1-sim --release --example redevelop -- tests/raw/fuji/candidates2/DSCF2320.JPG build/develop/portrait.jpg PORTRA_400 0 0 off off
cargo run -p gm1-sim --release --example redevelop -- tests/raw/fuji/candidates2/DSCF2320.JPG build/develop/night.jpg CINESTILL_800T -1 1 cine recipe
```

After the paths, supply a built-in film name or a saved `.gm1r` file, EV thirds, relative warmth, halation (`off`, `subtle`, `cine`, `recipe`) and grain (`off`, `recipe`). EV thirds and warmth each accept −12 through 12. Warmth trims red and blue after as-shot white balance. Use `recipe recipe` to preserve both saved effects. Portable recipes carry their editable source LUT, including CLONE LOOK. Legacy exports without a matching source and dual-LUT recipes with an ambiguous secondary index cannot be reliably restored.

The simulator renders the first shutter exposure in a fresh session from the 2160×1440 center crop. It preserves saved Studio edits. Previous frame history and EXIF are unavailable. Use a desktop volume supporting hard links. The program writes and syncs a staging file and creates the final JPEG exclusively. A cancelled process may leave a `.pending` file. Keep desktop exports off the camera card.

| Portra 400, effects off | Saved CineStill 800T, 65% opacity with grain and halation |
| --- | --- |
| ![Warm and cool light on the synthetic test scene](raw-proof/day.jpg) | ![Same scene through the portable recipe](raw-proof/night.jpg) |

Regenerate the synthetic examples with `GM1_PROOF_DIR="$PWD/docs/raw-proof" cargo test -p gm1-sim --example redevelop bundle_matches_clean_shutter`.

Physical feasibility requires evidence for stock RAW reopening, accessible linear pixels, adjustment order, scratch ownership, JPEG naming, playback indexing and cancellation or low-space recovery. A 4592×3448 packed YUYV buffer alone uses 31,666,432 bytes. The payload arena cannot supply it. Identify a platform-owned path before considering any adapter.
