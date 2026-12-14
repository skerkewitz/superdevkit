/* An interrupt has one handler; the messages name the definitions, not the prototypes. */
#include <stdint.h>
#include <dampf.h>

uint16_t g;

void first(void);
void second(void);

DAMPF_INTERRUPT(nmi) void first(void)
{
    g++;
}

DAMPF_INTERRUPT(nmi) void second(void)
{
    g--;
}

void test_main(void)
{
    g = 1;
}
