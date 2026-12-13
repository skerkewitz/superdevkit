/*
 * The stage: its map, the camera, the columns that come into view, the waves and checkpoints.
 *
 * The stages are level files, assets/stage1.map.json to stage3: 224 x 14 cells of 16 x 16 pixels,
 * the wall behind them, the waves and the checkpoints, edited with the Map Lab (tools/map_lab.md).
 * superdevkit build makes stage1.h to stage3.h from them, lists and grids as macros, and the
 * tables below come from those: a new enemy of the level file needs its E_ name in ertuep.h, a new
 * picture its SHEET_ number here; a new palette needs nothing. The look of a cell (the tile of its top, middle or bottom, by
 * the rules of the level file) is chosen by the build, so the game looks at no neighbours.
 *
 * Layer 1 (BG1) shows the stage in 16 x 16 tiles: its map of 64 x 32 entries is 1024 pixels wide,
 * and the column about to come into view is built in RAM and copied down the map in the next
 * vertical blank (sdevkit_dma_copy_vram_column), one column every 32 frames at the usual speed.
 * Layer 2 (BG2) is the wall behind, scrolled at half the speed: a picture of 16 x 14 cells per
 * room that repeats every 256 pixels.
 *
 * Stage 3, das Festzelt, has an empty level: it is a mode 7 picture flown over from above
 * (festzelt.c), with nothing solid in it. It shares the camera, the waves and the checkpoints.
 */
#include "ertuep.h"
#include "stage1.h"
#include "stage2.h"
#include "stage3.h"

constexpr uint16_t VRAM_BG1_MAP = 0x4000;   /* 64 x 32: the left half, the right 0x400 words on */
constexpr uint16_t VRAM_BG2_MAP = 0x4800;
static inline uint16_t PAL(uint8_t n) { return (uint16_t)(n << 10); }

static_assert(STAGE1_WIDTH == STAGE_COLS && STAGE1_HEIGHT == ROWS, "stage 1 has the size of a stage");
static_assert(STAGE2_WIDTH == STAGE_COLS && STAGE2_HEIGHT == ROWS, "stage 2 has the size of a stage");
static_assert(STAGE3_WIDTH == STAGE_COLS && STAGE3_HEIGHT == ROWS, "stage 3 has the size of a stage");
static_assert(STAGE1_LEVEL_COUNT == 1 && STAGE2_LEVEL_COUNT == 1 && STAGE3_LEVEL_COUNT == 1, "a file is one stage");

/* The stages: for every cell its look, a number into the tables below. */
static const uint8_t STAGE1[1][ROWS][STAGE_COLS] = STAGE1_LOOKS;
static const uint8_t STAGE2[1][ROWS][STAGE_COLS] = STAGE2_LOOKS;

/* The stage being played: a pointer to its rows. */
static const uint8_t (*stage)[STAGE_COLS] = STAGE1[0];
uint8_t stage_no;

/* Where game.c puts the pictures of the level files: the stage's sheets from BG1's first tile on,
 * the walls' from BG2's, 128 tiles each. */
enum {
    SHEET_STAGE_BAR = 0, SHEET_STAGE_CELLAR = 1, SHEET_STAGE_KITCHEN = 2,
    SHEET_STAGE_BREW = 0, SHEET_STAGE_METT = 1,     /* the Mett's cells 1 to 3 pulse (game.c copies the frames) */
    SHEET_WALL_BAR = 0, SHEET_WALL_CELLAR = 1, SHEET_WALL_KITCHEN = 2,
    SHEET_WALL_BREW = 0,
    SHEET_NONE = 255
};

/* The palettes of a stage, its cells' and its walls': BG palettes 1 to 7 in the order of the level
 * file. 0 is the status line's. The boss takes 7, which can only be a wall's: they come last, and
 * the walls are gone by then. */
#define PALETTE1(palette) PAL1_##palette,
#define PALETTE2(palette) PAL2_##palette,
enum { PAL1_NONE, STAGE1_PALETTE_LIST(PALETTE1) };
enum { PAL2_NONE, STAGE2_PALETTE_LIST(PALETTE2) };
static_assert(STAGE1_PALETTE_COUNT <= 7 && STAGE2_PALETTE_COUNT <= 7, "a stage has room for seven palettes");
static const uint16_t PALETTES1[1][STAGE1_PALETTE_COUNT][16] = STAGE1_PALETTES;
static const uint16_t PALETTES2[1][STAGE2_PALETTE_COUNT][16] = STAGE2_PALETTES;

/* With the screen off: the colours of stage 1 or 2. */
void stage_colours()
{
    if (stage_no == 0) {
        sdevkit_cgram_copy(16, PALETTES1[0], sizeof PALETTES1);
    } else {
        sdevkit_cgram_copy(16, PALETTES2[0], sizeof PALETTES2);
    }
}

/* What a look is: a cell of a sheet (16 x 16 pixels, see dev/art/ertuep.py), its palette, mirrored
 * or not, and whether it is solid ("solid" of its kind in the level file). */
typedef struct {
    uint8_t sheet, palette, block, flip_x, flip_y, solid;
} Look;

#define LOOK1(kind, sheet, palette, block, flip_x, flip_y, solid) { SHEET_##sheet, PAL1_##palette, block, flip_x, flip_y, solid },
#define LOOK2(kind, sheet, palette, block, flip_x, flip_y, solid) { SHEET_##sheet, PAL2_##palette, block, flip_x, flip_y, solid },
static const Look LOOKS1[] = { STAGE1_LOOK_LIST(LOOK1) };
static const Look LOOKS2[] = { STAGE2_LOOK_LIST(LOOK2) };

/* The same for the stage being played, made by stage_init: map entries and solidity. */
constexpr uint8_t MAX_LOOKS = 128;
static_assert(STAGE1_LOOK_COUNT <= MAX_LOOKS && STAGE2_LOOK_COUNT <= MAX_LOOKS, "the looks fit into their tables");
static uint16_t look_entry[MAX_LOOKS];
static uint8_t look_solid[MAX_LOOKS];

/* The map entry of cell k of a sheet whose first tile is base: a 16 x 16 tile is the 8 x 8 tiles
 * n, n + 1, n + 16, n + 17 of a sheet 128 pixels wide. */
static uint16_t cell_entry(uint16_t base, uint8_t k)
{
    return (uint16_t)(base + (uint16_t)(k >> 3) * 32 + (uint16_t)(k & 7) * 2);
}

static void stage_init()
{
    const Look *looks = stage_no == 0 ? LOOKS1 : LOOKS2;
    uint8_t n = stage_no == 0 ? STAGE1_LOOK_COUNT : STAGE2_LOOK_COUNT;
    uint8_t i;

    for (i = 0; i < n; i++) {
        const Look *l = &looks[i];
        uint16_t e = 0;
        if (l->sheet != SHEET_NONE) {
            e = (uint16_t)(cell_entry((uint16_t)(l->sheet * 128), l->block) | PAL(l->palette));
            if (l->flip_x) {
                e = (uint16_t)(e | SDEVKIT_BG_TIL_FLIPX);
            }
            if (l->flip_y) {
                e = (uint16_t)(e | SDEVKIT_BG_TIL_FLIPY);
            }
        }
        look_entry[i] = e;
        look_solid[i] = l->solid;
    }
}

/* --- the walls behind (BG2) ------------------------------------------------------------------- */
/* A room's wall: from which column of the stage on, its sheet and palette, and its picture, 16 x 14 cells of the
 * sheet, bit 7 set for one that is mirrored. */
typedef struct {
    uint16_t from;
    uint8_t sheet, palette;
} Room;

constexpr uint8_t WALL_COLS = 16;
static_assert(STAGE1_BEHIND_WIDTH == WALL_COLS && STAGE1_BEHIND_HEIGHT == ROWS, "a wall is as large as the screen");
static_assert(STAGE2_BEHIND_WIDTH == WALL_COLS && STAGE2_BEHIND_HEIGHT == ROWS, "a wall is as large as the screen");

#define ROOM1(from, sheet, palette) { from, SHEET_##sheet, PAL1_##palette },
#define ROOM2(from, sheet, palette) { from, SHEET_##sheet, PAL2_##palette },
static const Room ROOMS1[] = { STAGE1_BEHIND_LIST(ROOM1) };
static const Room ROOMS2[] = { STAGE2_BEHIND_LIST(ROOM2) };
static const uint8_t WALLS1[STAGE1_BEHIND_COUNT][ROWS][WALL_COLS] = STAGE1_BEHIND;
static const uint8_t WALLS2[STAGE2_BEHIND_COUNT][ROWS][WALL_COLS] = STAGE2_BEHIND;

/* The room of a column of the stage, a number into ROOMS and WALLS. */
static uint8_t room_at(uint16_t col)
{
    const Room *rooms = stage_no == 0 ? ROOMS1 : ROOMS2;
    uint8_t i = stage_no == 0 ? STAGE1_BEHIND_COUNT : STAGE2_BEHIND_COUNT;

    while (i > 1 && rooms[i - 1].from > col) {
        i--;
    }
    return (uint8_t)(i - 1);
}

/* --- the camera and the columns ----------------------------------------------------------------- */
uint16_t cam_x;
uint8_t cam_sub;
uint8_t scroll_step = 8;
uint8_t scrolled;
uint16_t shown_cam;
bool walls_off;

static uint8_t wave_next;
static void waves_from(uint16_t at);

static uint16_t next_col;                  /* the next stage column to build for BG1 */
static uint16_t next_wall;                 /* the next wall column for BG2 */
static uint16_t col_buf[ROWS], wall_buf[ROWS];
static uint16_t col_vram, wall_vram;       /* where they go; 0: nothing to copy */
static uint8_t col_half;                   /* the upper half of next_col is built */

/* Rows from to to - 1 of a column into col_buf. A column is built in two halves on two frames (it
 * comes every 32 frames, and a whole one costs a twelfth of a frame on top of the busiest). */
static void build_rows(uint16_t col, uint8_t from, uint8_t to)
{
    uint8_t r;

    for (r = from; r < to; r++) {
        col_buf[r] = look_entry[stage[r][col]];
    }
}

static void build_column(uint16_t col)
{
    build_rows(col, 0, ROWS);
    col_vram = (uint16_t)(VRAM_BG1_MAP + ((col & 32) ? 0x400 : 0) + (col & 31));
}

static void build_wall(uint16_t col)
{
    uint8_t room = room_at((uint16_t)(col * 2));
    const uint8_t (*wall)[WALL_COLS] = stage_no == 0 ? WALLS1[room] : WALLS2[room];
    const Room *it = stage_no == 0 ? &ROOMS1[room] : &ROOMS2[room];
    uint16_t base = (uint16_t)(it->sheet * 128);
    uint16_t pal = PAL(it->palette);
    uint8_t r;

    for (r = 0; r < ROWS; r++) {
        uint8_t k = wall[r][col & 15];
        uint16_t e = (uint16_t)(cell_entry(base, (uint8_t)(k & 0x7F)) | pal);
        wall_buf[r] = (k & 0x80) ? (uint16_t)(e | SDEVKIT_BG_TIL_FLIPX) : e;
    }
    wall_vram = (uint16_t)(VRAM_BG2_MAP + ((col & 32) ? 0x400 : 0) + (col & 31));
}

/* With the screen off: the camera at pixel at and all of both maps that it shows. */
void stage_start(uint16_t at)
{
    uint8_t i;

    stage_init();
    walls_off = false;
    cam_x = at;
    cam_sub = 0;
    shown_cam = at;
    scrolled = 0;
    next_col = (uint16_t)(at >> 4);
    next_wall = (uint16_t)(at >> 5);
    for (i = 0; i < 18 && stage_no < 2; i++) {
        build_column(next_col);
        sdevkit_vram_column_copy(col_vram, col_buf, sizeof col_buf);
        next_col++;
        build_wall(next_wall);
        sdevkit_vram_column_copy(wall_vram, wall_buf, sizeof wall_buf);
        next_wall++;
    }
    col_vram = 0;
    wall_vram = 0;
    col_half = 0;
    waves_from(at);
}

/* One frame of the camera. The column that will come into view next is built now and copied in
 * the vertical blank; at most one of each layer a frame. */
void stage_scroll()
{
    uint16_t s = (uint16_t)(cam_sub + scroll_step);

    scrolled = 0;
    if (cam_x < STAGE_END) {
        cam_x = (uint16_t)(cam_x + (s >> 4));
        cam_sub = (uint8_t)(s & 15);
        scrolled = scroll_step;
    }
    if (stage_no == 2) {
        return;                                     /* das Festzelt: no columns, no walls */
    }
    if (col_vram == 0 && next_col < STAGE_COLS && next_col <= (uint16_t)((cam_x >> 4) + 17)) {
        if (!col_half) {
            build_rows(next_col, 0, ROWS / 2);
            col_half = 1;
        } else {
            build_rows(next_col, ROWS / 2, ROWS);
            col_vram = (uint16_t)(VRAM_BG1_MAP + ((next_col & 32) ? 0x400 : 0) + (next_col & 31));
            col_half = 0;
            next_col++;
        }
    }
    if (!walls_off && wall_vram == 0 && next_wall <= (uint16_t)((cam_x >> 5) + 17)) {
        build_wall(next_wall);
        next_wall++;
    }
}

void stage_vblank()
{
    if (stage_no == 2) {
        festzelt_vblank();
        return;
    }
    if (col_vram != 0) {
        sdevkit_vram_column_copy(col_vram, col_buf, sizeof col_buf);
        col_vram = 0;
    }
    if (wall_vram != 0) {
        sdevkit_vram_column_copy(wall_vram, wall_buf, sizeof wall_buf);
        wall_vram = 0;
    }
    sdevkit_reg_write_twice(SDEVKIT_PPU_BG1HOFS, (uint16_t)(shown_cam & 0x3FF));
    sdevkit_reg_write_twice(SDEVKIT_PPU_BG1VOFS, 0x3FF);
    if (walls_off) {
        boss_vblank();
    } else {
        sdevkit_reg_write_twice(SDEVKIT_PPU_BG2HOFS, (uint16_t)((shown_cam >> 1) & 0x3FF));
        sdevkit_reg_write_twice(SDEVKIT_PPU_BG2VOFS, 0x3FF);
    }
}

/* Is the stage solid at this pixel of the screen? Above the stage is open, below it solid. */
uint8_t solid_at(int16_t sx, int16_t sy)
{
    uint16_t col;
    uint8_t row;

    if (sy < 0) {
        return 0;
    }
    if (sy >= SCREEN_H) {
        return 1;
    }
    if (stage_no == 2) {
        return 0;                                   /* the tent is flown over */
    }
    col = (uint16_t)((uint16_t)(cam_x + sx) >> 4);
    if (sx < 0 || col >= STAGE_COLS) {
        return 0;
    }
    row = (uint8_t)((uint16_t)sy >> 4);
    return look_solid[stage[row][col]];
}

/* --- the waves -------------------------------------------------------------------------------- */
/* Each wave comes in when its column reaches the right edge of the screen: count enemies of a kind
 * in a row, 20 pixels apart (flies 12), the first one carrying an item. param is the kind's:
 * for beer mats the height of their wave, for dice cups 1 on the ceiling. The level files have them
 * in pixels, on whole cells, sorted by column. */
typedef struct {
    uint8_t col, kind, row, count, param, drop;
} Wave;

#define WAVE(level, x, y, enemy, count, param, drop) { (x) / 16, E_##enemy, (y) / 16, count, param, I_##drop },
static const Wave WAVES1[] = { STAGE1_WAVE_LIST(WAVE) };
static const Wave WAVES2[] = { STAGE2_WAVE_LIST(WAVE) };
static const Wave WAVES3[] = { STAGE3_WAVE_LIST(WAVE) };

static const Wave *waves = WAVES1;
static uint8_t wave_count = STAGE1_WAVE_COUNT;

/* The waves after a camera at pixel at: those already on the screen there are left out. */
static void waves_from(uint16_t at)
{
    uint8_t i;

    for (i = 0; i < wave_count; i++) {
        if ((uint16_t)(waves[i].col * 16) > (uint16_t)(at + SCREEN_W + 8)) {
            break;
        }
    }
    wave_next = i;
}

/* At most one wave a frame: the camera moves a column in 32 frames, and no two waves share one. */
void waves_spawn()
{
    if (wave_next < wave_count && (uint16_t)(waves[wave_next].col * 16) <= (uint16_t)(cam_x + SCREEN_W + 8)) {
        const Wave *w = &waves[wave_next];
        int16_t x = (int16_t)(w->col * 16 - cam_x + 8);
        int16_t y = (int16_t)(w->row * 16 + 8);
        uint8_t gap = w->kind == E_FLY ? 12 : 20;
        uint8_t count = w->count;
        uint8_t i;

        DAMPF_RANGE(count, 1, 10);
        for (i = 0; i < count; i++) {
            Obj *e = enemy_spawn(w->kind, FX(x), FX(y), w->param);
            if (e == 0) {
                break;                              /* the table is full: so it stays this frame */
            }
            e->anim = (uint8_t)(i * 8);             /* a row of beer mats is a wave */
            if (i == 0) {
                e->flags = (uint8_t)(e->flags | (w->drop << 4));
            }
            x = (int16_t)(x + gap);
        }
        wave_next++;
    }
}

/* --- checkpoints -------------------------------------------------------------------------------- */
constexpr uint8_t CHECKPOINT_COUNT = 5;
static_assert(STAGE1_CHECKPOINT_COUNT == CHECKPOINT_COUNT && STAGE2_CHECKPOINT_COUNT == CHECKPOINT_COUNT
              && STAGE3_CHECKPOINT_COUNT == CHECKPOINT_COUNT, "every stage has its checkpoints");
#define CHECKPOINT(level, x) x,
static const uint16_t CHECKPOINTS1[] = { STAGE1_CHECKPOINT_LIST(CHECKPOINT) };
static const uint16_t CHECKPOINTS2[] = { STAGE2_CHECKPOINT_LIST(CHECKPOINT) };
static const uint16_t CHECKPOINTS3[] = { STAGE3_CHECKPOINT_LIST(CHECKPOINT) };   /* the tent: one a leg of the loop */

static const uint16_t *checkpoints = CHECKPOINTS1;

/* The stage to play: its map, waves and checkpoints (before stage_start). */
void stage_select(uint8_t n)
{
    stage_no = n;
    stage = n == 0 ? STAGE1[0] : STAGE2[0];              /* stage 3 has none: solid_at knows */
    if (n == 0) {
        waves = WAVES1;
        wave_count = STAGE1_WAVE_COUNT;
        checkpoints = CHECKPOINTS1;
    } else if (n == 1) {
        waves = WAVES2;
        wave_count = STAGE2_WAVE_COUNT;
        checkpoints = CHECKPOINTS2;
    } else {
        waves = WAVES3;
        wave_count = STAGE3_WAVE_COUNT;
        checkpoints = CHECKPOINTS3;
    }
}

uint16_t checkpoint_before(uint16_t px)
{
    uint8_t i = CHECKPOINT_COUNT;

    while (i > 1 && checkpoints[i - 1] > px) {
        i--;
    }
    return checkpoints[i - 1];
}

uint8_t checkpoint_reached(uint16_t px)
{
    uint8_t i;

    for (i = 1; i < CHECKPOINT_COUNT; i++) {
        if (checkpoints[i] == px) {
            return 1;
        }
    }
    return 0;
}
