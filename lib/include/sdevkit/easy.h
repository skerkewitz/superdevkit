#ifndef SDEVKIT_EASY_H
#define SDEVKIT_EASY_H

/**
 * @file easy.h
 * @brief The convenience tier of the kit, included at once (ADR-6FNPPCSX).
 *
 * `#include "sdevkit/easy.h"` pulls every header in `sdevkit/easy/`: the register shadow, the
 * sprite list, the upload queue, the input layer, and the one commit that writes them all. A game
 * that wants a single piece includes only that piece from `sdevkit/easy/`; a game that wants none
 * of them includes `sdevkit/snes.h` and writes the hardware itself. The layers cost what their
 * functions cost; a game that outgrows one replaces it by the core where it matters, the rest
 * stays.
 *
 * @code
 * #include "sdevkit/loop.h"
 * #include "sdevkit/easy.h"
 *
 * static int16_t x = 120, y = 100;
 *
 * void game_init(uint16_t seed)
 * {
 *     (void)seed;
 *     sdevkit_ppu.bgmode = SDEVKIT_BG_MODE1;
 *     sdevkit_ppu.tm = SDEVKIT_OBJ_ENABLE;
 *     sdevkit_ppu.obsel = SDEVKIT_OBSEL(0x4000, SDEVKIT_OBJ_SIZE8_L16);
 *     // the sprite's tiles and colours at once, the screen is off:
 *     // sdevkit_vram_copy(0x4000, tiles, sizeof tiles); sdevkit_cgram_copy(128, colours, 32);
 *     sdevkit_ppu.inidisp = 15;
 * }
 *
 * void game_tick(const uint16_t pad[SDEVKIT_PADS])
 * {
 *     sdevkit_input_update(pad);
 *     if (sdevkit_input.pad[0] & SDEVKIT_KEY_RIGHT) {
 *         x++;
 *     }
 *     sdevkit_sprite(x, y, 0, SDEVKIT_OAM_ATTR(0, 3, 0, 0), 1);
 * }
 *
 * void game_vblank(void)
 * {
 *     sdevkit_commit();
 * }
 * @endcode
 */

#include "sdevkit/easy/shadow.h"
#include "sdevkit/easy/sprites.h"
#include "sdevkit/easy/queue.h"
#include "sdevkit/easy/input.h"
#include "sdevkit/easy/commit.h"

#endif /* SDEVKIT_EASY_H */
