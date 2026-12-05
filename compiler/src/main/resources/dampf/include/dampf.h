/*
 * dampf's hints (docs/hints.md): what the programmer knows and the C code does not say.
 *
 * The same source builds with dampf and on the PC. dampf defines __DAMPF__, and the hints become
 * built-ins it understands. On the PC a hint that states a fact is a checked assertion (assert,
 * so NDEBUG switches it off), so a wrong hint is caught there before it makes wrong SNES code.
 *
 * On the PC, make this header reachable without dampf's <stdint.h> taking the place of the
 * host's: gcc -idirafter <dampf>/include (searched after the system directories).
 */
#ifndef DAMPF_H
#define DAMPF_H

#ifdef __DAMPF__

/*
 * DAMPF_RANGE(v, lo, hi): the local variable or parameter v lies in lo..hi here (both constant,
 * both included). dampf uses it from here on wherever this point is passed on the way: for
 * narrower code and for loop bounds in the timing analysis. A statement of its own.
 */
#define DAMPF_RANGE(v, lo, hi) __dampf_range(v, lo, hi)

/*
 * DAMPF_LIKELY(cond), DAMPF_UNLIKELY(cond): the condition is usually true (or usually false),
 * used inside an `if`, `while`, `for` or `do`-`while` condition. The value is the condition
 * itself; dampf tags the branch so passes that treat "every round" blocks differently (today
 * loop-invariant code motion) can speculate across the likely branch. The hint is a judgment
 * about frequency only; a wrong hint only costs a little (the speculation runs a few cycles
 * on the cold path), never changes behaviour. On the PC it is a plain pass-through (or
 * __builtin_expect on gcc/clang so the host compiler can use the same hint).
 */
#define DAMPF_LIKELY(cond) __dampf_likely(cond)
#define DAMPF_UNLIKELY(cond) __dampf_unlikely(cond)

/*
 * DAMPF_BUDGET(cycles), in front of a function definition: the function must finish within this
 * many master cycles, calls included (its worst case in the timing report; a CPU cycle is 6 to 8
 * of them, a frame 357,368; up to dampf 0.10.1 the budget counted CPU cycles). A worst case above
 * it, or none at all, is a compile error (a warning with --opt-limit); above 90 % of it, a
 * warning. A number, not an expression.
 */
#define DAMPF_BUDGET(cycles) __attribute__((dampf_budget(cycles)))

/*
 * DAMPF_INTERRUPT(nmi) or DAMPF_INTERRUPT(irq), in front of a function definition: the function is
 * the handler of that interrupt, 'void name(void)', called by the hardware through the runtime's
 * entry stub and by no C code. It and every function it calls run in a context of their own, with
 * their own frames, direct page and scratch registers and no hardware multiplier; a function
 * called from two contexts is compiled once for each (docs/subset.md, "Interrupt handlers"). A game
 * uses it for its IRQ, game_irq (sdevkit/irq.h); the NMI is the kit's (sdevkit/easy/publish.h).
 */
#define DAMPF_INTERRUPT(kind) __attribute__((dampf_interrupt(kind)))

/*
 * DAMPF_HAS_INTERRUPTS: 1 where interrupt handlers run, 0 on the PC, where a handler is an
 * ordinary function nothing calls. A constant, for code that does one thing when a handler does
 * the work and another when nothing would (sdevkit/easy/publish.h's game_vblank): dampf drops the
 * branch not taken, and the code generator from MIR leaves out a function only it called.
 */
#define DAMPF_HAS_INTERRUPTS 1

/*
 * unreachable(): C23's promise that execution does not reach this point. On dampf it lowers to
 * an unreachable MIR instruction (hint for range checks and dead-code removal); on the PC it is
 * __builtin_unreachable() with gcc/clang, __assume(0) with MSVC, so a hit stops the sanitized
 * host build with UBSan on. The C23 standard puts it in <stddef.h>; dampf.h is enough here.
 */
#define unreachable() __dampf_unreachable()

/*
 * DAMPF_ASM("file.s"), after the parameter list of a function definition:
 *     uint16_t random16(uint16_t s) DAMPF_ASM("asm/random16.s") { ... }
 * dampf links the hand-written assembly in the file (relative to this C file) instead of
 * compiling the body; the body stays what the PC compiles and what dampf checks the assembly
 * against. The convention and the checks: docs/hints.md, "DAMPF_ASM".
 */
#define DAMPF_ASM(file) __attribute__((dampf_asm(file)))

#else

/* one unsigned comparison: no "always true" warning for an unsigned v and lo 0 (-Wextra) */
#define DAMPF_RANGE_HOLDS(v, lo, hi) \
    ((unsigned long long)(v) - (unsigned long long)(lo) <= (unsigned long long)(hi) - (unsigned long long)(lo))
#if __STDC_HOSTED__ && !defined(_MSC_VER)
#include <assert.h>
#define DAMPF_RANGE(v, lo, hi) assert(DAMPF_RANGE_HOLDS(v, lo, hi) && "DAMPF_RANGE(" #v ", " #lo ", " #hi ")")
#elif defined(NDEBUG)
#define DAMPF_RANGE(v, lo, hi) ((void)0)
#else
/* without the host's headers (the desktop build of a game: -nostdinc -ffreestanding, or MSVC's
 * /X, which still calls itself hosted), no <assert.h>: a wrong hint stops the program all the same */
#ifdef _MSC_VER
#define DAMPF_RANGE(v, lo, hi) (DAMPF_RANGE_HOLDS(v, lo, hi) ? (void)0 : __debugbreak())
#else
#define DAMPF_RANGE(v, lo, hi) (DAMPF_RANGE_HOLDS(v, lo, hi) ? (void)0 : __builtin_trap())
#endif
#endif
/* checked by dampf at build time; the emulator tests measure it */
#define DAMPF_BUDGET(cycles)
/* on the PC an ordinary function, which nothing calls unless the program does */
#define DAMPF_INTERRUPT(kind)
#define DAMPF_HAS_INTERRUPTS 0
/* the PC compiles the C body; dampf checks the assembly against it */
#define DAMPF_ASM(file)

/* on the PC: a pass-through; gcc/clang get __builtin_expect so their own layout benefits too */
#if defined(__GNUC__) || defined(__clang__)
#define DAMPF_LIKELY(cond) (__builtin_expect(!!(cond), 1))
#define DAMPF_UNLIKELY(cond) (__builtin_expect(!!(cond), 0))
#else
#define DAMPF_LIKELY(cond) (cond)
#define DAMPF_UNLIKELY(cond) (cond)
#endif

/* unreachable(): C23 names it; <stddef.h> brings it in with clang's -std=c23, so guard the
 * redefinition. On compilers that do not define it, fall back to the builtin. */
#ifndef unreachable
#if defined(__GNUC__) || defined(__clang__)
#define unreachable() __builtin_unreachable()
#elif defined(_MSC_VER)
#define unreachable() __assume(0)
#else
#define unreachable() ((void)0)
#endif
#endif

/*
 * C23 `constexpr` for scalar objects, mapped to `const` on MSVC.
 *
 * dampf, gcc 13+ and clang 19+ accept the C23 spelling `constexpr uint16_t X = 0;`
 * for compile-time scalar constants (N3018; see
 * https://en.cppreference.com/c/compiler_support/23). As of MSVC 14.52.37025
 * (Visual Studio 2026, v18) the C compiler still does not: no `/std:` flag
 * accepts it, and the diagnostic is `error C2054: expected '(' to follow
 * 'constexpr'` because MSVC's C front end only knows C++'s function specifier
 * spelling. Microsoft has not announced a date for C23 `constexpr`;
 * cppreference's table has no MSVC entry for the feature.
 *
 * The kit's games are built with the host compiler on the desktop and the web
 * side (superdevkit build linux, win64 and web). To keep a single source for
 * all three, fall back to `const` on MSVC: at file scope with a scalar
 * integer initializer this gives the same observable behaviour MSVC does
 * accept, and the value still folds in practice (MSVC propagates `static
 * const` scalar initializers as compile-time constants in the uses the kit
 * has today). dampf's own build sees the real C23 keyword through the
 * __DAMPF__ branch above, so SNES code is unaffected.
 *
 * What this does not emulate: `constexpr` for non-scalar objects, at block
 * scope with the strict constant-expression requirement, or in contexts that
 * demand a constant expression and reject `const`. Nothing in the kit does
 * that today; if it ever does, this shim stops being enough and the kit
 * either waits for MSVC to ship C23 `constexpr` or switches Windows to
 * clang-cl.
 *
 * __clang__ is checked so that clang-cl on Windows keeps the real `constexpr`
 * (the Visual Studio 2026 install ships clang-cl as a component).
 */
#if defined(_MSC_VER) && !defined(__clang__)
#define constexpr const
#endif

#endif

#endif
