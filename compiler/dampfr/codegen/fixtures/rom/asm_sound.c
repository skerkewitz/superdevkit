/*
 * DAMPF_ASM with the sound processor (asm/asm_sound.s): the first call uploads a small driver to the
 * SPC700 through its boot code, as lib/snes/sfx.c does, and jumps to it; every call then sends the
 * driver a byte on port 1 with a kick on port 0, and the driver answers (v ^ $A5) + 1 on port 1 and
 * echoes the kick. In the check against the C body (docs/hints.md) the sound side keeps its state from
 * one call to the next: the C body's first call starts the driver, and every call after it, of the
 * body or of the assembly, finds it running. codegen/tests/asm_sound.rs builds the ROM, runs it in
 * dampfr-emu and checks the driver in the audio RAM, the ports and the answers.
 *
 * Not an execution test: the MIR interpreter reads 0 from every I/O register, so it would wait here
 * for ever.
 */
#include <stdint.h>
#include <dampf.h>

uint8_t answers[8];
uint16_t total;

#define REG8(a) (*(volatile uint8_t *)(a))
#define APUIO0 REG8(0x2140)
#define APUIO1 REG8(0x2141)
#define APUIO2 REG8(0x2142)
#define APUIO3 REG8(0x2143)

/* The driver, at $0200; it says $5A on port 3 when it runs. */
static const uint8_t driver[22] = {
    0xE4, 0xF4,         /* mov a,$F4: the jump's kick, the last value seen */
    0x8F, 0x5A, 0xF7,   /* mov $F7,#$5A */
    0x64, 0xF4,         /* loop: cmp a,$F4 */
    0xF0, 0xFC,         /*       beq loop */
    0xE4, 0xF5,         /* mov a,$F5 */
    0x48, 0xA5,         /* eor a,#$A5 */
    0xBC,               /* inc a */
    0xC4, 0xF5,         /* mov $F5,a: the answer */
    0xE4, 0xF4,         /* mov a,$F4 */
    0xC4, 0xF4,         /* mov $F4,a: the kick's echo */
    0x2F, 0xEF          /* bra loop */
};

uint8_t spc_answer(uint8_t v) DAMPF_ASM("asm/asm_sound.s")
{
    if (APUIO3 != 0x5A) {
        /* the boot code says $BBAA when it is ready; one block to $0200, then the jump there */
        while (APUIO0 != 0xAA) {
        }
        while (APUIO1 != 0xBB) {
        }
        APUIO2 = 0x00;
        APUIO3 = 0x02;
        APUIO1 = 1;
        APUIO0 = 0xCC;
        while (APUIO0 != 0xCC) {
        }
        for (uint8_t i = 0; i < sizeof driver; i++) {
            APUIO1 = driver[i];
            APUIO0 = i;
            while (APUIO0 != i) {
            }
        }
        APUIO2 = 0x00;
        APUIO3 = 0x02;
        APUIO1 = 0;
        APUIO0 = (uint8_t)(sizeof driver + 2);
        while (APUIO3 != 0x5A) {
        }
    }
    uint8_t kick = (uint8_t)(APUIO0 + 1);
    APUIO1 = v;
    APUIO0 = kick;
    while (APUIO0 != kick) {
    }
    return APUIO1;
}

void test_main(void)
{
    for (uint8_t i = 0; i < 8; i++) {
        answers[i] = spc_answer((uint8_t)(i * 37 + 3));
        total = (uint16_t)(total + answers[i]);
    }
}
