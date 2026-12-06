/*
 * metasprite: 16 moving metasprites, each eight sub-sprites (a 32 x 32 character made of 16 x 16
 * tiles). Every tick re-stages every metasprite's eight OAM entries from its position, and packs
 * the sixteen staged blocks into shadow_oam with a struct assignment: sixteen 32-byte copies a
 * tick, the pattern MVN is for.
 *
 *   enemies[i].visual   (32 bytes, 8 OAM entries, in WRAM)
 *   shadow_oam[i]       (32 bytes, same shape, also in WRAM)
 *
 * At the end of the tick, game_vblank DMAs shadow_oam into OAM. The DMA is one write regardless
 * of the compiler; the copy that dampf controls is the pack step in game_tick.
 */
#include <stdint.h>
#include "sdevkit/loop.h"
#include "sdevkit/snes.h"
#include "sdevkit/easy/shadow.h"
#include "sprite_gfx.h"

constexpr uint16_t VRAM_SPRITES = 0x4000;
constexpr uint8_t  N            = 16;   /* metasprites on screen */
constexpr uint8_t  SUBS         = 8;    /* 2 x 4 sub-sprites per metasprite (each 16 x 16 pixels) */

typedef struct { uint8_t bytes[SUBS * 4]; } oam_block_t;

static struct {
    oam_block_t visual;
    int16_t x, y;
    int8_t  vx, vy;
    uint8_t anim;
} enemies[N];

static oam_block_t shadow_oam[N];                 /* 16 * 32 = 512 bytes: the full OAM low table */
static uint8_t     shadow_oam_high[32];           /* 128 sprites' size+x9 bits, packed */

/* The sub-sprite offsets inside a 2 x 4 metasprite (16-pixel steps). */
static const int8_t sub_dx[SUBS] = { 0, 16,  0, 16,  0, 16,  0, 16 };
static const int8_t sub_dy[SUBS] = { 0,  0, 16, 16, 32, 32, 48, 48 };

/* Fills eight OAM entries into *out from (x, y) with the given attribute byte. */
static void stage(int16_t x, int16_t y, uint8_t attr, oam_block_t *out)
{
    for (uint8_t i = 0; i < SUBS; i++) {
        int16_t sx = x + sub_dx[i];
        int16_t sy = y + sub_dy[i];
        out->bytes[i * 4 + 0] = (uint8_t)sx;
        out->bytes[i * 4 + 1] = (uint8_t)(sy - 1);
        out->bytes[i * 4 + 2] = 0;           /* every sub-sprite shows tile 0 */
        out->bytes[i * 4 + 3] = attr;
    }
}

void game_init(uint16_t seed)
{
    (void)seed;
    sdevkit_ppu.bgmode = SDEVKIT_BG_MODE1;
    sdevkit_ppu.tm = SDEVKIT_OBJ_ENABLE;
    sdevkit_ppu.obsel = SDEVKIT_OBSEL(VRAM_SPRITES, SDEVKIT_OBJ_SIZE16_L32);
    sdevkit_vram_copy(VRAM_SPRITES, sprite_gfx_tiles, SPRITE_GFX_TILES_SIZE);
    sdevkit_cgram_copy(128, sprite_gfx_pal, SPRITE_GFX_PAL_SIZE);

    /* Lay the metasprites out in a 4 x 4 grid, every other row drifting the other way. */
    for (uint8_t i = 0; i < N; i++) {
        enemies[i].x = (int16_t)((i & 3) * 48 + 8);
        enemies[i].y = (int16_t)((i >> 2) * 48 + 8);
        enemies[i].vx = (i & 1) ? -1 : 1;
        enemies[i].vy = (i & 2) ? -1 : 1;
        enemies[i].anim = 0;
    }
    /* The high table's size bits: every sub-sprite is small (16 x 16, chosen by obsel). */
    for (uint8_t b = 0; b < 32; b++) {
        shadow_oam_high[b] = 0;
    }
    sdevkit_ppu.inidisp = 15;
}

void game_tick(const uint16_t pad[SDEVKIT_PADS])
{
    (void)pad;
    for (uint8_t i = 0; i < N; i++) {
        /* bounce inside a safe rectangle so the sprites stay visible */
        enemies[i].x = (int16_t)(enemies[i].x + enemies[i].vx);
        enemies[i].y = (int16_t)(enemies[i].y + enemies[i].vy);
        if (enemies[i].x < 0) {
            enemies[i].x = 0;
            enemies[i].vx = (int8_t)-enemies[i].vx;
        } else if (enemies[i].x > 192) {
            enemies[i].x = 192;
            enemies[i].vx = (int8_t)-enemies[i].vx;
        }
        if (enemies[i].y < 0) {
            enemies[i].y = 0;
            enemies[i].vy = (int8_t)-enemies[i].vy;
        } else if (enemies[i].y > 160) {
            enemies[i].y = 160;
            enemies[i].vy = (int8_t)-enemies[i].vy;
        }
        enemies[i].anim++;
        uint8_t attr = SDEVKIT_OAM_ATTR(0, 3, 0, 0);
        stage(enemies[i].x, enemies[i].y, attr, &enemies[i].visual);
    }
    /* the pack step: 16 struct copies of 32 bytes each, the MVN target */
    for (uint8_t i = 0; i < N; i++) {
        shadow_oam[i] = enemies[i].visual;
    }
    /* the sprite table every tick writes is 512 + 32 = 544 bytes; hash the pack step's output */
    sdevkit_dbg_hash(shadow_oam, (uint16_t)sizeof shadow_oam);
}

void game_vblank(void)
{
    sdevkit_shadow_commit();
    sdevkit_oam_copy(0, shadow_oam, (uint16_t)sizeof shadow_oam);
    sdevkit_oam_copy(512, shadow_oam_high, (uint16_t)sizeof shadow_oam_high);
}
