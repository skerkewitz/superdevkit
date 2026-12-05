#ifndef SDEVKIT_FIXED8_8_H
#define SDEVKIT_FIXED8_8_H

/**
 * @file fixed8_8.h
 * @brief 8.8 fixed-point arithmetic: a signed and an unsigned 16-bit type, one byte integer part
 *        and one byte fraction. The reference implementation the kit ships; a game that wants
 *        another shape (different split, 32-bit, floating-point) writes its own.
 *
 * The signed type covers values from -128 to 127.996 in steps of 1/256; the unsigned type covers
 * 0 to 255.996 in the same steps. Both pack into 16 bits, which is a single load and store on
 * the 65816.
 *
 * The constant macro folds at compile time, so a table of constants takes no cycles at runtime:
 *
 * @code
 * static const sdevkit_fx8_8 angles[] = {
 *     SDEVKIT_FX8_8(0,   0),       // 0.0
 *     SDEVKIT_FX8_8(1, 128),       // 1.5
 *     SDEVKIT_FX8_8(-2, 64),       // -2.25
 * };
 * @endcode
 *
 * The runtime conversions are `*`/`>>` by the factor, not hand shifts: `>> 8` on a 16-bit value
 * compiles to a byte load on the 65816 (`ByteLoads`), and `* 256` for a constant factor outruns
 * `<< 8` after dampf's folding (`lib/C_STYLE.md`'s `slow-hand-shifts`).
 *
 * `mul` and `div` wrap the two non-trivial operations: `mul` widens to 32 bits, multiplies and
 * narrows (the same shape as `examples/mode7`); `div` widens, shifts up and divides. Add and
 * subtract stay as `+` and `-` in the game's code.
 */

#include <stdint.h>

/** @brief Signed 8.8 fixed-point: 1 byte integer part, 1 byte fraction, range -128 to 127.996. */
typedef int16_t sdevkit_fx8_8;

/** @brief Unsigned 8.8 fixed-point: 1 byte integer part, 1 byte fraction, range 0 to 255.996. */
typedef uint16_t sdevkit_ufx8_8;

/**
 * @brief Compile-time 8.8 constant from a whole part and a fraction in 256ths.
 *
 * Folds to `i * 256 + frac`. `frac` is 0..255 regardless of sign; for a negative constant, write
 * the whole part negative and keep `frac` positive (`SDEVKIT_FX8_8(-2, 64)` is -2 + 64/256 = -1.75;
 * use `SDEVKIT_FX8_8(-3, 192)` for -2.25).
 */
#define SDEVKIT_FX8_8(i, frac) ((sdevkit_fx8_8)((i) * 256 + (frac)))

/** @brief Signed 8.8 from a whole number: `i * 256`. */
static inline sdevkit_fx8_8 sdevkit_fx8_8_from_int(int16_t i)
{
    return (sdevkit_fx8_8)(i * 256);
}

/** @brief Unsigned 8.8 from a whole number: `i * 256`. */
static inline sdevkit_ufx8_8 sdevkit_ufx8_8_from_int(uint16_t i)
{
    return (sdevkit_ufx8_8)(i * 256);
}

/** @brief The integer part of a signed 8.8 value, rounded towards minus infinity: `x >> 8`. */
static inline int16_t sdevkit_fx8_8_to_int(sdevkit_fx8_8 x)
{
    return (int16_t)(x >> 8);
}

/** @brief The integer part of an unsigned 8.8 value: `x >> 8`. */
static inline uint16_t sdevkit_ufx8_8_to_int(sdevkit_ufx8_8 x)
{
    return (uint16_t)(x >> 8);
}

/**
 * @brief Signed 8.8 multiply: `(a * b) / 256`, computed through int32_t to keep every bit of the
 *        product before the narrowing.
 */
static inline sdevkit_fx8_8 sdevkit_fx8_8_mul(sdevkit_fx8_8 a, sdevkit_fx8_8 b)
{
    return (sdevkit_fx8_8)(((int32_t)a * b) >> 8);
}

/** @brief Unsigned 8.8 multiply: `(a * b) / 256`, through uint32_t. */
static inline sdevkit_ufx8_8 sdevkit_ufx8_8_mul(sdevkit_ufx8_8 a, sdevkit_ufx8_8 b)
{
    return (sdevkit_ufx8_8)(((uint32_t)a * b) >> 8);
}

/**
 * @brief Signed 8.8 divide: `num / den` with the 8.8 fraction kept, computed as `(num * 256) / den`
 *        through int32_t. A division by zero is the caller's bug.
 */
static inline sdevkit_fx8_8 sdevkit_fx8_8_div(sdevkit_fx8_8 num, sdevkit_fx8_8 den)
{
    return (sdevkit_fx8_8)(((int32_t)num * 256) / den);
}

/** @brief Unsigned 8.8 divide: `(num * 256) / den`, through uint32_t. */
static inline sdevkit_ufx8_8 sdevkit_ufx8_8_div(sdevkit_ufx8_8 num, sdevkit_ufx8_8 den)
{
    return (sdevkit_ufx8_8)(((uint32_t)num * 256) / den);
}

#endif /* SDEVKIT_FIXED8_8_H */
