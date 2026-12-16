#ifndef SDEVKIT_GRID_H
#define SDEVKIT_GRID_H

/**
 * @file grid.h
 * @brief Walking on a grid of cells, as the mice and cats of a maze do: the directions, which way
 *        is open, which way leads to a cell. Part of the studio's library of conditions and
 *        actions (sdevkit/game/, ADR-6HDA8774), and the C of its behaviour "walk".
 *
 * A direction is 0 right, 1 up, 2 left, 3 down, 4 none: the choices of the field `dir` that
 * "walk" gives an actor (DIR_RIGHT and so on). A cell is (cell_x, cell_y), counted from the map's
 * top left; a cell off the map is any cell the game's map says it is.
 *
 * Which cells are open is the game's: the file that includes this header defines
 *
 * @code
 * static bool sdevkit_grid_open(int8_t cell_x, int8_t cell_y, uint8_t dir, uint8_t pass);
 * @endcode
 *
 * whether one may go from the cell one cell in `dir`, for an actor that passes the cells of
 * `pass` (a door, say). The asset compiler writes it from the map's kinds of cell, the walls a
 * kind of actor names and the ones each of its states passes.
 *
 * Every function with a `@studio` line is an entry of the studio's menus: the name and the
 * parameters the menu asks for, then what it does. A parameter the line does not name is the
 * acting actor's value of that name (its cell_x, cell_y, dir, pass).
 */

#include <stdint.h>
#include "sdevkit/easy/input.h"
#include "sdevkit/game/random.h"

enum { SDEVKIT_GRID_RIGHT, SDEVKIT_GRID_UP, SDEVKIT_GRID_LEFT, SDEVKIT_GRID_DOWN, SDEVKIT_GRID_NONE };

/** One cell in each direction, none the last: the change of x. */
static const int8_t SDEVKIT_GRID_DX[5] = { 1, 0, -1, 0, 0 };
/** The change of y. */
static const int8_t SDEVKIT_GRID_DY[5] = { 0, -1, 0, 1, 0 };

static bool sdevkit_grid_open(int8_t cell_x, int8_t cell_y, uint8_t dir, uint8_t pass);

/**
 * @brief The opposite direction; of none, down's opposite.
 * @studio value reverse(dir): the opposite direction
 */
static inline uint8_t sdevkit_grid_reverse(uint8_t dir)
{
    return (uint8_t)((dir + 2) & 3);
}

/**
 * @brief The change of a cell's x one step in a direction: 1, 0 or -1.
 * @studio value step_x(dir): 1 to the right, -1 to the left, else 0
 */
static inline int8_t sdevkit_grid_step_x(uint8_t dir)
{
    return SDEVKIT_GRID_DX[dir];
}

/**
 * @brief The change of a cell's y one step in a direction: 1, 0 or -1.
 * @studio value step_y(dir): 1 down, -1 up, else 0
 */
static inline int8_t sdevkit_grid_step_y(uint8_t dir)
{
    return SDEVKIT_GRID_DY[dir];
}

/**
 * @brief Whether the actor may go one cell in a direction.
 * @studio condition can_go(dir): the next cell in that direction is open
 */
static inline bool sdevkit_grid_can_go(int8_t cell_x, int8_t cell_y, uint8_t pass, uint8_t dir)
{
    return sdevkit_grid_open(cell_x, cell_y, dir, pass);
}

/**
 * @brief The open direction, never back, whose next cell is nearest to the cell (tx, ty); back
 *        when no other is open. Ties go to the first of right, up, left, down.
 * @studio value towards(tx, ty): the way, never back, that leads nearest to the cell (tx, ty)
 */
static inline uint8_t sdevkit_grid_towards(int8_t cell_x, int8_t cell_y, uint8_t dir, uint8_t pass, int8_t tx, int8_t ty)
{
    uint8_t back = sdevkit_grid_reverse(dir);
    uint8_t best = back;
    uint16_t best_d = 0xFFFF;
    uint8_t d;

    for (d = 0; d < 4; d++) {
        int16_t dx, dy;
        uint16_t dist;
        if (d == back || !sdevkit_grid_open(cell_x, cell_y, d, pass)) {
            continue;
        }
        dx = (int16_t)(cell_x + SDEVKIT_GRID_DX[d] - tx);
        dy = (int16_t)(cell_y + SDEVKIT_GRID_DY[d] - ty);
        dist = (uint16_t)(dx * dx + dy * dy);
        if (dist < best_d) {
            best_d = dist;
            best = d;
        }
    }
    return best;
}

/**
 * @brief An open direction at random, never back; back when no other is open. Draws one random
 *        number (sdevkit_random).
 * @studio value wander(): an open way at random, never back
 */
static inline uint8_t sdevkit_grid_wander(int8_t cell_x, int8_t cell_y, uint8_t dir, uint8_t pass)
{
    uint8_t back = sdevkit_grid_reverse(dir);
    uint8_t d = (uint8_t)(sdevkit_random() & 3);
    uint8_t n;

    for (n = 0; n < 4; n++) {
        if (d != back && sdevkit_grid_open(cell_x, cell_y, d, pass)) {
            return d;
        }
        d = (uint8_t)((d + 1) & 3);
    }
    return back;
}

/**
 * @brief Whether the cell (x2, y2) is at most r cells from (x1, y1), as the crow flies.
 * @studio condition within(x1, y1, x2, y2, r): the cells are at most r cells apart
 */
static inline bool sdevkit_grid_within(int16_t x1, int16_t y1, int16_t x2, int16_t y2, int16_t r)
{
    int16_t dx = (int16_t)(x1 - x2);
    int16_t dy = (int16_t)(y1 - y2);

    return dx * dx + dy * dy <= r * r;
}

/**
 * @brief The direction a joypad's cross points to, held now (sdevkit_input); none when it
 *        points nowhere. Up wins over down, down over left, left over right.
 * @studio value pad_dir(pad): where the cross of joypad pad (0 the first) points, or none
 */
static inline uint8_t sdevkit_grid_pad_dir(uint8_t pad)
{
    uint16_t held = sdevkit_input.pad[pad];

    if (held & SDEVKIT_KEY_UP) {
        return SDEVKIT_GRID_UP;
    }
    if (held & SDEVKIT_KEY_DOWN) {
        return SDEVKIT_GRID_DOWN;
    }
    if (held & SDEVKIT_KEY_LEFT) {
        return SDEVKIT_GRID_LEFT;
    }
    if (held & SDEVKIT_KEY_RIGHT) {
        return SDEVKIT_GRID_RIGHT;
    }
    return SDEVKIT_GRID_NONE;
}

#endif
