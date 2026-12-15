/* The comment at the loop promises fewer rounds than it has. */
#include <dampf.h>
#include <stdint.h>

uint16_t out;

uint16_t bits(uint16_t x) DAMPF_ASM("asm/bits.s") {
    uint16_t n = 0;
    for (uint8_t i = 0; i < 16; i++) {
        n = (uint16_t)(n + (x & 1));
        x = (uint16_t)(x >> 1);
    }
    return n;
}

void test_main(void) {
    out = bits(0x1234);
}
