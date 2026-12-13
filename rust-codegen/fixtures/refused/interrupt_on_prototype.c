/* The attribute belongs to a definition. */
#include <stdint.h>
#include <dampf.h>

uint16_t g;

DAMPF_INTERRUPT(irq) void on_irq(void);

void on_irq(void)
{
    g++;
}

void test_main(void)
{
    g = 1;
}
