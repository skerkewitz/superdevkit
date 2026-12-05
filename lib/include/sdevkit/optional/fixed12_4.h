#ifndef SDEVKIT_FIXED12_4_H
#define SDEVKIT_FIXED12_4_H

/**
 * @file fixed12_4.h
 * @brief 12.4 fixed-point arithmetic: a signed and an unsigned 16-bit type, 12 bits integer part
 *        and 4 bits fraction. For screen-space positions and speeds that need sub-pixel
 *        precision, like Er-Tüp (`examples/ertuep`): 16 is one pixel.
 *
 * The signed type covers -2048 to 2047.9375 in steps of 1/16; the unsigned type covers 0 to
 * 4095.9375. Both pack into 16 bits.
 *
 * The constant macro folds at compile time. `mul` and `div` widen to 32 bits. Add and subtract
 * stay as `+` and `-` in the game's code.
 */

#include <stdint.h>

/** @brief Signed 12.4 fixed-point: 12 bits integer part, 4 bits fraction, range -2048 to 2047.9375. */
typedef int16_t sdevkit_fx12_4;

/** @brief Unsigned 12.4 fixed-point: 12 bits integer part, 4 bits fraction, range 0 to 4095.9375. */
typedef uint16_t sdevkit_ufx12_4;

/**
 * @brief Compile-time 12.4 constant from a whole part and a fraction in 16ths.
 *
 * Folds to `i * 16 + frac`. `frac` is 0..15.
 */
#define SDEVKIT_FX12_4(i, frac) ((sdevkit_fx12_4)((i) * 16 + (frac)))

/** @brief Signed 12.4 from a whole number: `i * 16`. */
static inline sdevkit_fx12_4 sdevkit_fx12_4_from_int(int16_t i)
{
    return (sdevkit_fx12_4)(i * 16);
}

/** @brief Unsigned 12.4 from a whole number: `i * 16`. */
static inline sdevkit_ufx12_4 sdevkit_ufx12_4_from_int(uint16_t i)
{
    return (sdevkit_ufx12_4)(i * 16);
}

/** @brief The integer part of a signed 12.4 value, rounded towards minus infinity: `x >> 4`. */
static inline int16_t sdevkit_fx12_4_to_int(sdevkit_fx12_4 x)
{
    return (int16_t)(x >> 4);
}

/** @brief The integer part of an unsigned 12.4 value: `x >> 4`. */
static inline uint16_t sdevkit_ufx12_4_to_int(sdevkit_ufx12_4 x)
{
    return (uint16_t)(x >> 4);
}

/**
 * @brief Signed 12.4 multiply: `(a * b) / 16`, computed through int32_t to keep every bit of the
 *        product before the narrowing.
 */
static inline sdevkit_fx12_4 sdevkit_fx12_4_mul(sdevkit_fx12_4 a, sdevkit_fx12_4 b)
{
    return (sdevkit_fx12_4)(((int32_t)a * b) >> 4);
}

/** @brief Unsigned 12.4 multiply: `(a * b) / 16`, through uint32_t. */
static inline sdevkit_ufx12_4 sdevkit_ufx12_4_mul(sdevkit_ufx12_4 a, sdevkit_ufx12_4 b)
{
    return (sdevkit_ufx12_4)(((uint32_t)a * b) >> 4);
}

/**
 * @brief Signed 12.4 divide: `(num * 16) / den` through int32_t. A division by zero is the
 *        caller's bug.
 */
static inline sdevkit_fx12_4 sdevkit_fx12_4_div(sdevkit_fx12_4 num, sdevkit_fx12_4 den)
{
    return (sdevkit_fx12_4)(((int32_t)num * 16) / den);
}

/** @brief Unsigned 12.4 divide: `(num * 16) / den` through uint32_t. */
static inline sdevkit_ufx12_4 sdevkit_ufx12_4_div(sdevkit_ufx12_4 num, sdevkit_ufx12_4 den)
{
    return (sdevkit_ufx12_4)(((uint32_t)num * 16) / den);
}

#endif /* SDEVKIT_FIXED12_4_H */
