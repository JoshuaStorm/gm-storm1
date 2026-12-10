/*
 * Panasonic Lumix DMC-GM1 (GM1__V11.bin) placeholder memory layout.
 * Exact code-cave and arena addresses will be populated from
 * build/gm1_v11_symbols.json during Phase 1 reverse engineering.
 */
MEMORY
{
    /* Placeholder code-cave & RAM arena bounds (1 MB LUT arena budget) */
    CODE_CAVE (rx) : ORIGIN = 0x40740000, LENGTH = 64K
    LUT_ARENA (rw) : ORIGIN = 0x13000000, LENGTH = 1024K
}
