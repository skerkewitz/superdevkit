#ifndef SDEVKIT_SINTAB8_8_H
#define SDEVKIT_SINTAB8_8_H

/**
 * @file sintab8_8.h
 * @brief A 256-entry sine table in signed 8.8 fixed-point: `SDEVKIT_FX8_8_SIN[i]` approximates
 *        `256 * sin(2 * pi * i / 256)`, rounded to the nearest integer.
 *
 * `static const`, so every translation unit that includes gets its own copy and a game that does
 * not include pays nothing. For cosine, use `SDEVKIT_FX8_8_SIN[(i + 64) & 0xFF]`: the 90-degree
 * shift is one byte-sized index step on a 256-entry table.
 *
 * @code
 * sdevkit_fx8_8 x = SDEVKIT_FX8_8_SIN[angle];
 * sdevkit_fx8_8 y = SDEVKIT_FX8_8_SIN[(angle + 64) & 0xFF];
 * @endcode
 *
 * The values are the same as `examples/mode7`'s hand-rolled table had, so that example moves to
 * this header without a change in behaviour.
 */

#include <stdint.h>

#include "sdevkit/optional/fixed8_8.h"

/** @brief `256 * sin(2 * pi * i / 256)` in signed 8.8, rounded to the nearest integer. */
static const sdevkit_fx8_8 SDEVKIT_FX8_8_SIN[256] = {
       0,    6,   13,   19,   25,   31,   38,   44,   50,   56,   62,   68,   74,   80,   86,   92,
      98,  104,  109,  115,  121,  126,  132,  137,  142,  147,  152,  157,  162,  167,  172,  177,
     181,  185,  190,  194,  198,  202,  206,  209,  213,  216,  220,  223,  226,  229,  231,  234,
     237,  239,  241,  243,  245,  247,  248,  250,  251,  252,  253,  254,  255,  255,  256,  256,
     256,  256,  256,  255,  255,  254,  253,  252,  251,  250,  248,  247,  245,  243,  241,  239,
     237,  234,  231,  229,  226,  223,  220,  216,  213,  209,  206,  202,  198,  194,  190,  185,
     181,  177,  172,  167,  162,  157,  152,  147,  142,  137,  132,  126,  121,  115,  109,  104,
      98,   92,   86,   80,   74,   68,   62,   56,   50,   44,   38,   31,   25,   19,   13,    6,
       0,   -6,  -13,  -19,  -25,  -31,  -38,  -44,  -50,  -56,  -62,  -68,  -74,  -80,  -86,  -92,
     -98, -104, -109, -115, -121, -126, -132, -137, -142, -147, -152, -157, -162, -167, -172, -177,
    -181, -185, -190, -194, -198, -202, -206, -209, -213, -216, -220, -223, -226, -229, -231, -234,
    -237, -239, -241, -243, -245, -247, -248, -250, -251, -252, -253, -254, -255, -255, -256, -256,
    -256, -256, -256, -255, -255, -254, -253, -252, -251, -250, -248, -247, -245, -243, -241, -239,
    -237, -234, -231, -229, -226, -223, -220, -216, -213, -209, -206, -202, -198, -194, -190, -185,
    -181, -177, -172, -167, -162, -157, -152, -147, -142, -137, -132, -126, -121, -115, -109, -104,
     -98,  -92,  -86,  -80,  -74,  -68,  -62,  -56,  -50,  -44,  -38,  -31,  -25,  -19,  -13,   -6,
};

#endif /* SDEVKIT_SINTAB8_8_H */
