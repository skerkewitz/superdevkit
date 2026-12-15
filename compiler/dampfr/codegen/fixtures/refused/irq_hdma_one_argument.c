/* The hint behind SDEVKIT_IRQ_HDMA with an argument too few. */
#include <dampf.h>

DAMPF_INTERRUPT(irq) void game_irq(void)
{
    __dampf_irq_hdma(1);
}

void test_main(void)
{
}
