/* C23 keyword: nullptr. A pointer can be assigned from nullptr and compared against it. The
 * pointer values themselves are not observed (they differ between PC and SNES), but the
 * results of the comparisons and the values read through the pointer are. */
#include <stdint.h>

static uint8_t target = 7;

uint8_t is_null_initial;
uint8_t is_null_after_clear;
uint8_t not_null_after_set;
uint8_t read_through_null;
uint8_t read_through_target;

static uint8_t deref_or(uint8_t *p, uint8_t fallback)
{
    return p == nullptr ? fallback : *p;
}

void test_main(void)
{
    uint8_t *p = nullptr;
    is_null_initial = (uint8_t)(p == nullptr);
    read_through_null = deref_or(p, 99);                   /* p is null: returns 99 */

    p = &target;
    not_null_after_set = (uint8_t)(p != nullptr);
    read_through_target = deref_or(p, 99);                 /* p points to target: returns 7 */

    p = nullptr;
    is_null_after_clear = (uint8_t)(p == nullptr);
}
