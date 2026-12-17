/* An interrupt before every instruction of the main code (codegen/tests/interrupt_anywhere.rs): the
 * check calls the handlers itself, so nothing here waits for the hardware or asks for a line. The
 * main code holds values everywhere a handler could reach by mistake: in the direct page, in
 * frames beyond it, behind pointers, in the runtime's scratch registers and in the CPU's
 * multiplier. The handlers use all of these themselves, with helpers the main code calls too, so
 * each context has copies. Every handler computes the same values each time it comes, so the
 * results do not depend on how often that is; the PC calls each once. */
#include <stdint.h>
#include <dampf.h>

#define N 12

uint16_t data[N] = { 1, 255, 256, 1000, 4097, 12345, 32767, 32768, 40000, 65535, 0x5A5A, 600 };
uint32_t main_sum[3];
uint16_t main_table[N];
int32_t main_quotient;
uint32_t irq_out[2];
uint32_t nmi_out[2];

/* ---- what every context calls */

static uint16_t bytes(uint16_t a, uint16_t b)
{
    return (uint16_t)((uint16_t)(uint8_t)a * (uint8_t)b);   /* the multiplier, inline, in the main code */
}

static uint32_t words(uint16_t a, uint16_t b)
{
    return (uint32_t)a * b;                                 /* dampf_mul32, or in software */
}

static uint32_t chain(const uint16_t *p, uint16_t k)
{
    uint32_t h = k;
    uint16_t i = 0;
    do {
        h += words(bytes(p[i], k), (uint16_t)(p[(uint16_t)(i + 1u)] + bytes(k, p[i])));
        h ^= h >> 5;
        i++;
    } while (i < 2);
    return h;
}

static uint16_t last(const uint16_t *p, uint16_t n)
{
    return (uint16_t)(p[(uint16_t)(n - 1u)] / 7u);          /* dampf_udiv16 */
}

/* ---- the handlers: frames beyond the direct page */

DAMPF_INTERRUPT(irq) void on_irq(void)
{
    uint16_t t[120];
    t[0] = 77;
    t[1] = 1234;
    t[2] = 4321;
    t[119] = 999;
    irq_out[0] = chain(t, last(&t[110], 10));
    irq_out[1] = words(t[119], t[2]) / 1000u;               /* dampf_udiv32 */
}

DAMPF_INTERRUPT(nmi) void on_nmi(void)
{
    uint16_t t[3];
    t[0] = 5;
    t[1] = 60000;
    t[2] = 321;
    nmi_out[0] = chain(t, 3);
    nmi_out[1] = (uint32_t)bytes(t[1], t[2]) + last(t, 3);
}

/* ---- the main code */

static uint32_t sum(const uint16_t *p, uint16_t n)
{
    uint32_t h = 1;
    uint16_t i;
    for (i = 0; i < n; i++) {
        h = h * 31u + p[i];                                 /* dampf_mul32 */
    }
    return h;
}

void test_main(void)
{
    uint16_t t[130];
    uint16_t i;
    for (i = 0; i < N; i++) {
        t[(uint16_t)(i * 10u)] = (uint16_t)(data[i] ^ bytes(data[i], (uint16_t)(i + 9u)));
        main_table[i] = (uint16_t)(data[i] / (uint16_t)(i + 3u));
    }
    for (i = 0; i < N; i++) {
        main_table[i] = (uint16_t)(main_table[i] + t[(uint16_t)(i * 10u)]);
    }
    main_sum[0] = chain(data, 41);
    main_sum[1] = sum(main_table, N);
    main_sum[2] = words(last(data, N), 54321u) / 77u;
    main_quotient = -(int32_t)(main_sum[1] >> 3) / 1234;    /* dampf_sdiv32 */
#ifndef __DAMPF__
    on_irq();
    on_nmi();
#endif
}
