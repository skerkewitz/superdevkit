/*
 * Loops that step the counter before they use it as an index. Induction makes the index i - 1 (or
 * i + 1) a variable of its own and moves the loop's test to it, and for a byte counter it must
 * compute that index in 16 bits where the loop itself never has it: at the bound (i != 0: the
 * index there is -1, in a byte it would be 255) and at a start for which no round runs. Each loop
 * runs with the starts and bounds of starts[] and bounds[], which the compiler does not know:
 * 0, 1, 2, 12 and 255 rounds. The loops on recs130 to recs300 have elements for which 255 times
 * the size passes 32,767 or 65,535; wraps_up and wraps_down want the index to wrap in its byte.
 * past_127 and down_signed have byte counters on both sides of 127, compared as int (dampfr-mir
 * took their values for signed bytes).
 */
#include <stdint.h>

struct rec130 {
    uint8_t v;
    uint8_t pad[129];
};

struct rec200 {
    uint8_t v;
    uint8_t pad[199];
};

struct rec300 {
    uint8_t v;
    uint8_t pad[299];
};

uint16_t words[260];
uint8_t bytes[260];
const struct rec130 recs130[40] = {
    {130, {0}}, {167, {0}}, {204, {0}}, {241, {0}}, {22, {0}}, {59, {0}}, {96, {0}}, {133, {0}},
    {170, {0}}, {207, {0}}, {244, {0}}, {25, {0}}, {62, {0}}, {99, {0}}, {136, {0}}, {173, {0}},
    {210, {0}}, {247, {0}}, {28, {0}}, {65, {0}}, {102, {0}}, {139, {0}}, {176, {0}}, {213, {0}},
    {250, {0}}, {31, {0}}, {68, {0}}, {105, {0}}, {142, {0}}, {179, {0}}, {216, {0}}, {253, {0}},
    {34, {0}}, {71, {0}}, {108, {0}}, {145, {0}}, {182, {0}}, {219, {0}}, {0, {0}}, {37, {0}}
};
const struct rec200 recs200[40] = {
    {200, {0}}, {237, {0}}, {18, {0}}, {55, {0}}, {92, {0}}, {129, {0}}, {166, {0}}, {203, {0}},
    {240, {0}}, {21, {0}}, {58, {0}}, {95, {0}}, {132, {0}}, {169, {0}}, {206, {0}}, {243, {0}},
    {24, {0}}, {61, {0}}, {98, {0}}, {135, {0}}, {172, {0}}, {209, {0}}, {246, {0}}, {27, {0}},
    {64, {0}}, {101, {0}}, {138, {0}}, {175, {0}}, {212, {0}}, {249, {0}}, {30, {0}}, {67, {0}},
    {104, {0}}, {141, {0}}, {178, {0}}, {215, {0}}, {252, {0}}, {33, {0}}, {70, {0}}, {107, {0}}
};
const struct rec300 recs300[40] = {
    {44, {0}}, {81, {0}}, {118, {0}}, {155, {0}}, {192, {0}}, {229, {0}}, {10, {0}}, {47, {0}},
    {84, {0}}, {121, {0}}, {158, {0}}, {195, {0}}, {232, {0}}, {13, {0}}, {50, {0}}, {87, {0}},
    {124, {0}}, {161, {0}}, {198, {0}}, {235, {0}}, {16, {0}}, {53, {0}}, {90, {0}}, {127, {0}},
    {164, {0}}, {201, {0}}, {238, {0}}, {19, {0}}, {56, {0}}, {93, {0}}, {130, {0}}, {167, {0}},
    {204, {0}}, {241, {0}}, {22, {0}}, {59, {0}}, {96, {0}}, {133, {0}}, {170, {0}}, {207, {0}}
};

uint8_t starts[8] = {0, 1, 2, 12, 39, 254, 255, 255};
uint8_t bounds[8] = {0, 0, 1, 3, 0, 254, 255, 254};

uint16_t r_down_ne[8];
static uint16_t down_ne(uint8_t n)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i != 0) {
        i--;
        s = (uint16_t)(s + words[i]);
    }
    return s;
}

uint16_t r_down_gt[8];
static uint16_t down_gt(uint8_t n)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i > 0) {
        i--;
        s = (uint16_t)(s + words[i]);
    }
    return s;
}

uint16_t r_down_ge1[8];
static uint16_t down_ge1(uint8_t n)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i >= 1) {
        i--;
        s = (uint16_t)(s + words[i]);
    }
    return s;
}

uint16_t r_down_bytes[8];
static uint16_t down_bytes(uint8_t n)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i != 0) {
        i--;
        s = (uint16_t)(s + bytes[i]);
    }
    return s;
}

uint16_t r_down_do[8];
static uint16_t down_do(uint8_t n)
{
    uint16_t s = 0;
    uint8_t i = n;
    if (n != 0) {
        do {
            i--;
            s = (uint16_t)(s + words[i]);
        } while (i != 0);
    }
    return s;
}

uint16_t r_down_for[8];
static uint16_t down_for(uint8_t n)
{
    uint16_t s = 0;
    uint8_t i = n;
    for (; i != 0; i--) {
        s = (uint16_t)(s + words[(uint8_t)(i - 1)]);
    }
    return s;
}

uint16_t r_down_to_5[8];
static uint16_t down_to_5(uint8_t n)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i > 5) {
        i--;
        s = (uint16_t)(s + words[i]);
    }
    return s;
}

uint16_t r_down_to_m[8];
static uint16_t down_to_m(uint8_t n, uint8_t m)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i > m) {
        i--;
        s = (uint16_t)(s + words[i]);
    }
    return s;
}

uint16_t r_down_by_3[8];
static uint16_t down_by_3(uint8_t n)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i >= 3) {
        i = (uint8_t)(i - 3);
        s = (uint16_t)(s + words[i]);
    }
    return s;
}

uint16_t r_down_twice[8];
static uint16_t down_twice(uint8_t n)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i > 1) {
        i--;
        s = (uint16_t)(s + words[i]);
        i--;
        s = (uint16_t)(s + bytes[i]);
    }
    return s;
}

uint16_t r_down_both[8];
static uint16_t down_both(uint8_t n)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i != 0) {
        s = (uint16_t)(s + words[i]);
        i--;
        s = (uint16_t)(s + bytes[i]);
    }
    return s;
}

uint16_t r_down_break[8];
static uint16_t down_break(uint8_t n)
{
    uint16_t s = 0;
    uint8_t i = n;
    for (;;) {
        s = (uint16_t)(s + words[i + 3]);
        if (i == 0) {
            break;
        }
        i--;
        s = (uint16_t)(s + words[i]);
    }
    return s;
}

uint16_t r_signed_ne[8];
static uint16_t signed_ne(uint8_t n)
{
    uint16_t s = 0;
    int8_t i = (int8_t)(n & 127);
    while (i != 0) {
        i--;
        s = (uint16_t)(s + words[(uint8_t)i]);
    }
    return s;
}

uint16_t r_up_ne_255[8];
static uint16_t up_ne_255(uint8_t n)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i != 255) {
        i++;
        s = (uint16_t)(s + words[i]);
    }
    return s;
}

uint16_t r_up_lt_m[8];
static uint16_t up_lt_m(uint8_t n, uint8_t m)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i < m) {
        i++;
        s = (uint16_t)(s + words[i]);
    }
    return s;
}

uint16_t r_up_by_2[8];
static uint16_t up_by_2(uint8_t n)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i < 100) {
        i = (uint8_t)(i + 2);
        s = (uint16_t)(s + words[i]);
    }
    return s;
}

uint16_t r_wraps_up[8];
static uint16_t wraps_up(uint8_t n)
{
    uint16_t s = 0;
    uint8_t i = 0;
    for (; i < n; i++) {
        s = (uint16_t)(s + words[(uint8_t)(i - 1)]);
    }
    return s;
}

uint16_t r_wraps_down[8];
static uint16_t wraps_down(uint8_t n)
{
    uint16_t s = 0;
    uint8_t i = n;
    do {
        i--;
        s = (uint16_t)(s + words[i]);
    } while (i != 250);
    return s;
}

/* At most 39 as an index: called with larger starts only where no round runs. */
uint16_t r_down_130[8];
static uint16_t down_130(uint8_t n, uint8_t m)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i > m) {
        i--;
        s = (uint16_t)(s + recs130[i].v);
    }
    return s;
}

uint16_t r_up_130[8];
static uint16_t up_130(uint8_t n, uint8_t m)
{
    uint16_t s = 0;
    uint8_t i = m;
    while (i < n) {
        i++;
        s = (uint16_t)(s + recs130[i].v);
    }
    return s;
}

uint16_t r_down_200[8];
static uint16_t down_200(uint8_t n, uint8_t m)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i > m) {
        i--;
        s = (uint16_t)(s + recs200[i].v);
    }
    return s;
}

uint16_t r_up_200[8];
static uint16_t up_200(uint8_t n, uint8_t m)
{
    uint16_t s = 0;
    uint8_t i = m;
    while (i < n) {
        i++;
        s = (uint16_t)(s + recs200[i].v);
    }
    return s;
}

uint16_t r_down_300[8];
static uint16_t down_300(uint8_t n, uint8_t m)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i > m) {
        i--;
        s = (uint16_t)(s + recs300[i].v);
    }
    return s;
}

uint16_t r_up_300[8];
static uint16_t up_300(uint8_t n, uint8_t m)
{
    uint16_t s = 0;
    uint8_t i = m;
    while (i < n) {
        i++;
        s = (uint16_t)(s + recs300[i].v);
    }
    return s;
}

uint16_t r_past_127;
static uint16_t past_127(void)
{
    uint16_t s = 0;
    for (uint8_t y = 120; y < 140; y += 20) {
        for (uint8_t x = y; x < y + 20; x++) {
            s = (uint16_t)(s * 3u + words[x]);
        }
    }
    return s;
}

uint16_t r_down_signed[2];
static uint16_t down_signed(uint8_t n, int8_t m)
{
    uint16_t s = 0;
    uint8_t i = n;
    while (i >= m) {
        s = (uint16_t)(s + words[i]);
        i--;
    }
    return s;
}

uint16_t r_known;
uint16_t r_rows;

/* The calls in groups, each too large to be inlined at its two call sites: one function with
 * all the loops would take the compiler long. */
static void group0(uint8_t t)
{
    uint8_t n = starts[t];
    r_down_ne[t] = down_ne(n);
    r_down_gt[t] = down_gt(n);
    r_down_ge1[t] = down_ge1(n);
    r_down_bytes[t] = down_bytes(n);
    r_down_do[t] = down_do(n);
    r_down_for[t] = down_for(n);
}

static void group1(uint8_t t)
{
    uint8_t n = starts[t];
    uint8_t m = bounds[t];
    r_down_to_5[t] = down_to_5(n);
    r_down_to_m[t] = down_to_m(n, m);
    r_down_by_3[t] = down_by_3(n);
    r_down_twice[t] = down_twice(n);
    r_down_both[t] = down_both(n);
    r_down_break[t] = down_break(n);
}

static void group2(uint8_t t)
{
    uint8_t n = starts[t];
    uint8_t m = bounds[t];
    r_signed_ne[t] = signed_ne(n);
    r_up_ne_255[t] = up_ne_255(n);
    r_up_lt_m[t] = up_lt_m(n, m);
    r_up_by_2[t] = up_by_2(n);
    r_wraps_up[t] = wraps_up(n);
    r_wraps_down[t] = wraps_down(n);
}

static void records(uint8_t t)
{
    uint8_t n = starts[t];
    uint8_t m = bounds[t];
    if (n > 39) {
        m = n; /* no round, from a start whose offset passes 32,767 or 65,535 */
    }
    r_down_130[t] = down_130(n, m);
    r_up_130[t] = up_130(n, m);
    r_down_200[t] = down_200(n, m);
    r_up_200[t] = up_200(n, m);
    r_down_300[t] = down_300(n, m);
    r_up_300[t] = up_300(n, m);
}

void test_main(void)
{
    for (uint16_t k = 0; k < 260; k++) {
        words[k] = (uint16_t)(k * 263u + 7u);
        bytes[k] = (uint8_t)(k * 29u + 3u);
    }
    for (uint8_t t = 0; t < 8; t += 2) {
        group0(t);
        group0((uint8_t)(t + 1));
        group1(t);
        group1((uint8_t)(t + 1));
        group2(t);
        group2((uint8_t)(t + 1));
        records(t);
        records((uint8_t)(t + 1));
    }
    r_past_127 = past_127();
    r_down_signed[0] = down_signed(200, 1);
    r_down_signed[1] = down_signed(254, 12);
    /* the count is known */
    uint8_t i = 12;
    while (i != 0) {
        i--;
        r_known = (uint16_t)(r_known + words[i]);
    }
    /* nested: both loops step first */
    uint8_t y = starts[3];
    while (y != 0) {
        y--;
        uint8_t x = starts[y & 3u];
        while (x != 0) {
            x--;
            r_rows = (uint16_t)(r_rows * 3u + words[x] + bytes[y]);
        }
    }
}
