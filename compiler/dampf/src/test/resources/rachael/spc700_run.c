/*
 * RachaelSpc700Test's runner: Rachael's SPC700 (lib/rachael/spc700.c) on a test bus of 64 KB. Each
 * line of standard input is one test:
 *   A X Y SP PC PSW  N  addr value ... (N cells)  M  addr ... (M addresses to report)
 * all in decimal. For each it runs one instruction and prints one line:
 *   A X Y SP PC PSW CYCLES;value ... (the M addresses);r addr,w addr,i,...
 */
#include <stdio.h>
#include <string.h>
#include "rachael.h"

static uint8_t ram[65536];
static char trace[65536];
static size_t used;

static void note(const char *s)
{
    size_t n = strlen(s);
    if (used + n + 2 < sizeof trace) {
        if (used > 0) {
            trace[used++] = ',';
        }
        memcpy(trace + used, s, n);
        used += n;
        trace[used] = 0;
    }
}

static uint8_t bus_read(void *ctx, uint16_t address)
{
    char s[16];
    (void)ctx;
    snprintf(s, sizeof s, "r %u", (unsigned)address);
    note(s);
    return ram[address];
}

static void bus_write(void *ctx, uint16_t address, uint8_t value)
{
    char s[16];
    (void)ctx;
    snprintf(s, sizeof s, "w %u", (unsigned)address);
    note(s);
    ram[address] = value;
}

static void bus_idle(void *ctx)
{
    (void)ctx;
    note("i");
}

int main(void)
{
    static unsigned report[65536];
    unsigned a, x, y, sp, pc, psw, n, m, k, addr, value;
    sdevkit__spc700 s;

    while (scanf("%u %u %u %u %u %u %u", &a, &x, &y, &sp, &pc, &psw, &n) == 7) {
        memset(ram, 0, sizeof ram);
        for (k = 0; k < n; k++) {
            if (scanf("%u %u", &addr, &value) != 2) {
                return 2;
            }
            ram[addr & 0xFFFF] = (uint8_t)value;
        }
        if (scanf("%u", &m) != 1) {
            return 2;
        }
        for (k = 0; k < m; k++) {
            if (scanf("%u", &report[k]) != 1) {
                return 2;
            }
        }
        memset(&s, 0, sizeof s);
        s.bus.read = bus_read;
        s.bus.write = bus_write;
        s.bus.idle = bus_idle;
        s.a = (uint8_t)a;
        s.x = (uint8_t)x;
        s.y = (uint8_t)y;
        s.sp = (uint8_t)sp;
        s.pc = (uint16_t)pc;
        sdevkit__spc700_set_psw(&s, (uint8_t)psw);
        used = 0;
        trace[0] = 0;
        sdevkit__spc700_step(&s);
        printf("%u %u %u %u %u %u %llu;", s.a, s.x, s.y, s.sp, s.pc, sdevkit__spc700_psw(&s), (unsigned long long)s.cycles);
        for (k = 0; k < m; k++) {
            printf(k == 0 ? "%u" : " %u", ram[report[k] & 0xFFFF]);
        }
        printf(";%s\n", trace);
    }
    return 0;
}
