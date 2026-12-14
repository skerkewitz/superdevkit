/* C11 _Generic: picks an expression by the type of the controlling operand, at compile time.
 * The controlling expression is not evaluated at run time; only its type matters. The macros
 * below dispatch on uint8_t, uint16_t and uint8_t *; the default branch catches anything
 * else. Each code lands in a u8 global so PC and SNES compare equal.
 *
 * Exact type matching: no implicit conversions during the match, as in the C spec. A plain
 * signed/unsigned integer literal is 32-bit int by default, so the default branch catches
 * int32_t here. */
#include <stdint.h>

#define TYPE_CODE(x) _Generic((x),      \
    uint8_t:   (uint8_t)1,              \
    uint16_t:  (uint8_t)2,              \
    uint8_t *: (uint8_t)10,             \
    default:   (uint8_t)99)

static uint8_t target;

uint8_t code_u8;
uint8_t code_u16;
uint8_t code_ptr;
uint8_t code_default;

/* _Generic that picks a plain value: dispatch on type to return different u8 constants */
#define WIDTH(x) _Generic((x),  \
    uint8_t:  (uint8_t)1,       \
    int8_t:   (uint8_t)1,       \
    uint16_t: (uint8_t)2,       \
    int16_t:  (uint8_t)2,       \
    uint32_t: (uint8_t)4,       \
    int32_t:  (uint8_t)4)

uint8_t w_u8;
uint8_t w_i16;
uint8_t w_u32;

void test_main(void)
{
    uint8_t   a = 5;
    uint16_t  b = 100;
    uint8_t  *p = &target;
    int32_t   c = 0;

    code_u8 = TYPE_CODE(a);
    code_u16 = TYPE_CODE(b);
    code_ptr = TYPE_CODE(p);
    code_default = TYPE_CODE(c);

    uint8_t  x = 0;
    int16_t  y = 0;
    uint32_t z = 0;
    w_u8 = WIDTH(x);
    w_i16 = WIDTH(y);
    w_u32 = WIDTH(z);
}
