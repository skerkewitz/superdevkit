/* Only the variables change from call to call: many of them, long ones, and one with a pointer, which
 * keeps its value. The assembly forgets the carry between the bytes of the sum. */
#include <dampf.h>
#include <stdint.h>

uint16_t a, b, c, d;
uint8_t history[12];
struct { uint8_t *at; uint8_t n; } place = { history, 3 };
uint32_t sum;

void add_up(void) DAMPF_ASM("asm/add_up.s") {
    sum = (uint32_t)a + b + c + d + history[11] + place.n;
}

void test_main(void) {
    add_up();
}
