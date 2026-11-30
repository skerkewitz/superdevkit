/*
 * The sound on Rachael (docs/sound.md): the logic of lib/sound/sfx_voices.h, the same as on the
 * SNES. The uploads go straight into her audio RAM (she has no boot ROM), then her SPC700 (apu.c)
 * jumps to the driver, and the DSP writes go through the ports to it, as on the SNES: the driver
 * on her SPC700 writes her DSP (ADR-6G3QXFJ0). The audio RAM ends up with the same bytes: the
 * driver, the sample directory and the samples, and with Krautrecker's songs what its loader takes.
 * What the SNES sends is told to the frontend's check (sdevkit__sound.log) as the lines of
 * sound.txt (ADR-6G3E49C5).
 *
 * The driver is the kit's forwarding driver, also in a game with songs of Krautrecker's: her DSP
 * does not play yet what Krautrecker's driver writes (ADSR, echo, looped samples; the roadmap's
 * next step), so the songs stay silent, and the forwarding driver does for the effects what
 * Krautrecker's would: the DSP's starting state when it starts, the song's directory when one
 * plays. Those writes are hers, not the SNES's, so they are not told to the check. The loads go
 * straight into her audio RAM, the commands do nothing.
 */
#include <stdio.h>
#include "rachael.h"
#include "../sound/sfx_voices.h"

static uint16_t sfx_at;         /* where the next uploaded or loaded byte goes */
static uint8_t  sfx_kick;       /* port 0's last value: the jump's, then a count of the exchanges */
static uint16_t snd_from;       /* the LOAD's address */
static uint16_t snd_count;      /* its bytes */
static uint32_t snd_hash;       /* their FNV-1a, each with its address */

static void sent(const char *what)
{
    if (sdevkit__sound.log != 0) {
        sdevkit__sound.log(what);
    }
}

static uint32_t hash_byte(uint32_t h, uint16_t address, uint8_t value)
{
    h = (h ^ (uint8_t)address) * 16777619u;
    h = (h ^ (uint8_t)(address >> 8)) * 16777619u;
    return (h ^ value) * 16777619u;
}

/* One exchange with the driver on her SPC700: port 1 and 2, then a new value on port 0, which the
 * driver echoes when it has written the DSP. */
static void exchange(uint8_t p1, uint8_t p2)
{
    sdevkit__apu_port_write(1, p1);
    sdevkit__apu_port_write(2, p2);
    sfx_kick++;
    sdevkit__apu_port_write(0, sfx_kick);
    sdevkit__apu_wait(0, sfx_kick);
}

/* What the SNES sends the driver as a message, port 1 the register and port 2 the value. */
static void sfx_dsp(uint8_t reg, uint8_t value)
{
    char line[8];

    if (reg < 0x80) {
        snprintf(line, sizeof line, "%02x %02x", reg, value);
        sent(line);
    }
    exchange(reg, value);
}

static void sfx_upload_begin(uint16_t address)
{
    sfx_at = address;
}

static void sfx_upload(const uint8_t *data, uint16_t size)
{
    uint16_t k;

    for (k = 0; k < size; k++) {
        sdevkit__sound.aram[sfx_at] = data[k];
        if (sfx_at >= 0x0200) {
            sdevkit__sound.upload_hash = hash_byte(sdevkit__sound.upload_hash, sfx_at, data[k]);
        }
        sfx_at++;
    }
}

/* The jump to the driver, as the boot ROM jumps, and its answer. With a song of Krautrecker's the
 * kit's forwarding driver goes to $0200 in place of Krautrecker's, after the hash took what the
 * SNES uploads. */
static void sfx_upload_end(void)
{
    uint16_t k;

    if (snd_driver == SND_MUSIC) {
        for (k = 0; k < sizeof sfx_driver; k++) {
            sdevkit__sound.aram[SFX_DRIVER + k] = sfx_driver[k];
        }
    }
    sfx_kick = 0xCC;
    sdevkit__apu_port_write(0, sfx_kick);
    sdevkit__apu_jump(SFX_DRIVER);
    sdevkit__apu_wait(1, SFX_READY);
}

static void snd_command(uint8_t command, uint16_t arg)
{
    char line[16];

    switch (command) {
    case SND_PLAY:
        sent("play");
        break;
    case SND_STOP:
        sent("stop");
        break;
    case SND_ADDRESS:
        sfx_at = arg;
        break;
    case SND_LOAD:
        snd_from = sfx_at;
        snd_count = arg;
        snd_hash = SDEVKIT__HASH_START;
        break;
    default:
        snprintf(line, sizeof line, "command %02x", command);
        sent(line);
        break;
    }
}

static void snd_load(const uint8_t *data, uint16_t size)
{
    uint16_t k;
    uint8_t b;

    for (k = 0; k < size; k++) {
        b = data != 0 ? data[k] : 0;
        sdevkit__sound.aram[sfx_at] = b;
        snd_hash = hash_byte(snd_hash, sfx_at, b);
        sfx_at++;
    }
}

static void snd_load_end(void)
{
    char line[40];

    snprintf(line, sizeof line, "load %04x %04x %08x", snd_from, snd_count, (unsigned)snd_hash);
    sent(line);
}

/* Krautrecker's driver's starting state, as far as the effects hear it, through the forwarding
 * driver: the DSP out of reset and unmuted, no echo, full main volume (the song's own is not known
 * here). Not told to the check: the SNES does not send it. */
static void snd_driver_started(void)
{
    exchange(DSP_FLG, 0x20);
    exchange(DSP_KOF, 0);
    exchange(DSP_MVOLL, 0x7F);
    exchange(DSP_MVOLR, 0x7F);
    exchange(DSP_EVOLL, 0);
    exchange(DSP_EVOLR, 0);
    exchange(DSP_EON, 0);
    exchange(DSP_NON, 0);
    exchange(DSP_PMON, 0);
}

static void snd_played(uint8_t page)
{
    exchange(DSP_DIR, page);
}

void sdevkit_sfx_init(const sdevkit_sfx_bank *bank)
{
    sfx_voices_init(bank);
}

void sdevkit_sfx_play(uint8_t id)
{
    sfx_voices_play(id);
}

void sdevkit__sfx_frame(void)
{
    sfx_voices_frame();
}

/* The music: what the SNES would send, and the track for the frontend, which plays a file. */
void sdevkit_music_init(const sdevkit_music_bank *bank)
{
    music_init(bank);
}

void sdevkit_music_play(uint8_t track)
{
    music_play(track);
    if (sdevkit__music.track != track) {
        sdevkit__music.track = track;
        sdevkit__music.changed = 1;
    }
}

void sdevkit_music_stop(void)
{
    music_stop();
    if (sdevkit__music.track >= 0) {
        sdevkit__music.track = -1;
        sdevkit__music.changed = 1;
    }
}
