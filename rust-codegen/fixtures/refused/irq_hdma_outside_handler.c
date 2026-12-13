/* The declaration of the IRQ's HDMA in the main code. */
#include "sdevkit/irq.h"
#include "sdevkit/snes.h"

void test_main(void)
{
    SDEVKIT_IRQ_HDMA(SDEVKIT_HDMA_CHANNEL1, 1);
}
