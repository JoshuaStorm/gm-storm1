/*
 * Panasonic Lumix DMC-GM1 (GM1__V11.bin / 03_armcode.decoded.bin) memory layout.
 * Verified against decoded GM1 v1.1 03_armcode.decoded.bin:
 *   - 0x002d148b..0x00340000 is 442 KiB of contiguous zero-filled free space before stock .bss (0x00340000..0x00436d3c).
 *   - 0x002d2000..0x00340000 (440 KiB, 4 KiB-aligned) is reserved for GM-STORM1 payload (copied from NOR 0x41760000 via boot word 0x025c).
 *   - 0x33100000..0x33200000 is the upper 1 MiB of native pool10 in the ARMv7-A cached (WBWA, Shareable, L1 desc 0x00015c06)
 *     view (MN103 0x13000000..0x13200000 is mapped uncached 0x00011c02 on ARM). Linking at 0x33100000 leaves the lower
 *     1 MiB (including gm1-v11-luts.json's 128 KiB child at 0x13000000..0x13020000) untouched and stays strictly below
 *     movie_pool1 (0x13200000 / 0x33200000).
 */
MEMORY
{
    CODE_CAVE (rx) : ORIGIN = 0x002d2000, LENGTH = 440K
    LUT_ARENA (rw) : ORIGIN = 0x33100000, LENGTH = 1024K
}

ENTRY(gm1_storm1_entry)

SECTIONS
{
    .text : ALIGN(4)
    {
        KEEP(*(.rodata.gm1_dispatch))
        KEEP(*(.text.gm1_storm1_entry))
        KEEP(*(.text.gm1_clean_dcache_range))
        KEEP(*(.text.gm1_upload_identity_isp_lut))
        KEEP(*(.text.gm1_on_input_event))
        KEEP(*(.text.gm1_render_osd_frame))
        KEEP(*(.text.gm1_process_yuv_capture))
        KEEP(*(.text.gm1_benchmark_slider_rebake))
        KEEP(*(.text.gm1_apply_grain_yuyv))
        KEEP(*(.text.gm1_slider_preview_10))
        *(.text .text.*)
    } > CODE_CAVE

    .rodata : ALIGN(4)
    {
        *(.rodata .rodata.*)
    } > CODE_CAVE

    .data : ALIGN(4)
    {
        *(.data .data.*)
    } > LUT_ARENA AT > CODE_CAVE

    ASSERT(SIZEOF(.data) == 0, "cold start requires an empty .data section")
    .bss (NOLOAD) : ALIGN(4)
    {
        __bss_start = .;
        *(.bss .bss.*)
        *(COMMON)
        __bss_end = .;
    } > LUT_ARENA

    /DISCARD/ :
    {
        *(.ARM.exidx*)
        *(.ARM.extab*)
        *(.comment)
        *(.note*)
    }
}
