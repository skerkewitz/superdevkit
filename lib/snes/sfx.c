/*
 * Sound effects on the SNES (docs/sound.md): the logic of lib/sound/sfx_voices.h, and how it
 * reaches the SPC700 through the four ports $2140-$2143.
 *
 * The uploads go through the SPC700's boot code (the IPL ROM, as fullsnes documents its
 * protocol): it says $BBAA on ports 0 and 1 when it is ready; a block starts with its address on
 * ports 2 and 3, a non-zero byte on port 1 and a "kick" on port 0 that the boot code echoes; then
 * every byte goes to port 1 with its index (0, 1, 2, ...) on port 0, and the CPU waits for the
 * echo of the index. A block after the first is kicked with the last index + 2 (never 0); the jump
 * to the driver is a block with 0 on port 1.
 *
 * The driver (sfx_voices.h) then takes one DSP write per exchange: the register on port 1, the
 * value on port 2, then a new value on port 0, which it echoes when the write is done.
 * Krautrecker's driver, in a game with its songs, takes the same exchange, and a command when port
 * 1 is $80 or more, its argument on ports 2 and 3 (port interface 1, ADR-6G3HKN6P).
 */
#include "hw.h"
#include "../sound/sfx_voices.h"

static uint8_t sfx_index;       /* the index of the next byte of the block */
static uint8_t sfx_kick;        /* port 0's last value: the kick, then the counter of the DSP writes */
static uint8_t sfx_started;     /* a block has begun */

static uint8_t snd_three[3];    /* the bytes of a LOAD's next exchange */
static uint8_t snd_fill;        /* how many of them are there */

/* One exchange: ports 1 to 3, then the kick, which the driver echoes when it is done. */
static void snd_send(uint8_t p1, uint8_t p2, uint8_t p3)
{
    APUIO1 = p1;
    APUIO2 = p2;
    APUIO3 = p3;
    sfx_kick++;
    APUIO0 = sfx_kick;
    while (APUIO0 != sfx_kick) {
    }
}

static void sfx_dsp(uint8_t reg, uint8_t value)
{
    APUIO1 = reg;
    APUIO2 = value;
    sfx_kick++;
    APUIO0 = sfx_kick;
    while (APUIO0 != sfx_kick) {
    }
}

static void snd_command(uint8_t command, uint16_t arg)
{
    snd_send(command, (uint8_t)arg, (uint8_t)(arg >> 8));
    snd_fill = 0;
}

/* A LOAD's exchanges overlap: the CPU gathers the next three bytes while the driver stores the
 * last ones, and waits for the echo only before it writes the ports again (snd_load_end waits for
 * the last). */
static void snd_load(const uint8_t *data, uint16_t size)
{
    uint16_t k;
    uint8_t f = snd_fill;

    for (k = 0; k < size; k++) {
        snd_three[f] = data != 0 ? data[k] : 0;
        f++;
        if (f == 3) {
            while (APUIO0 != sfx_kick) {
            }
            APUIO1 = snd_three[0];
            APUIO2 = snd_three[1];
            APUIO3 = snd_three[2];
            sfx_kick++;
            APUIO0 = sfx_kick;
            f = 0;
        }
    }
    snd_fill = f;
}

static void snd_load_end(void)
{
    while (APUIO0 != sfx_kick) {
    }
    if (snd_fill == 1) {
        snd_send(snd_three[0], 0, 0);
    } else if (snd_fill == 2) {
        snd_send(snd_three[0], snd_three[1], 0);
    }
    snd_fill = 0;
}

/* What Rachael has to do herself, the driver does here. */
static void snd_driver_started(void)
{
}

static void snd_played(uint8_t page)
{
    (void)page;
}

/* A new block at this address: the first waits for the boot code; the others are kicked with an
 * index past the last one. */
static void sfx_upload_begin(uint16_t address)
{
    if (!sfx_started) {
        while (APUIO0 != 0xAA || APUIO1 != 0xBB) {
        }
        sfx_kick = 0xCC;
        sfx_started = 1;
    } else {
        sfx_kick = (uint8_t)(sfx_index + 2);
        if (sfx_kick == 0) {
            sfx_kick = 1;
        }
    }
    APUIO2 = (uint8_t)address;
    APUIO3 = (uint8_t)(address >> 8);
    APUIO1 = 1;
    APUIO0 = sfx_kick;
    while (APUIO0 != sfx_kick) {
    }
    sfx_index = 0;
}

static void sfx_upload(const uint8_t *data, uint16_t size)
{
    uint16_t k;
    uint8_t i = sfx_index;

    for (k = 0; k < size; k++) {
        APUIO1 = data[k];
        APUIO0 = i;
        while (APUIO0 != i) {
        }
        i++;
    }
    sfx_index = i;
}

/* The jump to the driver; it answers on port 1 when it runs, and keeps port 0 as the counter of
 * the DSP writes, starting from the jump's kick. */
static void sfx_upload_end(void)
{
    sfx_kick = (uint8_t)(sfx_index + 2);
    if (sfx_kick == 0) {
        sfx_kick = 1;
    }
    APUIO2 = (uint8_t)SFX_DRIVER;
    APUIO3 = (uint8_t)(SFX_DRIVER >> 8);
    APUIO1 = 0;
    APUIO0 = sfx_kick;
    while (APUIO1 != SFX_READY) {
    }
}

void sdevkit_sfx_init(const sdevkit_sfx_bank *bank)
{
    sfx_voices_init(bank);
}

void sdevkit_sfx_play(uint8_t id)
{
    sfx_voices_play(id);
}

void sdevkit_music_init(const sdevkit_music_bank *bank)
{
    music_init(bank);
}

void sdevkit_music_play(uint8_t track)
{
    music_play(track);
}

void sdevkit_music_stop(void)
{
    music_stop();
}

/* The main loop's part (main.c), after the commit. */
void sdevkit__sfx_frame(void)
{
    sfx_voices_frame();
}
