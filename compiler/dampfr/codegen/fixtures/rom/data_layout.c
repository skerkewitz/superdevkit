/* Every kind of initial contents a global can have, for dampfrRomDiff: odd sizes next to words (no
 * alignment), a struct with its members unaligned, 32 bits, bytes no initialiser covers, more than
 * one line of data, strings, and addresses with and without an offset, in RAM and in ROM, pointing
 * to RAM, to ROM and at each other. The code is small on purpose: what is compared is the data. */
#include <stdint.h>

struct record {
    uint8_t kind;
    uint32_t score;
    const char *name;
    uint16_t *place;
};

uint8_t one = 7;
uint16_t zero;
uint8_t three[3] = {1, 2, 3};
uint16_t word = 0x1234;
uint32_t wide = 0x89ABCDEF;
int32_t negative = -2;
uint16_t partly[12] = {1, 2, 3};
uint8_t explicit_zero[5] = {0};
uint16_t table[20];
const uint8_t lines[35] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18};
const uint8_t rom_zero[6] = {0};
const char text[] = "dampf; \"quoted\"";

uint16_t *into_table = &table[3];
const uint8_t *into_lines = &lines[17];
const char *literal = "a literal";
struct record records[2] = {
    {1, 100000, "first", &table[19]},
    {2, 5, text, &word},
};
const struct record rom_record = {3, 0x01020304, "rom", table};
uint16_t **chain = &into_table;

uint16_t result;

void test_main(void)
{
    result = 1;
}
