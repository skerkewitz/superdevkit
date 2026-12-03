/* Regression (2026-11-29): the truth value of a signed comparison of a 16-bit value with a
 * constant, (a - b) <= 232 with a and b bytes, came out as the unsigned a - b >= 233. Since the
 * signed comparisons by subtraction (BranchSelection.bySubtraction), a comparison with a constant
 * whose value ranges rule out an overflow is decided by N after CMP; the value form read C after
 * it, as for the biased form it meant to keep. Found by the random loop programs
 * (RandomLoopProgram, seed 20786007). */
#include <stdint.h>

uint8_t a[8] = {159, 248, 81, 170, 91, 92, 181, 14};
uint16_t b[8] = {208, 81, 442, 559, 676, 793, 910, 1027};
int16_t le[8], lt[8], ge[8], gt[8];
uint8_t k;

void test_main(void)
{
    uint8_t i, j;
    for (i = 0; i < 8; i++) {
        for (j = 0; j < 8; j++) {
            k = j;
            /* a - b is an int from -255 to 255: no overflow against the constants */
            le[i] = (int16_t)(le[i] * 2 + ((a[i] - (uint8_t)b[k & 7]) <= 232));
            lt[i] = (int16_t)(lt[i] * 2 + ((a[i] - (uint8_t)b[k & 7]) < -20));
            ge[i] = (int16_t)(ge[i] * 2 + ((a[i] - (uint8_t)b[k & 7]) >= 17));
            gt[i] = (int16_t)(gt[i] * 2 + ((a[i] - (uint8_t)b[k & 7]) > -100));
        }
    }
}
