/* The HDMA of the line is a fact for the compiler, so it must be constant. */
#include <stdint.h>
#include <dampf.h>
#include "sdevkit/irq.h"
#include "sdevkit/snes.h"

uint16_t x, y;

/* a scroll register, a byte at a time */
#define write_twice(reg, v) do { \
        *(volatile uint8_t *)(reg) = (uint8_t)(v); \
        *(volatile uint8_t *)(reg) = (uint8_t)((v) >> 8); \
    } while (0)

/* as in lib/snes/irq.c */
void sdevkit_irq_wait_hblank()
{
    while (!(*(volatile uint16_t *)0x4212 & 0x40)) {
    }
}

DAMPF_INTERRUPT(irq) void game_irq(void)
{
    SDEVKIT_IRQ_HDMA(SDEVKIT_HDMA_CHANNEL1, y);
    uint16_t a = x;
    sdevkit_irq_wait_hblank();
    write_twice(0x210D, a);
}

void test_main(void)
{
    x = 1;
}
