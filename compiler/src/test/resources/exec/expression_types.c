/*
 * The type of an expression that is never evaluated or only picked by its type: sizeof, typeof and
 * _Generic of sums, products, shifts, conditions, enumerators and pointer arithmetic. And lvalues
 * with side effects, which ++ and op= evaluate once. And enum values given to integers.
 */
#include <stdint.h>

#define KIND(x) _Generic((x), uint8_t: 1, int16_t: 2, int32_t: 3, uint32_t: 4, uint8_t *: 5, default: 6)

enum mode { IDLE, WALK, JUMP };

uint8_t kinds[14];
uint8_t sizes[10];
int32_t wide[6];
uint16_t words[4] = { 10, 20, 30, 40 };
uint8_t calls;
uint16_t stepped[6];
enum mode mode = WALK;
uint8_t small[4];
int32_t apart;

static uint8_t next(void)
{
    calls++;
    return calls;
}

static uint16_t *word(void)
{
    return &words[next() & 3];
}

static uint8_t same(uint8_t n)
{
    return n;
}

void test_main(void)
{
    uint8_t b = 250;
    int16_t s = -5;
    uint32_t u = 7;
    uint16_t w = 65535;
    uint8_t *p = &b;
    uint16_t *q = words;

    kinds[0] = KIND(b);
    kinds[1] = KIND(b + b);
    kinds[2] = KIND(s * u);
    kinds[3] = KIND(-b);
    kinds[4] = KIND(u >> 1);
    kinds[5] = KIND(b << u);
    kinds[6] = KIND(b ? s : u);
    kinds[7] = KIND(p + 1);
    kinds[8] = KIND(p == 0);
    kinds[9] = KIND(WALK);
    kinds[10] = KIND(+w);
    kinds[11] = KIND((uint8_t)(b + 1));
    kinds[12] = KIND(!u);
    kinds[13] = KIND(0x80000000);

    sizes[0] = sizeof(b + b);
    sizes[1] = sizeof JUMP;
    sizes[2] = sizeof(b ? b : b);
    sizes[3] = sizeof words[next()];
    sizes[4] = sizeof "four";
    sizes[5] = sizeof(typeof(w));
    sizes[6] = sizeof(-s);

    {
        typeof(b + b) sum = b + b;
        typeof(u - 8) below = u - 8;
        wide[0] = sum;
        wide[1] = below > 100;
        wide[2] = +w + 1;
        wide[3] = 2[words];
        wide[4] = (int32_t)(0x80000000 >> 4);
        wide[5] = *(1 + q);
    }

    words[next()]++;
    words[next()] += 5;
    --words[next()];
    stepped[0] = calls;
    stepped[1] = *q++;
    stepped[2] = ++*q;
    (*q++)++;
    stepped[3] = *q;
    *q++ -= 3;
    stepped[4] = (uint16_t)(q - words);
    stepped[5] = ++words[next() - 4];

    small[0] = mode;
    small[1] = same(mode);
    small[2] = (enum mode)JUMP && b;
    if ((enum mode)WALK) small[3] = 9;
    apart = word() - words;
}
