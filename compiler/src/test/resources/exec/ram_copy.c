/*
 * Structs copied from variable to variable and to and from the frame, in sizes below, at and above
 * the 8 bytes from which dampf uses a block move (MVN), up to 600 bytes, at constant and variable
 * indexes. Every function has a worst case in the static timing, and the test fails
 * if a copy takes longer than it says: a block move costs its cycles per byte.
 * The byte values around the copies make dampf switch A's width next to the move.
 */
#include <stdint.h>

struct b7 { uint8_t v[7]; };
struct b8 { uint8_t v[8]; };
struct b9 { uint8_t v[9]; };
struct b40 { uint8_t v[40]; };
struct big { uint16_t v[300]; };

struct b7 from7 = {{1, 2, 3, 4, 5, 6, 7}}, to7;
uint8_t after7 = 0xA7;
struct b8 from8 = {{11, 12, 13, 14, 15, 16, 17, 18}}, to8;
uint8_t after8 = 0xA8;
struct b9 from9 = {{21, 22, 23, 24, 25, 26, 27, 28, 29}}, to9;
uint8_t after9 = 0xA9;
struct b40 pool[4] = {{{1, 2, 3}}, {{4, 5, 6}}, {{7, 8, 9}}};
uint8_t after_pool = 0xAA;
struct big from_big = {{1000, 2000, 3000}}, to_big;
uint16_t after_big = 0xABCD;

uint8_t one = 1;
uint8_t length;
uint8_t flag;
uint16_t word_length;
uint16_t through_frame;

/* A holds the copy's length - 1 for another reason before the copy, as a byte and as a word */
static void same_constant(void)
{
    length = 39;
    pool[3] = pool[0];
    word_length = 39;
    pool[2] = pool[1];
}

static void beside_bytes(uint8_t i)
{
    flag = (uint8_t)(pool[i].v[0] + 1);
    pool[0] = pool[i];
    flag = (uint8_t)(flag ^ pool[0].v[1]);
    if (flag & 1) {
        pool[i] = pool[3];
    } else {
        pool[i] = pool[2];
    }
    flag++;
}

static uint16_t frame_copy(uint8_t i)
{
    struct b40 local;
    local = pool[i];
    local.v[i] = 99;
    pool[one] = local;
    return (uint16_t)(local.v[0] + local.v[1] + local.v[2]);
}

void test_main(void)
{
    to7 = from7;
    to8 = from8;
    to9 = from9;
    to_big = from_big;
    same_constant();
    beside_bytes(one);
    beside_bytes(0);
    through_frame = frame_copy(0);
    through_frame = (uint16_t)(through_frame + frame_copy(one));
}
