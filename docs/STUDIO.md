# Studio

Hold DISP twice from live view, press **A** and tap **STUDIO**, or press **SET** on Editor **Grain** / **Halation** rows to jump directly to `HALATION + GRAIN`. Tap the page name or press DISP to advance. Select a row with up/down, adjust with the dial or the two halves of a row, and press SET to restore one value's default (or run `Randomize` / `Advance` / `New roll`). **RST PG** restores the current page. **BACK** retraces to the caller with its selection intact, and shutter half-press (**Space**) returns directly to live view without firing, resetting or explicitly saving. Run `gm1-sim --keys` to print the single collision-free desktop shortcut table (`K` focus peaking, `W` zebra, `N`/`P` photos, `O` 1:1 print proof, `G` freeze `.gm1r` recipe).

## Exposure

Choose false color, eleven grayscale zones, a luma waveform or an RGB parade. Skin zebra highlights a warm band centered at 100 plus eight times the setting. High zebra stripes channels at or above 256 minus four times the setting. Both can be used together. Zero disables each aid. Spot RGB gives channel values and zone at the crosshair. Adjust Spot X and Y to position it.

The readout shows `SCOPE:IN` (input) or `SCOPE:GRADE` (graded signal), code values remaining until the brightest sampled channel clips, and the lowest sampled luma. LOW and CLIP warn within three code values per setting of black and white. Measurements use a 180×120 sample grid. The zones approximate display brightness. They cannot recover clipped sensor data or measure RAW stops. The simulator samples the rendered grade. The camera adapter applies the working LUT to the incoming signal for Grade, so supply an ungraded frame when using this mode. Guides show the chosen crop without cropping a capture.

## Adapter

The overlay reads a synchronized packed frame and draws only on the dedicated ARGB plane. Studio settings occupy a separate 512-byte CRC-protected file at `/PRIVATE/LUMIX/LUTS/STORM1_TOOLS.BIN`. Dispatch word 37 accepts the same worker service as word 32. Loading or saving with word 37 keeps the separate sector current for counter-only changes. Saving an edited grade through word 34 stages the baked cube, editable source, configuration and Studio sector in one transaction; word 35 validates the bound look digest and restores them together in either mount order. A failed or mismatched load leaves the current controls intact. Legacy version 1 sidecars still restore with the separately loaded sector. The simulator automatically saves edits. Check service availability, signal range, overlays and timing on the camera before enabling these tools.

## Halation tuning

The `HALATION + GRAIN` Studio page adjusts highlight halation away from the selected LUT Editor preset's neutral defaults and is reachable in one action (`SET`) from the Editor's Grain or Halation rows. Gain (0–15) scales the scatter, Spread widens or tightens the loose optical field, Threshold moves the highlight knee, Tint shifts the halo between red/remjet and cooler white, and Streak changes the horizontal/vertical anamorphic trail length. Grain Seed selects animated **Boil** (per-frame seed from the capture counter, default) or a fixed **Plate** field for repeatable stills and compositing. The page footer shows the active parent preset and enabled state and lets you toggle Halation or Grain directly (`Q` or tap footer) against the same slot settings. Individual pages reset back to neutral defaults via **RST PG**.

## Digital darkroom

The two curve pages give five control points each for master, red, green and blue. The number beside each control is its position along the tonal range in percent. Start by raising Master 25 and lowering Master 75 for a softer image. Signed values rest at zero. SET restores one default.

Tone sets the black and white points, shoulder compression, shadow lift, contrast around a movable pivot, highlight desaturation, gamut compression, density and warmth. Color adds tint, monochrome mixing with independent channel weights, shadow and highlight saturation, and split toning. Set the two hues before increasing Split tone.

The final three color pages interpolate hue, saturation and lightness adjustments across eight bands. For selective replacement, choose Key hue and Key width, then choose Replace hue and raise Replace mix. Hue positions run around the color wheel from red at 0 through cyan at 8. Isolation desaturates colors outside the key. Skin protect reduces selective edits for warm hues. This is a hue heuristic and does not detect people.

The working LUT incorporates these edits before the ISP fit. A baked export already contains the grade. Restore the original source with the Studio settings to keep it editable.

## Local adjustments

On MASK, turn Grad ND below zero to darken one edge and choose its direction with From. Set Luma key and Color key, then raise the corresponding widths to limit the treatment. With both widths active, a pixel must match both. Invert flips the combined selection. A width of zero bypasses that key.

On LOCAL, turn Dodge / burn up to brighten or down to darken. Tap the visible picture on either local page to position the center. The Center X and Y controls cover the whole image, including the portion behind the drawer. Radius sets the feathered area. Exposure applies throughout the key. Try negative Clarity to soften contrast, Diffuse for neighboring highlights and Cool shadows for color separation. Detail size sets the sampling distance for clarity, softening and sharpening.

Local effects use an overview of the current image, so they stay separate from exported color LUTs. The camera adapter reports bit 11 when the local pass runs. Measure the processing time on a camera before enabling it continuously.

## Experimental shooting

PRINT combines a negative response and paper response. Try Silver with Fiber, then adjust paper grade, enlarger exposure and cyan, magenta or yellow filtration. Inhibition changes the interaction between color layers. Reciprocity applies a manually controlled shadow color shift. These are stylized models without measured stock or shutter calibration.

CHEMISTRY mixes clustered silver grain and exposure-dependent dye noise. Correlation controls the shared noise component. Mackie enhances boundaries and Remjet loss adds warm edge spill. Develop reveals an instant print over successive frames. Uneven, Decay and Fog add patchy development, staining and fading.

FEEDBACK routes a delayed image back through shifted coordinates, a channel permutation and a choice of mix, inverse, difference or lighten. Set Feedback to 8 and Tap to 2, then move Shift X. SIGNAL limits the blend by luma, displaces rows, attenuates or reverses one of four horizontal eight-sample cosine components, and delays channels independently. Motion sort orders short spans when their sampled brightness changes. The history holds four 40×24 thumbnails per stream. Preview and capture have separate histories. Slot and size changes start a new history.

SEQUENCE controls sorting, a two-component reaction-diffusion field, and three oscillators in RGB or YUV. Turn up an oscillator on FEEDBACK first. Audio gain modulates phase from an optional external envelope supplied to dispatch word 38 (0–255). There is no microphone binding. Roll rate switches oscillator timing to the roll position and Roll depth modulates the feedback mix. Enable a roll in Analog Lab to advance it. Stage bit 12 reports experimental image processing. These operations can be expensive. Live preview bypasses them.

## Recipes and shooting

Open RECIPES and switch Browser on. The six tiles show the current scene through Sun, Chrome, Silver, Tungsten, Soft and Ink. Tap a tile to use its color transform on top of the active grade. The browser and brackets compare these transforms on the input image in isolation. The primary shutter result also includes your other edits.

Choose two or three bracket renders and assign Look A, B and C. Off in a look position keeps the input colors. In the desktop simulator press C. Each folder under `build/shots/` contains a clean primary PNG and a recovery receipt. The primary uses the input image dimensions or the 2160×1440 RAW development preset. Brackets use the 720×480 preview. A failed bracket or optional settings sidecar keeps the primary and records pending `failed_brackets` indices so `SimHarness::retry_failed_brackets` can write only the failed look(s) without re-shooting or incrementing counters. The Seed and Variation controls choose a repeatable set of small changes to curves, color and saturation. Press SET on Randomize to apply it. The same seed and strength reproduce the same edits.

SHOOTING lets you limit a roll to 6, 12, 24 or 36 exposures. Manual requires Advance after each exposure. Press SET on New roll to start over. Delay review holds the session contact sheet until the roll fills. Sheet shows small reference thumbnails from the current session. Only the current roll's thumbnails are kept in memory. Reboot preserves the counter and advance lock, and clears the thumbnails. Live View clearly distinguishes the shooting limit (`ROLL` / `ADV` / `FULL` plus an actionable `ADVANCE REQUIRED` or `ROLL FULL: NEW ROLL` banner in both Full and Minimal HUDs) from the Analog Lab 24/36-frame chemistry cycle (`CHEM` / `C:n/24`). Neither feature controls the camera's stock gallery.

Assign live-view shortcuts to Q.Menu, dial push or Playback. The fallback hold always stays available. Snap focus selects one of six target distances. The simulator updates its distance indicator. Actual lens movement needs a calibrated platform adapter.

## Capture adapter

Keep the source synchronized and unchanged while processing bracket variants. Call word 39 before releasing the source, once per configured zero-based index. Pass separate readable source and writable destination CameraFrame descriptors. The function returns the byte count. Each invocation renders only the specified profile and does not consume a shot. The adapter owns output storage and encoding. Call the primary capture once. A return of `0xfffffffc` means manual advance or a new roll is required. Stage bit 13 means the Studio roll count changed. Persist word 37 after such a capture or an Advance. Save the main configuration too when resetting an Analog Lab roll.

Word 40 copies the last enabled 1,044-byte pre-exposure snapshot into caller storage. Read it before another capture. It contains GM1S, little-endian seed, slot, audio level, ISO, shutter denominator, signed EV thirds, version, both 512-byte sectors and an outer CRC32. The external LUT source, frame history and image data must be kept separately for replay. Word 41 maps the selected distance to a supplied six-entry u16 lens table for 1, 1.5, 2, 3, 5 metres and infinity. A missing entry is 65535. Reject invalid and busy responses before using any position. This lookup never issues motor commands.

### Save acknowledgement

Word 42, `gm1_capture_to_sink(frame, id, sink)`, is an opt-in alternative to word 33 for adapters that can confirm a primary write synchronously. Keep IDs nonzero and strictly increasing per boot. Render any bracket variants from the original source before processing the primary. Keep an unmodified source for retries.

The sink receives the ID, read-only graded YUYV pointer, byte count and a nullable CPU pointer to the 1,044-byte metadata snapshot. Copy metadata before return. Synchronize any DMA, retain no pointers, and finish before returning. The runtime lease stays held throughout the callback. Other runtime calls can return busy. Verify callback stack, watchdog, task and DMA constraints before any physical integration.

| Sink response | Payload outcome |
| --- | --- |
| 0 or unexpected | Primary failed. Return `0xfffffffd`, preserve both roll counts and seed, clear pending metadata and reset shutter temporal history. Restore original pixels before a retry. |
| 1 | Primary saved. Bit 14 is set and roll and sheet changes commit once. |
| 2 | Primary saved with an optional failure. Bits 14 and 15 are set. Retry only the missing optional output. |

Check errors before flags. Invalid input, missing sink or stale ID returns `0xffffffff`. Busy and roll lock retain their existing codes. Stock fallback returns zero. None of these paths invokes the sink. After success, persist the sectors indicated by bits 10 and 13. Word 33 keeps its existing immediate roll behavior.

The payload cannot determine whether an interrupted external write landed. The adapter must reconcile ambiguous outcomes against durable file identities before retrying, including after reboot. IDs are held in RAM. This interface alone provides no power-loss recovery.

## Recovering a desktop shoot

Use `cargo run -p gm1-sim --release -- --image tests/testImage.jpeg --capture-dir build/shots` for a single capture. To continue from a particular result, add `--resume-shot build/shots/shot-ID` with the actual directory name. Choose the newest successful exposure for the current roll. Selecting an older one deliberately restores an earlier snapshot. Load the same LUT assets first. Recovery validates the primary, receipt and active LUTs and restores the settings sectors and next seed. Contact sheets and temporal buffers are session-only.

An interrupted save may leave a hidden `.pending-ID` folder. These folders are never resumed. Check for a published `shot-ID` before retrying. If the directory flush warns after publication, check the photo and receipt again after reopening the volume.

## Storage formats and migration

GM-STORM1 keeps legacy settings untouched in their original 512-byte sectors and stores newer per-slot controls in a third 512-byte sector so older cards and PRINT recipes continue to render identically.

| Artifact | Path / Magic | Size | Contents |
| --- | --- | --- | --- |
| Primary config | `/PRIVATE/LUMIX/LUTS/STORM1_CFG.BIN` (`STM1` v1) | 512 B | Header (`0..8`), roll counters (`8..16`, `506..508`), 5 × 80 B slots (`16..416`), 5 × 18 B Analog Lab tails (`416..506`), IEEE CRC32 (`508..512`). Preserved wire IDs for `GrainStrength` (`0=Off, 1=Weak, 2=Strong, 3=Extra, 4=Trace, 5=Fine`). |
| Studio tools | `/PRIVATE/LUMIX/LUTS/STORM1_TOOLS.BIN` (`STTL` v1) | 512 B | Header (`0..8`), 5 × 90 B nibble-packed `Studio` banks (`8..458`, 180 nibbles per slot), reserved (`458..508`), IEEE CRC32 (`508..512`). Studio index `100` (`Studio::NEGATIVE`) remains PRINT Negative (`0=Off, 1=Warm, ...`). |
| Extended settings | `/PRIVATE/LUMIX/LUTS/STORM1_EXT.BIN` (`STEX` v1) | 512 B | Header (`0..4` magic `STEX`, `4` version `1`, `5` flags, `6..8` slot record size `96` LE), 5 × 96 B `SlotExt` records (`8..488`), global reserved (`488..508`), IEEE CRC32 (`508..512`). |
| Capture sidecar | `settings.bin` (`GM1S` v1) + optional `ext.bin` (`STEX` v1) | 1,044 B (+ 512 B) | `GM1S` keeps its fixed 1,044-byte ABI (`header + STM1 + STTL + CRC32`). Desktop saves also write optional `ext.bin` when extended settings are non-default. |
| Recovery receipt | `resume.bin` (`SHOT1` / `SHOT2`) | 1,065 B / 1,577 B | `SHOT2` appends the 512-byte `STEX` sector before the outer CRC32. `SHOT1` receipts remain readable and restore neutral `ExtToolkit::default()`. |
| Portable bundle | `*.gm1r` (`GM1R`) | Variable | Header, metadata strings, `STM1` + `STTL` sectors, embedded `.cube` assets, and outer CRC32. |

### `SlotExt` layout (`96` bytes per slot in `STORM1_EXT.BIN`)

| Offset | Field | Default | Notes |
| --- | --- | --- | --- |
| `0` | `grain_texture` | `0` (`Off`) | `GrainTexture` (`0=Off, 1..=8`) |
| `1` | `grain_texture_strength` | `0` (`Off`) | `GrainStrength` legacy wire ID (`0..=5`) |
| `2` | `grain_texture_size` | `0` (`Small`) | `GrainSize` (`0..=2`) |
| `3` | `diffusion_profile` | `0` (`Off`) | `DiffusionProfile` (`0=Off, 1..=10`) |
| `4` | `diffusion_grade` | `0` (`Off`) | `DiffusionGrade` (`0=Off, 1=1/16..5=Full`) |
| `5` | `film_stock` | `0` (`Off`) | `FilmStock` (`0=Off, 1..=5`), separate from `Studio::NEGATIVE` |
| `6..14` | `film_push_pull`, `crossover`, `paper_grade`, `cmy[3]`, `scan_gamma`, `bloom` | `0` | Signed/clamped `FilmDevConfig` parameters |
| `14..16` | `lens_profile`, `lens_aperture_tenths` | `0`, `0` | `LensProfile` (`0=Off, 1..=6`); `0` = telemetry/default aperture |
| `16` | `aspect_ratio` | `0` (`4:3`) | `AspectRatio` (`0=4:3, 1=3:2, 2=1:1`) |
| `17..20` | `highlight_protect_mode`, `headroom_target`, `latched_ev_thirds` | `0`, `0`, `0` | `0=Off, 1=SuggestEV, 2=LatchShutter` |
| `20..56` | `extreme_rack_bytes` | Neutral rack | Exact 36-byte `ExtremeRack::encode()` payload |
| `56..96` | Reserved | `0` | Ignored by v1 readers for minor forward compatibility |

### Defaults and migration rules

- **Missing `STORM1_EXT.BIN`:** Boots cleanly with `ExtToolkit::default()` (all extended features `Off`/neutral). Existing `STM1` and `STTL` recipes—including PRINT `Studio::NEGATIVE = 1` (Warm)—render identically.
- **Corrupt `STORM1_EXT.BIN`:** Truncated files, bad magic, invalid record size, or CRC32 mismatch are rejected without mutating valid `STM1`/`STTL` slots; boot falls back to neutral defaults.
- **Future versions:** Unknown major versions (`version != 1`) are rejected cleanly to avoid misparsing breaking layouts. Nonzero trailing bytes in reserved v1 regions (`56..96` per slot, `488..508` global) with a valid CRC32 are ignored so minor extensions remain readable.
