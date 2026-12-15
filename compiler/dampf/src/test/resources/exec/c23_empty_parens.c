/* C23: an empty parameter list f() means f(void) — a prototype of a function that takes no
 * arguments. In C99 and earlier it meant "unspecified K&R-style parameters". dampf accepts
 * the C23 meaning, so declarations, definitions and calls all agree. */
#include <stdint.h>

/* definitions with () — no parameters */
static uint8_t get_seven()
{
    return 7;
}

static int16_t get_meaning()
{
    return 42;
}

/* a prototype with () followed by a definition using () */
static uint16_t get_wide();
static uint16_t get_wide()
{
    return 0xBEEF;
}

/* a function that calls the () functions */
static uint16_t combine()
{
    return (uint16_t)((uint16_t)get_seven() + (uint16_t)get_meaning() + get_wide());
}

uint8_t  r_seven;
int16_t  r_meaning;
uint16_t r_wide;
uint16_t r_combine;

void test_main(void)
{
    r_seven = get_seven();
    r_meaning = get_meaning();
    r_wide = get_wide();
    r_combine = combine();
}
