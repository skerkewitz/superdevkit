/* C23 typeof / typeof_unqual: the type is read from the operand (an expression or a type
 * name). The operand is not evaluated at run time; only its type is used. dampf's Type does
 * not carry const, so typeof and typeof_unqual give the same result for non-pointer operands;
 * they are accepted and tested below as separate spellings. */
#include <stdint.h>

static uint16_t ref_u16;
static uint8_t  ref_u8;
static int16_t  ref_i16;

typeof(ref_u16) copy_a;                /* uint16_t */
typeof_unqual(uint16_t) copy_b;        /* uint16_t */
typeof(ref_u8)  copy_c;                /* uint8_t */
typeof(ref_i16) copy_d;                /* int16_t */

uint16_t r_a;
uint16_t r_b;
uint8_t  r_c;
int16_t  r_d;
uint8_t  r_u16_size;
uint16_t r_sum;

void test_main(void)
{
    copy_a = 0x1234;
    copy_b = 0x5678;
    copy_c = 99;
    copy_d = -42;

    typeof(ref_u16) local_u16 = 0x2222;
    typeof_unqual(uint8_t) local_u8 = 7;

    r_a = copy_a;
    r_b = copy_b;
    r_c = copy_c;
    r_d = copy_d;
    r_u16_size = (uint8_t)sizeof(typeof(ref_u16));
    r_sum = (uint16_t)(local_u16 + local_u8);
}
