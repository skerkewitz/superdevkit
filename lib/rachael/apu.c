/*
 * Rachael's APU (ADR-6G3QXFJ0): the SPC700 (spc700.c) on her audio RAM, with the I/O registers, the
 * timers and the ports, as dampf's emulator has them (compiler/src/main/java/dampf/emu/Apu.java),
 * except the boot ROM, whose protocol the kit does not need here: the library puts the bytes into
 * the audio RAM and jumps (sdevkit__apu_jump).
 *
 * The I/O registers at $F0-$FF: CONTROL ($F1: the three timers on or off, the ports from the CPU
 * cleared, the boot ROM mapped at $FFC0), the DSP's address and data ($F2, $F3), the ports
 * ($F4-$F7), the timers' targets ($FA-$FC) and their 4-bit counters ($FD-$FF, cleared by a read).
 * Timers 0 and 1 step at 8 kHz (every 128 SPC700 cycles), timer 2 at 64 kHz (every 16); switching a
 * timer on resets it. Every write lands in the RAM too, as on the chip.
 */
#include "rachael.h"

#include <string.h>

static uint8_t bus_read(void *ctx, uint16_t address);
static void    bus_write(void *ctx, uint16_t address, uint8_t value);
static void    bus_idle(void *ctx);

/* Static-initialized so that a program that does not call sdevkit__reset first (test code, for
 * example) still finds a usable APU: the bus callbacks must never be null, or a call through them
 * from the SPC700 or from sdevkit_sfx_init crashes. sdevkit__apu_reset below re-sets the same
 * fields when it runs. */
sdevkit__apu_state sdevkit__apu = {
    .spc = { .bus = { .read = bus_read, .write = bus_write, .idle = bus_idle }, .stopped = 1 },
    .to_cpu = { 0xAA, 0xBB, 0, 0 },
    .control = 0xB0,
};

#define CYCLES_PER_SAMPLE 32                /* the DSP's 32 kHz against the SPC700's 1.024 MHz */
#define PENDING 2048                        /* samples kept from the waits for the driver */
#define WAIT_LIMIT (32000u * 10)            /* ten seconds of the SPC700's time */

static int16_t pending[PENDING * 2];
static unsigned pending_n;

static void timer_step(int t)
{
    unsigned target;

    if ((sdevkit__apu.control >> t & 1) == 0) {
        return;
    }
    target = sdevkit__apu.timer_target[t] == 0 ? 256u : sdevkit__apu.timer_target[t];
    if (++sdevkit__apu.timer_stage[t] >= target) {
        sdevkit__apu.timer_stage[t] = 0;
        sdevkit__apu.timer_out[t] = (uint8_t)((sdevkit__apu.timer_out[t] + 1) & 15);
    }
}

/* One SPC700 cycle: a step of the DSP, and the timers. */
static void tick(void)
{
    sdevkit__dsp_step();
    sdevkit__apu.prescale = (uint8_t)((sdevkit__apu.prescale + 1) & 127);
    if ((sdevkit__apu.prescale & 15) == 0) {
        timer_step(2);
        if (sdevkit__apu.prescale == 0) {
            timer_step(0);
            timer_step(1);
        }
    }
}

static uint8_t bus_read(void *ctx, uint16_t address)
{
    uint8_t v;

    (void)ctx;
    tick();
    if (address >= 0xF0 && address <= 0xFF) {
        switch (address) {
        case 0xF2:
            return sdevkit__apu.dsp_addr;
        case 0xF3:
            return sdevkit__sound.regs[sdevkit__apu.dsp_addr & 0x7F];
        case 0xF4: case 0xF5: case 0xF6: case 0xF7:
            return sdevkit__apu.from_cpu[address - 0xF4];
        case 0xF8: case 0xF9:
            return sdevkit__sound.aram[address];
        case 0xFD: case 0xFE: case 0xFF:
            v = sdevkit__apu.timer_out[address - 0xFD];
            sdevkit__apu.timer_out[address - 0xFD] = 0;
            return v;
        default:
            return 0;       /* $F0, $F1, $FA-$FC are write-only */
        }
    }
    if (address >= 0xFFC0 && (sdevkit__apu.control & 0x80) != 0) {
        sdevkit__apu.boot_rom_reads++;
        return 0;
    }
    return sdevkit__sound.aram[address];
}

static void bus_write(void *ctx, uint16_t address, uint8_t value)
{
    int t;

    (void)ctx;
    tick();
    sdevkit__sound.aram[address] = value;     /* the RAM under the registers takes the write too */
    if (address < 0xF0 || address > 0xFF) {
        return;
    }
    switch (address) {
    case 0xF1:
        for (t = 0; t < 3; t++) {
            if ((value >> t & 1) != 0 && (sdevkit__apu.control >> t & 1) == 0) {
                sdevkit__apu.timer_stage[t] = 0;
                sdevkit__apu.timer_out[t] = 0;
            }
        }
        if (value & 0x10) {
            sdevkit__apu.from_cpu[0] = 0;
            sdevkit__apu.from_cpu[1] = 0;
        }
        if (value & 0x20) {
            sdevkit__apu.from_cpu[2] = 0;
            sdevkit__apu.from_cpu[3] = 0;
        }
        sdevkit__apu.control = value;
        break;
    case 0xF2:
        sdevkit__apu.dsp_addr = value;
        break;
    case 0xF3:
        if (sdevkit__apu.dsp_addr < 0x80) {
            sdevkit__dsp_write(sdevkit__apu.dsp_addr, value);
            if (sdevkit__apu.dsp_written != 0) {
                sdevkit__apu.dsp_written(sdevkit__apu.dsp_addr, value);
            }
        }
        break;
    case 0xF4: case 0xF5: case 0xF6: case 0xF7:
        sdevkit__apu.to_cpu[address - 0xF4] = value;
        break;
    case 0xFA: case 0xFB: case 0xFC:
        sdevkit__apu.timer_target[address - 0xFA] = value;
        break;
    default:
        break;
    }
}

static void bus_idle(void *ctx)
{
    (void)ctx;
    tick();
}

void sdevkit__apu_reset(void)
{
    memset(&sdevkit__apu, 0, sizeof sdevkit__apu);
    pending_n = 0;
    sdevkit__apu.spc.bus.read = bus_read;
    sdevkit__apu.spc.bus.write = bus_write;
    sdevkit__apu.spc.bus.idle = bus_idle;
    sdevkit__apu.spc.stopped = 1;             /* until the jump: the boot ROM waits for the CPU */
    sdevkit__apu.control = 0xB0;
    sdevkit__apu.to_cpu[0] = 0xAA;
    sdevkit__apu.to_cpu[1] = 0xBB;
}

void sdevkit__apu_jump(uint16_t pc)
{
    sdevkit__spc700 *s = &sdevkit__apu.spc;

    /* the boot ROM jumps with jmp [$0000+x], after movw $00,ya and mov x,a with A = 0 */
    sdevkit__sound.aram[0] = (uint8_t)pc;
    sdevkit__sound.aram[1] = (uint8_t)(pc >> 8);
    s->pc = pc;
    s->sp = 0xEF;
    s->a = 0;
    s->x = 0;
    s->y = 0;
    sdevkit__spc700_set_psw(s, 0x02);
    s->stopped = 0;
}

void sdevkit__apu_run(uint64_t cycles)
{
    while (sdevkit__apu.spc.cycles < cycles) {
        sdevkit__spc700_step(&sdevkit__apu.spc);
    }
}

void sdevkit__apu_port_write(uint8_t port, uint8_t value)
{
    sdevkit__apu.from_cpu[port & 3] = value;
}

uint8_t sdevkit__apu_port_read(uint8_t port)
{
    return sdevkit__apu.to_cpu[port & 3];
}

/* --- the sound in time ---------------------------------------------------------------------- */
/* The DSP makes a sample every 32 SPC700 cycles (32 kHz against 1.024 MHz); the SPC700 and the DSP
 * run together, a sample at a time, so the driver's writes land on the sample they would on the
 * SNES. What they make while the library waits for the driver is kept (up to PENDING samples) and
 * played first by the next sdevkit__sound_render; more than that is skipped (counted in
 * skipped): a load of seconds, which the SNES spends with the game standing still. */

/* The SPC700 to the end of the next sample; the DSP has stepped along and made it. */
static void advance(int16_t *stereo)
{
    sdevkit__apu_run(sdevkit__apu.spc.cycles - sdevkit__apu.spc.cycles % CYCLES_PER_SAMPLE + CYCLES_PER_SAMPLE);
    sdevkit__dsp_sample(stereo);
}

void sdevkit__sound_render(int16_t *stereo, unsigned frames)
{
    unsigned i, from_pending = pending_n < frames ? pending_n : frames;

    memcpy(stereo, pending, from_pending * 2 * sizeof pending[0]);
    memmove(pending, pending + from_pending * 2, (pending_n - from_pending) * 2 * sizeof pending[0]);
    pending_n -= from_pending;
    for (i = from_pending; i < frames; i++) {
        advance(stereo + 2 * i);
    }
}

int sdevkit__apu_wait(uint8_t port, uint8_t value)
{
    int16_t sample[2];
    unsigned n;

    for (n = 0; sdevkit__apu.to_cpu[port & 3] != value; n++) {
        if (n == WAIT_LIMIT) {
            sdevkit__apu.hangs++;
            return 0;
        }
        advance(sample);
        if (pending_n < PENDING) {
            pending[2 * pending_n] = sample[0];
            pending[2 * pending_n + 1] = sample[1];
            pending_n++;
        } else {
            sdevkit__apu.skipped++;
        }
    }
    return 1;
}
