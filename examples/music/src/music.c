/*
 * music: a title screen with a song. Sprite Run, written in Krautrecker (the tracker for SNES
 * music) and exported as a zip, plays on Krautrecker's driver on the SPC700; two sound effects play
 * through the same driver, on the two voices the song leaves to them (docs/sound.md, Music).
 *
 * A and B play the effects, Start stops the song and plays it again. The desktop plays the
 * effects but not the song, for now.
 *
 * The music is two calls in game_init: sdevkit_music_init hands the build's music_bank to the
 * library, which uploads the driver, and sdevkit_music_play loads the song into the audio RAM
 * and starts it. The screen is switched on first, so the title shows during the two seconds of
 * the load.
 */
#include <stdint.h>
#include "sdevkit/loop.h"
#include "sdevkit/easy.h"
#include "font_gfx.h"
#include "music.h"
#include "sfx.h"

constexpr uint16_t VRAM_FONT = 0x0000;  /* background tiles, in 16-bit words */
constexpr uint16_t VRAM_MAP  = 0x1000;  /* the background map: 32 x 32 entries */
constexpr uint8_t  TILE_FONT = 32;      /* the first character of assets/font_gfx.png */

static const char FONT[] = " 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ!-:.";

static uint16_t map[32 * 32];  /* the background map in RAM; queued for the vertical blank */
static uint8_t map_changed;
static uint8_t playing;        /* the song plays */
static uint16_t held;          /* the buttons of the last tick, for presses */

/* Writes text into the map, at column x and row y (in tiles of 8 x 8 pixels). */
static void print(uint8_t x, uint8_t y, const char *s)
{
    while (*s != 0) {
        uint8_t i = 0;
        while (FONT[i] != 0 && FONT[i] != *s) {
            i++;
        }
        map[(uint16_t)y * 32 + x] = (uint16_t)(TILE_FONT + (FONT[i] != 0 ? i : 0));
        x++;
        s++;
    }
    map_changed = 1;
}

static void show_state(void)
{
    print(12, 20, playing ? "PLAYING" : "STOPPED");
}

void game_init(uint16_t seed)
{
    (void)seed;
    sdevkit_ppu.bgmode = SDEVKIT_BG_MODE1;
    sdevkit_ppu.tm = SDEVKIT_BG1_ENABLE;
    sdevkit_ppu.bgnba[0] = SDEVKIT_BGNBA(VRAM_FONT, 0);
    sdevkit_ppu.bgsc[0] = SDEVKIT_BGSC(VRAM_MAP, SDEVKIT_SC_32x32);
    sdevkit_ppu.vofs[0] = 0x3FF;                               /* the map's first line on the screen's first line */
    sdevkit_vram_copy(VRAM_FONT, font_gfx_tiles, FONT_GFX_TILES_SIZE);   /* the screen is off: copy at once */
    sdevkit_cgram_copy(0, font_gfx_pal, FONT_GFX_PAL_SIZE);
    print(11, 6, "SPRITE RUN");
    print(3, 8, "A SONG MADE IN KRAUTRECKER");
    print(6, 13, "START: STOP OR PLAY");
    print(7, 15, "A: GEM     B: LAND");
    playing = 1;
    show_state();
    sdevkit_vram_copy(VRAM_MAP, map, sizeof map);
    map_changed = 0;
    sdevkit_commit();                                          /* the registers, then the screen on */
    sdevkit_reg_write(SDEVKIT_PPU_INIDISP, 15);                /* the title shows while the song loads */
    sdevkit_ppu.inidisp = 15;
    sdevkit_music_init(&music_bank);                           /* Krautrecker's driver */
    sdevkit_sfx_init(&sfx_bank);                               /* the effects, through it */
    sdevkit_music_play(MUSIC_SPRITE_RUN);                      /* loads the song and the effects, and plays */
}

void game_tick(const uint16_t pad[SDEVKIT_PADS])
{
    uint16_t pressed = pad[0] & (uint16_t)~held;

    held = pad[0];
    if (pressed & SDEVKIT_KEY_A) {
        sdevkit_sfx_play(SFX_GEM);
    }
    if (pressed & SDEVKIT_KEY_B) {
        sdevkit_sfx_play(SFX_LAND);
    }
    if (pressed & SDEVKIT_KEY_START) {
        if (playing) {
            sdevkit_music_stop();
        } else {
            sdevkit_music_play(MUSIC_SPRITE_RUN);              /* in the audio RAM still: it starts at once */
        }
        playing = (uint8_t)!playing;
        show_state();
    }
    if (map_changed && sdevkit_queue_vram(VRAM_MAP, map, sizeof map)) {
        map_changed = 0;
    }
    /* the checks compare the SNES and the desktop after every tick */
    sdevkit_dbg_hash(&playing, 1);
}

void game_vblank(void)
{
    sdevkit_commit();
}
