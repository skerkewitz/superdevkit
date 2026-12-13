/*
 * Arrays whose size comes from their initialiser: global, static and automatic ones, of zeros,
 * numbers, strings, structs and pointers, with several dimensions and with inner braces left out.
 * Each one that can be written is written to its end, and what was declared behind it is read
 * afterwards: an array that is too short takes its neighbour's bytes.
 *
 * The automatic arrays stay below 8 bytes: from 8 on, dampf copies their initial values from the
 * wrong bank (branch fix-rom-copy-bank), which is not what this test is about.
 */
#include <stdint.h>

struct point { uint8_t kind; int16_t x; };

uint8_t zeros[] = { 0, 0, 0, 0 };
uint8_t behind_zeros = 77;
uint16_t words[] = { 1, 2, 3, };
uint8_t behind_words = 78;
static const int16_t pairs[][2] = { { 1, -2 }, { 3 }, { 5, 6 } };
static const uint8_t flat[][3] = { 1, 2, 3, 4, 5, 6, 7 };
static const struct point points[] = { { 1, -300 }, { 2 }, { 3, 400 } };
static const struct point run[] = { 1, 10, 2, 20, 3, 30, 4 };
static const char text[] = "size";
static const char high[] = "\xe9\xff!";
static const char *const names[] = { "a", "bc", "def" };
extern uint8_t later[];

uint16_t sizes[20];
uint16_t sums[8];
uint8_t behind[8];
uint8_t copies[10];
int16_t scalar;

static uint8_t from_later(void)
{
    return later[2];
}

uint8_t later[] = { 9, 8, 7 };

static void static_arrays(uint8_t step)
{
    static uint8_t a[] = { 0, 0, 0 };
    static uint8_t after_a = 11;
    static uint16_t w[] = { 5, 6, 7, 8, 9 };
    static uint8_t after_w = 12;
    static struct point p[] = { { 1, 2 }, { 3, 4 } };
    static uint8_t after_p = 13;
    static char s[] = "text";
    static uint8_t after_s = 14;
    uint8_t i;

    sizes[0] = sizeof a;
    sizes[1] = sizeof w;
    sizes[2] = sizeof p / sizeof p[0];
    sizes[3] = sizeof s;
    for (i = 0; i < 3; i++) {
        a[i] = (uint8_t)(a[i] + step + i);
    }
    for (i = 0; i < 5; i++) {
        w[i] = (uint16_t)(w[i] * step);
    }
    p[0].kind = 200;
    p[1].x = (int16_t)(p[1].x + step);
    s[4] = 'X';
    behind[0] = after_a;
    behind[1] = after_w;
    behind[2] = after_p;
    behind[3] = after_s;
    sums[0] = (uint16_t)(a[0] + a[1] + a[2]);
    sums[1] = (uint16_t)(w[0] + w[4]);
    sums[2] = (uint16_t)(p[0].kind + p[1].kind + p[1].x);
    copies[0] = (uint8_t)s[0];
    copies[1] = (uint8_t)s[4];
}

static void automatic_arrays(uint8_t n)
{
    uint8_t before = 21;
    uint8_t a[] = { 1, 2, 3, 4, 5 };
    uint8_t between = 22;
    uint8_t grid[][2] = { { 1, 2 }, { 3, 4 }, { 5 } };
    struct point p[] = { { 7, -7 }, { 8, -8 } };
    char s[] = "ab" "cd";
    uint8_t after = 23;
    int16_t one = { -5 };
    uint8_t i;

    sizes[4] = sizeof a;
    sizes[5] = sizeof grid / sizeof grid[0];
    sizes[6] = sizeof p / sizeof p[0];
    sizes[7] = sizeof s;
    for (i = 0; i < 5; i++) {
        a[i] = (uint8_t)(a[i] * n);
    }
    grid[2][1] = (uint8_t)(grid[2][0] + n);
    p[1].x = (int16_t)(p[1].x - p[0].x);
    s[4] = 'Z';
    behind[4] = before;
    behind[5] = between;
    behind[6] = after;
    sums[3] = (uint16_t)(a[0] + a[1] + a[2] + a[3] + a[4]);
    sums[4] = (uint16_t)(grid[0][0] + grid[0][1] + grid[1][0] + grid[1][1] + grid[2][0] + grid[2][1]);
    sums[5] = (uint16_t)(p[0].kind + p[1].kind + p[1].x);
    copies[2] = (uint8_t)s[3];
    copies[3] = (uint8_t)s[4];
    scalar = one;
}

void test_main(void)
{
    uint8_t i;

    sizes[8] = sizeof zeros;
    sizes[9] = sizeof words;
    sizes[10] = sizeof pairs;
    sizes[11] = sizeof flat;
    sizes[12] = sizeof points / sizeof points[0];
    sizes[13] = sizeof run / sizeof run[0];
    sizes[14] = sizeof text;
    sizes[15] = sizeof names / sizeof names[0];
    sizes[16] = sizeof later;
    sizes[17] = sizeof high;

    for (i = 0; i < sizeof zeros; i++) {
        zeros[i] = (uint8_t)(zeros[i] + 3);
    }
    for (i = 0; i < 3; i++) {
        words[i] = (uint16_t)(words[i] * 1000);
    }
    behind[7] = (uint8_t)(behind_zeros + behind_words);
    for (i = 0; i < 2; i++) {
        static_arrays((uint8_t)(i + 2));
    }
    automatic_arrays(3);
    automatic_arrays(4);
    for (i = 0; i < 3; i++) {
        sums[6] = (uint16_t)(sums[6] + pairs[i][0] * 10 + pairs[i][1] + points[i].x + run[i].x);
        sums[7] = (uint16_t)(sums[7] + flat[i][0] * 100 + flat[i][2] + (uint8_t)names[i][i]);
    }
    copies[4] = (uint8_t)text[3];
    copies[5] = (uint8_t)text[4];
    copies[6] = from_later();
    copies[7] = (uint8_t)high[0];
    copies[8] = (uint8_t)high[2];
    copies[9] = run[3].kind;
}
