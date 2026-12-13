/* Functions written in assembly (DAMPF_ASM) and what their files name: `big` stays in bank $7E,
 * where a 16-bit address reaches it, so `other` goes to $7F, although `big` is the larger one;
 * `named_only` and `table` are read by the assembly alone; and `body_only` is called by the C body
 * alone, which is not in the ROM. */
#include <stdint.h>
#include <dampf.h>

uint16_t total;
uint8_t big[31000];
uint8_t other[30000];
uint16_t named_only = 3;
const uint16_t table[4] = {5, 6, 7, 8};
uint16_t out[4];

uint16_t body_only(uint16_t x)
{
    for (uint8_t i = 0; i < 3; i++) {
        x = (uint16_t)((x << 1) ^ named_only);
        out[3] = (uint16_t)(out[3] + (x >> 4));
    }
    return x;
}

void add(const uint8_t *p, uint16_t x) DAMPF_ASM("asm/asm_variables.s")
{
    total = (uint16_t)(total + x + *p + big[5]);
}

int8_t low(uint8_t k) DAMPF_ASM("asm/asm_variables.s")
{
    return (int8_t)(table[k & 3] + named_only);
}

uint16_t mixed(uint16_t x) DAMPF_ASM("asm/mixed.s")
{
    return body_only(x);
}

void test_main(void)
{
    other[100] = 1;
    big[5] = 2;
    add(&other[100], 3);
    add(&big[0], 4);
    out[0] = total;
    out[1] = (uint16_t)low(2);
    out[2] = mixed(0x1234);
}
