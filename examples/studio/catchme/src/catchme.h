/*
 * CatchMe: a mouse eats the crumbs of a maze while four cats chase it. A chili turns the tables
 * for a while. The game of examples/catchme, made with the studio's assets: the actors, their
 * animations, the score and the save RAM are asset files (assets/*.json), and build/gen/assets.h
 * is what the build makes of them. The behaviour and the course of the game are C, as there.
 */
#ifndef CATCHME_H
#define CATCHME_H

#include <stdint.h>
#include <string.h>
#include "sdevkit/loop.h"
#include "sdevkit/easy.h"
#include "assets.h"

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

/* --- the mouse, the cats and the cheese (actors.c) ------------------------------------------- */
/* The level file spawns them into the pools of assets/catchme.game.json (maze_spawn): the mouse
 * into the first slot of the actors, the four cats into the next four, in the order of
 * assets/cat.actor.json, which gives each its way of chasing (chase) and its palette (fur), and
 * the cheese into the bonus pool. DIR_*, MODE_*, CORNER_* and CHASE_* are the choices of their
 * fields. */
constexpr uint8_t CATS = 4;
#define mouse (actor_pool[0])
#define cats (&actor_pool[1])
#define cheese (bonus_pool[0])
extern uint16_t scared_left;           /* frames the chili still works */

void actors_reset();
void actors_scare();
void mouse_move(uint16_t pad);         /* returns nothing; eating is game.c's (cell_entered) */
void cats_move();
uint8_t aligned(const Actor *a);
void actors_draw(uint8_t frame);       /* how they look now: their animation, its frame, their palette */
void actors_hide();

/* --- the game (game.c) ----------------------------------------------------------------------- */
void eat(uint8_t x, uint8_t y);        /* the mouse reached the middle of a cell */
uint16_t random16();

#endif
