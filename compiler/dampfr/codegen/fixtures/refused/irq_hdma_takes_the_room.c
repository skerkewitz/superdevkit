/* The handler of rom/irq_window_fits.c, whose writes just fit, with a byte more of HDMA on its line. */
#include <stdint.h>
#include <dampf.h>
#include "sdevkit/irq.h"
#include "sdevkit/snes.h"

#define WINDOW_1 (*(volatile uint16_t *)0x2126)     /* its left and its right end */
#define BRIGHTNESS (*(volatile uint8_t *)0x2100)

uint16_t ends, row, factor, rounds;
uint8_t brightness;

/* as in lib/snes/irq.c */
void sdevkit_irq_wait_hblank()
{
    while (!(*(volatile uint16_t *)0x4212 & 0x40)) {
    }
}

DAMPF_INTERRUPT(irq) void game_irq(void)
{
    SDEVKIT_IRQ_HDMA(SDEVKIT_HDMA_CHANNEL1, 0);
    SDEVKIT_IRQ_HDMA(SDEVKIT_HDMA_CHANNEL1, 3);
    uint16_t next = row * factor;
    uint16_t a = ends;
    uint8_t b = brightness;
    sdevkit_irq_wait_hblank();
    WINDOW_1 = a;
    BRIGHTNESS = b;
    while (rounds != row) {
        rounds++;
    }
    row = next;
}

void test_main(void)
{
    factor = 3;
    row = 1;
}
