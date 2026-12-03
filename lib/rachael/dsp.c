/*
 * Rachael's S-DSP (docs/sound.md, ADR-6G3QXFJ0): the whole sound chip, step by step as the chip
 * works, a port of ares's (ares/sfc/dsp, ISC licence, which follows blargg's snes_spc): 32 steps a
 * sample, one per SPC700 cycle, each reading and writing what the chip does at that point of the
 * sample. Per voice: BRR decoded from the audio RAM through the sample directory, with its loops;
 * the 14-bit pitch and pitch modulation by the voice before; the Gaussian interpolation with the
 * chip's table; noise; the ADSR and GAIN envelopes on the shared rate counter; the key-on delay of
 * five samples; the volumes. Then the main volume, the echo (its buffer in the audio RAM, the FIR
 * filter's eight taps, the feedback, the write enable) and FLG's mute and soft reset. ENDX, ENVX
 * and OUTX are written back into the registers as the chip writes them. Integers only.
 *
 * sdevkit__dsp_step is one step: the APU (apu.c) runs one after every SPC700 cycle. A test without
 * the SPC700 takes whole samples with sdevkit__dsp_render.
 */
#include "rachael.h"

#include <string.h>

static const int16_t GAUSS[512] = {
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2,
    2, 2, 3, 3, 3, 3, 3, 4, 4, 4, 4, 4, 5, 5, 5, 5, 6, 6, 6, 6, 7, 7, 7, 8, 8, 8, 9, 9, 9, 10, 10, 10,
    11, 11, 11, 12, 12, 13, 13, 14, 14, 15, 15, 15, 16, 16, 17, 17, 18, 19, 19, 20, 20, 21, 21, 22, 23, 23, 24, 24, 25, 26, 27, 27,
    28, 29, 29, 30, 31, 32, 32, 33, 34, 35, 36, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56,
    58, 59, 60, 61, 62, 64, 65, 66, 67, 69, 70, 71, 73, 74, 76, 77, 78, 80, 81, 83, 84, 86, 87, 89, 90, 92, 94, 95, 97, 99, 100, 102,
    104, 106, 107, 109, 111, 113, 115, 117, 118, 120, 122, 124, 126, 128, 130, 132, 134, 137, 139, 141, 143, 145, 147, 150, 152, 154, 156, 159, 161, 163, 166, 168,
    171, 173, 175, 178, 180, 183, 186, 188, 191, 193, 196, 199, 201, 204, 207, 210, 212, 215, 218, 221, 224, 227, 230, 233, 236, 239, 242, 245, 248, 251, 254, 257,
    260, 263, 267, 270, 273, 276, 280, 283, 286, 290, 293, 297, 300, 304, 307, 311, 314, 318, 321, 325, 328, 332, 336, 339, 343, 347, 351, 354, 358, 362, 366, 370,
    374, 378, 381, 385, 389, 393, 397, 401, 405, 410, 414, 418, 422, 426, 430, 434, 439, 443, 447, 451, 456, 460, 464, 469, 473, 477, 482, 486, 491, 495, 499, 504,
    508, 513, 517, 522, 527, 531, 536, 540, 545, 550, 554, 559, 563, 568, 573, 577, 582, 587, 592, 596, 601, 606, 611, 615, 620, 625, 630, 635, 640, 644, 649, 654,
    659, 664, 669, 674, 678, 683, 688, 693, 698, 703, 708, 713, 718, 723, 728, 732, 737, 742, 747, 752, 757, 762, 767, 772, 777, 782, 787, 792, 797, 802, 806, 811,
    816, 821, 826, 831, 836, 841, 846, 851, 855, 860, 865, 870, 875, 880, 884, 889, 894, 899, 904, 908, 913, 918, 923, 927, 932, 937, 941, 946, 951, 955, 960, 965,
    969, 974, 978, 983, 988, 992, 997, 1001, 1005, 1010, 1014, 1019, 1023, 1027, 1032, 1036, 1040, 1045, 1049, 1053, 1057, 1061, 1066, 1070, 1074, 1078, 1082, 1086, 1090, 1094, 1098, 1102,
    1106, 1109, 1113, 1117, 1121, 1125, 1128, 1132, 1136, 1139, 1143, 1146, 1150, 1153, 1157, 1160, 1164, 1167, 1170, 1174, 1177, 1180, 1183, 1186, 1190, 1193, 1196, 1199, 1202, 1205, 1207, 1210,
    1213, 1216, 1219, 1221, 1224, 1227, 1229, 1232, 1234, 1237, 1239, 1241, 1244, 1246, 1248, 1251, 1253, 1255, 1257, 1259, 1261, 1263, 1265, 1267, 1269, 1270, 1272, 1274, 1275, 1277, 1279, 1280,
    1282, 1283, 1284, 1286, 1287, 1288, 1290, 1291, 1292, 1293, 1294, 1295, 1296, 1297, 1297, 1298, 1299, 1300, 1300, 1301, 1302, 1302, 1303, 1303, 1303, 1304, 1304, 1304, 1304, 1304, 1305, 1305
};

sdevkit__sound_state sdevkit__sound;

enum { RELEASE, ATTACK, DECAY, SUSTAIN };

typedef struct {
    uint8_t  index;           /* the voice's registers: $00, $10, ... */
    int8_t   volume[2];
    uint16_t pitch;           /* 14 bits */
    uint8_t  source, adsr0, adsr1, gain, envx;
    uint8_t  keyon, keyoff, modulate, noise, echo, end;
    int16_t  buffer[12];      /* decoded samples, a ring */
    uint8_t  buffer_offset;   /* where the next ones are decoded */
    uint16_t gaussian_offset; /* the place between samples, 0x1000 = one sample */
    uint16_t brr_address;     /* the BRR block */
    uint8_t  brr_offset;      /* the byte in it, 1 to 8 */
    uint8_t  keyon_delay;     /* the key-on's samples still to go, 5 to 0 */
    uint8_t  envelope_mode;
    uint16_t envelope;        /* 0 to 0x7FF */
    int32_t  envelope_raw;    /* before the clamp: GAIN mode 7's quirk */
    uint8_t  keylatch, keyon_, keyoff_, modulate_, noise_, echo_, end_, looped_;
} voice;

static struct {
    uint16_t counter;         /* the rate counter, 15 bits */
    uint8_t  sample;          /* every other sample */
    uint8_t  reset, mute;
    int8_t   main_volume[2];
    int32_t  main_output[2];
    int8_t   echo_feedback, echo_volume[2], fir[8];
    int16_t  history[2][8];
    uint8_t  echo_page, echo_delay, echo_readonly;
    int32_t  echo_input[2], echo_output[2];
    uint8_t  echo_page_, echo_readonly_;
    uint16_t echo_address, echo_offset, echo_length;
    uint8_t  history_offset;  /* 3 bits */
    uint8_t  noise_frequency;
    uint16_t lfsr;            /* 15 bits */
    uint8_t  bank, bank_, source_;
    uint16_t brr_address_, brr_next_address;
    uint8_t  brr_header, brr_byte;
    uint8_t  adsr0, envx, outx;
    uint16_t pitch;           /* 15 bits */
    int16_t  output;
    voice    v[8];
    uint8_t  step;            /* 0 to 31 */
    int16_t  out[2];          /* the last sample */
} d;

static int32_t clamp16(int32_t v)
{
    return v < -32768 ? -32768 : v > 32767 ? 32767 : v;
}

#define A(address) sdevkit__sound.aram[(uint16_t)(address)]

/* --- the rate counter ------------------------------------------------------------------------ */

/* Samples per event of each rate; rate 0 never. All divide 30720. */
static const uint16_t RATE[32] = {
    0, 2048, 1536, 1280, 1024, 768, 640, 512, 384, 320, 256, 192, 160, 128, 96, 80,
    64, 48, 40, 32, 24, 20, 16, 12, 10, 8, 6, 5, 4, 3, 2, 1
};
static const uint16_t OFFSET[32] = {
    0, 0, 1040, 536, 0, 1040, 536, 0, 1040, 536, 0, 1040, 536, 0, 1040, 536,
    0, 1040, 536, 0, 1040, 536, 0, 1040, 536, 0, 1040, 536, 0, 1040, 0, 0
};

static void counter_tick(void)
{
    if (d.counter == 0) {
        d.counter = 2048 * 5 * 3;
    }
    d.counter--;
}

static int counter_poll(unsigned rate)
{
    return rate != 0 && (d.counter + OFFSET[rate]) % RATE[rate] == 0;
}

/* --- the voice's parts ------------------------------------------------------------------------ */

static int32_t gaussian(const voice *v)
{
    unsigned offset = (v->gaussian_offset >> 4) & 0xFF;
    const int16_t *forward = GAUSS + 255 - offset;
    const int16_t *reverse = GAUSS + offset;
    int32_t out;

    offset = (v->buffer_offset + (v->gaussian_offset >> 12)) % 12;
    out = (forward[0] * v->buffer[offset]) >> 11;
    if (++offset >= 12) offset = 0;
    out += (forward[256] * v->buffer[offset]) >> 11;
    if (++offset >= 12) offset = 0;
    out += (reverse[256] * v->buffer[offset]) >> 11;
    if (++offset >= 12) offset = 0;
    out = (int16_t)out;
    out += (reverse[0] * v->buffer[offset]) >> 11;
    return clamp16(out) & ~1;
}

static void envelope_run(voice *v)
{
    int32_t env = v->envelope, rate, data = v->adsr1;

    if (v->envelope_mode == RELEASE) {
        env -= 8;
        v->envelope = (uint16_t)(env < 0 ? 0 : env);
        return;
    }
    if (d.adsr0 & 0x80) {                         /* ADSR */
        if (v->envelope_mode >= DECAY) {
            env--;
            env -= env >> 8;
            rate = data & 0x1F;
            if (v->envelope_mode == DECAY) {
                rate = ((d.adsr0 >> 4) & 7) * 2 + 16;
            }
        } else {                                  /* attack */
            rate = (d.adsr0 & 15) * 2 + 1;
            env += rate < 31 ? 0x20 : 0x400;
        }
    } else {                                      /* GAIN */
        int32_t mode;
        data = v->gain;
        mode = data >> 5;
        if (mode < 4) {                           /* direct */
            env = data << 4;
            rate = 31;
        } else {
            rate = data & 0x1F;
            if (mode == 4) {                      /* linear decrease */
                env -= 0x20;
            } else if (mode < 6) {                /* exponential decrease */
                env--;
                env -= env >> 8;
            } else {                              /* linear increase, 7: bent */
                env += 0x20;
                if (mode > 6 && (uint32_t)v->envelope_raw >= 0x600) {
                    env += 0x8 - 0x20;
                }
            }
        }
    }
    if ((env >> 8) == (data >> 5) && v->envelope_mode == DECAY) {    /* the sustain level */
        v->envelope_mode = SUSTAIN;
    }
    v->envelope_raw = env;
    if ((uint32_t)env > 0x7FF) {                  /* a linear decrease below 0 too */
        env = env < 0 ? 0 : 0x7FF;
        if (v->envelope_mode == ATTACK) {
            v->envelope_mode = DECAY;
        }
    }
    if (counter_poll((unsigned)rate)) {
        v->envelope = (uint16_t)env;
    }
}

static void brr_decode(voice *v)
{
    int32_t nybbles = d.brr_byte << 8 | A(v->brr_address + v->brr_offset + 1);
    int32_t filter = (d.brr_header >> 2) & 3, scale = d.brr_header >> 4;
    int n;

    for (n = 0; n < 4; n++) {
        int32_t s = (int16_t)nybbles >> 12, p1, p2;
        int offset = v->buffer_offset;
        nybbles <<= 4;
        if (scale <= 12) {
            s <<= scale;
            s >>= 1;
        } else {
            s &= ~0x7FF;
        }
        if (--offset < 0) offset = 11;
        p1 = v->buffer[offset];
        if (--offset < 0) offset = 11;
        p2 = v->buffer[offset] >> 1;
        switch (filter) {
        case 1:
            s += p1 >> 1;
            s += (-p1) >> 5;
            break;
        case 2:
            s += p1;
            s -= p2;
            s += p2 >> 4;
            s += (p1 * -3) >> 6;
            break;
        case 3:
            s += p1;
            s -= p2;
            s += (p1 * -13) >> 7;
            s += (p2 * 3) >> 4;
            break;
        default:
            break;
        }
        s = clamp16(s);
        v->buffer[v->buffer_offset] = (int16_t)(s << 1);
        if (++v->buffer_offset >= 12) v->buffer_offset = 0;
    }
}

static void voice_output(voice *v, int channel)
{
    int32_t amp = (d.output * v->volume[channel]) >> 7;
    d.main_output[channel] = clamp16(d.main_output[channel] + amp);
    if (v->echo_) {
        d.echo_output[channel] = clamp16(d.echo_output[channel] + amp);
    }
}

static void voice1(voice *v)
{
    d.brr_address_ = (uint16_t)((d.bank_ << 8) + (d.source_ << 2));
    d.source_ = v->source;
}

static void voice2(voice *v)
{
    uint16_t address = d.brr_address_;
    if (v->keyon_delay == 0) {
        address = (uint16_t)(address + 2);
    }
    d.brr_next_address = (uint16_t)(A(address) | A(address + 1) << 8);
    d.adsr0 = v->adsr0;
    d.pitch = v->pitch & 0xFF;
}

static void voice3a(voice *v)
{
    d.pitch |= v->pitch & ~0xFF;
}

static void voice3b(voice *v)
{
    d.brr_byte = A(v->brr_address + v->brr_offset);
    d.brr_header = A(v->brr_address);
}

static void voice3c(voice *v)
{
    int32_t out;

    if (v->modulate_) {                           /* pitch modulation by the voice before */
        d.pitch = (uint16_t)((d.pitch + ((((int32_t)d.output >> 5) * d.pitch) >> 10)) & 0x7FFF);
    }
    if (v->keyon_delay) {
        if (v->keyon_delay == 5) {                /* the next sample starts the decoding */
            v->brr_address = d.brr_next_address;
            v->brr_offset = 1;
            v->buffer_offset = 0;
            d.brr_header = 0;
        }
        v->envelope = 0;
        v->envelope_raw = 0;
        v->gaussian_offset = 0;
        v->keyon_delay--;
        if (v->keyon_delay & 3) {
            v->gaussian_offset = 0x4000;
        }
        d.pitch = 0;
    }
    out = gaussian(v);
    if (v->noise_) {
        out = (int16_t)(d.lfsr << 1);
    }
    d.output = (int16_t)(((out * v->envelope) >> 11) & ~1);
    v->envx = (uint8_t)(v->envelope >> 4);
    if (d.reset || (d.brr_header & 3) == 1) {     /* an end without a loop, or FLG's soft reset */
        v->envelope_mode = RELEASE;
        v->envelope = 0;
    }
    if (d.sample) {
        if (v->keyoff_) {
            v->envelope_mode = RELEASE;
        }
        if (v->keyon_) {
            v->keyon_delay = 5;
            v->envelope_mode = ATTACK;
        }
    }
    if (v->keyon_delay == 0) {
        envelope_run(v);
    }
}

static void voice3(voice *v)
{
    voice3a(v);
    voice3b(v);
    voice3c(v);
}

static void voice4(voice *v)
{
    uint32_t g;

    v->looped_ = 0;
    if (v->gaussian_offset >= 0x4000) {
        brr_decode(v);
        v->brr_offset += 2;
        if (v->brr_offset >= 9) {
            v->brr_address = (uint16_t)(v->brr_address + 9);
            if (d.brr_header & 1) {
                v->brr_address = d.brr_next_address;
                v->looped_ = 1;
            }
            v->brr_offset = 1;
        }
    }
    g = (uint32_t)(v->gaussian_offset & 0x3FFF) + d.pitch;
    v->gaussian_offset = (uint16_t)(g > 0x7FFF ? 0x7FFF : g);
    voice_output(v, 0);
}

static void voice5(voice *v)
{
    voice_output(v, 1);
    v->end_ |= v->looped_;
    if (v->keyon_delay == 5) {
        v->end_ = 0;
    }
}

static void voice6(voice *v)
{
    (void)v;
    d.outx = (uint8_t)(d.output >> 8);
}

static void voice7(voice *v)
{
    int n;
    uint8_t endx = 0;
    for (n = 0; n < 8; n++) {
        endx |= (uint8_t)(d.v[n].end_ << n);
    }
    sdevkit__sound.regs[0x7C] = endx;
    d.envx = v->envx;
}

static void voice8(voice *v)
{
    sdevkit__sound.regs[v->index | 0x09] = d.outx;
}

static void voice9(voice *v)
{
    sdevkit__sound.regs[v->index | 0x08] = d.envx;
}

/* --- the echo --------------------------------------------------------------------------------- */

static int32_t fir(int channel, int index)
{
    int32_t s = d.history[channel][(d.history_offset + index + 1) & 7];
    return (s * d.fir[index]) >> 6;
}

static int16_t echo_mix(int channel)
{
    int16_t main_out = (int16_t)((d.main_output[channel] * d.main_volume[channel]) >> 7);
    int16_t echo_out = (int16_t)((d.echo_input[channel] * d.echo_volume[channel]) >> 7);
    return (int16_t)clamp16(main_out + echo_out);
}

static void echo_read(int channel)
{
    uint16_t address = (uint16_t)(d.echo_address + channel * 2);
    int32_t s = (int16_t)(A(address + 1) << 8 | A(address));
    d.history[channel][d.history_offset] = (int16_t)(s >> 1);
}

static void echo_write(int channel)
{
    if (!d.echo_readonly_) {
        uint16_t address = (uint16_t)(d.echo_address + channel * 2);
        A(address) = (uint8_t)d.echo_output[channel];
        A(address + 1) = (uint8_t)(d.echo_output[channel] >> 8);
    }
    d.echo_output[channel] = 0;
}

static void echo22(void)
{
    d.history_offset = (uint8_t)((d.history_offset + 1) & 7);
    d.echo_address = (uint16_t)((d.echo_page_ << 8) + d.echo_offset);
    echo_read(0);
    d.echo_input[0] = fir(0, 0);
    d.echo_input[1] = fir(1, 0);
}

static void echo23(void)
{
    d.echo_input[0] += fir(0, 1) + fir(0, 2);
    d.echo_input[1] += fir(1, 1) + fir(1, 2);
    echo_read(1);
}

static void echo24(void)
{
    d.echo_input[0] += fir(0, 3) + fir(0, 4) + fir(0, 5);
    d.echo_input[1] += fir(1, 3) + fir(1, 4) + fir(1, 5);
}

static void echo25(void)
{
    int32_t l = (int16_t)(d.echo_input[0] + fir(0, 6));
    int32_t r = (int16_t)(d.echo_input[1] + fir(1, 6));
    l += (int16_t)fir(0, 7);
    r += (int16_t)fir(1, 7);
    d.echo_input[0] = clamp16(l) & ~1;
    d.echo_input[1] = clamp16(r) & ~1;
}

static void echo26(void)
{
    int32_t l, r;
    d.main_output[0] = echo_mix(0);               /* kept for the next step, which outputs both */
    l = d.echo_output[0] + (int16_t)((d.echo_input[0] * d.echo_feedback) >> 7);
    r = d.echo_output[1] + (int16_t)((d.echo_input[1] * d.echo_feedback) >> 7);
    d.echo_output[0] = clamp16(l) & ~1;
    d.echo_output[1] = clamp16(r) & ~1;
}

static void echo27(void)
{
    int32_t outl = d.main_output[0], outr = echo_mix(1);
    d.main_output[0] = 0;
    d.main_output[1] = 0;
    if (d.mute) {
        outl = 0;
        outr = 0;
    }
    d.out[0] = (int16_t)outl;
    d.out[1] = (int16_t)outr;
}

static void echo28(void)
{
    d.echo_readonly_ = d.echo_readonly;
}

static void echo29(void)
{
    d.echo_page_ = d.echo_page;
    if (d.echo_offset == 0) {
        d.echo_length = (uint16_t)(d.echo_delay << 11);
    }
    d.echo_offset = (uint16_t)(d.echo_offset + 4);
    if (d.echo_offset >= d.echo_length) {
        d.echo_offset = 0;
    }
    echo_write(0);
    d.echo_readonly_ = d.echo_readonly;
}

static void echo30(void)
{
    echo_write(1);
}

/* --- what is shared ---------------------------------------------------------------------------- */

static void misc27(void)
{
    int n;
    for (n = 0; n < 8; n++) d.v[n].modulate_ = d.v[n].modulate;
}

static void misc28(void)
{
    int n;
    for (n = 0; n < 8; n++) {
        d.v[n].noise_ = d.v[n].noise;
        d.v[n].echo_ = d.v[n].echo;
    }
    d.bank_ = d.bank;
}

static void misc29(void)
{
    int n;
    d.sample = !d.sample;
    if (d.sample) {                               /* KON is cleared 63 steps after it was read */
        for (n = 0; n < 8; n++) d.v[n].keylatch &= (uint8_t)!d.v[n].keyon_;
    }
}

static void misc30(void)
{
    int n;
    if (d.sample) {
        for (n = 0; n < 8; n++) {
            d.v[n].keyon_ = d.v[n].keylatch;
            d.v[n].keyoff_ = d.v[n].keyoff;
        }
    }
    counter_tick();
    if (counter_poll(d.noise_frequency)) {
        int32_t feedback = d.lfsr << 13 ^ d.lfsr << 14;
        d.lfsr = (uint16_t)((feedback & 0x4000) | d.lfsr >> 1);
    }
}

/* --- the steps of a sample --------------------------------------------------------------------- */

#define V(k, n) voice##k(&d.v[n])

void sdevkit__dsp_step(void)
{
    switch (d.step) {
    case 0:  V(5, 0); V(2, 1); break;
    case 1:  V(6, 0); V(3, 1); break;
    case 2:  V(7, 0); V(4, 1); V(1, 3); break;
    case 3:  V(8, 0); V(5, 1); V(2, 2); break;
    case 4:  V(9, 0); V(6, 1); V(3, 2); break;
    case 5:  V(7, 1); V(4, 2); V(1, 4); break;
    case 6:  V(8, 1); V(5, 2); V(2, 3); break;
    case 7:  V(9, 1); V(6, 2); V(3, 3); break;
    case 8:  V(7, 2); V(4, 3); V(1, 5); break;
    case 9:  V(8, 2); V(5, 3); V(2, 4); break;
    case 10: V(9, 2); V(6, 3); V(3, 4); break;
    case 11: V(7, 3); V(4, 4); V(1, 6); break;
    case 12: V(8, 3); V(5, 4); V(2, 5); break;
    case 13: V(9, 3); V(6, 4); V(3, 5); break;
    case 14: V(7, 4); V(4, 5); V(1, 7); break;
    case 15: V(8, 4); V(5, 5); V(2, 6); break;
    case 16: V(9, 4); V(6, 5); V(3, 6); break;
    case 17: V(1, 0); V(7, 5); V(4, 6); break;
    case 18: V(8, 5); V(5, 6); V(2, 7); break;
    case 19: V(9, 5); V(6, 6); V(3, 7); break;
    case 20: V(1, 1); V(7, 6); V(4, 7); break;
    case 21: V(8, 6); V(5, 7); V(2, 0); break;
    case 22: V(3a, 0); V(9, 6); V(6, 7); echo22(); break;
    case 23: V(7, 7); echo23(); break;
    case 24: V(8, 7); echo24(); break;
    case 25: V(3b, 0); V(9, 7); echo25(); break;
    case 26: echo26(); break;
    case 27: misc27(); echo27(); break;
    case 28: misc28(); echo28(); break;
    case 29: misc29(); echo29(); break;
    case 30: misc30(); V(3c, 0); echo30(); break;
    default: V(4, 0); V(1, 2); break;
    }
    d.step = (uint8_t)((d.step + 1) & 31);
}

void sdevkit__dsp_sample(int16_t *stereo)
{
    stereo[0] = d.out[0];
    stereo[1] = d.out[1];
}

void sdevkit__dsp_render(int16_t *stereo, unsigned frames)
{
    unsigned i;
    int k;

    for (i = 0; i < frames; i++) {
        for (k = 0; k < 32; k++) {
            sdevkit__dsp_step();
        }
        sdevkit__dsp_sample(stereo + 2 * i);
    }
}

/* --- the registers ---------------------------------------------------------------------------- */

void sdevkit__dsp_write(uint8_t reg, uint8_t value)
{
    int n;
    voice *v;

    reg &= 0x7F;
    sdevkit__sound.regs[reg] = value;
    switch (reg) {
    case 0x0C: d.main_volume[0] = (int8_t)value; break;
    case 0x1C: d.main_volume[1] = (int8_t)value; break;
    case 0x2C: d.echo_volume[0] = (int8_t)value; break;
    case 0x3C: d.echo_volume[1] = (int8_t)value; break;
    case 0x4C:                                    /* KON */
        for (n = 0; n < 8; n++) {
            d.v[n].keyon = value >> n & 1;
            d.v[n].keylatch = value >> n & 1;
        }
        break;
    case 0x5C:                                    /* KOF */
        for (n = 0; n < 8; n++) d.v[n].keyoff = value >> n & 1;
        break;
    case 0x6C:                                    /* FLG */
        d.noise_frequency = value & 0x1F;
        d.echo_readonly = value >> 5 & 1;
        d.mute = value >> 6 & 1;
        d.reset = value >> 7 & 1;
        break;
    case 0x7C:                                    /* ENDX: any write clears it */
        for (n = 0; n < 8; n++) d.v[n].end_ = 0;
        sdevkit__sound.regs[0x7C] = 0;
        break;
    case 0x0D: d.echo_feedback = (int8_t)value; break;
    case 0x2D:                                    /* PMON: voice 0 has none */
        for (n = 0; n < 8; n++) d.v[n].modulate = value >> n & 1;
        d.v[0].modulate = 0;
        break;
    case 0x3D:
        for (n = 0; n < 8; n++) d.v[n].noise = value >> n & 1;
        break;
    case 0x4D:
        for (n = 0; n < 8; n++) d.v[n].echo = value >> n & 1;
        break;
    case 0x5D: d.bank = value; break;
    case 0x6D: d.echo_page = value; break;
    case 0x7D: d.echo_delay = value & 15; break;
    default: break;
    }
    v = &d.v[reg >> 4 & 7];
    switch (reg & 15) {
    case 0x0: v->volume[0] = (int8_t)value; break;
    case 0x1: v->volume[1] = (int8_t)value; break;
    case 0x2: v->pitch = (uint16_t)((v->pitch & 0x3F00) | value); break;
    case 0x3: v->pitch = (uint16_t)((v->pitch & 0xFF) | (value & 0x3F) << 8); break;
    case 0x4: v->source = value; break;
    case 0x5: v->adsr0 = value; break;
    case 0x6: v->adsr1 = value; break;
    case 0x7: v->gain = value; break;
    case 0x8: d.envx = value; break;
    case 0x9: d.outx = value; break;
    case 0xF: d.fir[reg >> 4 & 7] = (int8_t)value; break;
    default: break;
    }
}

/* Power on: the audio RAM and the registers zero, FLG in reset, muted, the echo not written. */
void sdevkit__sound_reset(void)
{
    void (*log)(const char *) = sdevkit__sound.log;   /* the frontend's, kept */
    int n;

    memset(&sdevkit__sound, 0, sizeof sdevkit__sound);
    sdevkit__sound.log = log;
    sdevkit__sound.upload_hash = SDEVKIT__HASH_START;
    memset(&d, 0, sizeof d);
    d.reset = 1;
    d.mute = 1;
    d.echo_readonly = 1;
    d.lfsr = 0x4000;
    d.sample = 1;
    for (n = 0; n < 8; n++) {
        d.v[n].index = (uint8_t)(n << 4);
        d.v[n].brr_offset = 1;
    }
    sdevkit__sound.regs[0x6C] = 0xE0;
}
