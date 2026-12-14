/* The assembly clears one byte more than C does: the first one of the next variable. The array
 * behind a pointer is in the part of bank $7F that the check fills. */
#include <dampf.h>
#include <stdint.h>

uint8_t small[3], next[20];
uint16_t used = 7;

void clear(uint8_t *p, uint8_t value) DAMPF_ASM("asm/clear.s") {
    small[0] = small[1] = small[2] = value;
    p[0] = value;
    next[19] = (uint8_t)used;
}

void test_main(void) {
    clear(next, 1);
}
