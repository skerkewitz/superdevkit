/* C23 binary integer literals: 0b... writes bit patterns the way hardware manuals do. Used in
 * initializers, cast expressions and masks; each observable global holds the result of a
 * bitwise operation driven by binary constants. */
#include <stdint.h>

static const uint8_t MASK_HI = 0b11110000;
static const uint8_t MASK_LO = 0b00001111;

uint8_t pattern_a = 0b10101010;
uint8_t pattern_b = 0b01010101;
uint8_t combined;
uint8_t masked_hi;
uint8_t masked_lo;
uint16_t wide = 0b0000000111111111;        /* 0x01FF */
uint16_t wide_shifted;

void test_main(void)
{
    combined = (uint8_t)(pattern_a | pattern_b);
    masked_hi = (uint8_t)(pattern_a & MASK_HI);
    masked_lo = (uint8_t)(pattern_a & MASK_LO);
    wide_shifted = (uint16_t)(wide >> 0b0100);     /* 0x01FF >> 4 = 0x001F */
}
