/* Exec test for DAMPF_LIKELY: the same code as the row-15 probe, but the hot
 * conditions are tagged DAMPF_LIKELY. Licm hoists `p + 10` through them, so
 * the branch body no longer rebuilds the pointer each iteration. On the PC
 * the macro is __builtin_expect; on dampf the hint propagates to the MIR
 * Branch and Licm reads it. Correctness stays the same. */
#include <stdint.h>
#include <dampf.h>

typedef struct {
    int16_t a[5];
    int16_t b[5];
} Pair;

static Pair pair1, pair2, pair3, pair4;
static int16_t out1, out2, out3, out4;
static int16_t acc1, acc2;
uint8_t thr_in;

/* Big enough to exceed Inline.SMALL. */
static int16_t process(const Pair *p, uint8_t threshold) {
    int16_t s = 0;
    for (uint8_t i = 0; i < 5; i++) {
        s = (int16_t)(s + p->a[i]);
        if (DAMPF_LIKELY(p->a[i] > (int16_t)threshold)) {
            s = (int16_t)(s + p->b[i]);
        }
    }
    for (uint8_t i = 0; i < 5; i++) {
        s = (int16_t)(s - p->a[i]);
        if (DAMPF_LIKELY(p->a[i] > 0)) {
            s = (int16_t)(s - p->b[i]);
        }
    }
    for (uint8_t i = 0; i < 5; i++) {
        if (DAMPF_LIKELY((p->a[i] & 1) == 0)) {
            s = (int16_t)(s ^ p->b[i]);
        }
        acc1 = s;
    }
    for (uint8_t i = 0; i < 5; i++) {
        int16_t v = p->a[i];
        if (DAMPF_UNLIKELY(v == 0)) continue;
        s = (int16_t)(s + v * p->b[i]);
        acc2 = s;
    }
    for (uint8_t i = 0; i < 5; i++) {
        if (DAMPF_LIKELY(p->a[i] > p->b[i])) {
            s = (int16_t)(s + 1);
        }
    }
    for (uint8_t i = 0; i < 5; i++) {
        if (DAMPF_LIKELY(p->a[i] < p->b[i])) {
            s = (int16_t)(s - 1);
        }
    }
    for (uint8_t i = 0; i < 5; i++) {
        s = (int16_t)(s + p->a[i]);
        if (DAMPF_UNLIKELY(s > 100)) {
            s = (int16_t)(s - p->b[i]);
        }
    }
    for (uint8_t i = 0; i < 5; i++) {
        s = (int16_t)(s ^ p->a[i]);
        if (DAMPF_UNLIKELY(s < -100)) {
            s = (int16_t)(s + p->b[i]);
        }
    }
    return s;
}

void test_main(void) {
    for (uint8_t i = 0; i < 5; i++) {
        pair1.a[i] = (int16_t)(i + 1);
        pair1.b[i] = (int16_t)(i + 2);
        pair2.a[i] = (int16_t)(i + 3);
        pair2.b[i] = (int16_t)(i + 4);
        pair3.a[i] = (int16_t)(i + 5);
        pair3.b[i] = (int16_t)(i + 6);
        pair4.a[i] = (int16_t)(i + 7);
        pair4.b[i] = (int16_t)(i + 8);
    }
    out1 = process(&pair1, thr_in);
    out2 = process(&pair2, thr_in);
    out3 = process(&pair3, thr_in);
    out4 = process(&pair4, thr_in);
}
