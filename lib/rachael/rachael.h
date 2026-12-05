#ifndef SDEVKIT__RACHAEL_H
#define SDEVKIT__RACHAEL_H

/* Rachael's own interface (ADR-6F3CK2AR: internal names start with sdevkit__): what the
 * frontends (lib/desktop) and the tests call, and the state shared by ppu.c (memories, registers)
 * and render.c (the picture). Not for games: they see only sdevkit/snes.h. Taken over from
 * Blubber Blasen's src/snes (snes.h's PC side, snes_internal.h); 16 x 16 background tiles are new. */

#include "sdevkit/snes.h"

#define SDEVKIT__VRAM_WORDS 0x8000
#define SDEVKIT__W 256
#define SDEVKIT__H 224

/* What one vertical blank can copy into VRAM, CGRAM and OAM: NTSC lines
 * 225..261 are 37 x 1364 master cycles, DMA takes 8 per byte, less a margin
 * for the setup. Writes beyond it, or outside the vertical blank, are lost
 * unless the screen is switched off (forced blank). */
#define SDEVKIT__VBLANK_DMA_BYTES 6244

typedef struct {
    uint16_t dma_bytes;          /* bytes copied by DMA in the last vertical blank */
    uint16_t dma_lost;           /* bytes written to VRAM / CGRAM / OAM that did not arrive (outside the vertical blank or over budget) */
    uint8_t  range_over_lines;   /* lines with more than 32 sprites (the rest are not drawn) */
    uint8_t  time_over_lines;    /* lines with more than 34 sprite tiles (some tiles are not drawn) */
    uint8_t  most_sprites;       /* on the busiest line */
    uint8_t  most_tiles;
} sdevkit__frame_stats;

void                 sdevkit__reset(void);              /* power on: memories cleared, screen off */
/* The frame rhythm of the console: sdevkit__vblank() starts the vertical blank
 * (the DMA budget restarts), sdevkit__render() draws the picture, which ends
 * it. VRAM, CGRAM and OAM accept writes only in between, within
 * SDEVKIT__VBLANK_DMA_BYTES, or while the screen is off; a register written
 * outside is counted (sdevkit__rachael.drawing). */
void                 sdevkit__vblank(void);
void                 sdevkit__render(uint16_t *out);    /* SDEVKIT__W * SDEVKIT__H colours, BGR 5:5:5 */
void                 sdevkit__display(void);            /* the picture is drawn, without making it (tests): VRAM closes */
sdevkit__frame_stats sdevkit__stats(void);              /* of the last sdevkit__render (DMA: of the last frame) */
const uint16_t      *sdevkit__cgram(void);              /* 256 colours */
const uint8_t       *sdevkit__oam(void);                /* 544 bytes, as OAM holds them */
uint8_t              sdevkit__reg(uint8_t reg);         /* last value written to a PPU register */
/* The checksum of the tick that just ended (the main loop calls it after game_tick): the bytes the
 * game named with sdevkit_dbg_hash since the last; the next tick starts afresh. */
#define SDEVKIT__HASH_START 2166136261u
uint32_t             sdevkit__tick_hash(void);

typedef struct {
    uint8_t        reg;          /* SDEVKIT_PPU_* the channel writes */
    uint8_t        two;          /* SDEVKIT_HDMA_*: one byte, reg and reg + 1, or reg twice */
    const uint8_t *table;
} sdevkit__hdma_channel;

typedef struct {
    uint16_t       vram[SDEVKIT__VRAM_WORDS];
    uint16_t       cgram[256];
    uint8_t        oam[128 * 4 + 8 * 4];   /* OAM, as the port and DMA wrote it */
    uint8_t        regs[0x40];             /* last value written, by SDEVKIT_PPU_* */
    uint16_t       hofs[4], vofs[4];       /* background scroll, 10 bits */
    uint8_t        scroll_latch;
    uint16_t       m7[6];                  /* M7A, M7B, M7C, M7D, M7X, M7Y as written (16 bits) */
    uint16_t       m7hofs, m7vofs;         /* BG1's scroll as mode 7 reads it (13 bits with sign) */
    uint8_t        m7_latch;               /* the previous byte written to $210D/E or $211B..$2120 */
    uint8_t        fixed_r, fixed_g, fixed_b;   /* COLDATA, 5 bits each */
    sdevkit__hdma_channel  hdma[8];
    uint8_t        hdma_enabled;
    uint16_t       dma_count;              /* bytes since the last vertical blank */
    uint16_t       dma_lost;               /* bytes that did not arrive since then */
    uint8_t        in_vblank;              /* between sdevkit__vblank() and sdevkit__render() */
    /* the ports of VRAM, CGRAM and OAM, as the SNES has them */
    uint8_t        vmain;                  /* VMAIN: the step, and after which byte */
    uint16_t       vram_addr;              /* VMADD: a word address */
    uint16_t       vram_read;              /* the word the VRAM port prefetched for a read */
    uint8_t        cg_addr;                /* CGADD: a colour */
    uint8_t        cg_latch, cg_high;      /* the low byte written, and that the next is the high one */
    uint16_t       oam_addr;               /* a byte address: OAMADD * 2, 0..543 */
    uint8_t        oam_latch;              /* the even byte of the low table, written with the odd one */
    uint16_t       drawing;                /* register writes while the picture was drawn, since power on */
    uint8_t        drawing_reg, drawing_value;   /* the first of them */
    uint16_t       unmarked;               /* sdevkit/easy/shadow.h: groups changed without their mark, since power on */
    uint8_t        unmarked_group;         /* the first of them, SDEVKIT_MARK_* */
    uint16_t       undrawn;                /* register writes Rachael does not draw, since power on */
    uint8_t        irq_on, irq_row;        /* sdevkit/irq.h: the game's IRQ runs before picture row irq_row */
    uint8_t        in_irq;                 /* game_irq is running */
    uint8_t        irq_waited;             /* ... and has called sdevkit_irq_wait_hblank: its register writes are free */
    uint8_t        irq_hdma_channels;      /* SDEVKIT_IRQ_HDMA in this call of game_irq: the channels it declared, */
    uint8_t        irq_hdma_bytes;         /* and their bytes on the line (none: no HDMA on the IRQ's line) */
    uint16_t       irq_hdma;               /* IRQ lines with more HDMA than declared, since power on */
    uint8_t        irq_hdma_row;           /* the first of them: its row, the declared channels and bytes, */
    uint8_t        irq_hdma_declared[2], irq_hdma_actual[2];   /* and those that ran */
    uint8_t        undrawn_reg, undrawn_value;   /* the first of them */
    sdevkit__frame_stats stats;
    uint32_t       tick_hash;              /* sdevkit_dbg_hash: FNV-1a of the bytes named this tick */
} sdevkit__rachael_state;

extern sdevkit__rachael_state sdevkit__rachael;

/* The game's IRQ handler (sdevkit/irq.h), or NULL: the frontend sets it from sdevkit__game_irq,
 * which superdevkit build generates next to the program (game_interrupts.c: game_irq, or none if
 * the game has no game_irq). sdevkit__render calls it before the row sdevkit_irq_line set, after that row's HDMA. */
extern void (*sdevkit__irq_handler)(void);

/* A register write as the hardware takes it, without the check of when (the kit's own writes). */
void sdevkit__write_reg(uint8_t reg, uint8_t value);

/* The optional layers (layers.c): back to their state at power on; copies the queue refused. */
void    sdevkit__layers_reset(void);
uint8_t sdevkit__queue_refused(void);

/* --- Sound (dsp.c, sfx.c; docs/sound.md) ---------------------------------------------------- */
#define SDEVKIT__DSP_RATE 32000   /* the S-DSP's samples a second */

typedef struct {
    uint8_t  aram[65536];          /* the audio RAM: driver, sample directory, samples (sfx.c) */
    uint8_t  regs[128];            /* the DSP's registers, as last written */
    uint32_t upload_hash;          /* FNV-1a of the bytes uploaded, each with its address (sound.txt's "aram") */
    uint16_t unheard;              /* writes that switch on what Rachael does not play: none since her DSP is complete */
    uint8_t  unheard_reg, unheard_value;   /* the first of them */
    void   (*log)(const char *sent);   /* the frontend's check: what the CPU sends, as a line of sound.txt
                                          without its tick: "RR VV", "play", "stop", "load AAAA NNNN H" (ADR-6G3E49C5) */
} sdevkit__sound_state;

extern sdevkit__sound_state sdevkit__sound;

void sdevkit__sound_reset(void);                       /* power on: silent, the registers as after reset */
void sdevkit__dsp_write(uint8_t reg, uint8_t value);   /* what the SPC700's driver does on the SNES */
/* One of the DSP's 32 steps of a sample: the APU runs one after every SPC700 cycle. */
void sdevkit__dsp_step(void);
/* The last sample the DSP made, left and right. */
void sdevkit__dsp_sample(int16_t *stereo);
/* The DSP's next samples at 32 kHz without the SPC700 (32 steps each), left and right after each
 * other: frames * 2 values. */
void sdevkit__dsp_render(int16_t *stereo, unsigned frames);
/* After each game_vblank (the frontend, as lib/snes/main.c): the effects the tick asked for start. */
void sdevkit__sfx_frame(void);

/* A register write whose effect Rachael does not draw, so the SNES would show something else:
 * modes 5 and 6, SETINI's interlace, high resolution and overscan (each would change the
 * picture's size), and HDMA with indirect tables (sdevkit_hdma_set).
 * Counted in sdevkit__rachael.undrawn; the frontends report it as they report lost bytes. */
uint8_t sdevkit__undrawn(uint8_t reg, uint8_t value);

/* --- The SPC700 and its APU (spc700.c, apu.c; ADR-6G3QXFJ0) -------------------------------- */
/* What the SPC700 is connected to: 16-bit addresses, one cycle per call. */
typedef struct {
    uint8_t (*read)(void *ctx, uint16_t address);
    void    (*write)(void *ctx, uint16_t address, uint8_t value);
    void    (*idle)(void *ctx);             /* a cycle without a memory access */
    void    *ctx;
} sdevkit__spc_bus;

/* The SNES's sound CPU, a port of dampf's (dampf.emu.Spc700): its registers, PSW's flags one a
 * byte (0 or 1), whether SLEEP or STOP stopped it, and the cycles it has run. */
typedef struct {
    uint8_t  a, x, y, sp;
    uint16_t pc;
    uint8_t  c, z, i, h, b, p, v, n;
    uint8_t  stopped;
    uint64_t cycles;
    sdevkit__spc_bus bus;
} sdevkit__spc700;

uint8_t sdevkit__spc700_psw(const sdevkit__spc700 *s);
void    sdevkit__spc700_set_psw(sdevkit__spc700 *s, uint8_t psw);
void    sdevkit__spc700_step(sdevkit__spc700 *s);   /* one instruction, every cycle on the bus */

/* The APU around it (apu.c, as dampf.emu.Apu): the SPC700 on the audio RAM (sdevkit__sound.aram),
 * the I/O registers at $F0-$FF (CONTROL, the DSP's address and data, the ports, the timers' targets
 * and counters), the three timers (0 and 1 at 8 kHz, 2 at 64 kHz) and the four ports. A write to
 * $F3 goes to Rachael's DSP (sdevkit__dsp_write), a read of $F3 gives its register as last
 * written. The boot ROM is not here: the kit loads the audio RAM itself and jumps
 * (sdevkit__apu_jump); a read at $FFC0 and up while CONTROL maps the boot ROM is counted in
 * boot_rom_reads, and reads 0. */
typedef struct {
    sdevkit__spc700 spc;
    uint8_t  from_cpu[4];           /* what the CPU wrote, the SPC700 reads at $F4-$F7 */
    uint8_t  to_cpu[4];             /* what the SPC700 wrote, the CPU reads */
    uint8_t  control;               /* $F1; $B0 after reset: the boot ROM mapped, the timers off */
    uint8_t  dsp_addr;              /* $F2 */
    uint8_t  prescale;              /* SPC700 cycles, modulo 128 */
    uint8_t  timer_target[3];       /* $FA-$FC */
    uint16_t timer_stage[3];
    uint8_t  timer_out[3];          /* $FD-$FF, cleared by a read */
    uint32_t boot_rom_reads;
    uint32_t skipped;               /* samples made while the library waited, beyond what is kept */
    uint32_t hangs;                 /* waits for the driver that gave up after ten seconds */
    void   (*dsp_written)(uint8_t reg, uint8_t value);   /* each DSP write of the SPC700, for a test; null */
} sdevkit__apu_state;

extern sdevkit__apu_state sdevkit__apu;

void    sdevkit__apu_reset(void);                         /* power on: the ports $AA $BB, CONTROL $B0 */
void    sdevkit__apu_jump(uint16_t pc);                   /* as the boot ROM jumps: SP $EF, A X Y 0, PSW Z, $00-$01 the address */
void    sdevkit__apu_run(uint64_t cycles);                /* runs the SPC700 until it has run this many cycles in all */
void    sdevkit__apu_port_write(uint8_t port, uint8_t value);   /* the CPU writes $2140 + port */
uint8_t sdevkit__apu_port_read(uint8_t port);             /* the CPU reads $2140 + port */
/* Runs the SPC700 and the DSP until the port says the value (the driver's answer), keeping the
 * samples they make for the next sdevkit__sound_render; 0 if it gave up (hangs). */
int     sdevkit__apu_wait(uint8_t port, uint8_t value);
/* The sound's next samples at 32 kHz, left and right after each other: frames * 2 values. The
 * SPC700 runs 32 cycles a sample, the DSP makes it; the frontends take a tick's samples here. */
void    sdevkit__sound_render(int16_t *stereo, unsigned frames);

/* --- Music (music.c, sfx.c; ADR-6F3CK03Z, ADR-6G3HKN6P) ----------------------------------- */
/* The track the game asked for (-1: none), and whether it changed since the frontend looked. The
 * frontend plays it from sdevkit__music_files, which the build writes (music_files.c next to the
 * program): the files of superdevkit.toml's [sound] music, in their order, null for a song of
 * Krautrecker's, which her SPC700 plays (sfx.c). */
typedef struct {
    int16_t track;
    uint8_t changed;
} sdevkit__music_state;

extern sdevkit__music_state sdevkit__music;
extern const char *const sdevkit__music_files[];
extern const int sdevkit__music_count;

void sdevkit__music_reset(void);   /* power on: no music */

/* --- The debug registrations (debug.c; ADR-6F3CK03Z) --------------------------------------- */
/* What the game registered with sdevkit_dbg_toggle, _range, _color, _action, _text and _value, for the desktop's
 * debug view, and the boxes sdevkit_dbg_box drew in the current tick. */
#define SDEVKIT__DBG_MAX   32
#define SDEVKIT__DBG_BOXES 256
enum { SDEVKIT__DBG_TOGGLE, SDEVKIT__DBG_RANGE, SDEVKIT__DBG_COLOR, SDEVKIT__DBG_ACTION, SDEVKIT__DBG_TEXT,
       SDEVKIT__DBG_VALUE };

typedef struct {
    uint8_t     kind;              /* SDEVKIT__DBG_* */
    const char *name;
    void       *p;                 /* uint8_t * (toggle, action), int16_t * (range), uint16_t * (colour,
                                      value), char * (text) */
    int16_t     lo, hi;            /* a range's bounds */
} sdevkit__dbg_entry;

enum { SDEVKIT__DBG_OUTLINE, SDEVKIT__DBG_FILLED, SDEVKIT__DBG_ARROW };

typedef struct {
    int16_t x, y;
    uint8_t w, h, kind;
    uint8_t style;                 /* SDEVKIT__DBG_OUTLINE, _FILLED or _ARROW */
    int8_t  dx, dy;                /* an arrow's way from (x, y) */
} sdevkit__dbg_rect;

extern sdevkit__dbg_entry sdevkit__dbg_entries[SDEVKIT__DBG_MAX];
extern int sdevkit__dbg_count;
extern sdevkit__dbg_rect sdevkit__dbg_boxes[SDEVKIT__DBG_BOXES];
extern int sdevkit__dbg_nboxes;

void sdevkit__dbg_reset(void);     /* power on: no registrations, no boxes */

#endif /* SDEVKIT__RACHAEL_H */
