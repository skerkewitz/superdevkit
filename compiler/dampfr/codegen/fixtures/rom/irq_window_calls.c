/* An IRQ handler whose way from the wait to the write goes through calls: the wait for the horizontal
 * blank and the function that writes the register are too large to be inlined. The main code waits too,
 * so the handler has a copy of both. The NMI's handler calls a function without a worst case. */
#include <stdint.h>
#include <dampf.h>
#include "sdevkit/irq.h"

#define BRIGHTNESS (*(volatile uint8_t *)0x2100)
#define MIX(i) lines[i] ^= (uint16_t)((lines[(i) + 1] >> 1) + lines[(i) + 2])
#define MIX_ALL MIX(0); MIX(1); MIX(2); MIX(3); MIX(4); MIX(5); MIX(6); MIX(7); MIX(8); MIX(9); MIX(10); MIX(11)

uint16_t x, lines[16], ticks, late;

void sdevkit_irq_wait_hblank()
{
    MIX_ALL;
    while (!(*(volatile uint16_t *)0x4212 & 0x40)) {
    }
}

static void show(void)
{
    BRIGHTNESS = 15;
    MIX_ALL;
}

static void settle(void)
{
    MIX_ALL;
    while (lines[x & 15] != ticks) {
        x += lines[(x + 1) & 15];
    }
}

DAMPF_INTERRUPT(irq) void game_irq(void)
{
    switch (x & 7) {
    case 0: late = 3; break;
    case 1: late += 7; break;
    case 2: late ^= 9; break;
    case 3: late = ticks; break;
    case 4: late >>= 1; break;
    case 5: late = 1; break;
    default: break;
    }
    sdevkit_irq_wait_hblank();
    show();
    settle();
    sdevkit_irq_wait_hblank();
    show();
    settle();
}

DAMPF_INTERRUPT(nmi) void game_nmi(void)
{
    ticks++;
    settle();
    ticks++;
    settle();
}

void test_main(void)
{
    x = 2;
    sdevkit_irq_wait_hblank();
    show();
    sdevkit_irq_wait_hblank();
    show();
}
