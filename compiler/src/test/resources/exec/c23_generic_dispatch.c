/* C23 _Generic in a call position: _Generic(x, T: f_T, ...)(x) picks the matching function
 * at compile time and calls it. dampf resolves the pick in the front end — no function
 * pointer is ever formed. */
#include <stdint.h>

static int16_t abs_i16(int16_t x) { return x < 0 ? (int16_t)-x : x; }
static int32_t abs_i32(int32_t x) { return x < 0 ? -x : x; }
static uint16_t abs_u16(uint16_t x) { return x; }   /* trivial, demonstrates type dispatch */

#define ABS(x) _Generic((x),                                                  \
    int16_t:  abs_i16,                                                        \
    int32_t:  abs_i32,                                                        \
    uint16_t: abs_u16)(x)

int16_t  r_short;
int32_t  r_long;
uint16_t r_unsigned;

void test_main(void)
{
    r_short = ABS((int16_t)-42);
    r_long = ABS((int32_t)-1234567);
    r_unsigned = ABS((uint16_t)999);
}
