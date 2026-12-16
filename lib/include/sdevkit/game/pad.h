#ifndef SDEVKIT_PAD_H
#define SDEVKIT_PAD_H

/**
 * @file pad.h
 * @brief The joypads for a game's rows. Part of the studio's library of conditions and actions
 *        (sdevkit/game/, ADR-6HDA8774).
 *
 * The buttons come from sdevkit/easy/input.h, which game_tick keeps up to date with
 * sdevkit_input_update. A row names a button by its name, as `pressed(0, start)`:
 *
 * @code
 * if (sdevkit_pressed(0, SDEVKIT_KEY_START)) {
 *     // a new game
 * }
 * @endcode
 */

#include <stdint.h>

#include "sdevkit/easy/input.h"
#include "sdevkit/loop.h"

/**
 * @brief Whether a button of a joypad was pressed in this tick: held now, and not in the tick before.
 * @param pad the joypad, 0 to SDEVKIT_PADS - 1
 * @param button the button, SDEVKIT_KEY_*
 * @studio condition pressed(pad, button): the button was pressed on joypad pad (0 is the first) in this tick
 */
static inline bool sdevkit_pressed(uint8_t pad, uint16_t button)
{
    return (sdevkit_input.pressed[pad] & button) != 0;
}

/**
 * @brief Whether a button of a joypad is held down.
 * @param pad the joypad, 0 to SDEVKIT_PADS - 1
 * @param button the button, SDEVKIT_KEY_*
 * @studio condition held(pad, button): the button is held down on joypad pad (0 is the first)
 */
static inline bool sdevkit_held(uint8_t pad, uint16_t button)
{
    return (sdevkit_input.pad[pad] & button) != 0;
}

#endif
