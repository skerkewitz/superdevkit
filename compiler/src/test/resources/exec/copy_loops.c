#include <stdint.h>

/* Struct copies of 8 bytes and more (a block move, which needs A, X and Y) in loops whose counter
   indexes an array: the counter cannot stay in X. Copies of 7 bytes are a loop of their own. */

struct b7 { uint8_t v[7]; };
struct b8 { uint8_t v[8]; };
struct b40 { uint8_t v[40]; };

static const struct b8 rom8[3] = { { { 1, 2, 3, 4, 5, 6, 7, 8 } }, { { 11, 12, 13, 14, 15, 16, 17, 18 } }, { { 21, 22, 23, 24, 25, 26, 27, 28 } } };
struct b7 a7 = { { 1, 2, 3, 4, 5, 6, 7 } }, b7;
struct b8 a8 = { { 31, 32, 33, 34, 35, 36, 37, 38 } }, b8, many[10];
struct b40 a40 = { { 41, 42, 43 } }, b40;
uint8_t bytes[10] = { 3, 1, 4, 1, 5, 9, 2, 6, 5, 3 };
uint16_t words[10] = { 300, 100, 400, 100, 500, 900, 200, 600, 500, 300 };
uint16_t sum7, sum8, sum40, sum_rom, sum_words, sum_nested, sum_after;

void test_main(void)
{
    uint8_t i;
    uint8_t j;

    for (i = 0; i < 10; i++) { sum7 += bytes[i]; b7 = a7; }
    for (i = 0; i < 10; i++) { sum8 += bytes[i]; b8 = a8; }
    for (i = 0; i < 10; i++) { b40 = a40; sum40 += bytes[i]; b40.v[i] = i; }
    for (i = 0; i < 10; i++) { sum_rom += bytes[i]; b8 = rom8[1]; }
    for (i = 0; i < 10; i++) { sum_words += words[i]; many[i] = a8; a8.v[0]++; }
    for (i = 0; i < 3; i++) {
        for (j = 0; j < 10; j++) { sum_nested += bytes[j]; }
        many[i] = rom8[i];
        for (j = 0; j < 10; j++) { sum_nested += words[j]; b8 = many[i]; }
    }
    for (i = 0; i < 10; i++) { if (bytes[i] == 9) { b8 = a8; } sum_after += bytes[i]; }
}
