/*
 * CatchMe: a mouse eats the crumbs of a maze while four cats chase it. A chili turns the tables
 * for a while. The game of examples/catchme, made with the studio's assets: the actors, their
 * animations and behaviour, the score and the save RAM are asset files (assets/*.json), and
 * build/gen/assets.h is what the build makes of them. The course of the game and the maze are C,
 * as there.
 *
 * The functions with a @studio line are entries of the studio's menus, which the rows of the
 * actor files call (assets/catchme.game.json names this header).
 */
#ifndef CATCHME_H
#define CATCHME_H

#include <stdint.h>
#include <string.h>
#include "sdevkit/loop.h"
#include "sdevkit/easy.h"
#include "sdevkit/game/random.h"
#include "assets.h"

/* --- the maze (maze.c) ----------------------------------------------------------------------- */
constexpr uint8_t MAZE_W     = 16;    /* cells of 16 x 16 pixels */
constexpr uint8_t MAZE_H     = 13;
constexpr uint8_t MAZE_TOP   = 16;    /* the maze starts below the status line, in pixels */

enum { CELL_EMPTY, CELL_WALL, CELL_CRUMB, CELL_CHILI, CELL_DOOR, CELL_HOUSE };

extern uint8_t maze[MAZE_H][MAZE_W];
extern uint8_t maze_crumbs;            /* crumbs and chilis left */
extern uint8_t maze_number;            /* which maze of the level file is played */
/* door_x, door_y: the house's door, its left half (the house is below it), variables of the game file */
extern uint16_t bg_map[32 * 32];       /* the background map, queued for VRAM when it changed */
extern uint8_t bg_map_dirty;

void maze_reset();                     /* the maze of the level that is played, with all its crumbs */
void maze_draw();
void maze_draw_cells(uint8_t from, uint8_t to, uint8_t y);   /* a piece of a row, where text stood */
void maze_colours();                             /* the maze's palette, with the screen off */
void maze_clear_cell(uint8_t x, uint8_t y);
[[nodiscard]] bool maze_blink(uint8_t on); /* the walls in white, when a level is cleared, or the maze's colours; 0: try again */
uint8_t maze_cell(int8_t x, int8_t y); /* CELL_* of a cell; off the sides of a tunnel: empty */
/* @studio condition maze_tunnel(y): the row y is open on both sides, where one leaves the screen */
bool maze_tunnel(uint8_t y);
void text(uint8_t x, uint8_t y, const char *s, uint8_t yellow);
void number(uint8_t x, uint8_t y, uint32_t value, uint8_t digits);

/* --- the mouse, the cats and the cheese (assets/*.actor.json) --------------------------------- */
/* The level file spawns them into the pools of assets/catchme.game.json (maze_spawn): the mouse
 * into the first slot of the actors, the four cats into the next four, in the order of
 * assets/cat.actor.json, which gives each its way of chasing (chase) and its palette (fur), and
 * the cheese into the bonus pool. mouse and cheese are the build's names of the one of each. */
constexpr uint8_t CATS = 4;
#define cats (&actor_pool[1])

/* --- the game (game.c) ----------------------------------------------------------------------- */
/* @studio action eat(x, y): the mouse eats what lies on the cell (x, y): a crumb or a chili */
void eat(uint8_t x, uint8_t y);

#endif
