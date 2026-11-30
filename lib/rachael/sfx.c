/*
 * The sound on Rachael (docs/sound.md): the logic of lib/sound/sfx_voices.h, the same as on the
 * SNES, with the bytes going straight into her audio RAM and the writes into her DSP (dsp.c),
 * where the SNES sends them through the ports to the SPC700. The audio RAM ends up with the same
 * bytes: the driver (which Rachael does not run), the sample directory and the samples, and with
 * Krautrecker's songs what the driver's loader takes. What the SNES sends is told to the
 * frontend's check (sdevkit__sound.log) as the lines of sound.txt (ADR-6G3E49C5).
 *
 * Rachael plays no song of Krautrecker's (ADR-6G3E49C5): she does for the effects what its driver
 * does, the DSP's starting state when it starts and the song's directory when one plays.
 */
#include <stdio.h>
#include "rachael.h"
#include "../sound/sfx_voices.h"

static uint16_t sfx_at;         /* where the next uploaded or loaded byte goes */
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

/* What the SNES sends the driver as a message, port 1 the register and port 2 the value. */
static void sfx_dsp(uint8_t reg, uint8_t value)
{
    char line[8];

    if (reg < 0x80) {
        snprintf(line, sizeof line, "%02x %02x", reg, value);
        sent(line);
    }
    sdevkit__dsp_write(reg, value);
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

static void sfx_upload_end(void)
{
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

/* The driver's starting state, as far as the effects hear it: the DSP out of reset and unmuted,
 * no echo, full main volume (the song's own is not known here). */
static void snd_driver_started(void)
{
    sdevkit__dsp_write(DSP_FLG, 0x20);
    sdevkit__dsp_write(DSP_KOF, 0);
    sdevkit__dsp_write(DSP_MVOLL, 0x7F);
    sdevkit__dsp_write(DSP_MVOLR, 0x7F);
    sdevkit__dsp_write(DSP_EVOLL, 0);
    sdevkit__dsp_write(DSP_EVOLR, 0);
    sdevkit__dsp_write(DSP_EON, 0);
    sdevkit__dsp_write(DSP_NON, 0);
    sdevkit__dsp_write(DSP_PMON, 0);
}

static void snd_played(uint8_t page)
{
    sdevkit__dsp_write(DSP_DIR, page);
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
