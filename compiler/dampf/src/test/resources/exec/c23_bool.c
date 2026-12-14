/* C23 keywords: bool, true, false. In C23 these are reserved keywords; no <stdbool.h> include
 * is needed. dampf represents bool with the same storage as uint8_t (1 byte unsigned, values
 * 0 or 1), which is what clang on the PC does too. Values stored, passed through a function
 * and compared; the results agree on PC and SNES. */
#include <stdint.h>

bool flag_true;
bool flag_false;
uint8_t as_u8_true;
uint8_t as_u8_false;
uint8_t as_u8_from_cmp;

static bool is_positive(int16_t x)
{
    return x > 0;
}

void test_main(void)
{
    flag_true = true;
    flag_false = false;
    as_u8_true = (uint8_t)is_positive(5);
    as_u8_false = (uint8_t)is_positive(-3);
    bool local = (int16_t)42 < (int16_t)100;
    as_u8_from_cmp = (uint8_t)local;
}
