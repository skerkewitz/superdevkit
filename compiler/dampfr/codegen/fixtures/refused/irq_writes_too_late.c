/* Three scroll registers after the wait: the last one is written after the blank. */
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
    uint16_t a = x;
    sdevkit_irq_wait_hblank();
    write_twice(0x210D, a);
    write_twice(0x210E, a);
    write_twice(0x210F, a);
}

void test_main(void)
{
    x = 1;
}
