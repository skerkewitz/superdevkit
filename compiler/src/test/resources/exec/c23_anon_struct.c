/* C11 anonymous struct members: a nested struct { ... }; with no tag and no field name.
 * Its members are accessed directly on the outer struct. dampf flattens them at parse time
 * (ADR-6GHHW1GV); clang on the PC also puts them at the same offsets with -std=c23 and
 * dampf does no padding, so the two agree. */
#include <stdint.h>

/* a plain anonymous struct inside a struct */
typedef struct {
    uint8_t tag;
    struct {
        uint16_t x;
        uint16_t y;
    };
    uint8_t  flags;
} Record;

/* nested anonymous structs: fields flatten all the way out */
typedef struct {
    uint8_t  code;
    struct {
        uint8_t a;
        struct {
            uint16_t deep;
        };
        uint8_t b;
    };
} Deep;

Record r;
Deep   d;

uint8_t  r_tag;
uint16_t r_x;
uint16_t r_y;
uint8_t  r_flags;

uint8_t  d_code;
uint8_t  d_a;
uint16_t d_deep;
uint8_t  d_b;

/* sizeof on these structs would differ between dampf (no padding) and clang (padded), so
 * the test checks only the observable values after assignment and read-back */

void test_main(void)
{
    r.tag = 1;
    r.x = 0x1234;
    r.y = 0x5678;
    r.flags = 0xAB;

    d.code = 7;
    d.a = 11;
    d.deep = 0xBEEF;
    d.b = 22;

    r_tag = r.tag;
    r_x = r.x;
    r_y = r.y;
    r_flags = r.flags;

    d_code = d.code;
    d_a = d.a;
    d_deep = d.deep;
    d_b = d.b;
}
