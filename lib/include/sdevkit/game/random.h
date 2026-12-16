#ifndef SDEVKIT_RANDOM_H
#define SDEVKIT_RANDOM_H

/**
 * @file random.h
 * @brief Random numbers for a game: a 16-bit linear feedback shift register. Part of the studio's
 *        library of conditions and actions (sdevkit/game/, ADR-6HDA8774).
 *
 * The same seed gives the same numbers, so a game played again with the same input plays the
 * same: the checks of the examples rely on it. A game mixes something it cannot predict into
 * the state once, as the frame a player presses Start:
 *
 * @code
 * if (pressed & SDEVKIT_KEY_START) {
 *     sdevkit_mix_random(timer);
 * }
 * @endcode
 *
 * The state is defined by the asset compiler's assets.c, which uses it; a game without asset
 * files that includes this header defines it once itself: `uint16_t sdevkit_random_state = 0xACE1;`.
 */

#include <stdint.h>

/** The register's state; never 0, or it stays 0. */
extern uint16_t sdevkit_random_state;

/**
 * @brief The next number of the register, 1 to 65535; its low bits are as random as its high ones.
 * @studio value random(): a random number from 1 to 65535; random() % 2 is 0 or 1
 */
static inline uint16_t sdevkit_random()
{
    uint16_t s = sdevkit_random_state;
    uint16_t bit = (uint16_t)(((s >> 0) ^ (s >> 2) ^ (s >> 3) ^ (s >> 5)) & 1);

    s = (uint16_t)((s >> 1) | (bit << 15));
    sdevkit_random_state = s;
    return s;
}

/**
 * @brief Mixes a value into the register's state, as the tick a player presses Start: the numbers
 *        that follow differ from game to game. A state that would become 0 stays as it is.
 * @param value the value
 * @studio action mix_random(value): mixes the value into the random numbers that follow, as the time a player pressed Start
 */
static inline void sdevkit_mix_random(uint16_t value)
{
    uint16_t s = (uint16_t)(sdevkit_random_state ^ value);

    if (s != 0) {
        sdevkit_random_state = s;
    }
}

#endif
