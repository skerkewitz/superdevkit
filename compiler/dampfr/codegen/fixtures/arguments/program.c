/* Functions with parameters of each kind, one in assembly; cases.txt gives the others theirs. */
#include <dampf.h>
#include <stdint.h>

uint16_t total;
uint32_t wide;
uint8_t seen;
uint16_t calls = 3;

/* through a pointer, and a variable read and written */
uint16_t first_word(const uint16_t *p) DAMPF_ASM("asm/first_word.s") {
    calls = (uint16_t)(calls + 1);
    return *p;
}

uint32_t add_wide(uint32_t a, int8_t b) {
    return a + (uint32_t)(int32_t)b;
}

static uint8_t twice(uint8_t x) {
    return (uint8_t)(x * 2);
}

void note(uint8_t x) {
    seen = (uint8_t)(seen ^ x);
}

static const uint16_t words[2] = {7, 9};

void test_main(void) {
    total = first_word(&words[1]);
    wide = add_wide(0x12345678u, -3);
    note(twice(5));
}
