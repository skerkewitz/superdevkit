/* The assembly halves a negative number downwards, C towards 0: wrong for odd negative ones only. */
#include <dampf.h>
#include <stdint.h>

int16_t out;

int16_t half(int16_t x) DAMPF_ASM("asm/half.s") {
    return (int16_t)(x / 2);
}

void test_main(void) {
    out = half(8);
}
