/*
 * RachaelDriverTest's runner: plays a song of Krautrecker's on Rachael as a game starts it, through
 * the library (lib/rachael/sfx.c): sdevkit_music_init uploads the driver and jumps to it,
 * sdevkit_music_play loads the song's parts with the driver's LOAD and sends PLAY, all through the
 * ports to her SPC700 (apu.c, spc700.c), which writes her DSP (dsp.c).
 *   driver_run TICKS DRIVER DIRECTORY ADDRESS=FILE ...
 * the song's sample directory and the parts' addresses in hex. Prints every DSP write of her
 * SPC700 from the PLAY on with the tick of the driver it belongs to, "tick reg value" (decimal,
 * hex, hex), as dev/mesen_dsp.lua writes Mesen's. The tick is the driver's word at $0048 (driver
 * release 1); the run ends when it reaches TICKS.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "rachael.h"

#define TICK 0x48
#define CYCLE_LIMIT (1024000ull * 600)      /* ten minutes of the SPC700's time */

static unsigned ticks;
static int logging;

static unsigned tick(void)
{
    return sdevkit__sound.aram[TICK] | sdevkit__sound.aram[TICK + 1] << 8;
}

static void written(uint8_t reg, uint8_t value)
{
    if (logging && tick() < ticks) {
        printf("%u %02x %02x\n", tick(), reg, value);
    }
}

static uint8_t *read_file(const char *path, uint16_t *size)
{
    static uint8_t buffer[0x10000];
    uint8_t *copy;
    size_t n;
    FILE *f = fopen(path, "rb");

    if (f == 0) {
        fprintf(stderr, "driver_run: cannot read %s\n", path);
        exit(2);
    }
    n = fread(buffer, 1, sizeof buffer, f);
    fclose(f);
    copy = malloc(n);
    memcpy(copy, buffer, n);
    *size = (uint16_t)n;
    return copy;
}

/* What the library tells the check: the PLAY starts the log. */
static void sent(const char *line)
{
    if (strcmp(line, "play") == 0) {
        logging = 1;
    }
}

static void start(int argc, char **argv)
{
    static sdevkit_music_part part[8];
    static sdevkit_music_song song;
    static sdevkit_music_bank bank;
    uint16_t size;
    char *eq;
    int k;

    bank.tracks = 1;
    bank.song = &song;
    bank.driver = read_file(argv[2], &bank.driver_size);
    song.directory = (uint16_t)strtoul(argv[3], 0, 16);
    song.part = part;
    for (k = 4; k < argc && song.parts < 8; k++) {
        eq = strchr(argv[k], '=');
        if (eq == 0) {
            fprintf(stderr, "driver_run: not ADDRESS=FILE: %s\n", argv[k]);
            exit(2);
        }
        part[song.parts].address = (uint16_t)strtoul(argv[k], 0, 16);
        part[song.parts].data = read_file(eq + 1, &size);
        part[song.parts].size = size;
        song.parts++;
    }
    sdevkit__apu_reset();
    sdevkit__sound_reset();
    sdevkit__sound.log = sent;
    sdevkit__apu.dsp_written = written;
    sdevkit_music_init(&bank);
    sdevkit_music_play(0);
}

int main(int argc, char **argv)
{
    sdevkit__spc700 *s = &sdevkit__apu.spc;

    if (argc < 5 || sscanf(argv[1], "%u", &ticks) != 1) {
        fprintf(stderr, "usage: driver_run TICKS DRIVER DIRECTORY ADDRESS=FILE ...\n");
        return 2;
    }
    start(argc, argv);
    while (tick() < ticks) {
        if (s->cycles > CYCLE_LIMIT) {
            fprintf(stderr, "driver_run: tick %u after ten minutes, not %u\n", tick(), ticks);
            return 1;
        }
        sdevkit__apu_run(s->cycles + 10000);
    }
    if (sdevkit__apu.hangs != 0 || sdevkit__apu.boot_rom_reads != 0) {
        fprintf(stderr, "driver_run: %u waits gave up, %u reads of the boot ROM\n", (unsigned)sdevkit__apu.hangs,
                (unsigned)sdevkit__apu.boot_rom_reads);
        return 1;
    }
    return 0;
}
