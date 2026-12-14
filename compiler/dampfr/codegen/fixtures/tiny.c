/* The slice-2 byte-identical .sfc fixture (ADR not needed: not a user-facing feature).
 *
 * Covers the minimum the tiny MirCodeGen handles: one BSS global, one function that writes
 * a constant to it, and `ret`. compiler/dampfr/codegen/known-passing.txt names this file; the Gradle
 * dampfrRomDiff task builds it with both Java dampf and dampfr and checks the .sfc bytes
 * match. Everything else (arithmetic, calls, branches, 32-bit types) waits for slice-3's
 * real selector. */
#include <stdint.h>

uint8_t g;

void test_main(void)
{
    g = 42;
}
