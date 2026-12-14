/* More than 200 constant objects, for dampfrRomDiff: dampf writes at most 200 segments into one
 * assembly module, so this program has two, and the second one's symbols are imported. The objects
 * do not fit into bank $80 together, and their sizes repeat, so their order in the banks is by name.
 * The code is small on purpose: what is compared is the data. */
#include <stdint.h>

#define OBJECT(n) const uint16_t object_##n[40 + (n) % 70] = {(n), 0x100 + (n)};
#define TEN(n) OBJECT(n##0) OBJECT(n##1) OBJECT(n##2) OBJECT(n##3) OBJECT(n##4) \
    OBJECT(n##5) OBJECT(n##6) OBJECT(n##7) OBJECT(n##8) OBJECT(n##9)

TEN(1) TEN(2) TEN(3) TEN(4) TEN(5) TEN(6) TEN(7) TEN(8) TEN(9) TEN(10) TEN(11) TEN(12)
TEN(13) TEN(14) TEN(15) TEN(16) TEN(17) TEN(18) TEN(19) TEN(20) TEN(21) TEN(22) TEN(23) TEN(24)

const uint16_t *first = object_10;
const uint16_t *last = &object_249[2];
uint16_t result;

void test_main(void)
{
    result = 1;
}
