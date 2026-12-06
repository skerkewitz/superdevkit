/* C23 [[nodiscard]]: calling the function and dropping the result is an error. The test here
 * uses the result, so dampf and clang both accept it and the observed values agree. A failing
 * variant is checked at the AstBuilder level (negative compile test). */
#include <stdint.h>

[[nodiscard]] static uint8_t must_use(uint8_t x)
{
    return (uint8_t)(x + 1);
}

[[nodiscard]] static uint16_t must_use_wide(uint16_t x)
{
    return (uint16_t)(x * 3);
}

uint8_t  r_byte;
uint16_t r_wide;
uint8_t  r_cond;

void test_main(void)
{
    r_byte = must_use(10);
    r_wide = must_use_wide(100);
    r_cond = (uint8_t)(must_use(5) + must_use(7));
}
