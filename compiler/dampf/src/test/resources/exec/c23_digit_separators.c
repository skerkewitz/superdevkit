/* C23 digit separators: a single quote between digits in an integer literal, with no effect
 * on the value. Covers decimal, hexadecimal, binary and the unsigned suffix. */
#include <stdint.h>

static const uint32_t MILLION   = 1'000'000;
static const uint32_t HEX_MASK  = 0xFF'FF'FF'FF;
static const uint8_t  BIT_MASK  = 0b1010'1010;
static const uint16_t WIDE_MASK = 0b0000'0001'1111'1111;

uint32_t r_million;
uint32_t r_hex;
uint8_t  r_bits;
uint16_t r_wide;
uint32_t r_unsigned;
uint16_t r_sum;

void test_main(void)
{
    r_million = MILLION;
    r_hex = HEX_MASK;
    r_bits = BIT_MASK;
    r_wide = WIDE_MASK;
    r_unsigned = 4'000'000'000u;
    r_sum = (uint16_t)(0x12'34 + 0b0001'0010'0011'0100);  /* 0x1234 + 0x1234 = 0x2468 */
}
