# Studio

Hold DISP twice from live view, or press A and tap STUDIO in the simulator. Tap the page name or press DISP to advance. Select a row with up/down, adjust with the dial or the two halves of a row, and press SET to restore its default. RESET restores the page. BACK returns to the live view.

## Exposure

Choose false color, eleven grayscale zones, a luma waveform or an RGB parade. Skin zebra highlights a warm band centered at 100 plus eight times the setting. High zebra stripes channels at or above 256 minus four times the setting. Both can be used together. Zero disables each aid. Spot RGB gives channel values and zone at the crosshair. Adjust Spot X and Y to position it.

The readout shows input or graded signal, code values remaining until the brightest sampled channel clips, and the lowest sampled luma. LOW and CLIP warn within three code values per setting of black and white. Measurements use a 180×120 sample grid. The zones approximate display brightness. They cannot recover clipped sensor data or measure RAW stops. The simulator samples the rendered grade. The camera adapter applies the working LUT to the incoming signal for Grade, so supply an ungraded frame when using this mode. Guides show the chosen crop without cropping a capture.

## Adapter

The overlay reads a synchronized packed frame and draws only on the dedicated ARGB plane. Studio settings occupy a separate 512-byte CRC-protected file at `/PRIVATE/LUMIX/LUTS/STORM1_TOOLS.BIN`. Dispatch word 37 accepts the same worker service as word 32. Load with operation 0 after restoring the main settings. Save with operation 1 after edits, outside the frame callback. A failed load leaves the current controls intact. The simulator automatically saves edits. Check service availability, signal range, overlays and timing on the camera before enabling these tools.
