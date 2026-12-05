#ifndef SDEVKIT_COMMIT_H
#define SDEVKIT_COMMIT_H

/**
 * @file commit.h
 * @brief The one commit that writes every layer of `sdevkit/easy/` in order.
 */

/**
 * @brief Commits all layers: in game_vblank, as its first call.
 *
 * A screen to be switched off goes off first; then the sprite list, the registers of the groups
 * marked, the queue; then INIDISP, which may switch the screen on. Also allowed in game_init (the
 * screen is off there), for a picture before a long job such as sdevkit_sfx_init. 249 to 6,381
 * cycles; lib/README.md ("The commit's time") has its worst case against the vertical blank.
 */
void sdevkit_commit(void);

#endif /* SDEVKIT_COMMIT_H */
