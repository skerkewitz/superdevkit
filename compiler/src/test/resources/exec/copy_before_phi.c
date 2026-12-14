#include <stdint.h>

/* A struct copy of 2 to 7 bytes (a loop of its own) at the end of a branch that gives a variable
   another value: the copy for the variable at the end of the block belongs to this way only. */

struct b2 { uint8_t v[2]; };
struct b5 { uint8_t v[5]; };
struct b7 { uint8_t v[7]; };

struct b2 from2 = { { 1, 2 } }, to2;
struct b5 from5 = { { 3, 4, 5, 6, 7 } }, to5[2];
struct b7 from7 = { { 8, 9, 10, 11, 12, 13, 14 } }, to7;
uint16_t words[4] = { 1000, 2000, 3000, 4001 };
uint8_t bytes[4] = { 1, 2, 1, 3 };
uint16_t sum2, sum5, sum7;

static uint16_t two(uint8_t i, uint16_t k)
{
    uint8_t q = i;

    if (bytes[i] == k) {
        q = (uint8_t)(words[i] ^ 2);
        to2 = from2;
    }
    return (uint16_t)(k + q);
}

static uint16_t five(uint8_t i, uint16_t k)
{
    uint8_t q = i;

    if (bytes[i] == k) {
        q = (uint8_t)(words[i] ^ 5);
        to5[i & 1] = from5;
    } else {
        from5.v[0]++;
    }
    return (uint16_t)(k + q);
}

static uint16_t seven(uint8_t i, uint16_t k)
{
    uint16_t q = k;

    if (bytes[i] != k) {
        q = (uint16_t)(words[i] + i);
        to7 = from7;
    }
    return (uint16_t)(q + i);
}

void test_main(void)
{
    uint8_t i;

    for (i = 0; i < 4; i++) {
        sum2 = (uint16_t)(sum2 * 3u + two(i, 1));
        sum5 = (uint16_t)(sum5 * 3u + five(i, 1));
        sum7 = (uint16_t)(sum7 * 3u + seven(i, 1));
    }
}
