// Same UC_HOOK_BLOCK metric as ArmProfiler. The payload executes A32 only.
#include <stdint.h>
void count_blocks(void *uc, uint64_t address, uint32_t size, void *user) {
    (void)uc;
    (void)address;
    *(uint64_t *)user += size / 4;
}
