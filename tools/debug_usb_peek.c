/*
 * Strictly read-only macOS Service-USB (04da:2370) live memory peek tool for DMC-GM1.
 *
 * Uses Panasonic's class-1 0x5c 1024-byte block-read request (same framing as
 * vendor/lumix-firmware-research/tools/gm1_usb_probe_macos.c). Never sends any
 * write, reset, seize, or settings-modify command.
 *
 * Build:
 *   clang -std=c11 -O2 -Wall -Wextra -Werror -Wno-deprecated-declarations \
 *     tools/debug_usb_peek.c -framework IOKit -framework CoreFoundation \
 *     -o build/debug_usb_peek
 *
 * Usage:
 *   build/debug_usb_peek storm1
 *   build/debug_usb_peek read <hex_addr_1k_aligned> <num_1k_blocks> [out.bin]
 *   build/debug_usb_peek diff <file_a.bin> <file_b.bin> <base_hex_addr>
 */
#include <CoreFoundation/CoreFoundation.h>
#include <IOKit/IOCFPlugIn.h>
#include <IOKit/IOKitLib.h>
#include <IOKit/usb/IOUSBLib.h>
#include <ctype.h>
#include <errno.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

enum {
    BLOCK_BYTES = 1024,
    BLOCK_FRAME_BYTES = 1030,
    BLOCK_DELAY_MS = 20,
    TIMEOUT_MS = 1500,
};

static uint8_t frame_checksum(const uint8_t *p, size_t size) {
    uint8_t sum = 0;
    for (size_t i = 1; i < size - 2; ++i) sum = (uint8_t)(sum + p[i]);
    return sum;
}

static uint32_t rd32(const uint8_t *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static int registry_number(io_service_t service, CFStringRef key) {
    CFTypeRef value = IORegistryEntryCreateCFProperty(service, key, kCFAllocatorDefault, 0);
    int result = -1;
    if (value && CFGetTypeID(value) == CFNumberGetTypeID())
        CFNumberGetValue(value, kCFNumberIntType, &result);
    if (value) CFRelease(value);
    return result;
}

static bool is_gm1_service(io_service_t service) {
    return registry_number(service, CFSTR("idVendor")) == 0x04da &&
           registry_number(service, CFSTR("idProduct")) == 0x2370 &&
           registry_number(service, CFSTR("bInterfaceClass")) == 0xff &&
           registry_number(service, CFSTR("bInterfaceSubClass")) == 0xa0 &&
           registry_number(service, CFSTR("bInterfaceProtocol")) == 0xb0;
}

static io_service_t find_interface(void) {
    io_iterator_t iterator = IO_OBJECT_NULL;
    IOReturn result = IOServiceGetMatchingServices(
        kIOMainPortDefault, IOServiceMatching("IOUSBHostInterface"), &iterator);
    if (result) {
        fprintf(stderr, "IOServiceGetMatchingServices failed: 0x%x\n", result);
        return IO_OBJECT_NULL;
    }
    io_service_t selected = IO_OBJECT_NULL, service;
    unsigned matches = 0;
    while ((service = IOIteratorNext(iterator))) {
        if (is_gm1_service(service)) {
            ++matches;
            if (!selected) {
                selected = service;
                continue;
            }
        }
        IOObjectRelease(service);
    }
    IOObjectRelease(iterator);
    if (matches != 1) {
        fprintf(stderr,
                "Expected 1 DMC-GM1 Service-USB (04da:2370 ff/a0/b0) interface; found %u.\n"
                "Boot camera holding PLAYBACK + Q.MENU/DELETE + RIGHT in P mode.\n",
                matches);
        if (selected) IOObjectRelease(selected);
        return IO_OBJECT_NULL;
    }
    return selected;
}

static bool prepare(IOUSBInterfaceInterface300 **usb, UInt16 index) {
    IOUSBDevRequestTO req = {0};
    req.bmRequestType = 0x40;
    req.bRequest = 0;
    req.wValue = 0;
    req.wIndex = index;
    req.wLength = 0;
    req.noDataTimeout = TIMEOUT_MS;
    req.completionTimeout = TIMEOUT_MS;
    return (*usb)->ControlRequestTO(usb, 0, &req) == kIOReturnSuccess;
}

static bool read_block_1k(IOUSBInterfaceInterface300 **usb, UInt8 out_pipe, UInt8 in_pipe,
                          uint32_t addr, uint8_t out[BLOCK_BYTES]) {
    if (addr % BLOCK_BYTES != 0) {
        fprintf(stderr, "Address 0x%08x is not 1024-byte aligned.\n", addr);
        return false;
    }
    uint8_t tx[BLOCK_FRAME_BYTES];
    uint8_t rx[BLOCK_FRAME_BYTES];
    memset(tx, 0, sizeof tx);
    tx[0] = 1;
    tx[2] = 0xff;
    tx[3] = 0x5c;
    uint32_t end = addr + BLOCK_BYTES;
    for (unsigned i = 0; i < 4; ++i) {
        tx[4 + i] = (uint8_t)(addr >> (8 * i));
        tx[8 + i] = (uint8_t)(end >> (8 * i));
    }
    tx[BLOCK_FRAME_BYTES - 2] = frame_checksum(tx, BLOCK_FRAME_BYTES);

    if (!prepare(usb, 0)) return false;
    if ((*usb)->WritePipeTO(usb, out_pipe, tx, sizeof tx, TIMEOUT_MS, TIMEOUT_MS) !=
        kIOReturnSuccess)
        return false;

    struct timespec delay = {.tv_sec = 0, .tv_nsec = BLOCK_DELAY_MS * 1000000L};
    while (nanosleep(&delay, &delay) && errno == EINTR) {}

    if (!prepare(usb, 1)) return false;
    UInt32 len = 1;
    if ((*usb)->ReadPipeTO(usb, in_pipe, rx, &len, TIMEOUT_MS, TIMEOUT_MS) != kIOReturnSuccess ||
        len != 1 || rx[0] != 1) {
        fprintf(stderr, "Unexpected bulk-in type at 0x%08x (len=%u, byte=0x%02x)\n", addr,
                (unsigned)len, rx[0]);
        return false;
    }

    if (!prepare(usb, 1)) return false;
    memset(rx, 0, sizeof rx);
    len = sizeof rx;
    if ((*usb)->ReadPipeTO(usb, in_pipe, rx, &len, TIMEOUT_MS, TIMEOUT_MS) != kIOReturnSuccess ||
        len != sizeof rx) {
        fprintf(stderr, "Short bulk-in frame at 0x%08x (len=%u)\n", addr, (unsigned)len);
        return false;
    }
    if (rx[0] != 1 || rx[1] != 0 || rx[2] != 0xff || rx[3] != 5 ||
        rx[BLOCK_FRAME_BYTES - 2] != frame_checksum(rx, BLOCK_FRAME_BYTES) ||
        rx[BLOCK_FRAME_BYTES - 1] != 0) {
        fprintf(stderr, "Bad response framing/checksum at 0x%08x\n", addr);
        return false;
    }
    memcpy(out, rx + 4, BLOCK_BYTES);
    return true;
}

static bool open_gm1(IOUSBInterfaceInterface300 ***usb_out, UInt8 *out_pipe, UInt8 *in_pipe) {
    io_service_t service = find_interface();
    if (!service) return false;
    IOCFPlugInInterface **plugin = NULL;
    IOUSBInterfaceInterface300 **usb = NULL;
    SInt32 score = 0;
    IOReturn r = IOCreatePlugInInterfaceForService(
        service, kIOUSBInterfaceUserClientTypeID, kIOCFPlugInInterfaceID, &plugin, &score);
    IOObjectRelease(service);
    if (r || !plugin) return false;
    HRESULT q = (*plugin)->QueryInterface(
        plugin, CFUUIDGetUUIDBytes(kIOUSBInterfaceInterfaceID300), (LPVOID *)&usb);
    (*plugin)->Release(plugin);
    if (q != S_OK || !usb) return false;
    if ((*usb)->USBInterfaceOpen(usb) != kIOReturnSuccess) {
        fprintf(stderr, "USBInterfaceOpen failed.\n");
        (*usb)->Release(usb);
        return false;
    }
    UInt8 count = 0, op = 0, ip = 0;
    if ((*usb)->GetNumEndpoints(usb, &count) != kIOReturnSuccess) {
        (*usb)->USBInterfaceClose(usb);
        (*usb)->Release(usb);
        return false;
    }
    for (UInt8 p = 1; p <= count; ++p) {
        UInt8 dir = 0, num = 0, type = 0, iv = 0;
        UInt16 sz = 0;
        if ((*usb)->GetPipeProperties(usb, p, &dir, &num, &type, &sz, &iv) != kIOReturnSuccess)
            continue;
        if (type == kUSBBulk && dir == kUSBOut && num == 1) op = p;
        else if (type == kUSBBulk && dir == kUSBIn && num == 2) ip = p;
    }
    if (!op || !ip) {
        fprintf(stderr, "Could not find bulk pipes (out=%u in=%u).\n", op, ip);
        (*usb)->USBInterfaceClose(usb);
        (*usb)->Release(usb);
        return false;
    }
    *usb_out = usb;
    *out_pipe = op;
    *in_pipe = ip;
    return true;
}

static void hexdump(uint32_t base, const uint8_t *buf, size_t len) {
    for (size_t off = 0; off < len; off += 16) {
        printf("%08x  ", base + (uint32_t)off);
        for (size_t i = 0; i < 16; ++i) {
            if (off + i < len) printf("%02x ", buf[off + i]);
            else printf("   ");
            if (i == 7) printf(" ");
        }
        printf(" |");
        for (size_t i = 0; i < 16 && off + i < len; ++i) {
            uint8_t c = buf[off + i];
            putchar(isprint(c) ? c : '.');
        }
        printf("|\n");
    }
}

static int cmd_storm1(IOUSBInterfaceInterface300 **usb, UInt8 op, UInt8 ip) {
    uint8_t sdram0[BLOCK_BYTES]; /* 0xB31FEC00..0xB31FEFFF */
    uint8_t sdram1[BLOCK_BYTES]; /* 0xB31FF000..0xB31FF3FF */
    uint8_t p2[BLOCK_BYTES];     /* 0x7BD2E800..0x7BD2EBFF */
    uint8_t ae[BLOCK_BYTES];     /* 0x700FC400..0x700FC7FF */

    if (!read_block_1k(usb, op, ip, 0xB31FEC00, sdram0)) return 1;
    if (!read_block_1k(usb, op, ip, 0xB31FF000, sdram1)) return 1;
    if (!read_block_1k(usb, op, ip, 0x7BD2E800, p2)) return 1;
    if (!read_block_1k(usb, op, ip, 0x700FC400, ae)) return 1;

    printf("=== GM-STORM1 Live SDRAM (0xB31FEC00..0xB31FF0FF) ===\n");
    const uint8_t *osd = sdram0 + 0x40; /* 0xB31FEC40 */
    printf("Stage4b OSD (0xB31FEC40): magic=0x%08x fb=0x%08x w=%u h=%u stride=%u style=%u\n",
           rd32(osd + 0), rd32(osd + 4), rd32(osd + 8), rd32(osd + 12), rd32(osd + 16),
           rd32(osd + 36));
    printf("Stage6 AE mirror (0xB31FEC68..7C): tv_av=0x%08x sv=0x%08x meta=0x%08x man=0x%08x lv_x=0x%08x lv_y=0x%08x\n",
           rd32(sdram0 + 0x68), rd32(sdram0 + 0x6C), rd32(sdram0 + 0x70), rd32(sdram0 + 0x74),
           rd32(sdram0 + 0x78), rd32(sdram0 + 0x7C));

    const uint8_t *s5 = sdram0 + 0x100; /* 0xB31FED00 */
    printf("Stage5 Still (0xB31FED00): magic=0x%08x y_ptr=0x%08x stride=%u w=%u h=%u fmt=%u style=%u done=0x%08x\n",
           rd32(s5 + 0), rd32(s5 + 4), rd32(s5 + 8), rd32(s5 + 12), rd32(s5 + 16),
           rd32(s5 + 20), rd32(s5 + 24), rd32(s5 + 28));
    printf("Stage5 Counters (0xB31FED20..28): cnt_90=%u  cnt_21090=%u  cnt_91=%u\n",
           rd32(s5 + 32), rd32(s5 + 36), rd32(s5 + 40));
    printf("Stage5 Status   (0xB31FED2C..3C): status=%u uv_ptr=0x%08x uv_stride=%u stage=0x%08x\n",
           rd32(s5 + 44), rd32(s5 + 48), rd32(s5 + 52), rd32(s5 + 56));

    const uint8_t *s6 = sdram0 + 0x200; /* 0xB31FEE00 */
    printf("Stage6 Input (0xB31FEE00): shell_active=%u key=%u seq=%u raw=0x%08x\n",
           rd32(s6 + 0), rd32(s6 + 4), rd32(s6 + 8), rd32(s6 + 12));

    printf("Stage3b ACTIVE_BANK (0xB31FF01C): %u (0x%08x)\n", rd32(sdram1 + 0x1C), rd32(sdram1 + 0x1C));
    printf("Stage4a Mailbox     (0xB31FF020): magic=0x%08x size=%u status=%u\n",
           rd32(sdram1 + 0x20), rd32(sdram1 + 0x24), rd32(sdram1 + 0x28));

    printf("\n=== Live 02_program2 Stage 5 Hook Sites (0x7BD2E800..EBFF) ===\n");
    const struct { const char *name; uint32_t addr; } sites[] = {
        {"0x7bd2eaeb (90)", 0x7bd2eaeb},
        {"0x7bd2e9ef (21)", 0x7bd2e9ef},
        {"0x7bd2ebb7 (91)", 0x7bd2ebb7},
    };
    for (size_t i = 0; i < 3; ++i) {
        size_t off = sites[i].addr - 0x7BD2E800;
        printf("  %s: %02x %02x %02x %02x %02x\n", sites[i].name,
               p2[off], p2[off + 1], p2[off + 2], p2[off + 3], p2[off + 4]);
    }

    printf("\n=== Live Panasonic AE RAM (0x700FC700..0x700FC73F) ===\n");
    hexdump(0x700FC700, ae + 0x300, 64);
    return 0;
}

static int cmd_diff(const char *path_a, const char *path_b, uint32_t base) {
    FILE *fa = fopen(path_a, "rb");
    FILE *fb = fopen(path_b, "rb");
    if (!fa || !fb) {
        perror("fopen");
        if (fa) fclose(fa);
        if (fb) fclose(fb);
        return 1;
    }
    fseek(fa, 0, SEEK_END);
    long sa = ftell(fa);
    fseek(fa, 0, SEEK_SET);
    fseek(fb, 0, SEEK_END);
    long sb = ftell(fb);
    fseek(fb, 0, SEEK_SET);
    if (sa != sb || sa <= 0) {
        fprintf(stderr, "Size mismatch: %ld vs %ld\n", sa, sb);
        fclose(fa);
        fclose(fb);
        return 1;
    }
    uint8_t *a = malloc((size_t)sa);
    uint8_t *b = malloc((size_t)sb);
    if (!a || !b || fread(a, 1, (size_t)sa, fa) != (size_t)sa ||
        fread(b, 1, (size_t)sb, fb) != (size_t)sb) {
        fprintf(stderr, "Read error\n");
        free(a);
        free(b);
        fclose(fa);
        fclose(fb);
        return 1;
    }
    fclose(fa);
    fclose(fb);
    size_t diffs = 0;
    for (size_t i = 0; i < (size_t)sa; ++i) {
        if (a[i] != b[i]) {
            printf("0x%08x (+0x%04zx): 0x%02x -> 0x%02x\n", base + (uint32_t)i, i, a[i], b[i]);
            ++diffs;
        }
    }
    printf("Total changed bytes: %zu / %ld\n", diffs, sa);
    free(a);
    free(b);
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr,
                "Usage:\n"
                "  %s storm1\n"
                "  %s read <hex_addr_1k> <blocks> [out.bin]\n"
                "  %s diff <a.bin> <b.bin> <base_hex>\n",
                argv[0], argv[0], argv[0]);
        return 2;
    }
    if (!strcmp(argv[1], "diff")) {
        if (argc != 5) return 2;
        uint32_t base = (uint32_t)strtoul(argv[4], NULL, 0);
        return cmd_diff(argv[2], argv[3], base);
    }

    IOUSBInterfaceInterface300 **usb = NULL;
    UInt8 op = 0, ip = 0;
    if (!open_gm1(&usb, &op, &ip)) return 1;

    int rc = 1;
    if (!strcmp(argv[1], "storm1")) {
        rc = cmd_storm1(usb, op, ip);
    } else if (!strcmp(argv[1], "read") && argc >= 4) {
        uint32_t addr = (uint32_t)strtoul(argv[2], NULL, 0);
        unsigned blocks = (unsigned)strtoul(argv[3], NULL, 0);
        const char *out_path = argc >= 5 ? argv[4] : NULL;
        FILE *f = out_path ? fopen(out_path, "wb") : NULL;
        if (out_path && !f) {
            perror("fopen out");
        } else {
            rc = 0;
            uint8_t buf[BLOCK_BYTES];
            for (unsigned i = 0; i < blocks; ++i) {
                uint32_t cur = addr + i * BLOCK_BYTES;
                if (!read_block_1k(usb, op, ip, cur, buf)) {
                    rc = 1;
                    break;
                }
                if (f) {
                    if (fwrite(buf, 1, BLOCK_BYTES, f) != BLOCK_BYTES) {
                        rc = 1;
                        break;
                    }
                } else {
                    hexdump(cur, buf, BLOCK_BYTES);
                }
            }
            if (f) {
                fclose(f);
                if (rc == 0)
                    printf("Wrote %u bytes (0x%08x..0x%08x) to %s\n", blocks * BLOCK_BYTES, addr,
                           addr + blocks * BLOCK_BYTES, out_path);
            }
        }
    } else {
        fprintf(stderr, "Unknown command: %s\n", argv[1]);
        rc = 2;
    }

    (*usb)->USBInterfaceClose(usb);
    (*usb)->Release(usb);
    return rc;
}
