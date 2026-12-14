/*
 * Locals and parameters whose address is taken inside something else: a cast, a condition, an
 * argument, an index, a comparison, an assignment's right side, and in a function that is inlined
 * into its caller. Each is changed through the pointer and then read by its name, and the other
 * way round.
 */
#include <stdint.h>

struct pair { uint16_t low; uint16_t high; };

uint16_t results[16];
uint32_t hash;
uint8_t bytes[4];

static void mix(const uint8_t *p, uint16_t n)
{
    uint16_t i;
    for (i = 0; i < n; i++) {
        hash = (hash ^ p[i]) * 16777619u;
    }
}

/* like sdevkit_dbg_hash: the address of an automatic variable, cast */
static void hash_word(uint16_t a)
{
    mix((const uint8_t *)&a, sizeof a);
}

static void add(uint16_t *p, uint16_t n)
{
    *p = (uint16_t)(*p + n);
}

static inline uint16_t doubled(uint16_t v)
{
    uint16_t w = v;
    add(&w, v);
    return w;
}

static uint16_t through_void(uint16_t v)
{
    void *p = (void *)&v;
    *(uint16_t *)p = (uint16_t)(v + 1);
    return v;
}

static uint16_t field(uint8_t which)
{
    struct pair p = { 100, 200 };
    uint16_t *f = which ? &p.high : &p.low;
    *f = (uint16_t)(*f + 5);
    ((struct pair *)(uint8_t *)&p)->low++;
    return (uint16_t)(p.low + p.high);
}

void test_main(void)
{
    uint16_t a = 1000;
    uint16_t b = 2000;
    uint8_t c = 3;
    uint32_t wide = 0x01020304;
    uint16_t *p;
    uint8_t i;

    hash = 2166136261u;
    for (i = 0; i < 3; i++) {
        hash_word((uint16_t)(a + i));
        mix((const uint8_t *)&i, 1);
    }
    for (i = 0; i < 4; i++) {
        bytes[i] = ((const uint8_t *)&wide)[i];
    }
    p = c > 2 ? &a : &b;
    *p = 1111;
    results[0] = a;
    results[1] = b;
    (&b)[0] = 2222;
    results[2] = b;
    *(uint8_t *)&c = 9;
    results[3] = c;
    results[4] = p == &a;
    results[5] = (uint16_t)(p - &a);
    results[6] = doubled(21);
    results[7] = (uint16_t)(doubled(c) + doubled(a));
    results[8] = through_void(41);
    results[9] = field(0);
    results[10] = field(1);
    add((uint16_t *)(void *)&b, 1);
    results[11] = b;
    *&a += 4;
    results[12] = a;
}
