// RachaelDspTest's runner for blargg's accurate S-DSP (snes_spc 0.9.0's SPC_DSP, LGPL 2.1, fetched by
// the test and never part of the kit): the same scenario as dsp_run.c, the same output.
#include <cstdio>
#include <cstring>
#include "SPC_DSP.h"

// The chip wraps the sample directory's address at 64 KB (DIR $FF with a high SRCN); blargg's
// SPC_DSP reads on past its RAM there, as snes_spc pads its RAM, so the start of the RAM is kept
// mirrored behind its end.
static unsigned char ram[0x10000 + 0x400];
static SPC_DSP dsp;
static SPC_DSP::sample_t buf[2 * 4096];
static unsigned long clock_;

static void step()
{
    dsp.run(1);
    memcpy(ram + 0x10000, ram, 0x400);
    clock_++;
    int n = dsp.sample_count();
    for (int i = 0; i < n; i += 2) printf("%d %d\n", buf[i], buf[i + 1]);
    dsp.set_output(buf, 4096);
}

int main()
{
    static char hex[200000];
    char word[16];
    unsigned long at;
    unsigned addr, reg, value, samples;
    dsp.init(ram);
    dsp.reset();
    // the power-on state Rachael has: every register 0 but FLG, $E0
    for (int r = 0; r < 128; r++) dsp.write(r, r == 0x6C ? 0xE0 : 0);
    dsp.set_output(buf, 4096);
    while (scanf("%15s", word) == 1) {
        if (!strcmp(word, "ram")) {
            if (scanf("%u %199999s", &addr, hex) != 2) return 2;
            for (unsigned k = 0; hex[2 * k] && hex[2 * k + 1]; k++) {
                unsigned b;
                sscanf(hex + 2 * k, "%2x", &b);
                ram[(addr + k) & 0xFFFF] = (unsigned char)b;
            }
            memcpy(ram + 0x10000, ram, 0x400);
        } else if (!strcmp(word, "w")) {
            if (scanf("%lu %u %u", &at, &reg, &value) != 3) return 2;
            while (clock_ < at) step();
            dsp.write(reg, value);
        } else if (!strcmp(word, "run")) {
            if (scanf("%u", &samples) != 1) return 2;
            while (clock_ < (unsigned long)samples * 32) step();
        }
    }
    return 0;
}
