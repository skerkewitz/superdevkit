/*
 * The mouse, the four cats and the cheese: actors of the pools of assets/catchme.game.json
 * (catchme.h), spawned by the level file (maze_spawn). The rest is examples/catchme's.
 *
 * Every actor moves one pixel at a time; its speed is in sixteenths of a pixel per frame, and
 * what is left of a pixel carries over to the next frame (sub). Only where an actor stands exactly
 * on a cell (aligned) may it turn: the mouse turns where the joypad points, a cat chooses the open
 * cell that brings it closest to its target. A cat never turns back on its own, only when its mode
 * changes.
 *
 * The tunnel: in a row that is open on both sides (maze_tunnel) an actor may leave the maze on one side and come back on the other.
 * Its x then runs from -16 to 256, where the cell just off the screen is the same on both sides.
 */
#include "catchme.h"
#include "maze.h"                                /* where they start, from assets/maze.map.json */

uint16_t scared_left;

static uint8_t want = DIR_NONE;    /* the direction the joypad last pointed to */
static uint16_t phase;             /* frames into the level: the cats chase, or go to their corners */
static uint8_t was_scatter;

static const int8_t DX[4] = { 1, 0, -1, 0 };
static const int8_t DY[4] = { 0, -1, 0, 1 };

/* An actor turns only where it stands exactly on a cell. The mouse may start between two. */
#define BETWEEN(level, x, y) static_assert((x) % 8 == 0 && (y) % 16 == 0, "the mouse and the cheese are in a row of cells");
#define ON_CELL(level, x, y, wait, corner) static_assert((x) % 16 == 0 && (y) % 16 == 0, "a cat starts on a cell");
MAZE_MOUSE_LIST(BETWEEN) MAZE_CHEESE_LIST(BETWEEN)
MAZE_GINGER_LIST(ON_CELL) MAZE_BLACK_LIST(ON_CELL) MAZE_WHITE_LIST(ON_CELL) MAZE_BROWN_LIST(ON_CELL)

/* The corner each cat goes to, its cell in this maze (actors_reset). */
static uint8_t corner_x[CATS];
static uint8_t corner_y[CATS];

static uint8_t reverse(uint8_t dir)
{
    return (uint8_t)((dir + 2) & 3);
}

uint8_t aligned(const Actor *a)
{
    return (a->x & 15) == 0 && (a->y & 15) == 0;
}

static int8_t cell_x(const Actor *a)
{
    return (int8_t)(a->x >> 4);
}

static int8_t cell_y(const Actor *a)
{
    return (int8_t)(a->y >> 4);
}

/* Whether an actor on a cell may go one cell in dir; the door and the house only for cats that
 * leave the house or go back to it. */
[[nodiscard]] static bool can_go(const Actor *a, uint8_t dir, uint8_t through_door)
{
    uint8_t c = maze_cell((int8_t)(cell_x(a) + DX[dir]), (int8_t)(cell_y(a) + DY[dir]));
    if (c == CELL_WALL) {
        return false;
    }
    if (c == CELL_DOOR || c == CELL_HOUSE) {
        return through_door;
    }
    return true;
}

static void step(Actor *a)
{
    a->x = (int16_t)(a->x + DX[a->dir]);
    a->y = (int16_t)(a->y + DY[a->dir]);
    if (a->x < -16) {
        a->x = (int16_t)(a->x + 272);
    } else if (a->x > 256) {
        a->x = (int16_t)(a->x - 272);
    }
}

/* The actors of this maze where the level file puts them (their wait, corner, chase and fur too). A
 * cat that starts in the house waits there; one that starts in the maze chases at once. */
void actors_reset()
{
    uint8_t i;

    maze_spawn(maze_number);
    mouse.dir = DIR_LEFT;
    want = DIR_LEFT;
    for (i = 0; i < CATS; i++) {
        Actor *a = &cats[i];
        uint8_t home = maze[a->y >> 4][a->x >> 4] == CELL_HOUSE;

        a->dir = home ? DIR_UP : DIR_LEFT;
        a->mode = home ? MODE_HOME : MODE_CHASE;
        corner_x[i] = (a->corner & 1) ? MAZE_W - 1 : 0;
        corner_y[i] = (a->corner & 2) ? MAZE_H - 1 : 0;
    }
    actors_draw(0);
    scared_left = 0;
    phase = 0;
    was_scatter = 1;
}

void actors_scare()
{
    uint8_t i;
    uint16_t frames = (uint16_t)(level < 8 ? 420 - level * 40 : 120);

    scared_left = frames;
    for (i = 0; i < CATS; i++) {
        if (cats[i].mode == MODE_CHASE) {
            cats[i].mode = MODE_SCARED;
            cats[i].dir = reverse(cats[i].dir);
        }
    }
}

/* --- the mouse ------------------------------------------------------------------------------- */
void mouse_move(uint16_t pad)
{
    uint8_t speed = (uint8_t)(level < 8 ? 15 + level : 23);

    if (pad & SDEVKIT_KEY_UP) {
        want = DIR_UP;
    } else if (pad & SDEVKIT_KEY_DOWN) {
        want = DIR_DOWN;
    } else if (pad & SDEVKIT_KEY_LEFT) {
        want = DIR_LEFT;
    } else if (pad & SDEVKIT_KEY_RIGHT) {
        want = DIR_RIGHT;
    }
    if (want != DIR_NONE && want == reverse(mouse.dir)) {
        mouse.dir = want;                    /* turning back works anywhere */
    }
    mouse.sub = (uint8_t)(mouse.sub + speed);
    while (mouse.sub >= 16) {
        mouse.sub = (uint8_t)(mouse.sub - 16);
        if (aligned(&mouse)) {
            if (cell_x(&mouse) >= 0 && cell_x(&mouse) < MAZE_W) {
                eat((uint8_t)cell_x(&mouse), (uint8_t)cell_y(&mouse));
            }
            if (want != DIR_NONE && can_go(&mouse, want, 0)) {
                mouse.dir = want;
            }
            if (!can_go(&mouse, mouse.dir, 0)) {
                mouse.sub = 0;               /* against a wall: wait there */
                return;
            }
        }
        step(&mouse);
    }
}

/* --- the cats -------------------------------------------------------------------------------- */
/* The open direction (never back) whose next cell is closest to (tx, ty). */
static uint8_t towards(const Actor *a, int8_t tx, int8_t ty, uint8_t through_door)
{
    uint8_t best = reverse(a->dir);
    uint16_t best_d = 0xFFFF;
    uint8_t d;

    for (d = 0; d < 4; d++) {
        int16_t dx, dy;
        uint16_t dist;
        if (d == reverse(a->dir) || !can_go(a, d, through_door)) {
            continue;
        }
        dx = (int16_t)(cell_x(a) + DX[d] - tx);
        dy = (int16_t)(cell_y(a) + DY[d] - ty);
        dist = (uint16_t)(dx * dx + dy * dy);
        if (dist < best_d) {
            best_d = dist;
            best = d;
        }
    }
    return best;
}

/* An open direction at random (never back). */
static uint8_t wander(const Actor *a)
{
    uint8_t d = (uint8_t)(random16() & 3);
    uint8_t n;

    for (n = 0; n < 4; n++) {
        if (d != reverse(a->dir) && can_go(a, d, 0)) {
            return d;
        }
        d = (uint8_t)((d + 1) & 3);
    }
    return reverse(a->dir);
}

/* Where a chasing cat is going: each has its own way (its chase, assets/cat.actor.json). */
static uint8_t chase(uint8_t i, uint8_t scatter)
{
    Actor *a = &cats[i];
    int8_t mx = cell_x(&mouse);
    int8_t my = cell_y(&mouse);

    if (scatter) {
        return towards(a, (int8_t)corner_x[i], (int8_t)corner_y[i], 0);
    }
    switch (a->chase) {
    case CHASE_DIRECT:                       /* the ginger one goes for the mouse itself */
        return towards(a, mx, my, 0);
    case CHASE_AHEAD:                        /* the black one for three cells ahead of it */
        return towards(a, (int8_t)(mx + 3 * DX[mouse.dir]), (int8_t)(my + 3 * DY[mouse.dir]), 0);
    case CHASE_WANDER:                       /* the white one wanders */
        return wander(a);
    default: {                               /* CHASE_SHY, the brown one: hunts from afar, and is shy close by */
        int16_t dx = (int16_t)(cell_x(a) - mx);
        int16_t dy = (int16_t)(cell_y(a) - my);
        if (dx * dx + dy * dy > 25) {
            return towards(a, mx, my, 0);
        }
        return towards(a, (int8_t)corner_x[i], (int8_t)corner_y[i], 0);
    }
    }
}

static uint8_t cat_speed(const Actor *a)
{
    if (a->mode == MODE_EYES) {
        return 32;
    }
    if (a->mode == MODE_SCARED || a->mode == MODE_LEAVING || ((a->x < 16 || a->x > 224) && maze_tunnel((uint8_t)cell_y(a)))) {
        return 8;
    }
    return (uint8_t)(level < 8 ? 14 + level : 22);
}

/* What a cat on a cell does next. */
static void decide(uint8_t i, uint8_t scatter)
{
    Actor *a = &cats[i];

    switch (a->mode) {
    case MODE_LEAVING:                        /* up through the door, then out into the maze */
        if (cell_y(a) >= (int8_t)door_y) {
            if (can_go(a, DIR_UP, 1)) {
                a->dir = DIR_UP;
            } else {                         /* below the house's roof: to the door first */
                a->dir = cell_x(a) > (int8_t)door_x ? DIR_LEFT : DIR_RIGHT;
            }
        } else {
            a->mode = scared_left > 0 ? MODE_SCARED : MODE_CHASE;
            a->dir = (random16() & 1) ? DIR_LEFT : DIR_RIGHT;
        }
        break;
    case MODE_EYES:                           /* back to the house, then out again */
        if (cell_y(a) == (int8_t)(door_y + 1) && cell_x(a) == (int8_t)door_x) {
            a->mode = MODE_LEAVING;
            a->dir = DIR_UP;
        } else if (cell_x(a) == (int8_t)door_x && (cell_y(a) == (int8_t)(door_y - 1) || cell_y(a) == (int8_t)door_y)) {
            a->dir = DIR_DOWN;               /* in front of the door, or in it */
        } else {
            a->dir = towards(a, (int8_t)door_x, (int8_t)(door_y - 1), 0);
        }
        break;
    case MODE_SCARED:
        a->dir = wander(a);
        break;
    default:
        a->dir = chase(i, scatter);
        break;
    }
}

void cats_move()
{
    uint8_t i;
    uint8_t scatter;

    phase++;
    scatter = (uint8_t)((phase % 1620) < 420);
    if (scared_left > 0) {
        scared_left--;
        if (scared_left == 0) {
            for (i = 0; i < CATS; i++) {
                if (cats[i].mode == MODE_SCARED) {
                    cats[i].mode = MODE_CHASE;
                }
            }
        }
    }
    for (i = 0; i < CATS; i++) {
        Actor *a = &cats[i];
        if (a->mode == MODE_HOME) {
            if (a->wait > 0) {
                a->wait--;
                continue;
            }
            a->mode = MODE_LEAVING;
        }
        if (scatter != was_scatter && a->mode == MODE_CHASE) {
            a->dir = reverse(a->dir);        /* a change of mind shows: they turn round */
        }
        a->sub = (uint8_t)(a->sub + cat_speed(a));
        while (a->sub >= 16) {
            a->sub = (uint8_t)(a->sub - 16);
            if (aligned(a)) {
                decide(i, scatter);
            }
            step(a);
        }
    }
    was_scatter = scatter;
}

/* --- how they look ---------------------------------------------------------------------------- */
/* The animations of assets/sprites.anim.json and the sprite palettes, as loaded in game.c; the build
 * draws the actors with them (assets_sprites, in game_tick). */
constexpr uint8_t PAL_MOUSE     = 0;
constexpr uint8_t PAL_SCARED    = 5;
constexpr uint8_t PAL_HOT       = 6;
constexpr uint8_t PAL_WHITE     = 3;

void actors_draw(uint8_t frame)
{
    uint8_t i;
    uint8_t step2 = (uint8_t)((frame >> 3) & 1);

    mouse.anim = (uint8_t)(ANIM_MOUSE_RIGHT + mouse.dir);
    mouse.frame = step2;
    mouse.palette = scared_left > 0 ? PAL_HOT : PAL_MOUSE;
    mouse.shown = 1;
    for (i = 0; i < CATS; i++) {
        Actor *a = &cats[i];
        if (a->mode == MODE_EYES) {
            a->anim = (uint8_t)(ANIM_EYES_RIGHT + a->dir);
            a->frame = 0;
            a->palette = PAL_SCARED;
        } else if (a->mode == MODE_SCARED) {
            uint8_t flash = (uint8_t)(scared_left < 120 && ((frame >> 3) & 1));
            a->anim = ANIM_SCARED;
            a->frame = step2;
            a->palette = flash ? PAL_WHITE : PAL_SCARED;
        } else {
            uint8_t look = a->mode == MODE_CHASE ? a->dir : DIR_DOWN;
            a->anim = (uint8_t)(ANIM_CAT_RIGHT + look);
            a->frame = step2;
            a->palette = a->fur;
        }
        a->shown = 1;
    }
}

void actors_hide()
{
    uint8_t i;

    for (i = 0; i <= CATS; i++) {
        actor_pool[i].shown = 0;
    }
}
