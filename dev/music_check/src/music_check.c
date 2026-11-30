/*
 * The kit's check of SNES music (ADR-6G3HKN6P): Krautrecker's driver plays a song, and two sound
 * effects play through it on the voices the song leaves. The music comes first and the effects
 * after, so sdevkit_sfx_init loads the song again with the effects' samples.
 *
 * Every 30 ticks a gem, every 45 a landing. Start stops the music; A plays the song (the same one
 * again: no load, only PLAY); Select plays the chase, a file the SNES does not play, which stops
 * the song there. The checks compare what the CPU sends (sound.txt) on the SNES and the desktop.
 */
#include <stdint.h>
#include "sdevkit/loop.h"
#include "sdevkit/easy.h"
#include "font_gfx.h"
#include "music.h"
#include "sfx.h"

#define VRAM_FONT 0x0000
#define VRAM_MAP  0x1000
#define TILE_FONT 32

static const char FONT[] = " 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ!-:.";

static uint16_t map[32 * 32];
static uint16_t ticks;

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
}

void game_init(uint16_t seed)
{
    (void)seed;
    sdevkit_ppu.bgmode = SDEVKIT_BG_MODE1;
    sdevkit_ppu.tm = SDEVKIT_BG1_ENABLE;
    sdevkit_ppu.bgnba[0] = SDEVKIT_BGNBA(VRAM_FONT, 0);
    sdevkit_ppu.bgsc[0] = SDEVKIT_BGSC(VRAM_MAP, SDEVKIT_SC_32x32);
    sdevkit_ppu.vofs[0] = 0x3FF;
    sdevkit_vram_copy(VRAM_FONT, font_gfx_tiles, FONT_GFX_TILES_SIZE);
    sdevkit_cgram_copy(0, font_gfx_pal, FONT_GFX_PAL_SIZE);
    print(9, 8, "MUSIC CHECK");
    print(4, 12, "START: STOP  A: SPRITE RUN");
    print(4, 14, "SELECT: CHASE");
    sdevkit_vram_copy(VRAM_MAP, map, sizeof map);
    sdevkit_ppu.inidisp = 15;
    sdevkit_music_init(&music_bank);
    sdevkit_music_play(MUSIC_SPRITE_RUN);
    sdevkit_sfx_init(&sfx_bank);
}

void game_tick(const uint16_t pad[SDEVKIT_PADS])
{
    ticks++;
    if (ticks % 30 == 0) {
        sdevkit_sfx_play(SFX_GEM);
    }
    if (ticks % 45 == 0) {
        sdevkit_sfx_play(SFX_LAND);
    }
    if (pad[0] & SDEVKIT_KEY_START) {
        sdevkit_music_stop();
    }
    if (pad[0] & SDEVKIT_KEY_A) {
        sdevkit_music_play(MUSIC_SPRITE_RUN);
    }
    if (pad[0] & SDEVKIT_KEY_SELECT) {
        sdevkit_music_play(MUSIC_CHASE);
    }
    sdevkit_dbg_hash(&ticks, sizeof ticks);
}

void game_vblank(void)
{
    sdevkit_commit();
}
