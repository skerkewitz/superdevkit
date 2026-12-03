/*
 * RachaelDspTest's runner for Rachael's S-DSP (lib/rachael/dsp.c). Standard input is a scenario:
 *   ram ADDR HEX        bytes for the audio RAM from ADDR on (hex digits, two a byte)
 *   w CLOCK REG VALUE   a register write before step CLOCK (counted from 0, 32 a sample)
 *   run SAMPLES         then runs this many samples
 * all numbers decimal but HEX; the writes in the order of their clocks. Prints every sample, "L R".
 */
#include <stdio.h>
#include <string.h>
#include "rachael.h"

int main(void)
{
    static char hex[200000];
    char word[16];
    unsigned long clock = 0, at;
    unsigned addr, reg, value, samples, k;
    int16_t out[2];
    int have = 0;
    unsigned long next = 0;
    unsigned wreg = 0, wvalue = 0;

    sdevkit__sound_reset();
    while (scanf("%15s", word) == 1) {
        if (strcmp(word, "ram") == 0) {
            if (scanf("%u %199999s", &addr, hex) != 2) return 2;
            for (k = 0; hex[2 * k] && hex[2 * k + 1]; k++) {
                unsigned b;
                sscanf(hex + 2 * k, "%2x", &b);
                sdevkit__sound.aram[(addr + k) & 0xFFFF] = (uint8_t)b;
            }
        } else if (strcmp(word, "w") == 0) {
            if (scanf("%lu %u %u", &at, &reg, &value) != 3) return 2;
            while (clock < at) {
                sdevkit__dsp_step();
                clock++;
                if (clock % 32 == 0) {
                    sdevkit__dsp_sample(out);
                    printf("%d %d\n", out[0], out[1]);
                }
            }
            sdevkit__dsp_write((uint8_t)reg, (uint8_t)value);
        } else if (strcmp(word, "run") == 0) {
            if (scanf("%u", &samples) != 1) return 2;
            while (clock < (unsigned long)samples * 32) {
                sdevkit__dsp_step();
                clock++;
                if (clock % 32 == 0) {
                    sdevkit__dsp_sample(out);
                    printf("%d %d\n", out[0], out[1]);
                }
            }
        }
    }
    (void)have; (void)next; (void)wreg; (void)wvalue;
    return 0;
}
