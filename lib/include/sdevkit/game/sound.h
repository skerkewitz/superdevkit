#ifndef SDEVKIT_SOUND_H
#define SDEVKIT_SOUND_H

/**
 * @file sound.h
 * @brief Music for a game's rows. Part of the studio's library of conditions and actions
 *        (sdevkit/game/, ADR-6HDA8774).
 *
 * The songs are the ones of [sound] in superdevkit.toml, MUSIC_* of the build's music.h; a row names
 * one by its name, as `play_song(chase)`.
 */

#include <stdint.h>

#include "sdevkit/snes.h"

/**
 * @brief Plays a song, over and over, until another one or sdevkit_stop_song.
 * @param song the song, MUSIC_*
 * @studio action play_song(song): plays the song over and over, until another or stop_song
 */
static inline void sdevkit_play_song(uint8_t song)
{
    sdevkit_music_play(song);
}

/**
 * @brief Stops the music.
 * @studio action stop_song(): stops the music
 */
static inline void sdevkit_stop_song()
{
    sdevkit_music_stop();
}

#endif
