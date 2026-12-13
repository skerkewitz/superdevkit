/* The attribute belongs in front of the definition. */
#include <stdint.h>
#include <dampf.h>

uint16_t g;

void on_irq(void) DAMPF_INTERRUPT(irq)
{
    g++;
}

void test_main(void)
{
    g = 1;
}
