#ifndef SDEVKIT_FIXED4_12_H
#define SDEVKIT_FIXED4_12_H

/**
 * @file fixed4_12.h
 * @brief 4.12 fixed-point arithmetic: a signed and an unsigned 16-bit type, 4 bits integer part
 *        and 12 bits fraction. For values in a small range that need precision, like the
 *        Mandelbrot set (`examples/mandelbrot`).
 *
 * The signed type covers -8 to 7.9998 in steps of 1/4096; the unsigned type covers 0 to 15.9998.
 * Both pack into 16 bits.
 *
 * The constant macro folds at compile time. `mul` and `div` widen to 32 bits so the whole product
 * is kept before narrowing. Add and subtract stay as `+` and `-` in the game's code.
 */

#include <stdint.h>

/** @brief Signed 4.12 fixed-point: 4 bits integer part, 12 bits fraction, range -8 to 7.9998. */
typedef int16_t sdevkit_fx4_12;

/** @brief Unsigned 4.12 fixed-point: 4 bits integer part, 12 bits fraction, range 0 to 15.9998. */
typedef uint16_t sdevkit_ufx4_12;

/**
 * @brief Compile-time 4.12 constant from a whole part and a fraction in 4096ths.
 *
 * Folds to `i * 4096 + frac`. `frac` is 0..4095.
 */
#define SDEVKIT_FX4_12(i, frac) ((sdevkit_fx4_12)((i) * 4096 + (frac)))

/** @brief Signed 4.12 from a whole number: `i * 4096`. */
static inline sdevkit_fx4_12 sdevkit_fx4_12_from_int(int16_t i)
{
    return (sdevkit_fx4_12)(i * 4096);
}

/** @brief Unsigned 4.12 from a whole number: `i * 4096`. */
static inline sdevkit_ufx4_12 sdevkit_ufx4_12_from_int(uint16_t i)
{
    return (sdevkit_ufx4_12)(i * 4096);
}

/** @brief The integer part of a signed 4.12 value, rounded towards minus infinity: `x >> 12`. */
static inline int16_t sdevkit_fx4_12_to_int(sdevkit_fx4_12 x)
{
    return (int16_t)(x >> 12);
}

/** @brief The integer part of an unsigned 4.12 value: `x >> 12`. */
static inline uint16_t sdevkit_ufx4_12_to_int(sdevkit_ufx4_12 x)
{
    return (uint16_t)(x >> 12);
}

/**
 * @brief Signed 4.12 multiply: `(a * b) / 4096`, computed through int32_t to keep every bit of
 *        the product before the narrowing.
 */
static inline sdevkit_fx4_12 sdevkit_fx4_12_mul(sdevkit_fx4_12 a, sdevkit_fx4_12 b)
{
    return (sdevkit_fx4_12)(((int32_t)a * b) >> 12);
}

/** @brief Unsigned 4.12 multiply: `(a * b) / 4096`, through uint32_t. */
static inline sdevkit_ufx4_12 sdevkit_ufx4_12_mul(sdevkit_ufx4_12 a, sdevkit_ufx4_12 b)
{
    return (sdevkit_ufx4_12)(((uint32_t)a * b) >> 12);
}

/**
 * @brief Signed 4.12 divide: `(num * 4096) / den` through int32_t. A division by zero is the
 *        caller's bug.
 */
static inline sdevkit_fx4_12 sdevkit_fx4_12_div(sdevkit_fx4_12 num, sdevkit_fx4_12 den)
{
    return (sdevkit_fx4_12)(((int32_t)num * 4096) / den);
}

/** @brief Unsigned 4.12 divide: `(num * 4096) / den` through uint32_t. */
static inline sdevkit_ufx4_12 sdevkit_ufx4_12_div(sdevkit_ufx4_12 num, sdevkit_ufx4_12 den)
{
    return (sdevkit_ufx4_12)(((uint32_t)num * 4096) / den);
}

#endif /* SDEVKIT_FIXED4_12_H */
