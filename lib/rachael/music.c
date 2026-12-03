/*
 * Music on Rachael (ADR-6F3CK03Z): the track the game asked for (sdevkit_music_play in sfx.c),
 * which the frontend plays from its file (lib/desktop, raylib's music stream). Rachael only keeps
 * the request, so she stays free of raylib (the web runs the same frontend, lib/desktop with
 * lib/web). A song of Krautrecker's she plays herself, on her SPC700 (sfx.c). Power on: no music.
 */
#include "rachael.h"

sdevkit__music_state sdevkit__music = { -1, 0 };

void sdevkit__music_reset(void)
{
    sdevkit__music.track = -1;
    sdevkit__music.changed = 1;
}
