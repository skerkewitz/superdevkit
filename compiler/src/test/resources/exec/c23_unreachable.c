/* C23 unreachable(): the programmer promises execution does not reach this point. dampf
 * lowers it to an MIR unreachable terminator; clang on the PC uses __builtin_unreachable()
 * through dampf.h. Both treat reaching it as undefined behaviour, so a test that reaches it
 * would fail under UBSan; this test calls only the branches that return. */
#include <stdint.h>
#include <dampf.h>

/* an exhaustive switch where the default is impossible */
static uint8_t width(uint8_t kind)
{
    switch (kind) {
        case 0: return 1;
        case 1: return 2;
        case 2: return 4;
    }
    unreachable();
}

/* unreachable() after an if that always returns */
static uint16_t squared(uint16_t x)
{
    if (x < 256) {
        return (uint16_t)(x * x);
    }
    if (x < 65535) {
        return 0xFFFF;
    }
    unreachable();
}

uint8_t  r_width_0;
uint8_t  r_width_1;
uint8_t  r_width_2;
uint16_t r_squared_7;
uint16_t r_squared_mid;

void test_main(void)
{
    r_width_0 = width(0);
    r_width_1 = width(1);
    r_width_2 = width(2);
    r_squared_7 = squared(7);           /* 49 */
    r_squared_mid = squared(1000);      /* 0xFFFF */
}
