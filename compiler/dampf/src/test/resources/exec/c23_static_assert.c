/* C11 _Static_assert / C23 static_assert: a compile-time check. The checks below all pass;
 * a wrong one would fail the build on dampf and on clang (the exec harness only observes that
 * the file compiles and runs, but the real guard is at build time). Covers both spellings, the
 * optional message of C23, enum arithmetic and sizeof on primitive types, and a check inside
 * a function body.
 *
 * To see a failing case by hand: replace one of the conditions below with its negation and
 * run `./gradlew :compiler:test --tests 'dampf.exec.ExecutionTest' -Pexec=c23_static_assert`.
 * The error message will carry the string literal if one is given. */
#include <stdint.h>

enum E { E_A = 1, E_B = 2, E_C = 7 };

/* C23 spelling, with message */
static_assert(sizeof(uint8_t) == 1, "uint8_t is one byte");
static_assert(sizeof(uint16_t) == 2, "uint16_t is two bytes");
static_assert(sizeof(int32_t) == 4, "int32_t is four bytes");

/* C23 spelling, message omitted */
static_assert(sizeof(uint8_t) < sizeof(uint16_t));
static_assert(E_A + E_B == E_C - 4);

/* C11 spelling still works */
_Static_assert(sizeof(int32_t) == sizeof(uint32_t), "same width, either signedness");

/* an enum value in an arithmetic expression */
static_assert(E_C * 2 == 14, "E_C * 2 == 14");

uint8_t r_u8_size;
uint8_t r_u16_size;
uint8_t r_u32_size;
uint8_t r_computed;

void test_main(void)
{
    /* check inside a function body, both spellings, with and without message */
    static_assert(sizeof(int32_t) == 4, "int32_t stays four bytes");
    static_assert(sizeof(uint8_t) + sizeof(uint16_t) == 3);
    _Static_assert(1 + 2 == 3, "C11 inside function");

    r_u8_size = (uint8_t)sizeof(uint8_t);
    r_u16_size = (uint8_t)sizeof(uint16_t);
    r_u32_size = (uint8_t)sizeof(uint32_t);
    r_computed = (uint8_t)(E_C + 1);
}
