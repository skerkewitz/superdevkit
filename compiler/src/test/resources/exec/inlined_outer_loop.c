/* Kit finding 20 of Blubber Blasen (docs/kit-findings.md) in the kit's tests: an inlined callee
 * that writes a struct in an inner loop must not take X or Y from the outer loop. Reduced from
 * the game's docs/kit-bench/outer_loop.c; the Enemy struct is kept at 21 bytes with x at offset
 * 17 and y at 19, as in the game, and predict is called twice so the inliner keeps it. See
 * ADR-6GC705EG. InlinedOuterLoopTest checks the shape of the code; this file checks that it
 * still computes the same as on the PC. */
#include <stdint.h>

typedef int16_t fx8_8;
#define N           5
#define SLOTS       8
#define MAX_D       32
#define NOT_YET     (-1000)
#define RECOVER     8

typedef struct {
    uint8_t  active, type, facing_left, moving_down, throw_timer, throw_pose;
    fx8_8    vy;
    uint8_t  angry, entering, spawn_delay, jump_left, gap_jump, walk_over_edge, tx, ty, stun;
    uint16_t x, y;
} Enemy;

typedef struct { int16_t xy[2 * N]; uint8_t reach; } Danger;

Enemy    g_enemies[SLOTS];
uint8_t  g_freeze;
uint16_t prev_ex[SLOTS], prev_ey[SLOTS];
Danger   dangers[MAX_D];
uint8_t  danger_count;

static const uint8_t sample_t[N] = { 4, 8, 14, 20, 26 };

static int16_t signed_by(int8_t d, int16_t v)
{
    return (int16_t)(d < 0 ? -v : d > 0 ? v : 0);
}

static uint8_t shot_in(const Enemy *e)
{
    if (!e->active || (e->type != 3 && (e->type & 0xFE) != 6) || e->throw_pose <= RECOVER) {
        return 0;
    }
    return (uint8_t)(e->throw_pose - RECOVER);
}

static void add_danger(uint16_t x, uint16_t y, fx8_8 vx, fx8_8 vy, uint8_t reach)
{
    if (danger_count >= MAX_D) return;
    if (vx > 768 || vx < -768 || vy > 768 || vy < -768) { vx = 0; vy = 0; }
    Danger *d = &dangers[danger_count++];
    d->reach = reach;
    int16_t px = (int16_t)(uint8_t)(x >> 8);
    int16_t py = (int16_t)(uint8_t)(y >> 8);
#define AHEAD(v, t) ((int16_t)((v) * (t)) >> 8)
    d->xy[0] = (int16_t)(px + AHEAD(vx, 4));
    d->xy[1] = (int16_t)(px + AHEAD(vx, 8));
    d->xy[2] = (int16_t)(px + AHEAD(vx, 14));
    d->xy[3] = (int16_t)(px + AHEAD(vx, 20));
    d->xy[4] = (int16_t)(px + AHEAD(vx, 26));
    d->xy[N + 0] = (int16_t)(py + AHEAD(vy, 4));
    d->xy[N + 1] = (int16_t)(py + AHEAD(vy, 8));
    d->xy[N + 2] = (int16_t)(py + AHEAD(vy, 14));
    d->xy[N + 3] = (int16_t)(py + AHEAD(vy, 20));
    d->xy[N + 4] = (int16_t)(py + AHEAD(vy, 26));
#undef AHEAD
}

static void add_coming_shot(const Enemy *e)
{
    uint8_t in = shot_in(e);
    int8_t dir = (int8_t)(e->facing_left ? -1 : 1);
    int16_t x0 = (int16_t)(uint8_t)(e->x >> 8), y0 = (int16_t)(uint8_t)(e->y >> 8);
    if (!in || danger_count >= MAX_D) return;
    if (e->type == 6) x0 = (int16_t)(x0 + signed_by(dir, 6));
    else if (e->type != 3) y0 = (int16_t)(y0 + 8);
    Danger *d = &dangers[danger_count++];
    d->reach = 0;
    for (uint8_t k = 0; k < N; k++) {
        int16_t t = (int16_t)sample_t[k] - in;
        if (t < 0) { d->xy[k] = NOT_YET; d->xy[N + k] = NOT_YET; continue; }
        switch (e->type) {
        case 3:  d->xy[k] = (int16_t)(x0 + (signed_by(dir, (int16_t)(t * 512)) >> 8)); d->xy[N + k] = y0; break;
        case 6:  d->xy[k] = (int16_t)(x0 + (signed_by(dir, (int16_t)(t * 640)) >> 8)); d->xy[N + k] = y0; break;
        default: d->xy[k] = x0; d->xy[N + k] = (int16_t)(y0 + ((int16_t)(t * 640) >> 8)); break;
        }
    }
}

static void predict(void)
{
    danger_count = 0;
    for (uint8_t i = 0; i < SLOTS; i++) {
        const Enemy *e = &g_enemies[i];
        if (e->active && !e->entering && !g_freeze) {
            add_danger(e->x, e->y, (fx8_8)(e->x - prev_ex[i]), (fx8_8)(e->y - prev_ey[i]), 0);
            add_coming_shot(e);
        }
        prev_ex[i] = e->x;
        prev_ey[i] = e->y;
    }
}

uint16_t result_sum;
uint8_t  result_count;

void test_main(void)
{
    for (uint8_t i = 0; i < SLOTS; i++) {
        g_enemies[i].active = (uint8_t)(i & 1);
        g_enemies[i].type = (uint8_t)((i * 3) & 7);
        g_enemies[i].facing_left = (uint8_t)(i & 2);
        g_enemies[i].throw_pose = (uint8_t)(i * 3 + 10);
        g_enemies[i].x = (uint16_t)(0x3000 + 10 * i);
        g_enemies[i].y = (uint16_t)(0x2000 + 5 * i);
    }
    predict();
    predict();   /* a second call so predict is not inlined */
    uint16_t sum = 0;
    for (uint8_t d = 0; d < danger_count; d++) {
        for (uint8_t k = 0; k < N; k++) {
            sum = (uint16_t)(sum + (uint16_t)dangers[d].xy[k] + (uint16_t)dangers[d].xy[N + k]);
        }
        sum = (uint16_t)(sum + dangers[d].reach);
    }
    for (uint8_t i = 0; i < SLOTS; i++) {
        sum = (uint16_t)(sum + prev_ex[i] + prev_ey[i]);
    }
    result_sum = sum;
    result_count = danger_count;
}
