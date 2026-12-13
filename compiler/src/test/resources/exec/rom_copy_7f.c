/*
 * Structs copied where the variables need both banks of WRAM: far and far_big are the largest
 * objects, so they lie in bank $7F, the others in $7E, the constant tables in ROM. Every pair of
 * a source and a destination, in sizes below and above 8 bytes, at an index known at compile time
 * and at one that is not. A copy into $7F must leave the data bank at $7E: the variables read and
 * written after it are near ones.
 */
#include <stdint.h>

struct b7 { uint8_t v[7]; };
struct row { uint16_t v[6]; };

static const struct row rows[3] = {{{1, 2, 3, 4, 5, 6}}, {{11, 12, 13, 14, 15, 16}}, {{21, 22, 23, 24, 25, 26}}};
static const struct b7 sevens[2] = {{{1, 2, 3, 4, 5, 6, 7}}, {{11, 12, 13, 14, 15, 16, 17}}};

uint8_t one = 1;
uint16_t two_thousand = 2000;

struct row from_rom, from_far, from_far_at, from_far_far, from_local;
struct b7 seven_from_far;
uint16_t near_count;

void test_main(void)
{
    static struct row far[2600];              /* 31,200 bytes */
    static uint8_t far_big[29000];
    static uint8_t near[26000];
    static struct b7 near_seven;

    near[25999] = 3;
    far_big[28999] = 4;

    /* ROM to $7F */
    far[5] = rows[1];
    near_count++;
    far[two_thousand] = rows[one + 1];
    near_count++;

    /* $7F to $7F */
    far[6] = far[5];
    far[one] = far[two_thousand];
    near_count++;

    /* $7F and ROM to $7E */
    from_rom = rows[one];
    from_far = far[5];
    from_far_at = far[two_thousand];
    from_far_far = far[one];
    near_count++;

    /* $7E to $7F and back, through a frame */
    {
        struct row local;
        local = rows[2];
        local.v[one] = 777;
        far[2599] = local;
        local = far[6];
        local.v[0]++;
        from_local = far[2599];
        near_count = (uint16_t)(near_count + local.v[0] + local.v[5]);
    }
    near_seven = sevens[one];
    *(struct b7 *)&far_big[100] = near_seven;
    seven_from_far = *(struct b7 *)&far_big[100];
    near_count = (uint16_t)(near_count + near[25999] + far_big[28999]);
}
