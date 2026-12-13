/* Regression (2026-12-13): a store put at one blank line of the listing went to all of them.
 * The register choice keeps w in X inside the loop and stores it where the loop is left. After
 * the first round it took the code after the struct copy for code outside the loop; that code
 * starts with the blank line before its C line, and all blank lines of a function were one
 * object, which the choice looked up. So STX w also stood before every other C line, with
 * something else in X, and the sum at the end read the last of them: 90 instead of 109. */
#include <stdint.h>

struct Triple { uint16_t a; uint16_t b; uint16_t c; };

struct Triple from[8];
struct Triple to[8];
uint16_t in[16];
uint16_t out[16];
uint16_t sum;

static void copy_in_loop(const struct Triple *p, struct Triple *q)
{
    uint16_t i;
    uint16_t x = 76;
    uint16_t y = 4;
    uint16_t z = 4;
    uint16_t w = 31;
    i = 8;
    while (i) {
        w = in[z & 15];
        *q = *p;
        out[w & 7] = z;
        i--;
    }
    sum += x;
    sum += y;
    sum += w;
}

void test_main(void)
{
    uint16_t i;
    for (i = 0; i < 16; i++) {
        in[i] = (uint16_t)(i * 7 + 1);
    }
    from[1].a = 11;
    from[1].b = 22;
    from[1].c = 33;
    copy_in_loop(&from[1], &to[4]);
}
