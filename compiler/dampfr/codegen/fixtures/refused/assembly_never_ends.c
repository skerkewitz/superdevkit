/* The loop waits for a bit that is never set when x is 0, whatever its comment says. */
#include <dampf.h>
#include <stdint.h>

uint16_t out;

uint16_t lowest(uint16_t x) DAMPF_ASM("asm/lowest.s") {
    uint16_t n = 0;
    while (n < 16 && !(x >> n & 1)) {
        n++;
    }
    return n;
}

void test_main(void) {
    out = lowest(4);
}
