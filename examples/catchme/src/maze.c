/*
 * The maze and the background map.
 *
 * The maze is 16 x 13 cells of 16 x 16 pixels, the level file assets/maze.map.json, edited with the
 * Map Lab (tools/map_lab.md); superdevkit build makes maze.h from it. On screen every cell is
 * 2 x 2 background tiles of 8 x 8 pixels: a wall tile is chosen by which of its four neighbours
 * are walls too (the tile sheet has one for each of the 16 cases), so the walls get their bevels
 * and round corners by themselves.
 *
 * The background map lives in RAM (bg_map, 32 x 32 entries) and is queued for VRAM whenever
 * something changed (game_tick in game.c): 2 KB, well within what one vertical blank can copy.
 */
#include "catchme.h"
#include "maze.h"                                /* the maze, from assets/maze.map.json */

static_assert(MAZE_WIDTH == MAZE_W && MAZE_HEIGHT == MAZE_H, "the level file has the size of the maze");

static const uint8_t LAYOUT[MAZE_LEVEL_COUNT][MAZE_H][MAZE_W] = MAZE_CELLS;

/* What the kinds of cell of the level file are here. */
#define KIND(name, palette) CELL_##name,
static const uint8_t KINDS[] = { MAZE_KIND_LIST(KIND) };

/* The tiles of the background sheet (assets/maze.png). */
constexpr uint8_t TILE_WALL   = 1;    /* + the mask of wall neighbours: 1 up, 2 right, 4 down, 8 left */
constexpr uint8_t TILE_CRUMB  = 17;
constexpr uint8_t TILE_DOOR   = 18;
constexpr uint8_t TILE_CHILI  = 20;   /* four tiles: top left, top right, bottom left, bottom right */
constexpr uint8_t TILE_TEXT   = 32;   /* the font, in the order of FONT below */
constexpr uint8_t TILE_YELLOW = 80;   /* the same font in yellow */

static const char FONT[] = " 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ!-:.";

uint8_t maze[MAZE_H][MAZE_W];
uint8_t maze_crumbs;
uint16_t bg_map[32 * 32];
uint8_t bg_map_dirty;

void maze_reset()
{
    uint8_t x, y;

    maze_crumbs = 0;
    for (y = 0; y < MAZE_H; y++) {
        for (x = 0; x < MAZE_W; x++) {
            uint8_t cell = KINDS[LAYOUT[0][y][x]];
            if (cell == CELL_CRUMB || cell == CELL_CHILI) {
                maze_crumbs++;
            }
            maze[y][x] = cell;
        }
    }
}

uint8_t maze_cell(int8_t x, int8_t y)
{
    if (y < 0 || y >= MAZE_H) {
        return CELL_WALL;
    }
    if (x < 0 || x >= MAZE_W) {
        return y == TUNNEL_ROW ? CELL_EMPTY : CELL_WALL;
    }
    return maze[y][x];
}

/* Whether the background tile at (tx, ty) of the screen belongs to a wall. */
static uint8_t wall_tile(int8_t tx, int8_t ty)
{
    if (ty < MAZE_TOP / 8 || ty >= MAZE_TOP / 8 + MAZE_H * 2 || tx < 0 || tx >= MAZE_W * 2) {
        return 0;
    }
    return maze[(ty - MAZE_TOP / 8) >> 1][tx >> 1] == CELL_WALL;
}

static void set_tile(uint8_t tx, uint8_t ty, uint16_t tile)
{
    bg_map[(uint16_t)ty * 32 + tx] = tile;
}

/* The four tiles of one cell, from what the cell holds. */
static void draw_cell(uint8_t x, uint8_t y)
{
    uint8_t tx = (uint8_t)(x * 2);
    uint8_t ty = (uint8_t)(MAZE_TOP / 8 + y * 2);
    uint8_t cell = maze[y][x];
    uint8_t i;

    if (cell == CELL_WALL) {
        for (i = 0; i < 4; i++) {
            int8_t px = (int8_t)(tx + (i & 1));
            int8_t py = (int8_t)(ty + (i >> 1));
            uint8_t mask = (uint8_t)(wall_tile(px, (int8_t)(py - 1)) | (wall_tile((int8_t)(px + 1), py) << 1)
                                     | (wall_tile(px, (int8_t)(py + 1)) << 2) | (wall_tile((int8_t)(px - 1), py) << 3));
            set_tile((uint8_t)px, (uint8_t)py, (uint16_t)(TILE_WALL + mask));
        }
        return;
    }
    for (i = 0; i < 4; i++) {
        set_tile((uint8_t)(tx + (i & 1)), (uint8_t)(ty + (i >> 1)), 0);
    }
    if (cell == CELL_CRUMB) {
        set_tile(tx, ty, TILE_CRUMB);
    } else if (cell == CELL_CHILI) {
        for (i = 0; i < 4; i++) {
            set_tile((uint8_t)(tx + (i & 1)), (uint8_t)(ty + (i >> 1)), (uint16_t)(TILE_CHILI + i));
        }
    } else if (cell == CELL_DOOR) {
        set_tile(tx, ty, TILE_DOOR);
        set_tile((uint8_t)(tx + 1), ty, TILE_DOOR);
    }
}

void maze_draw()
{
    uint8_t x, y;

    for (y = 0; y < MAZE_H; y++) {
        for (x = 0; x < MAZE_W; x++) {
            draw_cell(x, y);
        }
    }
    bg_map_dirty = 1;
}

void maze_clear_cell(uint8_t x, uint8_t y)
{
    maze[y][x] = CELL_EMPTY;
    maze_crumbs--;
    draw_cell(x, y);
    bg_map_dirty = 1;
}

/* Palette 0, the maze's, from the level file; its colours 1 to 5 are the walls', dark to bright, all
 * white while blinking. */
static_assert(MAZE_PALETTE_COUNT == 1, "the maze has one palette");
static const uint16_t COLOURS[1][1][16] = MAZE_PALETTES;

void maze_colours()
{
    sdevkit_cgram_copy(0, COLOURS[0][0], sizeof COLOURS);
}

static const uint16_t WALL_WHITE[5] = {
    SDEVKIT_RGB8(250, 250, 250), SDEVKIT_RGB8(250, 250, 250), SDEVKIT_RGB8(250, 250, 250),
    SDEVKIT_RGB8(250, 250, 250), SDEVKIT_RGB8(250, 250, 250),
};

[[nodiscard]] bool maze_blink(uint8_t on)
{
    return sdevkit_queue_cgram(1, on ? WALL_WHITE : &COLOURS[0][0][1], sizeof WALL_WHITE);
}

static uint16_t glyph(char c, uint8_t yellow)
{
    uint8_t i = 0;

    while (FONT[i] != 0 && FONT[i] != c) {
        i++;
    }
    if (FONT[i] == 0) {
        i = 0;
    }
    return (uint16_t)((yellow ? TILE_YELLOW : TILE_TEXT) + i);
}

/* Text on the screen at tile (x, y); the background map is copied in the next vertical blank. */
void text(uint8_t x, uint8_t y, const char *s, uint8_t yellow)
{
    while (*s != 0) {
        set_tile(x, y, glyph(*s, yellow));
        x++;
        s++;
    }
    bg_map_dirty = 1;
}

void number(uint8_t x, uint8_t y, uint32_t value, uint8_t digits)
{
    uint8_t i;

    for (i = digits; i > 0; i--) {
        set_tile((uint8_t)(x + i - 1), y, glyph((char)('0' + value % 10), 0));
        value /= 10;
    }
    bg_map_dirty = 1;
}
