/* Functions written in assembly (DAMPF_ASM) and what their files name: `big` stays in bank $7E,
 * where a 16-bit address reaches it, so `other` goes to $7F, although `big` is the larger one;
 * `named_only` and `table` are read by the assembly alone; and `body_only` is called by the C body
 * alone, which is not in the ROM. In bounded(), what is known of the assembly's cycles decides
 * where the accumulator is 8 bits wide (ADR-6FXZQXQB). */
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

uint8_t a = 200;
uint8_t b = 0x0F;
int8_t c = -1;
uint16_t not_a;
uint8_t not_a_low;
uint16_t masked;
int16_t neg_b;
uint8_t letter;
int16_t sign_bits;

void bounded(void)
{
    out[2] = mixed(0x1234);
    not_a = ~a;
    not_a_low = ~a;
    masked = a & b | 0x300;
    neg_b = -b;
    letter = 'A' + 2;
    sign_bits = c & 0x7F00;
}

void test_main(void)
{
    other[100] = 1;
    big[5] = 2;
    add(&other[100], 3);
    add(&big[0], 4);
    out[0] = total;
    out[1] = (uint16_t)low(2);
    bounded();
}
