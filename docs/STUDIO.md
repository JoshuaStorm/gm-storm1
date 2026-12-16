# Studio

Hold DISP twice from live view, or press A and tap STUDIO in the simulator. Tap the page name or press DISP to advance. Select a row with up/down, adjust with the dial or the two halves of a row, and press SET to restore its default. RESET restores the page. BACK returns to the live view.

## Exposure

Choose false color, eleven grayscale zones, a luma waveform or an RGB parade. Skin zebra highlights a warm band centered at 100 plus eight times the setting. High zebra stripes channels at or above 256 minus four times the setting. Both can be used together. Zero disables each aid. Spot RGB gives channel values and zone at the crosshair. Adjust Spot X and Y to position it.

The readout shows input or graded signal, code values remaining until the brightest sampled channel clips, and the lowest sampled luma. LOW and CLIP warn within three code values per setting of black and white. Measurements use a 180×120 sample grid. The zones approximate display brightness. They cannot recover clipped sensor data or measure RAW stops. The simulator samples the rendered grade. The camera adapter applies the working LUT to the incoming signal for Grade, so supply an ungraded frame when using this mode. Guides show the chosen crop without cropping a capture.

## Adapter

The overlay reads a synchronized packed frame and draws only on the dedicated ARGB plane. Studio settings occupy a separate 512-byte CRC-protected file at `/PRIVATE/LUMIX/LUTS/STORM1_TOOLS.BIN`. Dispatch word 37 accepts the same worker service as word 32. Load with operation 0 after restoring the main settings. Save with operation 1 after edits, outside the frame callback. A failed load leaves the current controls intact. The simulator automatically saves edits. Check service availability, signal range, overlays and timing on the camera before enabling these tools.

## Digital darkroom

The two curve pages give five control points each for master, red, green and blue. The number beside each control is its position along the tonal range in percent. Start by raising Master 25 and lowering Master 75 for a softer image. Signed values rest at zero. SET restores one default.

Tone sets the black and white points, shoulder compression, shadow lift, contrast around a movable pivot, highlight desaturation, gamut compression, density and warmth. Color adds tint, monochrome mixing with independent channel weights, shadow and highlight saturation, and split toning. Set the two hues before increasing Split tone.

The final three color pages interpolate hue, saturation and lightness adjustments across eight bands. For selective replacement, choose Key hue and Key width, then choose Replace hue and raise Replace mix. Hue positions run around the color wheel from red at 0 through cyan at 8. Isolation desaturates colors outside the key. Skin protect reduces selective edits for warm hues. This is a hue heuristic and does not detect people.

The working LUT incorporates these edits before the ISP fit. A baked export already contains the grade. Restore the original source with the Studio settings to keep it editable.

## Local adjustments

On MASK, turn Grad ND below zero to darken one edge and choose its direction with From. Set Luma key and Color key, then raise the corresponding widths to limit the treatment. With both widths active, a pixel must match both. Invert flips the combined selection. A width of zero bypasses that key.

On LOCAL, turn Dodge / burn up to brighten or down to darken. Tap the visible picture on either local page to position the center. The Center X and Y controls cover the whole image, including the portion behind the drawer. Radius sets the feathered area. Exposure applies throughout the key. Try negative Clarity to soften contrast, Diffuse for neighboring highlights and Cool shadows for color separation. Detail size sets the sampling distance for clarity, softening and sharpening.

Local effects use an overview of the current image, so they stay separate from exported color LUTs. The camera adapter reports bit 11 when the local pass runs. Measure the processing time on a camera before enabling it continuously.
