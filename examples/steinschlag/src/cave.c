/*
 * The caves and their physics.
 *
 * The caves are written below as text, one character a cell. assets/caves.map.json holds the same
 * caves for the Map Lab (tools/map_lab.md), and a test compares the two until the build reads it.
 *
 * The physics runs in ticks, a few frames apart (game.c). One tick looks at every cell once, top
 * to bottom: a boulder or a gem falls into the space below it, rolls off another boulder, a gem
 * or a wall when there is room beside and below, and crushes what it lands on after a fall; a
 * beetle follows the wall on its left; a blast grows, then leaves space (or gems). Something that
 * moved down is not looked at again in the same tick: every cell that was handled carries the
 * tick's parity in its DONE bit. The scan of one tick is spread over several frames
 * (cave_scan_rows), so that no frame takes too long.
 */
#include "steinschlag.h"

/* ' ' space, '.' dirt, '%' brick, '#' steel, 'O' boulder, '*' gem, 'E' the exit, 'B' a beetle, 'M' the
 * miner's start. Steel is all around; the physics relies on it. */
static const char MAPS[CAVES][CAVE_H][CAVE_W + 1] = {
    {
        "########################################",
        "#.... ........*O...*..OO. O. ..*.......#",
        "#..M...*OO......*OOOOO....*..... ...*O.#",
        "#.....*O. ..*..OO.........*...%........#",
        "#.......*.................*OOO%.... ..O#",
        "#............*O. ............*%.O..... #",
        "#..*O...%%%%%%%%%%%%%%......*O%. OO. ..#",
        "#*OO.......*..OO. ..*OO. O....%..*OO. .#",
        "#.......*OO. OOOO...*..O......%. ..O. .#",
        "#.*....*O...*..... OOO. OO....%........#",
        "#.....................*O. ..*O%O. O....#",
        "#*.........*..OO....*O...*...*OOOOO. OO#",
        "#....*.........*O.%%%%%%%%%%%%%%. O...*#",
        "#........*OO. ....*O. OOOO. O. ........#",
        "#*..OOOO. O. ..*.......*...............#",
        "#O. OOO. OO. O....*O.........*OOO   ...#",
        "#.......*.....*OO. .......... O.  B *..#",
        "# O. O.....*OOOOOO. ...*O. OO. OO   ...#",
        "#..... O......*O...*OOO. OO. ..........#",
        "#....*OO...*OO. ..*O......*O........*E.#",
        "#........ OOOO....*.........*O. O. OOOO#",
        "########################################",
    },
    {
        "########################################",
        "#....OOOO.*.........%.*OOO.*OOOO.......#",
        "#.M..........*O.*...%..O.*O.*O.*OO.*.EO#",
        "#..........O.*O...O.%.... O.*OOOO......#",
        "#.*....*........O.*.%O.................#",
        "#....%%%%%%%%%%%%%%%%%%%%%%%%%%%%%%OO.*#",
        "#OOO...... ...OO......*.....*O.........#",
        "#OOO.....   *OOO.*O.*O.*O.*OO.*OOOOOOOO#",
        "#......OO B .....*OOOO.......O......O..#",
        "#.OO.*O.*   ..O....*O.....OO.*OOOO....*#",
        "#.......*O.*...O....*O.*O...O.*OOO.....#",
        "#.*. %%%%%%%%%%%%%%%%%%%%%%%%%%%%%% . .#",
        "#.*OOOOOOO.*. O...OOO.*O.....*...O.*...#",
        "#..OOO...O...........OO.*..   .......OO#",
        "#*. . O.*OOOOO.*O...O.*. .  B  OO....*O#",
        "#O.*. OOOO.....O...O.......   OOO......#",
        "#......O.*. O.*...O.*.............OOOOO#",
        "#..*O%%%%%%%%%%%%%%%%%%%%%%%%%%%%%%.*OO#",
        "#.......*. O.*...O.....*O.*...O.....O.*#",
        "#..OO.....OO.*O.*O....*....*OO...O.*. O#",
        "#*...O........O...O...O.*. OOOOOOOO....#",
        "########################################",
    },
    {
        "########################################",
        "#O...OOO..%...OOO.... ...... .%.....OOO#",
        "#..O.*....%....O....EO.*.....O%... .*OO#",
        "#..O..... %O...OO.*.*OO.*.*.*.%....... #",
        "#OO...OOO.%OO.   ....O....O.*O%*.*   O.#",
        "#OO.....OO%*O. B .*.*O...OO...%... B .*#",
        "#O....O...%. O   O.*.*.*O.*O..%..    .O#",
        "#... O...O%*O.......OO.*O.....%....... #",
        "#OOOOOOOO.%.. O.*OOO....... O.%O.*....O#",
        "#*OOO.*O.*%O....OO.*OO...OOOOO%..... ..#",
        "#.%%%%%%.......O.*O.*.........OO%%%%%%O#",
        "#.... ...O.*.............OO.*OOO.*.*...#",
        "#..OOO.*...O...O.*OO%...OOOO.*.*O......#",
        "#O...... .*O......OO%*..... O.... OO...#",
        "#.....O.*.*OOO.*O.*.%...OOO.*O.*OOO.*.*#",
        "#*OO.*OOO....O......%.*O   ............#",
        "#O.*O.*....O.*O.*O.*%.*. B OOOOOOO.*...#",
        "#.OOO.*OOOO..... O..%...   *O.... .....#",
        "#.*......OO.*...OO..%.O.*O....OOOO...O.#",
        "#OO......OOOO.*OO.............O.*O.....#",
        "#....O.....O.*.*.*O.M.......O..... .*..#",
        "########################################",
    },
};

/* For each cave the gems that open the exit, and the seconds. */
static const uint8_t NEEDED[CAVES]  = { 10, 14, 18 };
static const uint8_t SECONDS[CAVES] = { 150, 150, 180 };

uint8_t cave[CAVE_H][CAVE_W];
uint8_t gems_needed, gems_got;
uint16_t time_left;
uint8_t miner_x, miner_y;
uint8_t miner_dead, cave_won;

static uint8_t parity;               /* DONE or 0: what the DONE bit of a cell handled in this tick holds */
static uint8_t push_wait;            /* ticks the miner has pushed against a boulder */

static const int8_t DX[4] = { 1, 0, -1, 0 };
static const int8_t DY[4] = { 0, -1, 0, 1 };

static void set(uint8_t x, uint8_t y, uint8_t value)
{
    cave[y][x] = (uint8_t)(value | parity);
    cell_changed(x, y);
}

static uint8_t kind_of(char c)
{
    switch (c) {
    case '.': return K_DIRT;
    case '%': return K_BRICK;
    case '#': return K_STEEL;
    case 'O': return K_BOULDER;
    case '*': return K_GEM;
    case 'E': return K_EXIT;
    case 'B': return K_BEETLE;
    case 'M': return K_MINER;
    default:  return K_SPACE;
    }
}

void cave_start(uint8_t number)
{
    uint8_t x, y;

    for (y = 0; y < CAVE_H; y++) {
        for (x = 0; x < CAVE_W; x++) {
            uint8_t k = kind_of(MAPS[number][y][x]);
            cave[y][x] = k;
            if (k == K_MINER) {
                miner_x = x;
                miner_y = y;
            }
        }
    }
    gems_needed = NEEDED[number];
    gems_got = 0;
    time_left = SECONDS[number];
    miner_dead = 0;
    cave_won = 0;
    push_wait = 0;
    parity = 0;
}

void cave_tick_begin()
{
    parity = (uint8_t)(parity ^ DONE);
}

/* --- blasts ---------------------------------------------------------------------------------- */
/* Everything in the 3 x 3 cells around (x, y) but steel becomes a blast; one with gems leaves gems. */
static void blast(uint8_t x, uint8_t y, uint8_t gems)
{
    uint8_t bx, by;

    for (by = (uint8_t)(y - 1); by <= y + 1; by++) {
        for (bx = (uint8_t)(x - 1); bx <= x + 1; bx++) {
            uint8_t k = KIND(cave[by][bx]);
            if (k == K_STEEL || k == K_EXIT || k == K_EXIT_OPEN) {
                continue;
            }
            if (k == K_MINER && !miner_dead) {
                miner_dead = 1;
                sdevkit_sfx_play(SFX_CRUSHED);
            }
            set(bx, by, gems ? K_BLAST_GEM : K_BLAST);
        }
    }
}

/* --- falling and rolling --------------------------------------------------------------------- */
static uint8_t round_top(uint8_t k)
{
    return k == K_BOULDER || k == K_GEM || k == K_BRICK;
}

static void fall(uint8_t x, uint8_t y, uint8_t c)
{
    uint8_t k = KIND(c);
    uint8_t below = KIND(cave[y + 1][x]);

    if (below == K_SPACE) {
        set(x, y, K_SPACE);
        set(x, (uint8_t)(y + 1), (uint8_t)(k | FALLING));
        return;
    }
    if (c & FALLING) {
        if (below == K_MINER) {
            blast(x, (uint8_t)(y + 1), 0);
            return;
        }
        if (below == K_BEETLE) {
            sdevkit_sfx_play(SFX_BEETLE);
            blast(x, (uint8_t)(y + 1), 1);
            return;
        }
    }
    if (round_top(below)) {
        if (KIND(cave[y][x - 1]) == K_SPACE && KIND(cave[y + 1][x - 1]) == K_SPACE) {
            set(x, y, K_SPACE);
            set((uint8_t)(x - 1), y, (uint8_t)(k | FALLING));
            return;
        }
        if (KIND(cave[y][x + 1]) == K_SPACE && KIND(cave[y + 1][x + 1]) == K_SPACE) {
            set(x, y, K_SPACE);
            set((uint8_t)(x + 1), y, (uint8_t)(k | FALLING));
            return;
        }
    }
    cave[y][x] = (uint8_t)(k | parity);                /* at rest */
    if (c & FALLING) {
        cell_changed(x, y);
        if (k == K_BOULDER) {
            sdevkit_sfx_play(SFX_LAND);
        }
    }
}

/* --- beetles --------------------------------------------------------------------------------- */
static uint8_t next_to_miner(uint8_t x, uint8_t y)
{
    uint8_t d;

    for (d = 0; d < 4; d++) {
        if (KIND(cave[y + DY[d]][x + DX[d]]) == K_MINER) {
            return 1;
        }
    }
    return 0;
}

/* A beetle keeps the wall on its left: it turns left where it can, else goes on, else turns right. */
static void crawl(uint8_t x, uint8_t y, uint8_t c)
{
    uint8_t dir = EXTRA(c);
    uint8_t left = (uint8_t)((dir + 1) & 3);

    if (next_to_miner(x, y)) {
        blast(x, y, 0);
        return;
    }
    if (KIND(cave[y + DY[left]][x + DX[left]]) == K_SPACE) {
        set(x, y, K_SPACE);
        set((uint8_t)(x + DX[left]), (uint8_t)(y + DY[left]), (uint8_t)(K_BEETLE | (left << 4)));
    } else if (KIND(cave[y + DY[dir]][x + DX[dir]]) == K_SPACE) {
        set(x, y, K_SPACE);
        set((uint8_t)(x + DX[dir]), (uint8_t)(y + DY[dir]), (uint8_t)(K_BEETLE | (dir << 4)));
    } else {
        cave[y][x] = (uint8_t)(K_BEETLE | (((dir + 3) & 3) << 4) | parity);
    }
}

void cave_scan_rows(uint8_t from, uint8_t to)
{
    uint8_t x, y;

    for (y = from; y < to && y < CAVE_H - 1; y++) {
        for (x = 1; x < CAVE_W - 1; x++) {
            uint8_t c = cave[y][x];
            uint8_t k = KIND(c);
            if (k <= K_STEEL || (c & DONE) == parity) {
                continue;                              /* nothing moves, or done in this tick */
            }
            switch (k) {
            case K_BOULDER:
            case K_GEM:
                fall(x, y, c);
                break;
            case K_BEETLE:
                crawl(x, y, c);
                break;
            case K_BLAST:
            case K_BLAST_GEM: {
                uint8_t stage = EXTRA(c);
                if (stage < 2) {
                    set(x, y, (uint8_t)(k | ((stage + 1) << 4)));
                } else {
                    set(x, y, k == K_BLAST_GEM ? K_GEM : K_SPACE);
                }
                break;
            }
            case K_EXIT:
                if (gems_got >= gems_needed) {
                    set(x, y, K_EXIT_OPEN);
                    sdevkit_sfx_play(SFX_EXIT);
                }
                break;
            default:
                cave[y][x] = (uint8_t)((c & (uint8_t)~DONE) | parity);   /* the miner, the open exit */
                break;
            }
        }
    }
}

/* --- the miner ------------------------------------------------------------------------------- */
[[nodiscard]] bool miner_step(uint8_t dir, uint8_t grab)
{
    uint8_t tx = (uint8_t)(miner_x + DX[dir]);
    uint8_t ty = (uint8_t)(miner_y + DY[dir]);
    uint8_t k = KIND(cave[ty][tx]);

    if (k == K_GEM) {
        sdevkit_sfx_play(SFX_GEM);
        gems_got++;
        add_score(gems_got > gems_needed ? 15 : 10);
    }
    if (k == K_DIRT) {
        sdevkit_sfx_play(SFX_DIG);
    }
    if (k == K_DIRT || k == K_GEM) {
        if (grab) {                                    /* dig or take it from where you stand */
            set(tx, ty, K_SPACE);
            return false;
        }
    } else if (k == K_EXIT_OPEN) {
        cave_won = 1;
    } else if (k == K_BOULDER && DY[dir] == 0 && !grab
               && KIND(cave[ty][tx + DX[dir]]) == K_SPACE && !(cave[ty][tx] & FALLING)) {
        if (++push_wait < 2) {
            return false;                                  /* a boulder moves on the second push */
        }
        push_wait = 0;
        set((uint8_t)(tx + DX[dir]), ty, K_BOULDER);
    } else if (k != K_SPACE) {
        return false;
    }
    set(miner_x, miner_y, K_SPACE);
    miner_x = tx;
    miner_y = ty;
    set(miner_x, miner_y, K_MINER);
    return true;
}
