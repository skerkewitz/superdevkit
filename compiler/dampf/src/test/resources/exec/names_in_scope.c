/*
 * One name for several things: a parameter or local called like a function, a global or an
 * enumerator declared before, static locals of the same name in two functions, in two blocks of
 * one function and beside a global, and an inner block that hides an outer variable.
 */
#include <stdint.h>

enum { COUNT = 7, SIZE = 3 };

uint16_t results[20];
uint8_t level = 5;

static uint8_t speed(uint8_t v)
{
    return (uint8_t)(v * 3);
}

static uint8_t lives(void)
{
    return 9;
}

static uint16_t sum(uint8_t speed, uint8_t lives)
{
    return (uint16_t)(speed * 10 + lives);
}

static uint16_t hidden_enumerator(uint8_t COUNT)
{
    uint8_t SIZE = (uint8_t)(COUNT + 1);
    return (uint16_t)(COUNT * 100 + SIZE);
}

static uint8_t next(void)
{
    static uint8_t level = 40;
    level++;
    return level;
}

static uint8_t other(void)
{
    static uint8_t level = 60;
    level = (uint8_t)(level + 2);
    return level;
}

static uint16_t blocks(uint8_t which)
{
    if (which) {
        static uint16_t total = 100;
        total = (uint16_t)(total + 1);
        return total;
    } else {
        static uint16_t total = 500;
        total = (uint16_t)(total + 5);
        return total;
    }
}

static uint8_t reads_global(void)
{
    return level;
}

void test_main(void)
{
    uint8_t lives_left = lives();
    uint8_t i = 1;
    uint8_t table[] = { 1, 2 };

    results[0] = sum(4, 2);
    results[1] = speed(lives_left);
    results[2] = hidden_enumerator(6);
    results[3] = (uint16_t)(COUNT * 10 + SIZE);
    results[4] = next();
    results[5] = other();
    results[6] = next();
    results[7] = other();
    results[8] = level;
    results[9] = reads_global();
    results[10] = blocks(0);
    results[11] = blocks(1);
    results[12] = blocks(0);
    results[13] = blocks(1);
    {
        uint8_t i = 50;
        uint8_t table[] = { 30, 40, 50 };
        uint8_t speed = 6;
        i++;
        results[14] = (uint16_t)(i + speed);
        results[15] = (uint16_t)(sizeof table + table[2]);
    }
    results[16] = i;
    results[17] = (uint16_t)(sizeof table + table[1]);
    results[18] = speed(2);
}
