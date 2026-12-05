/* Fixed-point math from sdevkit/optional: the mul and div of each format, signed and unsigned,
 * through a range of inputs. Every variable must match gcc on x86-64 bit for bit (ADR-6F0R64GD):
 * if dampf's inliner, byte loads or hand-shift rule produce different bits, the test fails here.
 */
#include <stdint.h>
#include "sdevkit/optional/fixed8_8.h"
#include "sdevkit/optional/fixed4_12.h"
#include "sdevkit/optional/fixed12_4.h"
#include "sdevkit/optional/sintab8_8.h"

/* --- 8.8 --- */
sdevkit_fx8_8   s88_mul_pos;       /* 1.5 * 2.0 = 3.0 */
sdevkit_fx8_8   s88_mul_neg;       /* -1.5 * 2.0 = -3.0 */
sdevkit_fx8_8   s88_mul_small;     /* 0.5 * 0.5 = 0.25 */
sdevkit_fx8_8   s88_mul_extreme;   /* 127 * 0.5 = 63.5 */
sdevkit_fx8_8   s88_div_pos;       /* 3.0 / 2.0 = 1.5 */
sdevkit_fx8_8   s88_div_neg;       /* -3.0 / 2.0 = -1.5 */
sdevkit_ufx8_8  u88_mul;           /* 10.0 * 2.5 = 25.0 */
sdevkit_ufx8_8  u88_div;           /* 25.0 / 2.0 = 12.5 */
sdevkit_fx8_8   s88_from_int;      /* -42 -> -42 * 256 = -10752 */
int16_t         s88_to_int_pos;    /* 3.5 -> 3 */
int16_t         s88_to_int_neg;    /* -3.5 -> -4 (floor) */
sdevkit_ufx8_8  u88_from_int;      /* 7 -> 7 * 256 = 1792 */
uint16_t        u88_to_int;        /* 200.5 -> 200 */

/* --- 4.12 --- */
sdevkit_fx4_12  s412_mul_pos;      /* 1.5 * 2.0 = 3.0 */
sdevkit_fx4_12  s412_mul_neg;      /* -2.0 * 3.5 = -7.0 */
sdevkit_fx4_12  s412_mul_small;    /* 0.25 * 0.25 = 0.0625 */
sdevkit_fx4_12  s412_div_pos;      /* 3.0 / 2.0 = 1.5 */
sdevkit_fx4_12  s412_div_neg;      /* -3.5 / 2.0 = -1.75 */
sdevkit_ufx4_12 u412_mul;          /* 2.5 * 3.0 = 7.5 */
sdevkit_ufx4_12 u412_div;          /* 15.5 / 2.0 = 7.75 */
sdevkit_fx4_12  s412_from_int;     /* -3 -> -3 * 4096 = -12288 */
int16_t         s412_to_int_neg;   /* -1.5 -> -2 */
sdevkit_ufx4_12 u412_from_int;     /* 2 -> 8192 */

/* --- 12.4 --- */
sdevkit_fx12_4  s124_mul_pos;      /* 100.0 * 2.5 = 250.0 */
sdevkit_fx12_4  s124_mul_neg;      /* -100.0 * 2.5 = -250.0 */
sdevkit_fx12_4  s124_div_pos;      /* 250.0 / 2.0 = 125.0 */
sdevkit_fx12_4  s124_div_neg;      /* -250.0 / 2.0 = -125.0 */
sdevkit_ufx12_4 u124_mul;          /* 100.0 * 5.0 = 500.0 */
sdevkit_ufx12_4 u124_div;          /* 500.0 / 4.0 = 125.0 */
sdevkit_fx12_4  s124_from_int;     /* -500 -> -8000 */
int16_t         s124_to_int;       /* 125.5 -> 125 */
int16_t         s124_to_int_neg;   /* -125.5 -> -126 (floor) */
sdevkit_ufx12_4 u124_from_int;     /* 42 -> 672 */

/* --- Compile-time constant macros fold in place --- */
sdevkit_fx8_8   k88    = SDEVKIT_FX8_8(-2, 64);     /* -2 + 64/256 = -1.75 -> -448 */
sdevkit_fx4_12  k412   = SDEVKIT_FX4_12(1, 2048);   /* 1.5 -> 6144 */
sdevkit_fx12_4  k124   = SDEVKIT_FX12_4(-10, 8);    /* -10 + 8/16 = -9.5 -> -152 */

/* --- Sine table samples at known offsets --- */
sdevkit_fx8_8   sin_0;    /* 0 */
sdevkit_fx8_8   sin_64;   /* +256 */
sdevkit_fx8_8   sin_128;  /* 0 */
sdevkit_fx8_8   sin_192;  /* -256 */

void test_main(void)
{
    s88_mul_pos     = sdevkit_fx8_8_mul(SDEVKIT_FX8_8(1, 128), SDEVKIT_FX8_8(2, 0));
    s88_mul_neg     = sdevkit_fx8_8_mul(SDEVKIT_FX8_8(-2, 128), SDEVKIT_FX8_8(2, 0));  /* -1.5 * 2.0 */
    s88_mul_small   = sdevkit_fx8_8_mul(SDEVKIT_FX8_8(0, 128), SDEVKIT_FX8_8(0, 128));
    s88_mul_extreme = sdevkit_fx8_8_mul(SDEVKIT_FX8_8(127, 0), SDEVKIT_FX8_8(0, 128));
    s88_div_pos     = sdevkit_fx8_8_div(SDEVKIT_FX8_8(3, 0), SDEVKIT_FX8_8(2, 0));
    s88_div_neg     = sdevkit_fx8_8_div(SDEVKIT_FX8_8(-3, 0), SDEVKIT_FX8_8(2, 0));
    u88_mul         = sdevkit_ufx8_8_mul(sdevkit_ufx8_8_from_int(10), SDEVKIT_FX8_8(2, 128));
    u88_div         = sdevkit_ufx8_8_div(sdevkit_ufx8_8_from_int(25), sdevkit_ufx8_8_from_int(2));
    s88_from_int    = sdevkit_fx8_8_from_int(-42);
    s88_to_int_pos  = sdevkit_fx8_8_to_int(SDEVKIT_FX8_8(3, 128));
    s88_to_int_neg  = sdevkit_fx8_8_to_int(SDEVKIT_FX8_8(-4, 128));   /* -4 + 0.5 = -3.5 -> floor -> -4 */
    u88_from_int    = sdevkit_ufx8_8_from_int(7);
    u88_to_int      = sdevkit_ufx8_8_to_int((sdevkit_ufx8_8)(200 * 256 + 128));

    s412_mul_pos    = sdevkit_fx4_12_mul(SDEVKIT_FX4_12(1, 2048), SDEVKIT_FX4_12(2, 0));
    s412_mul_neg    = sdevkit_fx4_12_mul(SDEVKIT_FX4_12(-2, 0), SDEVKIT_FX4_12(3, 2048));
    s412_mul_small  = sdevkit_fx4_12_mul(SDEVKIT_FX4_12(0, 1024), SDEVKIT_FX4_12(0, 1024));
    s412_div_pos    = sdevkit_fx4_12_div(SDEVKIT_FX4_12(3, 0), SDEVKIT_FX4_12(2, 0));
    s412_div_neg    = sdevkit_fx4_12_div(SDEVKIT_FX4_12(-3, 2048), SDEVKIT_FX4_12(2, 0));
    u412_mul        = sdevkit_ufx4_12_mul(SDEVKIT_FX4_12(2, 2048), SDEVKIT_FX4_12(3, 0));
    u412_div        = sdevkit_ufx4_12_div(SDEVKIT_FX4_12(15, 2048), SDEVKIT_FX4_12(2, 0));
    s412_from_int   = sdevkit_fx4_12_from_int(-3);
    s412_to_int_neg = sdevkit_fx4_12_to_int(SDEVKIT_FX4_12(-2, 2048));   /* -1.5 -> floor -> -2 */
    u412_from_int   = sdevkit_ufx4_12_from_int(2);

    s124_mul_pos    = sdevkit_fx12_4_mul(sdevkit_fx12_4_from_int(100), SDEVKIT_FX12_4(2, 8));
    s124_mul_neg    = sdevkit_fx12_4_mul(sdevkit_fx12_4_from_int(-100), SDEVKIT_FX12_4(2, 8));
    s124_div_pos    = sdevkit_fx12_4_div(sdevkit_fx12_4_from_int(250), sdevkit_fx12_4_from_int(2));
    s124_div_neg    = sdevkit_fx12_4_div(sdevkit_fx12_4_from_int(-250), sdevkit_fx12_4_from_int(2));
    u124_mul        = sdevkit_ufx12_4_mul(sdevkit_ufx12_4_from_int(100), sdevkit_ufx12_4_from_int(5));
    u124_div        = sdevkit_ufx12_4_div(sdevkit_ufx12_4_from_int(500), sdevkit_ufx12_4_from_int(4));
    s124_from_int   = sdevkit_fx12_4_from_int(-500);
    s124_to_int     = sdevkit_fx12_4_to_int(SDEVKIT_FX12_4(125, 8));
    s124_to_int_neg = sdevkit_fx12_4_to_int(SDEVKIT_FX12_4(-126, 8));    /* -125.5 -> floor -> -126 */
    u124_from_int   = sdevkit_ufx12_4_from_int(42);

    sin_0   = SDEVKIT_FX8_8_SIN[0];
    sin_64  = SDEVKIT_FX8_8_SIN[64];
    sin_128 = SDEVKIT_FX8_8_SIN[128];
    sin_192 = SDEVKIT_FX8_8_SIN[192];
}
