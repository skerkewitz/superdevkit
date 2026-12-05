/*
 * The desktop frontend of superdevkit (Linux and Windows; ADR-6F3CK03Z and ADR-6F60Z709): a window with
 * raylib, the keyboard and a gamepad as the SNES joypad, and the frame rhythm of sdevkit/loop.h
 * on Rachael (lib/rachael):
 *
 *   game_tick(pads)     the picture is being drawn: VRAM, CGRAM and OAM take nothing now
 *   sdevkit__vblank()   the vertical blank begins
 *   game_vblank()       the game's writes to the hardware
 *   sdevkit__sfx_frame() the sound effects the tick asked for start (lib/sound/sfx_voices.h)
 *   sdevkit__render()   the picture of the frame, which ends the vertical blank
 *
 * Each tick also makes a frame's samples of Rachael's DSP (32 kHz, stereo): in the window they
 * play through raylib's audio stream; a check writes them to a WAV file with --wav file. The music
 * the game asks for (sdevkit_music_play) plays in the window from its file, music/<file> next to
 * the program (sdevkit__music_files, which the build writes), over and over; it pauses with the
 * run. A song of Krautrecker's plays in Rachael's samples, as on the SNES: its driver runs on her
 * SPC700 (ADR-6G3QXFJ0). A check plays no file, and --mute starts the window without sound (the
 * game and its checksums run the same).
 * Before game_init, as on the SNES, the splash screen (lib/splash/splash.h): its frames are drawn
 * and shown like the game's, then the console is reset again.
 *
 * Rachael counts every byte that would not arrive on the console (written outside the
 * vertical blank, or more than one vertical blank can copy), so the desktop finds what the SNES
 * would lose, and every register written while the picture is drawn, which the SNES would show
 * from the line being drawn on (sdevkit/snes.h).
 *
 * Save RAM (sdevkit_sram, built with -DSDEVKIT_SRAM_SIZE): in the window it is the file <game>.srm
 * next to the program, read before the game starts, written when it changed (looked at every
 * half second) and when the window closes. A check, a replay and a recording start with the save
 * RAM their file names ("sram H": its bytes in hex, the rest zero), or zeros; they never touch
 * the .srm file. A recording names the save RAM of its start.
 *
 * The window shows the picture through the retro TV filter (crt.c); Tab turns it off and on,
 * --no-crt starts without it. Screenshots (F12, --check) are Rachael's picture, unfiltered.
 *
 * Every session in the window is recorded: the joypad and the checksum of every tick. F11 flags
 * the moment (a mark) and saves the session so far as <game>_rec_<n>.txt, a file in the format of
 * check.txt ("ticks", "press", and "mark T" and "hash T H"), so the same file plays on the SNES
 * too (dev/replay.sh <rom> <recording>, in dampf's emulator, which compares the hashes and skips
 * the marks). --replay file plays one in the window: it pauses at each mark, and at the first
 * tick whose checksum is not the recorded one; after its last tick the keyboard takes over (and the recording goes on). F5 pauses and
 * goes on, F6 steps one tick while paused, F7 runs eight ticks a frame, F8 a tick every four
 * frames (slow motion). --jump TICK with --replay plays fast to that tick and pauses there, and
 * Shift+F6 goes a tick back: a game's state cannot be rewound, so the program starts again and
 * plays up to the tick before (a session goes into <game>_back.txt first). Not on the web.
 * With --check, --record file writes the recording of the check's run.
 *
 * --seed N is the seed game_init gets (0 without it), and --set name=value, any number of times,
 * sets what the game registered with sdevkit_dbg_toggle, _range, _color or _action before the first
 * tick. Both are written into a recording ("seed N", "set VALUE name"), so its replay starts the
 * same; the SNES has neither, so dampf's emulator refuses such a file.
 *
 * F1 opens the debug view beside the picture (view.c): the run, what the game registered with
 * sdevkit_dbg_toggle, _range, _color and _action, the lines of _text and _value, its boxes
 * (sdevkit_dbg_box) over the picture,
 * CGRAM, VRAM's tiles and the sprites. A change made there is not part of the recording: the
 * window says from which tick a replay plays another game, and the recording notes it.
 * --view-shot file.png (with --check) draws the view once after the check into a PNG, in a
 * hidden window (--view-tab 0..3 picks the tab), for the tests and the docs.
 *
 * With --check <file> it runs without a window, with the input of the file (the format of the
 * examples' check.txt: "ticks N", "press T1 T2 buttons...", "shot T", "splash N"; on the desktop
 * every frame is one tick, and the splash comes before them, without input), writes the screenshots it
 * asks for as PNG into the folder of --out (default .), the checksum of every tick
 * (sdevkit_dbg_hash: "tick hash" in hex, one a line) into hashes.txt there, and prints "frames N ticks N lost L
 * undrawn U unheard H sprites S drawing D unmarked M refused R repeated P"; the exit status is 1
 * when a byte was lost, a register write was one Rachael does not draw (sdevkit__undrawn), a
 * register was written while the picture was drawn, an IRQ line had more HDMA than game_irq
 * declares (SDEVKIT_IRQ_HDMA), a group of sdevkit/easy/shadow.h changed without
 * its mark, a DSP write was one she does not play (sdevkit__sound.unheard), the vertical blank of a
 * game that publishes changed the picture when it ran a second time (repeat_vblank),
 * or the file is a recording and a tick's checksum is not the recorded one. sound.txt there has
 * the sound as dampf's emulator also writes it (dampf.emu.ExampleCheck), what the CPU sends to the
 * sound CPU (ADR-6G3E49C5): "init" (in game_init) or the tick after which it was sent, then every
 * DSP write it sends the driver as the register and the value in hex, and a command of
 * Krautrecker's driver as "play", "stop" or "load A N H" (the address and the byte count in hex, the
 * FNV-1a of the bytes, each with its address); after game_init the line "aram H": the FNV-1a of
 * the bytes uploaded through the boot code to $0200 and up (each its address, low and high byte,
 * then the value, in the order sent). S counts the lines over the sprite limits (32 sprites,
 * 34 tiles); a game may mean that (flicker), so it does not fail the check.
 *
 * The web (superdevkit build web, emcc) builds this file too, with lib/web: the window is the
 * browser's canvas, and the loops wait for the browser's frames (sdevkit__web_frame), which a
 * clock of 60 ticks a second steps the game by; the save RAM is /save/<game>.srm, kept in
 * IndexedDB; the music is /music/<file> (packed into the page's data); F11 and F12 offer their
 * files as downloads. The debug view and the run keys F5 to F8 are only in superdevkit build web
 * --debug (DEBUG_VIEW). main takes the same options there but --view-shot (ADR-6FD1Y6W2): the page
 * passes none; the examples' test calls Module.callMain with --check after writing the file into
 * Module.FS (tools/web_check), and reads hashes.txt and sound.txt from there.
 *
 * This file is host code for the desktop's C compiler (and emcc), not for dampf.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <process.h>                    /* _execvp: a tick back starts the program again */
#elif !defined(__EMSCRIPTEN__)
#include <unistd.h>
#endif

#include "sdevkit/loop.h"
#include "sdevkit/snes.h"
#include "rachael.h"
#include "raylib.h"
#include "crt.h"
#include "view.h"
#ifdef __EMSCRIPTEN__
#include "web.h"
#define APP_DIR "/"                             /* the music: /music/<file>, packed into the page's data */
#else
#define APP_DIR GetApplicationDirectory()
#endif

#ifndef GAME_NAME
#define GAME_NAME "superdevkit"
#endif

/* The debug view and its run keys (F1, F5 to F8): always on the desktop; on the web only in a
 * build for debugging (superdevkit build web --debug defines SDEVKIT_WEB_DEBUG, ADR-6FD7KEJV),
 * so a page put online gives its players neither. */
#if !defined(__EMSCRIPTEN__) || defined(SDEVKIT_WEB_DEBUG)
#define DEBUG_VIEW 1
#else
#define DEBUG_VIEW 0
#endif

static unsigned char rgba[SDEVKIT__W * SDEVKIT__H * 4];

/* The picture of Rachael (BGR 5:5:5) as RGBA. */
static void picture(void)
{
    static uint16_t frame[SDEVKIT__W * SDEVKIT__H];
    int i;

    sdevkit__render(frame);
    for (i = 0; i < SDEVKIT__W * SDEVKIT__H; i++) {
        uint16_t c = frame[i];
        int r = c & 31, g = (c >> 5) & 31, b = (c >> 10) & 31;
        rgba[i * 4 + 0] = (unsigned char)((r << 3) | (r >> 2));
        rgba[i * 4 + 1] = (unsigned char)((g << 3) | (g >> 2));
        rgba[i * 4 + 2] = (unsigned char)((b << 3) | (b >> 2));
        rgba[i * 4 + 3] = 255;
    }
}

/* Lines of the frames so far with more sprites or sprite tiles than the SNES draws. */
static unsigned sprite_lines;

/* The checksum of each tick (sdevkit_dbg_hash), written by a check to hashes.txt. */
static FILE *hashes;
static long tick_count;
static uint32_t last_hash;                 /* the checksum of the last tick */

/* --- the sound ------------------------------------------------------------------------------- */
/* What a tick makes of the DSP's output: on the SNES 32000 / 60.0988 samples (NTSC), in the window
 * 32000 / 60, the window's frame rate, so that the stream neither runs dry nor fills up. */
static long sound_ticks;                   /* ticks whose samples were made */
static long sound_rate = 600988;           /* frames per 10,000 seconds */
static FILE *sound_log;                    /* a check's sound.txt */
static long sound_tick = -1;               /* the tick what is sent belongs to; -1 is game_init */
static FILE *wav;                          /* --wav: the DSP's output */
static unsigned long wav_frames;

static void log_sent(const char *sent)
{
    if (sound_tick < 0) {
        fprintf(sound_log, "init %s\n", sent);
    } else {
        fprintf(sound_log, "%ld %s\n", sound_tick, sent);
    }
}

#define AUDIO_CHUNK 1024                    /* frames the stream asks for at a time */
#define FIFO_FRAMES (AUDIO_CHUNK * 8)
static AudioStream stream;
static int audio_on;
static int16_t fifo[FIFO_FRAMES * 2];
static unsigned fifo_n;

static void le(FILE *f, unsigned long v, int bytes)
{
    int i;

    for (i = 0; i < bytes; i++) {
        fputc((int)(v >> (8 * i)) & 0xFF, f);
    }
}

static void wav_header(FILE *f, unsigned long frames)
{
    fwrite("RIFF", 1, 4, f);
    le(f, 36 + frames * 4, 4);
    fwrite("WAVEfmt ", 1, 8, f);
    le(f, 16, 4);
    le(f, 1, 2);                            /* PCM */
    le(f, 2, 2);                            /* stereo */
    le(f, SDEVKIT__DSP_RATE, 4);
    le(f, SDEVKIT__DSP_RATE * 4, 4);
    le(f, 4, 2);
    le(f, 16, 2);
    fwrite("data", 1, 4, f);
    le(f, frames * 4, 4);
}

/* The samples of one tick: into the window's stream, or the check's WAV file. */
static void sound_step(void)
{
    static int16_t buf[1200 * 2];
    long long a = (long long)sound_ticks * SDEVKIT__DSP_RATE * 10000 / sound_rate;
    long long b = (long long)(sound_ticks + 1) * SDEVKIT__DSP_RATE * 10000 / sound_rate;
    unsigned n = (unsigned)(b - a), i;

    sound_ticks++;
    sdevkit__sound_render(buf, n);          /* the SPC700 and the DSP, a sample at a time */
    if (wav != NULL) {
        for (i = 0; i < n * 2; i++) {
            le(wav, (unsigned long)(uint16_t)buf[i], 2);
        }
        wav_frames += n;
    }
    if (audio_on) {
        if (fifo_n + n > FIFO_FRAMES) {     /* fast forward: the oldest go */
            unsigned drop = fifo_n + n - FIFO_FRAMES;
            memmove(fifo, fifo + drop * 2, (fifo_n - drop) * 2 * sizeof fifo[0]);
            fifo_n -= drop;
        }
        memcpy(fifo + fifo_n * 2, buf, n * 2 * sizeof buf[0]);
        fifo_n += n;
    }
}

/* The window's stream asks for its next chunk: from the samples made, silence where there are none. */
static void audio_feed(void)
{
    static int16_t chunk[AUDIO_CHUNK * 2];

    while (audio_on && IsAudioStreamProcessed(stream)) {
        unsigned n = fifo_n < AUDIO_CHUNK ? fifo_n : AUDIO_CHUNK;
        memcpy(chunk, fifo, n * 2 * sizeof fifo[0]);
        memset(chunk + n * 2, 0, (AUDIO_CHUNK - n) * 2 * sizeof chunk[0]);
        memmove(fifo, fifo + n * 2, (fifo_n - n) * 2 * sizeof fifo[0]);
        fifo_n -= n;
        UpdateAudioStream(stream, chunk, AUDIO_CHUNK);
    }
}


/* --- the music ------------------------------------------------------------------------------- */
static Music music;
static int music_loaded;

/* The track the game asked for: the old one stops, the new one starts from its file. */
static void music_step(int paused)
{
    if (sdevkit__music.changed) {
        sdevkit__music.changed = 0;
        if (music_loaded) {
            StopMusicStream(music);
            UnloadMusicStream(music);
            music_loaded = 0;
        }
        if (audio_on && sdevkit__music.track >= 0) {
            if (sdevkit__music.track >= sdevkit__music_count) {
                fprintf(stderr, "%s: music track %d, but the project lists %d\n", GAME_NAME, sdevkit__music.track,
                        sdevkit__music_count);
            } else if (sdevkit__music_files[sdevkit__music.track] != NULL) {   /* null: Krautrecker's, in Rachael's samples */
                char path[1024];
                snprintf(path, sizeof path, "%s%s", APP_DIR, sdevkit__music_files[sdevkit__music.track]);
                music = LoadMusicStream(path);
                if (IsMusicValid(music)) {
                    music.looping = true;
                    PlayMusicStream(music);
                    music_loaded = 1;
                } else {
                    fprintf(stderr, "%s: cannot play %s\n", GAME_NAME, path);
                }
            }
        }
    }
    if (music_loaded) {
        if (paused && IsMusicStreamPlaying(music)) {
            PauseMusicStream(music);
        } else if (!paused && !IsMusicStreamPlaying(music)) {
            ResumeMusicStream(music);
        }
        UpdateMusicStream(music);
    }
}

/* --- recordings ------------------------------------------------------------------------------- */
static const struct { const char *name; uint16_t bit; } BUTTONS[] = {
    { "b", 0x8000u }, { "y", 0x4000u }, { "select", 0x2000u }, { "start", 0x1000u },
    { "up", 0x0800u }, { "down", 0x0400u }, { "left", 0x0200u }, { "right", 0x0100u },
    { "a", 0x0080u }, { "x", 0x0040u }, { "l", 0x0020u }, { "r", 0x0010u },
};
#define NBUTTONS (sizeof BUTTONS / sizeof BUTTONS[0])
#define MAX_MARKS 64

/* How the game starts: the seed game_init gets and the registrations of the debug view set before
 * the first tick (--seed, --set name=value, or the lines "seed N" and "set VALUE name" of a check
 * or a recording, which the options on the command line come after). */
#define MAX_SETS 32
typedef struct {
    char name[64];
    long value;
} Set;
static uint16_t start_seed;
static Set start_sets[MAX_SETS];
static int start_nsets;
static long cli_seed = -1;
static Set cli_sets[MAX_SETS];
static int cli_nsets;

static void add_set(Set *sets, int *n, const char *name, size_t len, long value)
{
    if (*n == MAX_SETS || len == 0 || len >= sizeof sets[0].name) {
        fprintf(stderr, "%s: --set: at most %d, each name under %d characters\n", GAME_NAME, MAX_SETS,
                (int)sizeof sets[0].name);
        exit(2);
    }
    memcpy(sets[*n].name, name, len);
    sets[*n].name[len] = 0;
    sets[*n].value = value;
    (*n)++;
}

/* A whole number, decimal or 0x hex; anything else ends the program with a message. */
static long whole(const char *what, const char *s)
{
    char *end;
    long v = strtol(s, &end, 0);
    if (*s == 0 || *end != 0) {
        fprintf(stderr, "%s: %s: '%s' is not a number\n", GAME_NAME, what, s);
        exit(2);
    }
    return v;
}

static uint16_t seed_of(const char *s)
{
    long v = whole("seed", s);
    if (v < 0 || v > 65535) {
        fprintf(stderr, "%s: the seed is 0 to 65535, not %ld\n", GAME_NAME, v);
        exit(2);
    }
    return (uint16_t)v;
}

/* Sets a registration of the debug view by its name, after game_init has made them. */
static void apply_set(const Set *set)
{
    int i;

    for (i = 0; i < sdevkit__dbg_count; i++) {
        sdevkit__dbg_entry *e = &sdevkit__dbg_entries[i];
        if (strcmp(e->name, set->name) != 0) {
            continue;
        }
        if (e->kind == SDEVKIT__DBG_TEXT || e->kind == SDEVKIT__DBG_VALUE) {
            fprintf(stderr, "%s: --set: '%s' is only shown in the view\n", GAME_NAME, set->name);
            exit(2);
        }
        if (set->value < e->lo || set->value > e->hi) {
            fprintf(stderr, "%s: --set %s: %ld is outside %d to %d\n", GAME_NAME, set->name, set->value, e->lo,
                    e->kind == SDEVKIT__DBG_COLOR ? 0x7FFF : e->hi);
            exit(2);
        }
        if (e->kind == SDEVKIT__DBG_RANGE) {
            *(int16_t *)e->p = (int16_t)set->value;
        } else if (e->kind == SDEVKIT__DBG_COLOR) {
            *(uint16_t *)e->p = (uint16_t)set->value;
        } else {
            *(uint8_t *)e->p = (uint8_t)set->value;
        }
        return;
    }
    fprintf(stderr, "%s: --set: the game registers no '%s'; it registers:", GAME_NAME, set->name);
    for (i = 0; i < sdevkit__dbg_count; i++) {
        fprintf(stderr, "%s %s", i ? "," : "", sdevkit__dbg_entries[i].name);
    }
    fprintf(stderr, "%s\n", sdevkit__dbg_count ? "" : " nothing");
    exit(2);
}

/* The session being recorded: pad 1 and the checksum of every tick, and the marks. */
static struct {
    int on;
    uint16_t *pad;
    uint32_t *hash;
    long n, cap;
    long marks[MAX_MARKS];
    int nmarks;
    uint8_t sram[SDEVKIT_SRAM_SIZE > 0 ? SDEVKIT_SRAM_SIZE : 1];   /* the save RAM when it began */
    long debug_tick;                   /* the first tick the debug view changed the game before; -1 none */
    const char *debug_name;
} rec = { .debug_tick = -1 };

/* The save RAM in hex, up to its last byte that is not zero; nothing when all are zero. */
static void write_sram_line(FILE *f, const uint8_t *sram)
{
    long n = SDEVKIT_SRAM_SIZE, i;

    while (n > 0 && sram[n - 1] == 0) {
        n--;
    }
    if (n == 0) {
        return;
    }
    fprintf(f, "sram ");
    for (i = 0; i < n; i++) {
        fprintf(f, "%02x", sram[i]);
    }
    fprintf(f, "\n");
}

static void *grow(void *p, size_t size)
{
    void *q = realloc(p, size);
    if (q == NULL) {
        fprintf(stderr, "%s: out of memory\n", GAME_NAME);
        exit(2);
    }
    return q;
}

static void rec_tick(uint16_t pad, uint32_t hash)
{
    if (rec.n == rec.cap) {
        rec.cap = rec.cap ? rec.cap * 2 : 4096;
        rec.pad = grow(rec.pad, (size_t)rec.cap * sizeof rec.pad[0]);
        rec.hash = grow(rec.hash, (size_t)rec.cap * sizeof rec.hash[0]);
    }
    rec.pad[rec.n] = pad;
    rec.hash[rec.n] = hash;
    rec.n++;
}

/* The session as a check.txt: a press line for every run of ticks with the same buttons held,
 * the marks, and the checksum of every tick. */
static int rec_save(const char *path)
{
    FILE *f = fopen(path, "wb");
    long t, start;
    int i;

    if (f == NULL) {
        fprintf(stderr, "%s: cannot write %s\n", GAME_NAME, path);
        return 0;
    }
    fprintf(f, "# a recording of %s (lib/desktop): pad 1 and the checksum of every tick\n", GAME_NAME);
    fprintf(f, "ticks %ld\n", rec.n);
    if (rec.debug_tick >= 0) {
        fprintf(f, "# the debug view changed %s before tick %ld: from there a replay plays another game\n",
                rec.debug_name, rec.debug_tick);
    }
    write_sram_line(f, rec.sram);
    if (start_seed != 0) {
        fprintf(f, "seed %u\n", (unsigned)start_seed);
    }
    for (i = 0; i < start_nsets; i++) {
        fprintf(f, "set %ld %s\n", start_sets[i].value, start_sets[i].name);
    }
    for (start = 0; start < rec.n; start = t) {
        uint16_t p = rec.pad[start];
        for (t = start + 1; t < rec.n && rec.pad[t] == p; t++) {
        }
        if (p != 0) {
            size_t b;
            fprintf(f, "press %ld %ld", start, t);
            for (b = 0; b < NBUTTONS; b++) {
                if (p & BUTTONS[b].bit) {
                    fprintf(f, " %s", BUTTONS[b].name);
                }
            }
            fprintf(f, "\n");
        }
    }
    for (i = 0; i < rec.nmarks; i++) {
        fprintf(f, "mark %ld\n", rec.marks[i]);
    }
    for (t = 0; t < rec.n; t++) {
        fprintf(f, "hash %ld %08x\n", t, (unsigned)rec.hash[t]);
    }
    fclose(f);
    return 1;
}

/* A check.txt or a recording, read: pad 1 for every tick, the recorded checksums, the marks and
 * the screenshots asked for. */
typedef struct {
    long ticks;
    uint16_t *pad;
    uint32_t *hash;
    uint8_t *has_hash;
    long *shots;
    int nshots;
    long marks[MAX_MARKS];
    int nmarks;
    uint8_t sram[SDEVKIT_SRAM_SIZE > 0 ? SDEVKIT_SRAM_SIZE : 1];   /* the save RAM at power-on */
} Input;

/* A line of a check or a recording; an "sram" line has two hex digits per byte of save RAM. */
static char line[2 * 32768 + 64];

static int hex_digit(char c)
{
    return c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : c >= 'A' && c <= 'F' ? c - 'A' + 10 : -1;
}

static uint16_t button(const char *name);
static long splash_shots[64];
static int splash_nshot;

static long number(const char *path, const char *w)
{
    if (w == NULL) {
        fprintf(stderr, "%s: a line ends too early\n", path);
        exit(2);
    }
    return atol(w);
}

static int load_input(const char *path, Input *in, long default_ticks)
{
    long size;
    FILE *f = fopen(path, "r");

    memset(in, 0, sizeof *in);
    in->ticks = default_ticks;
    if (f == NULL) {
        fprintf(stderr, "%s: no file %s\n", GAME_NAME, path);
        return 0;
    }
    size = 0;                                       /* first: how many ticks the file speaks of */
    while (fgets(line, sizeof line, f) != NULL) {
        char *w = strtok(line, " \t\r\n");
        if (w != NULL && strcmp(w, "ticks") == 0) {
            in->ticks = number(path, strtok(NULL, " \t\r\n"));
        } else if (w != NULL && strcmp(w, "press") == 0) {
            long to;
            number(path, strtok(NULL, " \t\r\n"));
            to = number(path, strtok(NULL, " \t\r\n"));
            if (to > size) {
                size = to;
            }
        }
    }
    if (in->ticks > size) {
        size = in->ticks;
    }
    in->pad = calloc((size_t)size + 1, sizeof in->pad[0]);
    in->hash = calloc((size_t)size + 1, sizeof in->hash[0]);
    in->has_hash = calloc((size_t)size + 1, 1);
    in->shots = calloc((size_t)size + 1, sizeof in->shots[0]);
    if (in->pad == NULL || in->hash == NULL || in->has_hash == NULL || in->shots == NULL) {
        fprintf(stderr, "%s: out of memory\n", GAME_NAME);
        exit(2);
    }
    rewind(f);
    while (fgets(line, sizeof line, f) != NULL) {
        char *w = strtok(line, " \t\r\n");
        if (w == NULL || w[0] == '#') {
            continue;
        }
        if (strcmp(w, "press") == 0) {
            long from = number(path, strtok(NULL, " \t\r\n")), to = number(path, strtok(NULL, " \t\r\n")), t;
            uint16_t bits = 0;
            while ((w = strtok(NULL, " \t\r\n")) != NULL) {
                bits |= button(w);
            }
            for (t = from < 0 ? 0 : from; t < to; t++) {
                in->pad[t] |= bits;
            }
        } else if (strcmp(w, "hash") == 0) {
            long t = number(path, strtok(NULL, " \t\r\n"));
            const char *h = strtok(NULL, " \t\r\n");
            if (t >= 0 && t < size && h != NULL) {
                in->hash[t] = (uint32_t)strtoul(h, NULL, 16);
                in->has_hash[t] = 1;
            }
        } else if (strcmp(w, "mark") == 0 && in->nmarks < MAX_MARKS) {
            in->marks[in->nmarks++] = number(path, strtok(NULL, " \t\r\n"));
        } else if (strcmp(w, "shot") == 0 && in->nshots < size) {
            in->shots[in->nshots++] = number(path, strtok(NULL, " \t\r\n"));
        } else if (strcmp(w, "splash") == 0 && splash_nshot < 64) {
            splash_shots[splash_nshot++] = number(path, strtok(NULL, " \t\r\n"));
        } else if (strcmp(w, "seed") == 0) {
            const char *v = strtok(NULL, " \t\r\n");
            start_seed = seed_of(v != NULL ? v : "");
        } else if (strcmp(w, "set") == 0) {
            const char *v = strtok(NULL, " \t\r\n");
            const char *name = strtok(NULL, "\r\n");          /* a name may have spaces */
            if (v == NULL || name == NULL) {
                fprintf(stderr, "%s: a set line is: set VALUE name\n", path);
                exit(2);
            }
            add_set(start_sets, &start_nsets, name, strlen(name), whole("set", v));
        } else if (strcmp(w, "sram") == 0) {
            const char *h = strtok(NULL, " \t\r\n");
            long i, n = h != NULL ? (long)strlen(h) / 2 : 0;
            if (h == NULL || (long)strlen(h) % 2 != 0 || n > SDEVKIT_SRAM_SIZE) {
                fprintf(stderr, "%s: the sram line of %s does not fit the game's %d bytes of save RAM\n",
                        GAME_NAME, path, SDEVKIT_SRAM_SIZE);
                exit(2);
            }
            for (i = 0; i < n; i++) {
                int hi = hex_digit(h[2 * i]), lo = hex_digit(h[2 * i + 1]);
                if (hi < 0 || lo < 0) {
                    fprintf(stderr, "%s: the sram line of %s is not hex\n", GAME_NAME, path);
                    exit(2);
                }
                in->sram[i] = (uint8_t)(hi << 4 | lo);
            }
        }
    }
    fclose(f);
    return 1;
}

/* The game's interrupt handlers, or NULL: generated next to the program by superdevkit build,
 * which reads the game's objects (game_interrupts.c, beside music_files.c): game_irq, and the NMI
 * handler that SDEVKIT_PUBLISH defines (sdevkit/easy/publish.h). */
extern void (*const sdevkit__game_irq)(void);
extern void (*const sdevkit__game_nmi)(void);

/* A check of a game whose vertical blank the SNES's NMI runs (sdevkit/easy/publish.h): after each
 * game_vblank, the NMI's handler runs once more in a vertical blank of its own, as on the SNES
 * while a tick overruns, and every byte of the picture's state it changes counts. Rachael is
 * then put back as it was, so the check plays on as if it had not run. */
static int repeat_check;
static unsigned repeated;               /* bytes the second run changed, since the check began */
static const char *repeated_what;       /* the first of them: where */
static unsigned repeated_at;            /* ... its register, address or index */

static void repeat_count(const char *what, unsigned at)
{
    if (repeated == 0) {
        repeated_what = what;
        repeated_at = at;
    }
    repeated++;
}

static void repeat_vblank(void)
{
    static sdevkit__rachael_state before;
    const sdevkit__rachael_state *now = &sdevkit__rachael;
    unsigned i;

    before = sdevkit__rachael;
    sdevkit__vblank();
    sdevkit__game_nmi();
    for (i = 0; i < SDEVKIT__VRAM_WORDS; i++) {
        if (now->vram[i] != before.vram[i]) {
            repeat_count("VRAM word", i);
        }
    }
    for (i = 0; i < 256; i++) {
        if (now->cgram[i] != before.cgram[i]) {
            repeat_count("CGRAM colour", i);
        }
    }
    for (i = 0; i < sizeof now->oam; i++) {
        if (now->oam[i] != before.oam[i]) {
            repeat_count("OAM byte", i);
        }
    }
    for (i = 0; i < sizeof now->regs; i++) {
        if (now->regs[i] != before.regs[i]) {
            repeat_count("register $21", i);
        }
    }
    for (i = 0; i < 4; i++) {
        if (now->hofs[i] != before.hofs[i] || now->vofs[i] != before.vofs[i]) {
            repeat_count("scroll of BG", i + 1);
        }
    }
    for (i = 0; i < 6; i++) {
        if (now->m7[i] != before.m7[i]) {
            repeat_count("register $21", 0x1B + i);
        }
    }
    if (now->m7hofs != before.m7hofs || now->m7vofs != before.m7vofs) {
        repeat_count("mode 7 scroll", 0);
    }
    if (now->fixed_r != before.fixed_r || now->fixed_g != before.fixed_g || now->fixed_b != before.fixed_b) {
        repeat_count("register $21", 0x32);
    }
    for (i = 0; i < 8; i++) {
        if (now->hdma[i].reg != before.hdma[i].reg || now->hdma[i].two != before.hdma[i].two
            || now->hdma[i].table != before.hdma[i].table) {
            repeat_count("HDMA channel", i);
        }
    }
    if (now->hdma_enabled != before.hdma_enabled) {
        repeat_count("register $42", 0x0C);
    }
    if (now->irq_on != before.irq_on || (now->irq_on && now->irq_row != before.irq_row)) {
        repeat_count("IRQ row", now->irq_row);
    }
    sdevkit__rachael = before;
}

/* One frame of the console; returns the bytes lost in it: those written during the picture
 * (in game_tick, which the vertical blank would otherwise forget) and those over the vertical
 * blank's budget (in game_vblank). */
static unsigned frame_step(const uint16_t pad[SDEVKIT_PADS])
{
    sdevkit__frame_stats s;
    unsigned lost;

    sdevkit__dbg_nboxes = 0;
    game_tick(pad);
    {
        uint32_t h = sdevkit__tick_hash();
        if (hashes != NULL) {
            fprintf(hashes, "%ld %08x\n", tick_count, (unsigned)h);
        }
        if (rec.on) {
            rec_tick(pad[0], h);
        }
        last_hash = h;
        tick_count++;
    }
    lost = sdevkit__stats().dma_lost;
    sdevkit__vblank();
    game_vblank();
    if (repeat_check && sdevkit__game_nmi != NULL) {
        repeat_vblank();
    }
    sound_tick = tick_count - 1;
    sdevkit__sfx_frame();
    sound_step();
    s = sdevkit__stats();
    picture();
    lost += s.dma_lost;
    s = sdevkit__stats();
    sprite_lines += (unsigned)s.range_over_lines + s.time_over_lines;
    return lost;
}

static void save_png(const char *path)
{
    Image img = { rgba, SDEVKIT__W, SDEVKIT__H, 1, PIXELFORMAT_UNCOMPRESSED_R8G8B8A8 };
    ExportImage(img, path);
}

/* --- the splash screen ------------------------------------------------------------------------ */
static int crt_ok, crt_on;              /* the filter compiled; it is shown */
static int splash_scale;                /* the window's first scale; 0: a check, no window */
static Texture2D splash_texture;
static long splash_count;               /* frames of the splash so far */
static const char *splash_out = ".";

static uint16_t keyboard(void);
static const char *show(Texture2D tex, sdevkit__run_state *run);

/* One frame of the splash (lib/splash/splash.h): the brightness written in the vertical blank,
 * the picture drawn; in the window shown, with the keyboard as pad 1; in a check, the screenshots
 * of the splash it asks for. */
static uint16_t sdevkit__splash_frame(uint8_t brightness)
{
    int i;

    sdevkit__vblank();
    sdevkit__write_reg(SDEVKIT_PPU_INIDISP, brightness);
    picture();
    splash_count++;
    if (splash_scale > 0) {
#ifdef __EMSCRIPTEN__
        static int due;                     /* ticks due in the browser's frame that are not shown */
        if (due > 0) {                      /* a slow screen: the splash keeps the clock's time */
            due--;
            return keyboard();
        }
        due = sdevkit__web_frame() - 1;
#else
        if (WindowShouldClose()) {
            CloseWindow();
            exit(0);
        }
#endif
        show(splash_texture, NULL);
        return keyboard();
    }
    for (i = 0; i < splash_nshot; i++) {
        if (splash_shots[i] == splash_count) {
            char name[512];
            snprintf(name, sizeof name, "%s/example_splash_%ld.png", splash_out, splash_count);
            save_png(name);
        }
    }
    return 0;
}

#include "../splash/splash.h"

/* Power on with this save RAM (null: as it is): the splash, the console reset again, then the
 * game. The recording begins with the save RAM of this moment. */
static void start(const uint8_t *sram)
{
    int i;

#if SDEVKIT_SRAM_SIZE > 0
    if (sram != NULL) {
        memcpy(sdevkit_sram(), sram, SDEVKIT_SRAM_SIZE);
    }
    memcpy(rec.sram, sdevkit_sram(), SDEVKIT_SRAM_SIZE);
#else
    (void)sram;
#endif
    sdevkit__reset();
    sdevkit__splash();
    sdevkit__reset();
    sdevkit__irq_handler = sdevkit__game_irq;   /* the game's IRQ, if it has one (sdevkit/irq.h) */
    sdevkit__dbg_reset();
    sdevkit__music_reset();
    if (cli_seed >= 0) {
        start_seed = (uint16_t)cli_seed;
    }
    for (i = 0; i < cli_nsets; i++) {
        add_set(start_sets, &start_nsets, cli_sets[i].name, strlen(cli_sets[i].name), cli_sets[i].value);
    }
    game_init(start_seed);
    for (i = 0; i < start_nsets; i++) {
        apply_set(&start_sets[i]);
    }
    (void)sdevkit__tick_hash();          /* as on the SNES, the first tick's checksum starts after game_init */
}

/* --- the save RAM file ------------------------------------------------------------------------ */
#if SDEVKIT_SRAM_SIZE > 0
static char sram_path[1024];                /* <game>.srm next to the program; empty: not kept */
static uint8_t sram_saved[SDEVKIT_SRAM_SIZE];   /* what the file holds */

/* Reads the file into the save RAM: what it has, the rest zero. */
static void sram_load(void)
{
    FILE *f;

#ifdef __EMSCRIPTEN__
    sdevkit__web_mount();
    snprintf(sram_path, sizeof sram_path, "/save/%s.srm", GAME_NAME);
#else
    snprintf(sram_path, sizeof sram_path, "%s%s.srm", GetApplicationDirectory(), GAME_NAME);
#endif
    memset(sdevkit_sram(), 0, SDEVKIT_SRAM_SIZE);
    f = fopen(sram_path, "rb");
    if (f != NULL) {
        size_t n = fread(sdevkit_sram(), 1, SDEVKIT_SRAM_SIZE, f);
        (void)n;
        fclose(f);
    }
    memcpy(sram_saved, sdevkit_sram(), SDEVKIT_SRAM_SIZE);
}

/* Writes the save RAM into the file when it is not what the file holds. */
static void sram_store(void)
{
    FILE *f;

    if (sram_path[0] == 0 || memcmp(sram_saved, sdevkit_sram(), SDEVKIT_SRAM_SIZE) == 0) {
        return;
    }
    f = fopen(sram_path, "wb");
    if (f == NULL || fwrite(sdevkit_sram(), 1, SDEVKIT_SRAM_SIZE, f) != SDEVKIT_SRAM_SIZE) {
        fprintf(stderr, "%s: cannot write the save RAM to %s\n", GAME_NAME, sram_path);
        sram_path[0] = 0;
    } else {
        memcpy(sram_saved, sdevkit_sram(), SDEVKIT_SRAM_SIZE);
    }
    if (f != NULL) {
        fclose(f);
    }
#ifdef __EMSCRIPTEN__
    if (sram_path[0] != 0) {
        sdevkit__web_sync();
    }
#endif
}
#endif

/* --- the window ------------------------------------------------------------------------------ */
/* The picture, with the filter or without, and the debug view when it is open, into a window (or a
 * texture) of w x h: the picture fills what the panel leaves as far as its shape allows, centred;
 * the rest stays black. Returns what the debug view changed. */
static const char *draw_frame(Texture2D tex, float w, float h, int filter, sdevkit__run_state *run)
{
    static sdevkit__run_state none;
    float pw = sdevkit__debug_is_open() ? w - SDEVKIT__PANEL_W : w;
    float s = pw / SDEVKIT__W < h / SDEVKIT__H ? pw / SDEVKIT__W : h / SDEVKIT__H;
    float dw = SDEVKIT__W * s, dh = SDEVKIT__H * s;
    Rectangle dst = { (pw - dw) / 2, (h - dh) / 2, dw, dh };

    ClearBackground(BLACK);
    if (filter) {
        sdevkit__crt_draw(dst, s);
    } else {
        DrawTexturePro(tex, (Rectangle){ 0, 0, SDEVKIT__W, SDEVKIT__H }, dst, (Vector2){ 0, 0 }, 0, WHITE);
    }
    return sdevkit__debug_draw(dst, s, w, h, run != NULL ? run : &none);
}

static const char *show(Texture2D tex, sdevkit__run_state *run)
{
    float w = (float)GetScreenWidth(), h = (float)GetScreenHeight();
    float pw, s;
    const char *changed;

    /* The keys before the drawing: EndDrawing polls the next ones on the desktop, and on the web,
     * where the browser has delivered them already, marks them as seen, so a key read after it is
     * never pressed there. */
    if (IsKeyPressed(KEY_TAB) && crt_ok) {
        crt_on = !crt_on;
    }
    if (DEBUG_VIEW) {
        sdevkit__debug_keys();
    }
    pw = sdevkit__debug_is_open() ? w - SDEVKIT__PANEL_W : w;
    s = pw / SDEVKIT__W < h / SDEVKIT__H ? pw / SDEVKIT__W : h / SDEVKIT__H;
    UpdateTexture(tex, rgba);
    if (crt_on) {
        sdevkit__crt_prepare(tex, s);
    }
    BeginDrawing();
    changed = draw_frame(tex, w, h, crt_on, run);
    EndDrawing();
    return changed;
}

static uint16_t keyboard(void)
{
    uint16_t p = 0;

    if (IsKeyDown(KEY_UP)) p |= 0x0800u;
    if (IsKeyDown(KEY_DOWN)) p |= 0x0400u;
    if (IsKeyDown(KEY_LEFT)) p |= 0x0200u;
    if (IsKeyDown(KEY_RIGHT)) p |= 0x0100u;
    if (IsKeyDown(KEY_Z)) p |= 0x8000u;           /* B */
    if (IsKeyDown(KEY_X)) p |= 0x0080u;           /* A */
    if (IsKeyDown(KEY_A)) p |= 0x4000u;           /* Y */
    if (IsKeyDown(KEY_S)) p |= 0x0040u;           /* X */
    if (IsKeyDown(KEY_Q)) p |= 0x0020u;           /* L */
    if (IsKeyDown(KEY_W)) p |= 0x0010u;           /* R */
    if (IsKeyDown(KEY_ENTER)) p |= 0x1000u;       /* Start */
    if (IsKeyDown(KEY_RIGHT_SHIFT) || IsKeyDown(KEY_BACKSPACE)) p |= 0x2000u;   /* Select */
    if (IsGamepadAvailable(0)) {
        if (IsGamepadButtonDown(0, GAMEPAD_BUTTON_LEFT_FACE_UP)) p |= 0x0800u;
        if (IsGamepadButtonDown(0, GAMEPAD_BUTTON_LEFT_FACE_DOWN)) p |= 0x0400u;
        if (IsGamepadButtonDown(0, GAMEPAD_BUTTON_LEFT_FACE_LEFT)) p |= 0x0200u;
        if (IsGamepadButtonDown(0, GAMEPAD_BUTTON_LEFT_FACE_RIGHT)) p |= 0x0100u;
        if (IsGamepadButtonDown(0, GAMEPAD_BUTTON_RIGHT_FACE_DOWN)) p |= 0x8000u;
        if (IsGamepadButtonDown(0, GAMEPAD_BUTTON_RIGHT_FACE_RIGHT)) p |= 0x0080u;
        if (IsGamepadButtonDown(0, GAMEPAD_BUTTON_RIGHT_FACE_LEFT)) p |= 0x4000u;
        if (IsGamepadButtonDown(0, GAMEPAD_BUTTON_RIGHT_FACE_UP)) p |= 0x0040u;
        if (IsGamepadButtonDown(0, GAMEPAD_BUTTON_LEFT_TRIGGER_1)) p |= 0x0020u;
        if (IsGamepadButtonDown(0, GAMEPAD_BUTTON_RIGHT_TRIGGER_1)) p |= 0x0010u;
        if (IsGamepadButtonDown(0, GAMEPAD_BUTTON_MIDDLE_RIGHT)) p |= 0x1000u;
        if (IsGamepadButtonDown(0, GAMEPAD_BUTTON_MIDDLE_LEFT)) p |= 0x2000u;
    }
    return p;
}

/* Register writes Rachael does not draw (sdevkit__undrawn): the SNES would show another picture. */
static void report_undrawn(FILE *out)
{
    if (sdevkit__rachael.undrawn > 0) {
        fprintf(out, "%s: %u register writes Rachael does not draw, the first $21%02X = $%02X "
                     "(the SNES would show something else)\n",
                GAME_NAME, sdevkit__rachael.undrawn, sdevkit__rachael.undrawn_reg, sdevkit__rachael.undrawn_value);
    }
}

/* Registers written while the picture was drawn, and groups of the register shadow changed
 * without their mark: the SNES would show something else. */
static void report_timing(FILE *out)
{
    if (sdevkit__rachael.drawing > 0) {
        fprintf(out, "%s: %u register writes while the picture is drawn, the first $21%02X = $%02X "
                     "(the SNES would change the picture from the line being drawn on: write it in game_vblank)\n",
                GAME_NAME, sdevkit__rachael.drawing, sdevkit__rachael.drawing_reg, sdevkit__rachael.drawing_value);
    }
    if (sdevkit__rachael.unmarked > 0) {
        fprintf(out, "%s: %u changes of sdevkit_ppu without their mark, the first in group $%02X "
                     "(sdevkit/easy/shadow.h: the SNES does not commit them)\n",
                GAME_NAME, sdevkit__rachael.unmarked, sdevkit__rachael.unmarked_group);
    }
    if (sdevkit__rachael.irq_hdma > 0) {
        fprintf(out, "%s: %u IRQ lines with more HDMA than game_irq declares, the first before row %u: "
                     "declared channels $%02X with %u bytes, ran channels $%02X with %u bytes "
                     "(sdevkit/irq.h, SDEVKIT_IRQ_HDMA: dampf takes the declared HDMA from the time after the wait)\n",
                GAME_NAME, sdevkit__rachael.irq_hdma, sdevkit__rachael.irq_hdma_row,
                sdevkit__rachael.irq_hdma_declared[0], sdevkit__rachael.irq_hdma_declared[1],
                sdevkit__rachael.irq_hdma_actual[0], sdevkit__rachael.irq_hdma_actual[1]);
    }
    if (repeated > 0) {
        fprintf(out, "%s: %u bytes the vertical blank changed when it ran again on the same published data, "
                     "the first a %s %u (sdevkit/easy/publish.h: the SNES runs it again while a tick overruns, "
                     "and would show something else)\n",
                GAME_NAME, repeated, repeated_what, repeated_at);
    }
}

/* DSP writes Rachael does not play (sdevkit__sound.unheard): the SNES would sound different. */
static void report_unheard(FILE *out)
{
    if (sdevkit__sound.unheard > 0) {
        fprintf(out, "%s: %u DSP writes Rachael does not play, the first $%02X = $%02X "
                     "(docs/sound.md: what Rachael's DSP plays)\n",
                GAME_NAME, sdevkit__sound.unheard, sdevkit__sound.unheard_reg, sdevkit__sound.unheard_value);
    }
    if (sdevkit__apu.hangs > 0 || sdevkit__apu.boot_rom_reads > 0) {
        fprintf(out, "%s: the sound driver on Rachael's SPC700 did not answer %u times and read the boot ROM %u times "
                     "(lib/rachael/apu.c)\n", GAME_NAME, (unsigned)sdevkit__apu.hangs, (unsigned)sdevkit__apu.boot_rom_reads);
    }
}

/* The window's title: the game, the tick, and what the debugger does. */
static void title(const sdevkit__run_state *run, int replaying)
{
    char t[200];

    snprintf(t, sizeof t, "%s (superdevkit) - tick %ld%s%s%s%s%s", GAME_NAME, tick_count,
             replaying ? " - replay" : "", run->paused ? " - paused (F5 on, F6 a tick, Shift+F6 back)" : "",
             run->fast ? " - fast" : "", run->slow ? " - slow" : "",
             rec.debug_tick >= 0 ? " - changed in the debug view" : "");
    SetWindowTitle(t);
}

/* F11: a mark at this tick, and the session so far into the next free <game>_rec_<n>.txt. */
static void flag(void)
{
    char name[64];
    int n;
    FILE *f;

    if (rec.nmarks < MAX_MARKS) {
        rec.marks[rec.nmarks++] = tick_count;
    }
    for (n = 0; n < 1000; n++) {
        snprintf(name, sizeof name, "%s_rec_%d.txt", GAME_NAME, n);
        f = fopen(name, "r");
        if (f == NULL) {
            break;
        }
        fclose(f);
    }
    if (rec_save(name)) {
        fprintf(stderr, "%s: tick %ld flagged, the recording is %s\n", GAME_NAME, tick_count, name);
#ifdef __EMSCRIPTEN__
        sdevkit__web_download(name);
#endif
    }
}

/* --- a tick back ------------------------------------------------------------------------------ */
/* What the program was started with, for starting it again. */
static struct {
    const char *program, *replay;
    int scale, no_crt, mute;
} launch;

#ifndef __EMSCRIPTEN__
/* An argument for _execvp, which joins them without quoting; elsewhere the argument itself. */
static char *exec_arg(const char *a)
{
#ifdef _WIN32
    size_t n = strlen(a) + 3;
    char *q = grow(NULL, n);
    snprintf(q, n, "\"%s\"", a);
    return q;
#else
    return (char *)a;
#endif
}

/* Shift+F6: a game's state cannot be rewound (its variables are its own), so the program starts
 * again and plays the session up to the tick before, fast and without the splash, then pauses.
 * A replay still playing starts from its own file; a session goes into <game>_back.txt first. */
static void restart_at(long tick, int replaying)
{
    static char file[128], number[32], scale_text[16], seed_text[32], set_text[MAX_SETS][96];
    char *args[16 + 2 * MAX_SETS];
    int n = 0, i;
    const char *replay = launch.replay;

    if (!replaying) {
        snprintf(file, sizeof file, "%s_back.txt", GAME_NAME);
        if (!rec_save(file)) {
            return;
        }
        replay = file;
    }
    if (rec.debug_tick >= 0) {
        fprintf(stderr, "%s: a tick back leaves out what the debug view changed\n", GAME_NAME);
    }
#if SDEVKIT_SRAM_SIZE > 0
    if (!replaying) {
        sram_store();
    }
#endif
    args[n++] = exec_arg(launch.program);
    snprintf(scale_text, sizeof scale_text, "%d", launch.scale);
    args[n++] = "--scale";
    args[n++] = scale_text;
    if (launch.no_crt) {
        args[n++] = "--no-crt";
    }
    if (launch.mute) {
        args[n++] = "--mute";
    }
    if (replaying) {                        /* a file of the session has them already */
        if (cli_seed >= 0) {
            snprintf(seed_text, sizeof seed_text, "%ld", cli_seed);
            args[n++] = "--seed";
            args[n++] = seed_text;
        }
        for (i = 0; i < cli_nsets; i++) {
            snprintf(set_text[i], sizeof set_text[i], "%.63s=%ld", cli_sets[i].name, cli_sets[i].value);
            args[n++] = "--set";
            args[n++] = exec_arg(set_text[i]);
        }
    }
    snprintf(number, sizeof number, "%ld", tick);
    args[n++] = "--replay";
    args[n++] = exec_arg(replay);
    args[n++] = "--jump";
    args[n++] = number;
    args[n] = NULL;
    if (audio_on) {
        UnloadAudioStream(stream);
        CloseAudioDevice();
    }
    CloseWindow();
    fflush(NULL);
#ifdef _WIN32
    _execvp(launch.program, (const char *const *)args);
#else
    execvp(launch.program, args);
#endif
    fprintf(stderr, "%s: cannot start %s again\n", GAME_NAME, launch.program);
    exit(2);
}
#endif

static int window(int scale, int no_crt, const char *replay_file, int mute, long jump)
{
    Texture2D tex;
    unsigned lost = 0;
    int shots = 0;
    Input replay;
    int replaying = 0, reported = 0, next_mark = 0, jumping = jump > 0;
    int f6_quiet = jump >= 0 ? 30 : 0;      /* after a tick back, the key still held arrives as a new press */
    long shown_tick = -1, frames = 0;
    sdevkit__run_state run = { 0 };

    if (replay_file != NULL) {
        int m;
        if (!load_input(replay_file, &replay, 0)) {
            return 2;
        }
        replaying = 1;
        if (jump > replay.ticks) {
            fprintf(stderr, "%s: --jump %ld, but the recording has %ld ticks\n", GAME_NAME, jump, replay.ticks);
            return 2;
        }
        for (m = 0; m < replay.nmarks && rec.nmarks < MAX_MARKS; m++) {
            rec.marks[rec.nmarks++] = replay.marks[m];   /* a new recording keeps the old marks */
        }
    }
    SetTraceLogLevel(LOG_WARNING);
    SetConfigFlags(FLAG_WINDOW_RESIZABLE);
#ifdef __EMSCRIPTEN__
    {
        int w, h;                           /* the canvas fills the page; raylib follows its size */
        sdevkit__web_size(&w, &h);
        (void)scale;
        InitWindow(w, h, GAME_NAME);
    }
#else
    InitWindow(SDEVKIT__W * scale, SDEVKIT__H * scale, GAME_NAME " (superdevkit)");
    SetTargetFPS(60);
#endif
    {
        Image img = { rgba, SDEVKIT__W, SDEVKIT__H, 1, PIXELFORMAT_UNCOMPRESSED_R8G8B8A8 };
        tex = LoadTextureFromImage(img);
    }
    crt_ok = sdevkit__crt_load();
    crt_on = crt_ok && !no_crt;
    sound_rate = 600000;                    /* the window's 60 frames a second */
    if (!mute) {                            /* --mute: no audio device, so no effects and no music */
        InitAudioDevice();
        if (IsAudioDeviceReady()) {
            SetAudioStreamBufferSizeDefault(AUDIO_CHUNK);
            stream = LoadAudioStream(SDEVKIT__DSP_RATE, 16, 2);
            PlayAudioStream(stream);
            audio_on = 1;
        }
    }
    splash_texture = tex;
    splash_scale = jump >= 0 ? 0 : scale;   /* a jump shows no splash */
    if (jump >= 0) {
        splash_nshot = 0;
        run.paused = jump == 0;
    }
    rec.on = 1;
#if SDEVKIT_SRAM_SIZE > 0
    if (!replaying) {
        sram_load();                        /* a replay starts with its own and keeps no file */
    }
#endif
    start(replaying ? replay.sram : NULL);
#ifdef __EMSCRIPTEN__
    for (;;) {
        int due = sdevkit__web_frame();     /* the browser's next frame, and the ticks the clock has due */
#else
    while (!WindowShouldClose()) {
        int due = 1;                        /* EndDrawing waited for the frame (SetTargetFPS) */
#endif
        int steps;
        int k, run_key;
        const char *changed;
        if (f6_quiet > 0) {
            f6_quiet--;
        } else if (DEBUG_VIEW && IsKeyPressed(KEY_F6)) {
#ifndef __EMSCRIPTEN__
            if ((IsKeyDown(KEY_LEFT_SHIFT) || IsKeyDown(KEY_RIGHT_SHIFT)) && tick_count > 0) {
                restart_at(tick_count - 1, replaying);
            }
            if (!IsKeyDown(KEY_LEFT_SHIFT) && !IsKeyDown(KEY_RIGHT_SHIFT))
#endif
            run.step = 1;
        }
        /* slow motion: a tick every fourth one due */
        steps = run.paused ? (run.step ? 1 : 0) : run.fast ? 8 * due : run.slow ? (int)((frames + due + 3) / 4 - (frames + 3) / 4)
                : due;
        run.step = 0;
        if (jumping) {                      /* --jump: as fast as the window stays alive */
            steps = jump - tick_count > 256 ? 256 : (int)(jump - tick_count);
        }
        frames += due;
        if (DEBUG_VIEW && IsKeyPressed(KEY_F5)) {
            run.paused = !run.paused;
        }
        if (DEBUG_VIEW && IsKeyPressed(KEY_F7)) {
            run.fast = !run.fast;
            run.slow = 0;
        }
        if (DEBUG_VIEW && IsKeyPressed(KEY_F8)) {
            run.slow = !run.slow;
            run.fast = 0;
        }
        if (IsKeyPressed(KEY_F11)) {
            flag();
        }
        for (k = 0; k < steps; k++) {
            uint16_t pad[SDEVKIT_PADS] = { 0, 0 };
            long t = tick_count;
            if (replaying && t >= replay.ticks) {
                replaying = 0;                      /* the recording is over: the keyboard plays on */
                fprintf(stderr, "%s: the replay ended at tick %ld\n", GAME_NAME, t);
            }
            pad[0] = replaying ? replay.pad[t] : keyboard();
            lost += frame_step(pad);
            if (replaying && replay.has_hash[t] && replay.hash[t] != last_hash && !reported) {
                fprintf(stderr, "%s: tick %ld has checksum %08x, the recording %08x: from here it plays "
                                "another game\n", GAME_NAME, t, (unsigned)last_hash, (unsigned)replay.hash[t]);
                reported = 1;
                run.paused = 1;
                jumping = 0;
            }
            if (replaying && next_mark < replay.nmarks && tick_count == replay.marks[next_mark]) {
                if (!jumping) {
                    fprintf(stderr, "%s: the mark at tick %ld\n", GAME_NAME, tick_count);
                    run.paused = 1;
                }
                next_mark++;
            }
            if (run.paused) {
                break;
            }
        }
        if (jumping && tick_count >= jump) {
            jumping = 0;
            run.paused = 1;
        }
        audio_feed();
        music_step(run.paused);
        run.tick = tick_count;
        run.lost = lost;
        if (IsKeyPressed(KEY_F12)) {            /* before show(), as its keys */
            char name[64];
            snprintf(name, sizeof name, "%s_%d.png", GAME_NAME, shots++);
            save_png(name);
#ifdef __EMSCRIPTEN__
            sdevkit__web_download(name);
#endif
        }
        run_key = DEBUG_VIEW && (IsKeyPressed(KEY_F5) || IsKeyPressed(KEY_F7) || IsKeyPressed(KEY_F8));
        changed = show(tex, &run);
        if (changed != NULL && rec.debug_tick < 0) {
            rec.debug_tick = tick_count;
            rec.debug_name = changed;
            fprintf(stderr, "%s: the debug view changed %s before tick %ld: a replay of this session plays "
                            "another game from there\n", GAME_NAME, changed, tick_count);
            shown_tick = -1;
        }
        if (tick_count != shown_tick || run_key || run.step) {
            if ((tick_count & 15) == 0 || run.paused || run.fast || run.slow || tick_count - shown_tick != 1) {
                title(&run, replaying);
            }
            shown_tick = tick_count;
        }
#if SDEVKIT_SRAM_SIZE > 0
        if (tick_count % 30 == 0) {
            sram_store();
        }
#endif
    }
#if SDEVKIT_SRAM_SIZE > 0
    sram_store();
#endif
    sdevkit__debug_unload();
    sdevkit__crt_unload();
    UnloadTexture(tex);
    if (music_loaded) {
        UnloadMusicStream(music);
    }
    if (audio_on) {
        UnloadAudioStream(stream);
        CloseAudioDevice();
    }
    CloseWindow();
    if (lost > 0) {
        fprintf(stderr, "%s: %u bytes would not have reached the PPU on the SNES\n", GAME_NAME, lost);
    }
    report_undrawn(stderr);
    report_timing(stderr);
    report_unheard(stderr);
    return 0;
}

/* --- without a window: a check ---------------------------------------------------------------- */
static uint16_t button(const char *name)
{
    size_t i;

    for (i = 0; i < NBUTTONS; i++) {
        if (strcmp(BUTTONS[i].name, name) == 0) {
            return BUTTONS[i].bit;
        }
    }
    fprintf(stderr, "check: unknown button '%s'\n", name);
    exit(2);
}

/* The debug view after a check, into a PNG: a hidden window (the drawing needs one), the picture
 * and the panel of the tab drawn into a texture of the window's size at scale 3. */
static int view_shot(const char *path, int tab)
{
    const int w = SDEVKIT__W * 3 + SDEVKIT__PANEL_W, h = SDEVKIT__H * 3;
    Texture2D tex;
    RenderTexture2D target;
    Image shot;
    sdevkit__run_state run = { 0 };
    int ok;

    SetConfigFlags(FLAG_WINDOW_HIDDEN);
    InitWindow(w, h, GAME_NAME " (superdevkit) - view shot");
    {
        Image img = { rgba, SDEVKIT__W, SDEVKIT__H, 1, PIXELFORMAT_UNCOMPRESSED_R8G8B8A8 };
        tex = LoadTextureFromImage(img);
    }
    target = LoadRenderTexture(w, h);
    sdevkit__debug_set_open(1, tab);
    run.tick = tick_count;
    run.paused = 1;
    BeginTextureMode(target);
    draw_frame(tex, (float)w, (float)h, 0, &run);
    EndTextureMode();
    BeginTextureMode(target);                /* the tiles' texture is filled while drawing: once more */
    draw_frame(tex, (float)w, (float)h, 0, &run);
    EndTextureMode();
    shot = LoadImageFromTexture(target.texture);
    ImageFlipVertical(&shot);
    ok = ExportImage(shot, path);
    UnloadImage(shot);
    sdevkit__debug_unload();
    UnloadRenderTexture(target);
    UnloadTexture(tex);
    CloseWindow();
    if (!ok) {
        fprintf(stderr, "check: cannot write %s\n", path);
        return 2;
    }
    return 0;
}

/* Plays the input of a check.txt (or a recording) without a window. With a recording's
 * checksums, a tick that differs is reported, and the exit status is 1. */
static int check(const char *path, const char *out, const char *record, const char *wav_file)
{
    Input in;
    long f, differs = -1;
    unsigned lost = 0;

    if (!load_input(path, &in, 600)) {
        return 2;
    }
    splash_out = out;
    repeat_check = 1;
    {
        char name[512];
        snprintf(name, sizeof name, "%s/hashes.txt", out);
        hashes = fopen(name, "wb");   /* "b": the same bytes on Windows, without CR */
        if (hashes == NULL) {
            fprintf(stderr, "check: cannot write %s\n", name);
            return 2;
        }
    }
    {
        char name[512];
        snprintf(name, sizeof name, "%s/sound.txt", out);
        sound_log = fopen(name, "wb");
        if (sound_log == NULL) {
            fprintf(stderr, "check: cannot write %s\n", name);
            return 2;
        }
        sdevkit__sound.log = log_sent;
    }
    if (wav_file != NULL) {
        wav = fopen(wav_file, "wb");
        if (wav == NULL) {
            fprintf(stderr, "check: cannot write %s\n", wav_file);
            return 2;
        }
        wav_header(wav, 0);
    }
    rec.on = record != NULL;
    sound_tick = -1;
    start(in.sram);
    fprintf(sound_log, "aram %08x\n", (unsigned)sdevkit__sound.upload_hash);
    for (f = 0; f < in.ticks; f++) {
        uint16_t pad[SDEVKIT_PADS] = { 0, 0 };
        unsigned l;
        int i;
        pad[0] = in.pad[f];
        l = frame_step(pad);
        if (l > 0) {
            printf("lost frame %ld: %u bytes\n", f + 1, l);
        }
        lost += l;
        if (differs < 0 && in.has_hash[f] && in.hash[f] != last_hash) {
            differs = f;
            printf("tick %ld has checksum %08x, the recording %08x\n", f, (unsigned)last_hash, (unsigned)in.hash[f]);
        }
        for (i = 0; i < in.nshots; i++) {
            if (in.shots[i] == f + 1) {
                char name[512];
                snprintf(name, sizeof name, "%s/example_shot_%ld.png", out, f + 1);
                save_png(name);
            }
        }
    }
    fclose(hashes);
    hashes = NULL;
    sdevkit__sound.log = NULL;
    fclose(sound_log);
    sound_log = NULL;
    if (wav != NULL) {
        fseek(wav, 0, SEEK_SET);
        wav_header(wav, wav_frames);
        fclose(wav);
        wav = NULL;
    }
    if (record != NULL) {
        int i;
        for (i = 0; i < in.nmarks && rec.nmarks < MAX_MARKS; i++) {
            rec.marks[rec.nmarks++] = in.marks[i];
        }
        if (!rec_save(record)) {
            return 2;
        }
    }
    report_undrawn(stdout);
    report_timing(stdout);
    report_unheard(stdout);
    printf("frames %ld ticks %ld lost %u undrawn %u unheard %u sprites %u drawing %u unmarked %u refused %u repeated %u\n",
           in.ticks, in.ticks, lost, sdevkit__rachael.undrawn, sdevkit__sound.unheard, sprite_lines,
           sdevkit__rachael.drawing, sdevkit__rachael.unmarked, sdevkit__queue_refused(), repeated);
    return lost > 0 || sdevkit__rachael.undrawn > 0 || sdevkit__rachael.drawing > 0 || sdevkit__rachael.irq_hdma > 0
            || sdevkit__rachael.unmarked > 0
           || sdevkit__sound.unheard > 0 || sdevkit__apu.hangs > 0 || sdevkit__apu.boot_rom_reads > 0
           || repeated > 0 || differs >= 0 ? 1 : 0;
}

/* The options, the same on the web, where the page passes none (Module.callMain takes them, after
 * Module.FS has the files they name) and the view shot is missing: it needs a hidden window. */
#ifdef __EMSCRIPTEN__
#define VIEW_USAGE ""
#else
#define VIEW_USAGE "                 [--view-shot view.png [--view-tab 0..3]]\n"
#endif

int main(int argc, char **argv)
{
    const char *check_file = NULL;
    const char *replay_file = NULL;
    const char *record_file = NULL;
    const char *wav_file = NULL;
    const char *view_file = NULL;
    const char *out = ".";
    int view_tab = 0;
    int scale = 3;
    int no_crt = 0;
    int mute = 0;
    long jump = -1;
    int i;

    for (i = 1; i < argc; i++) {
        if (strcmp(argv[i], "--check") == 0 && i + 1 < argc) {
            check_file = argv[++i];
        } else if (strcmp(argv[i], "--replay") == 0 && i + 1 < argc) {
            replay_file = argv[++i];
        } else if (strcmp(argv[i], "--record") == 0 && i + 1 < argc) {
            record_file = argv[++i];
        } else if (strcmp(argv[i], "--wav") == 0 && i + 1 < argc) {
            wav_file = argv[++i];
        } else if (strcmp(argv[i], "--out") == 0 && i + 1 < argc) {
            out = argv[++i];
        } else if (strcmp(argv[i], "--scale") == 0 && i + 1 < argc) {
            scale = atoi(argv[++i]);
#ifndef __EMSCRIPTEN__
        } else if (strcmp(argv[i], "--view-shot") == 0 && i + 1 < argc) {
            view_file = argv[++i];
        } else if (strcmp(argv[i], "--view-tab") == 0 && i + 1 < argc) {
            view_tab = atoi(argv[++i]);
#endif
        } else if (strcmp(argv[i], "--no-crt") == 0) {
            no_crt = 1;
        } else if (strcmp(argv[i], "--mute") == 0) {
            mute = 1;
        } else if (strcmp(argv[i], "--jump") == 0 && i + 1 < argc) {
            jump = whole("--jump", argv[++i]);
        } else if (strcmp(argv[i], "--seed") == 0 && i + 1 < argc) {
            cli_seed = seed_of(argv[++i]);
        } else if (strcmp(argv[i], "--set") == 0 && i + 1 < argc && strchr(argv[i + 1], '=') != NULL) {
            const char *eq = strchr(argv[++i], '=');
            add_set(cli_sets, &cli_nsets, argv[i], (size_t)(eq - argv[i]), whole("--set", eq + 1));
        } else {
            fprintf(stderr, "usage: %s [--scale N] [--no-crt] [--mute] [--seed N] [--set name=value] [--replay recording.txt [--jump TICK]]\n"
                            "       %s --check check.txt [--seed N] [--set name=value] [--out dir] [--record recording.txt] [--wav sound.wav]\n"
                            VIEW_USAGE, argv[0], argv[0]);
            return 2;
        }
    }
    if (check_file != NULL) {
        int status;
        SetTraceLogLevel(LOG_WARNING);
        status = check(check_file, out, record_file, wav_file);
        if (view_file != NULL) {
            int v = view_shot(view_file, view_tab);
            if (v != 0) {
                status = v;
            }
        }
        return status;
    }
    if (jump >= 0 && replay_file == NULL) {
        fprintf(stderr, "%s: --jump goes with --replay\n", GAME_NAME);
        return 2;
    }
    launch.program = argv[0];
    launch.replay = replay_file;
    launch.scale = scale < 1 ? 1 : scale;
    launch.no_crt = no_crt;
    launch.mute = mute;
    return window(launch.scale, no_crt, replay_file, mute, jump);
}
