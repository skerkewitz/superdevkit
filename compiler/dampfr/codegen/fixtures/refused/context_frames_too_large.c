/* The contexts' frames must leave low RAM its first page. */
#include <stdint.h>
#include <dampf.h>

uint16_t g;

DAMPF_INTERRUPT(irq) void on_irq(void)
{
    uint16_t t[2000];
    uint16_t i;
    for (i = 0; i < 2000; i++) {
        t[i] = (uint16_t)(g + i);
    }
    g = t[g & 1023];
}

DAMPF_INTERRUPT(nmi) void on_nmi(void)
{
    uint16_t t[2000];
    uint16_t i;
    for (i = 0; i < 2000; i++) {
        t[i] = (uint16_t)(g ^ i);
    }
    g = t[g & 1023];
}

void test_main(void)
{
    g = 1;
}
