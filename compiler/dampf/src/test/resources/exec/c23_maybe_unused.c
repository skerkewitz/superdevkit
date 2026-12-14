/* C23 [[maybe_unused]]: silences the "unused parameter" / "unused variable" error that
 * dampf now raises for a declared local or parameter that is never read. The test here
 * declares a function with an unused parameter (marked to silence) and an unused local in
 * test_main itself, then uses other variables normally; both sides agree on the observed
 * values. */
#include <stdint.h>

/* a parameter the body ignores: marked so the check does not complain */
static uint8_t only_one([[maybe_unused]] uint8_t ignored, uint8_t used)
{
    return (uint8_t)(used + 1);
}

uint8_t r_only;
uint8_t r_used;

void test_main(void)
{
    /* a local that is never read: marked to silence */
    [[maybe_unused]] uint8_t scratch = 99;

    uint8_t x = 10;
    r_only = only_one(55, x);
    r_used = (uint8_t)(x + 1);
}
