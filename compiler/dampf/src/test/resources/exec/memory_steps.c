/*
 * Variables counted down or up by 1 in their memory (INC or DEC of the variable, FrameLayout's
 * steps), and the tests of the result with 0 that take the flags of the INC or DEC: globals of
 * 8 and 16 bits, signed and unsigned, a field of a global struct and an element of a local
 * array at a constant index, tested with == 0, != 0, < 0 and >= 0, from the edges (0, 1, the
 * greatest, the least) so that every step wraps once. Then the cases where the flags cannot be
 * taken or the step cannot be done in memory: a comparison with another constant, the value
 * used after the step, a φ copy between the step and the branch, a call or a store through a
 * pointer between the load and the step, a volatile access, a step in a loop.
 */
#include <stdint.h>

/* a store the compiler does not see through: the step after it loads the variable */
#define SET(v, x) (*(volatile typeof(v) *)&(v) = (typeof(v))(x))

uint8_t starts8[6] = {0, 1, 2, 127, 128, 255};
uint16_t starts16[6] = {0, 1, 2, 0x7FFF, 0x8000, 0xFFFF};

uint8_t timer;
uint8_t up8;
uint16_t down16;
uint16_t up16;
int8_t signed8;
int16_t signed16;
uint8_t far_down;
uint16_t zeros, nonzeros, negatives, positives, others, used, joined, called, aliased, volatiles, looped;

struct actor { uint16_t x; uint8_t hurt; uint8_t wait; };
struct actor actors[2] = {{1, 0, 3}, {2, 5, 0}};
struct actor boss = {7, 2, 0};

uint8_t messages[24];
uint16_t results[24];

/* the shape of a timer: tested for > 0, counted down, tested for 0 */
static void tick(uint8_t k)
{
    if (timer > 0) {
        timer--;
        if (timer == 0) {
            messages[k] = 1;
        }
    }
}

static void bump(void)
{
    up8 = (uint8_t)(up8 + 3);
}

void test_main(void)
{
    uint8_t k;
    for (k = 0; k < 6; k++) {
        /* 8 bits, down, == 0 */
        SET(timer, starts8[k]);
        tick(k);
        tick((uint8_t)(k + 6));
        results[k] = timer;

        /* 8 bits, up, != 0 */
        SET(up8, starts8[k]);
        up8++;
        if (up8 != 0) {
            nonzeros++;
        }
        results[k + 6] = up8;

        /* 16 bits, down, == 0, and up, != 0 */
        SET(down16, starts16[k]);
        down16--;
        if (down16 == 0) {
            zeros++;
        }
        SET(up16, starts16[k]);
        ++up16;
        if (up16 != 0) {
            nonzeros += 2;
        }
        results[k + 12] = (uint16_t)(down16 ^ up16);

        /* signed: < 0 after a DEC of 8 bits, >= 0 after an INC of 16 bits */
        SET(signed8, starts8[k]);
        signed8--;
        if (signed8 < 0) {
            negatives++;
        }
        SET(signed16, starts16[k]);
        signed16++;
        if (signed16 >= 0) {
            positives++;
        }
        results[k + 18] = (uint16_t)(signed16 + signed8);

        /* a field of a global struct, and of an element at a constant index */
        SET(boss.hurt, starts8[k]);
        if (boss.hurt > 0) {
            boss.hurt--;
        }
        SET(actors[1].wait, starts8[k]);
        actors[1].wait++;
        if (actors[1].wait == 0) {
            zeros += 16;
        }
        messages[k + 12] = (uint8_t)(boss.hurt + actors[1].wait);

        /* an element of a local array at a constant index: a frame slot */
        uint8_t local[3];
        local[0] = starts8[k];
        SET(local[1], starts8[5 - k]);
        local[2] = 0;
        local[1]--;
        if (local[1] == 0) {
            local[2] = 9;
        }
        messages[k + 18] = (uint8_t)(local[0] + local[1] + local[2]);

        /* a comparison with another constant: the flags are no use */
        SET(timer, starts8[k]);
        timer--;
        if (timer == 1) {
            others++;
        }

        /* the value read again after the step */
        SET(down16, starts16[k]);
        down16--;
        used += down16;

        /* a value that joins after the test: its φ copy comes before the branch */
        uint8_t r = starts8[5 - k];
        SET(timer, starts8[k]);
        timer--;
        if (timer == 0) {
            r = 77;
        }
        joined += r;

        /* a call between the load and the step: the step uses the value read before it */
        SET(up8, starts8[k]);
        uint8_t before = up8;
        bump();
        up8 = (uint8_t)(before - 1);
        called += up8;

        /* a store through a pointer to the variable between the load and the step */
        uint8_t *p = &timer;
        SET(timer, starts8[k]);
        uint8_t old = timer;
        *p = 42;
        timer = (uint8_t)(old + 1);
        aliased += timer;

        /* volatile: a load and a store, as written */
        timer = starts8[k];
        (*(volatile uint8_t *)&timer)--;
        if (*(volatile uint8_t *)&timer == 0) {
            volatiles++;
        }
        volatiles += timer;

        /* counted down in a loop until 0 */
        SET(far_down, starts8[k] & 15);
        while (far_down != 0) {
            far_down--;
            looped++;
        }
    }
}
