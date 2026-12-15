/*
 * CatchMe: a mouse eats the crumbs of a maze while four cats chase it. A chili turns the tables
 * for a while. An example of superdevkit: one screen, a background layer for the maze and the
 * text, sprites for the mouse and the cats.
 */
#ifndef CATCHME_H
#define CATCHME_H

#include <stdint.h>
#include <string.h>
#include "sdevkit/loop.h"
#include "sdevkit/easy.h"

/* --- the maze (maze.c) ----------------------------------------------------------------------- */
constexpr uint8_t MAZE_W     = 16;    /* cells of 16 x 16 pixels */
constexpr uint8_t MAZE_H     = 13;
constexpr uint8_t MAZE_TOP   = 16;    /* the maze starts below the status line, in pixels */

enum { CELL_EMPTY, CELL_WALL, CELL_CRUMB, CELL_CHILI, CELL_DOOR, CELL_HOUSE };

extern uint8_t maze[MAZE_H][MAZE_W];
extern uint8_t maze_crumbs;            /* crumbs and chilis left */
extern uint8_t maze_number;            /* which maze of the level file is played */
extern uint8_t door_x, door_y;         /* the house's door, its left half: the house is below it */
extern uint16_t bg_map[32 * 32];       /* the background map, queued for VRAM when it changed */
extern uint8_t bg_map_dirty;

void maze_reset();                     /* the maze of the level that is played, with all its crumbs */
void maze_draw();
void maze_draw_cells(uint8_t from, uint8_t to, uint8_t y);   /* a piece of a row, where text stood */
void maze_colours();                             /* the maze's palette, with the screen off */
void maze_clear_cell(uint8_t x, uint8_t y);
[[nodiscard]] bool maze_blink(uint8_t on); /* the walls in white, when a level is cleared, or the maze's colours; 0: try again */
uint8_t maze_cell(int8_t x, int8_t y); /* CELL_* of a cell; off the sides of a tunnel: empty */
bool maze_tunnel(uint8_t y);           /* a row that is open on both sides: one leaves the screen there */
void text(uint8_t x, uint8_t y, const char *s, uint8_t yellow);
void number(uint8_t x, uint8_t y, uint32_t value, uint8_t digits);

/* --- the mouse and the cats (actors.c) ------------------------------------------------------- */
enum { DIR_RIGHT, DIR_UP, DIR_LEFT, DIR_DOWN, DIR_NONE };
enum { CAT_HOME, CAT_LEAVING, CAT_CHASE, CAT_SCARED, CAT_EYES };

typedef struct {
    int16_t x, y;              /* pixels in the maze, the top left corner of the sprite */
    uint8_t dir;               /* DIR_* it moves in */
    uint8_t sub;               /* sixteenths of a pixel carried to the next frame */
    uint8_t mode;              /* CAT_* (cats only) */
    uint16_t wait;             /* frames until a cat leaves the house */
} Actor;

constexpr uint8_t CATS = 4;
extern Actor mouse;
extern Actor cats[CATS];
extern uint16_t scared_left;           /* frames the chili still works */
extern uint8_t level;

void actors_reset();
void cheese_place(int16_t *x, int16_t *y);   /* where the cheese lies in this maze */
void actors_scare();
void mouse_move(uint16_t pad);         /* returns nothing; eating is game.c's (cell_entered) */
void cats_move();
uint8_t aligned(const Actor *a);
void actors_draw(uint8_t frame);
void actors_hide();
/* A sprite of the table at slot id (a byte offset, 4 a sprite), small, at (x, y) on the maze's
 * screen; it stays until it is set or hidden again. */
void sprite_set(uint16_t id, int16_t x, int16_t y, uint16_t tile, uint8_t palette);
void sprite_hide(uint16_t id);
void sprites_copy();                     /* in game_vblank: the sprites' slots into OAM */

/* --- the game (game.c) ----------------------------------------------------------------------- */
void eat(uint8_t x, uint8_t y);        /* the mouse reached the middle of a cell */
uint16_t random16();

#endif
