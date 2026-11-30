/* Regression (2026-11-30): HighByteZero took every byte's place as zero-extended, but a byte
 * that only byte-wise code reads keeps whatever high byte its code left (Selection.maskResult):
 * here a[c] >> 15, truncated to a byte, is $FFFF in its place for a negative a[c]. A 16-bit EOR
 * with it was then believed to leave B at 0, and the byte counter's c += 2 after it went to 8
 * bits and was stored with that high byte, so the loop indexed and ended wrong. The predicate now
 * takes only the bytes the selection keeps clean. Found by the random loop programs
 * (RandomLoopProgram, seeds 20787012 and 20787028). */
#include <stdint.h>

uint16_t g = 31163;
uint8_t mix;
uint16_t b[32];
int16_t a[300];
uint8_t limit = 254;

void test_main(void)
{
    uint16_t i;
    uint8_t c;
    uint8_t m = limit;
    for (i = 0; i < 32; i++) {
        b[i] = (uint16_t)(i * 79 + 202);
    }
    for (i = 0; i < 300; i++) {
        a[i] = (int16_t)(i * 65 + 252);
    }
    for (c = 0; c < m; c += 2) {
        a[c] += (int16_t)(g >> ((b[c & 31] << (b[0] & 7)) & 15));
        mix ^= (uint8_t)((g == c) ^ (a[c] >> 15));
    }
}
