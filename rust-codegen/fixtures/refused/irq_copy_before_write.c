/* A struct copy between the wait and the write: the block move takes its cycles once per byte, so the
 * write ends after 858 master cycles. Counted as one byte it would be 168. */
#include <stdint.h>
#include <dampf.h>

#define BRIGHTNESS (*(volatile uint8_t *)0x2100)

struct row { uint16_t v[8]; };

struct row now, next;
uint8_t brightness;

/* as in lib/snes/irq.c */
void sdevkit_irq_wait_hblank()
{
    while (!(*(volatile uint16_t *)0x4212 & 0x40)) {
    }
}

DAMPF_INTERRUPT(irq) void game_irq(void)
{
    uint8_t b = brightness;
    sdevkit_irq_wait_hblank();
    now = next;
    BRIGHTNESS = b;
}

void test_main(void)
{
    brightness = 15;
}
