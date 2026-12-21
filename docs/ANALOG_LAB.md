# Analog Lab

Run the simulator with a photograph.

```sh
cargo run -p gm1-sim --release -- --image tests/testImage.jpeg
```

Press **A** or tap **LAB** in the Glitch Rack. On the camera input map, hold **DISP**. Press **D** or tap the page title to advance. Use up/down to select, left/right or brackets to adjust, Enter to zero one setting, **Backspace** / **Esc** to retrace back to the caller (live view when opened directly, or Glitch Rack when opened from the rack), and **Space** (shutter half-press) to return straight to live view without firing or resetting. Tap the left or right side of a row to decrease or increase it. **RST LAB** clears the lab settings for the current slot while preserving the roll counter. Use **C** for a simulated shutter event, **N** / **P** to change photos (navigation only — never exports a file), **K** for focus peaking, **W** for highlight zebra, **O** for a 1:1 print proof, **G** to freeze a `.gm1r` recipe, **V** to toggle the focus distance display, and `--keys` to print the complete desktop shortcut guide.

## First experiments

| Look | Starting settings | What to watch |
|---|---|---|
| Faded print | Emulsion → Expired, base fog 5, crossover 4, latitude 5 | Colored shadows and softer whites |
| Unstable tape | Tape → VHS, phase 4, timebase 6, dropout 2 | Color fringes, moving line offsets and narrow losses of signal |
| Exposure-driven fold | Mod Matrix → A source EV, A target Wavefold, A depth +6 | Increase exposure compensation above zero to bring in the fold |
| Damaged CCD | Sensor → hot/dead 6, columns 2, CCD smear 12, bloom 7 | Stationary damage and a vertical trail below bright lights |
| Night lens | Optics → radial CA 5, swirl 6, vignette 9, stars 10 | Corner separation and rays around the brightest light |
| Two exposures | Time + Film → Double, blend 8, roll 24 shots | Capture, change the photo and capture again to superimpose the previous shot |

## Controls and limits

- **Emulsion** offers Negative, Bleach, Cross, Push, Pull, Expired, Reticulate, Solarize and Split Tone. Select a process before adjusting the curve and color controls. The emulsion and tape profiles are creative models without calibration to a specific film or deck.
- **Tape** offers NTSC, PAL, VHS, U-matic and Video8. The controls adjust the selected profile. The phase route activates NTSC when no tape format is set.
- **Mod Matrix** evaluates A, B and C in order. Sources include sine, triangle, sample and hold, noise, mean brightness, highlight density, local edges, roll angle, focus distance, exposure compensation, frame count and shutter. Targets include phase, wavefold, sync tear, RGB split and feedback. A zero depth disables the route. Negative depths follow +8 on the dial. Routing changes the rendered frame without rewriting the stored settings.
- **Sensor** combines fixed damage with variable line jitter, black drift and rolling shear. **Optics** adds softness, decentering, veil, ghosting, gate weave and color registration. Decenter controls the vignette position.
- **Time + Film** provides echo, trails, slit scan, temporal RGB, phosphor, freeze, mosh and double exposure. Blend 0 selects the default mix of 8. Freeze holds the first image in that mode. History resets on a change of mode, slot or dimensions at the next processed frame. Preview and shutter frames have independent histories. Switching the source photo at the same dimensions preserves the previous exposure. A cold start clears both histories.
- A 24- or 36-shot roll advances only on capture. Each roll has a stable color bias and recurring defects, with fresh grain for each shot. Dust, hair, scratches, pressure marks, uneven development, edge exposure and leaks can be adjusted independently. The simulator writes the sector to its virtual card on a roll capture. Use the editor's custom save for other edits. Virtual card state survives a simulated reboot within the same process.

To reproduce the screenshot, run the following command.

```sh
cargo run -p gm1-sim --release -- --image tests/testImage.jpeg --lab-showcase docs/media/analog_lab.png
```

## Adapter and verification notes

The stock callbacks remain unbound. Follow [bring-up and recovery](BRINGUP.md) before considering hardware tests. The hardware ISP must receive the newly fitted grade when the corresponding software LUT pass is bypassed. A saved cube contains the baked color changes. Spatial and temporal effects require the slot configuration.

Dispatch word 36, `gm1_preview_frame`, accepts a writable, tightly packed, CPU-owned YUYV copy with the same descriptor as `gm1_capture_frame`. Never pass the DMA producer's buffer. The read-only `gm1_live_frame` continues to update telemetry and draw the overlay. Check for invalid or busy returns before inspecting stage bits. Bit 9 means a lab image pass ran. On capture, bit 10 means a roll advanced. Schedule `gm1_config_io(service, 1)` outside the frame callback and retry on a busy or failed write. Persist the full slot transaction for an edited grade; it stages the configuration, editable source, baked cube and Studio sector with a bound look digest. Counter changes alone preserve the editable source binding and do not invalidate that digest.

Each 512-byte sector uses 12 bytes at offset 68 in each 80-byte record and 18 bytes at offset 416 + 18 × slot. Low nibbles precede high nibbles. The five little-endian 16-bit shot counters occupy bytes 8–15 and 506–507. They wrap after 65,536 captures. The last four bytes retain the sector CRC. Older zero-filled settings leave all lab effects off. Older writers clear the extensions.

Each history stores a 180×120 RGB image, so frozen images and moving detail can look soft. Two histories consume 129,600 bytes plus metadata. The ARM budget uses a warmed 64×32 VHS, fixed-pattern, vignette and echo pass. It includes fixed-cost history sampling. The measurement cannot predict a live frame rate. Measure display cadence, thermal behavior and capture latency on the camera before enabling continuous preview.

## Preview quality

Tap the quality name at the bottom left of the Lab drawer to cycle through three settings. This choice lasts for the session. Shutter processing always uses the full pipeline and its own history.

- **Live** shows the base grade in the simulator. On camera, the adapter displays the incoming ISP plane and skips the software pass.
- **Enhanced** runs the spatial Lab effects at up to 180×120 and enlarges the result. It preserves packed chroma pairs. Other processing stages still use the supplied preview resolution.
- **Proof** starts enabled and runs the full effect chain at the supplied resolution. It does not advance the roll. Motion, noise and the independent capture history can still change the final exposure.
