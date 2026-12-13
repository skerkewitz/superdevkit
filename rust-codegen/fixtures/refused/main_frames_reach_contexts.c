/* The main code's frames must end below the contexts' direct pages. */
#include <stdint.h>
#include <dampf.h>

uint16_t g;

DAMPF_INTERRUPT(irq) void on_irq(void)
{
    uint16_t t[200];
    uint16_t i;
    for (i = 0; i < 200; i++) {
        t[i] = (uint16_t)(g + i);
    }
    g = t[g & 127];
}

DAMPF_INTERRUPT(nmi) void on_nmi(void)
{
    g++;
}

void test_main(void)
{
    uint16_t t[3500];
    uint16_t i;
    for (i = 0; i < 3500; i++) {
        t[i] = (uint16_t)(g + i);
    }
    g = t[g & 1023];
}
