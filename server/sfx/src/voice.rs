//! One voice of the S-DSP at 32 kHz, as the BRR Lab plays a sample "as the SNES plays it": the lab's
//! `voicePlay` (tools/brr_lab.html), which RachaelSoundTest holds to Rachael's DSP (lib/rachael/dsp.c),
//! step for step. Voice 0 keyed on at power on, its BRR at $0400 through the directory at $0300, the fixed
//! envelope (GAIN $7F), the voice's volume; the result before the main volume. Only voice 0 and the steps
//! shared by all voices run, in the order of the 32 steps of a sample, which is what the chip does for a
//! voice that plays alone: the five samples of the key-on delay, the BRR decoded four samples ahead, the
//! Gaussian interpolation, the end flag's silence. tests/voice.rs compares it with the lab's under Node.

/// The S-DSP's interpolation table, read from the chip.
const GAUSS: [i32; 512] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2,
    2, 2, 3, 3, 3, 3, 3, 4, 4, 4, 4, 4, 5, 5, 5, 5,
    6, 6, 6, 6, 7, 7, 7, 8, 8, 8, 9, 9, 9, 10, 10, 10,
    11, 11, 11, 12, 12, 13, 13, 14, 14, 15, 15, 15, 16, 16, 17, 17,
    18, 19, 19, 20, 20, 21, 21, 22, 23, 23, 24, 24, 25, 26, 27, 27,
    28, 29, 29, 30, 31, 32, 32, 33, 34, 35, 36, 36, 37, 38, 39, 40,
    41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56,
    58, 59, 60, 61, 62, 64, 65, 66, 67, 69, 70, 71, 73, 74, 76, 77,
    78, 80, 81, 83, 84, 86, 87, 89, 90, 92, 94, 95, 97, 99, 100, 102,
    104, 106, 107, 109, 111, 113, 115, 117, 118, 120, 122, 124, 126, 128, 130, 132,
    134, 137, 139, 141, 143, 145, 147, 150, 152, 154, 156, 159, 161, 163, 166, 168,
    171, 173, 175, 178, 180, 183, 186, 188, 191, 193, 196, 199, 201, 204, 207, 210,
    212, 215, 218, 221, 224, 227, 230, 233, 236, 239, 242, 245, 248, 251, 254, 257,
    260, 263, 267, 270, 273, 276, 280, 283, 286, 290, 293, 297, 300, 304, 307, 311,
    314, 318, 321, 325, 328, 332, 336, 339, 343, 347, 351, 354, 358, 362, 366, 370,
    374, 378, 381, 385, 389, 393, 397, 401, 405, 410, 414, 418, 422, 426, 430, 434,
    439, 443, 447, 451, 456, 460, 464, 469, 473, 477, 482, 486, 491, 495, 499, 504,
    508, 513, 517, 522, 527, 531, 536, 540, 545, 550, 554, 559, 563, 568, 573, 577,
    582, 587, 592, 596, 601, 606, 611, 615, 620, 625, 630, 635, 640, 644, 649, 654,
    659, 664, 669, 674, 678, 683, 688, 693, 698, 703, 708, 713, 718, 723, 728, 732,
    737, 742, 747, 752, 757, 762, 767, 772, 777, 782, 787, 792, 797, 802, 806, 811,
    816, 821, 826, 831, 836, 841, 846, 851, 855, 860, 865, 870, 875, 880, 884, 889,
    894, 899, 904, 908, 913, 918, 923, 927, 932, 937, 941, 946, 951, 955, 960, 965,
    969, 974, 978, 983, 988, 992, 997, 1001, 1005, 1010, 1014, 1019, 1023, 1027, 1032, 1036,
    1040, 1045, 1049, 1053, 1057, 1061, 1066, 1070, 1074, 1078, 1082, 1086, 1090, 1094, 1098, 1102,
    1106, 1109, 1113, 1117, 1121, 1125, 1128, 1132, 1136, 1139, 1143, 1146, 1150, 1153, 1157, 1160,
    1164, 1167, 1170, 1174, 1177, 1180, 1183, 1186, 1190, 1193, 1196, 1199, 1202, 1205, 1207, 1210,
    1213, 1216, 1219, 1221, 1224, 1227, 1229, 1232, 1234, 1237, 1239, 1241, 1244, 1246, 1248, 1251,
    1253, 1255, 1257, 1259, 1261, 1263, 1265, 1267, 1269, 1270, 1272, 1274, 1275, 1277, 1279, 1280,
    1282, 1283, 1284, 1286, 1287, 1288, 1290, 1291, 1292, 1293, 1294, 1295, 1296, 1297, 1297, 1298,
    1299, 1300, 1300, 1301, 1302, 1302, 1303, 1303, 1303, 1304, 1304, 1304, 1304, 1304, 1305, 1305,
];

fn clamp(v: i32) -> i32 {
    v.clamp(-32768, 32767)
}

fn i16_of(v: i32) -> i32 {
    i32::from(v as i16)
}

/// The left channel of voice 0 playing `brr` at `pitch` (0..0x3FFF) and `volume` (0..127), until it ended.
pub fn play(brr: &[u8], pitch: i32, volume: i32) -> Vec<i16> {
    let mut ram = vec![0u8; 65536];
    let len = brr.len().min(65536 - 0x0400);
    ram[0x0400..0x0400 + len].copy_from_slice(&brr[..len]);
    ram[0x0300] = 0x00;
    ram[0x0301] = 0x04;
    let mut v = Voice { ram, buf: [0; 12], buf_off: 0, brr_addr: 0, brr_off: 1, brr_byte: 0, header: 0 };
    let (mut g_off, mut delay, mut release, mut env) = (0i32, 0i32, 1i32, 0i32);
    let (mut keylatch, mut keyon, mut sample) = (1i32, 0i32, 1i32);
    let (mut main_out, mut ended) = (0i32, false);
    let steps = (brr.len() / 9) as f64 * 16.0 * f64::from(0x4000) / f64::from(pitch.max(1)) + 64.0;
    let mut out: Vec<i16> = Vec::new();
    let mut s = 0.0;
    while s < steps && !(ended && delay == 0) {
        let next = usize::from(v.ram[0x0300]) | usize::from(v.ram[0x0301]) << 8; // step 21: the directory's start
        let mut latch_pitch = pitch & 0x3FFF; // steps 21, 22: the pitch
        v.brr_byte = v.ram[(v.brr_addr + v.brr_off) & 0xFFFF]; // step 25: the block's byte and header
        v.header = i32::from(v.ram[v.brr_addr & 0xFFFF]);
        out.push(main_out as i16); // step 27: the sample (the left side)
        main_out = 0;
        sample ^= 1; // step 29
        if sample != 0 {
            keylatch &= if keyon != 0 { 0 } else { 1 };
            keyon = keylatch; // step 30: KON (the counter, which a lone voice does not need), then the voice
        }
        if delay != 0 {
            if delay == 5 {
                v.brr_addr = next;
                v.brr_off = 1;
                v.buf_off = 0;
                v.header = 0;
            }
            env = 0;
            g_off = 0;
            delay -= 1;
            if delay & 3 != 0 {
                g_off = 0x4000;
            }
            latch_pitch = 0;
        }
        let output = i16_of(((v.gauss(g_off) * env) >> 11) & !1);
        if v.header & 3 == 1 {
            release = 1;
            env = 0;
            if delay == 0 {
                ended = true;
            }
        }
        if sample != 0 && keyon != 0 {
            delay = 5;
            release = 0;
        }
        if delay == 0 {
            env = if release != 0 { (env - 8).max(0) } else { 0x7F0 }; // GAIN $7F, rate 31: every sample
        }
        if g_off >= 0x4000 {
            // step 31: decode, step, the left side
            v.decode();
            v.brr_off += 2;
            if v.brr_off >= 9 {
                v.brr_addr = (v.brr_addr + 9) & 0xFFFF;
                if v.header & 1 != 0 {
                    v.brr_addr = next;
                }
                v.brr_off = 1;
            }
        }
        g_off = ((g_off & 0x3FFF) + latch_pitch).min(0x7FFF);
        main_out = clamp(main_out + ((output * volume) >> 7));
        s += 1.0;
    }
    out.push(main_out as i16); // the last step 31's, played next
    out
}

struct Voice {
    ram: Vec<u8>,
    buf: [i32; 12],
    buf_off: usize,
    brr_addr: usize,
    brr_off: usize,
    brr_byte: u8,
    header: i32,
}

impl Voice {
    fn decode(&mut self) {
        let mut nyb = i32::from(self.brr_byte) << 8 | i32::from(self.ram[(self.brr_addr + self.brr_off + 1) & 0xFFFF]);
        let filter = (self.header >> 2) & 3;
        let scale = self.header >> 4;
        for _ in 0..4 {
            let mut x = i16_of(nyb) >> 12;
            nyb <<= 4;
            if scale <= 12 {
                x <<= scale;
                x >>= 1;
            } else {
                x &= !0x7FF;
            }
            let mut o = self.buf_off;
            o = if o == 0 { 11 } else { o - 1 };
            let p1 = self.buf[o];
            o = if o == 0 { 11 } else { o - 1 };
            let p2 = self.buf[o] >> 1;
            match filter {
                1 => {
                    x += p1 >> 1;
                    x += (-p1) >> 5;
                }
                2 => {
                    x += p1;
                    x -= p2;
                    x += p2 >> 4;
                    x += (p1 * -3) >> 6;
                }
                3 => {
                    x += p1;
                    x -= p2;
                    x += (p1 * -13) >> 7;
                    x += (p2 * 3) >> 4;
                }
                _ => {}
            }
            self.buf[self.buf_off] = i16_of(clamp(x) << 1);
            self.buf_off = (self.buf_off + 1) % 12;
        }
    }

    fn gauss(&self, g_off: i32) -> i32 {
        let o = ((g_off >> 4) & 0xFF) as usize;
        let (fwd, rev) = (255 - o, o);
        let mut o = (self.buf_off + (g_off >> 12) as usize) % 12;
        let mut x = (GAUSS[fwd] * self.buf[o]) >> 11;
        o = (o + 1) % 12;
        x += (GAUSS[fwd + 256] * self.buf[o]) >> 11;
        o = (o + 1) % 12;
        x += (GAUSS[rev + 256] * self.buf[o]) >> 11;
        o = (o + 1) % 12;
        x = i16_of(x);
        x += (GAUSS[rev] * self.buf[o]) >> 11;
        clamp(x) & !1
    }
}
