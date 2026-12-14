/*
 * Rachael's SPC700, the SNES's sound CPU (ADR-6G3QXFJ0): all 256 opcodes, cycle by cycle, a port
 * of dampf's (compiler/dampf/src/main/java/dampf/emu/Spc700.java). Every bus call is one cycle: a read,
 * a write or an idle cycle, in the order the chip makes them, dummy reads included (a read of a
 * timer's counter clears it, so they matter). Checked against the SingleStepTests SPC700 suite and
 * against dampf's SPC700 on random states (RachaelSpc700Test).
 *
 * The cycle sequences follow those of ares (byuu's emulator, ISC licence), which the suite
 * confirms; the code here is written for the kit.
 */
#include "rachael.h"

typedef sdevkit__spc700 Spc;
typedef uint8_t (*Op2)(Spc *s, uint8_t x, uint8_t y);
typedef uint8_t (*Op1)(Spc *s, uint8_t x);

enum { RA, RX, RY };

/* --- bus cycles ---------------------------------------------------------------------------- */

static uint8_t rd(Spc *s, unsigned address)
{
    s->cycles++;
    return s->bus.read(s->bus.ctx, (uint16_t)address);
}

static void wr(Spc *s, unsigned address, unsigned value)
{
    s->cycles++;
    s->bus.write(s->bus.ctx, (uint16_t)address, (uint8_t)value);
}

static void idle(Spc *s)
{
    s->cycles++;
    s->bus.idle(s->bus.ctx);
}

static uint8_t fetch(Spc *s)
{
    uint8_t v = rd(s, s->pc);
    s->pc = (uint16_t)(s->pc + 1);
    return v;
}

/* A direct-page address: page 0, or page 1 with P set. */
static unsigned dp(Spc *s, unsigned address)
{
    return (s->p ? 0x100u : 0u) | (address & 0xFF);
}

static uint8_t load(Spc *s, unsigned address)
{
    return rd(s, dp(s, address));
}

static void store(Spc *s, unsigned address, unsigned value)
{
    wr(s, dp(s, address), value);
}

static uint8_t pull(Spc *s)
{
    s->sp = (uint8_t)(s->sp + 1);
    return rd(s, 0x100u | s->sp);
}

static void push(Spc *s, unsigned value)
{
    wr(s, 0x100u | s->sp, value);
    s->sp = (uint8_t)(s->sp - 1);
}

static unsigned absolute(Spc *s)
{
    unsigned lo = fetch(s);
    return lo | (unsigned)fetch(s) << 8;
}

/* --- the ALU ------------------------------------------------------------------------------- */

static uint8_t nz(Spc *s, unsigned v)
{
    v &= 0xFF;
    s->z = v == 0;
    s->n = (v & 0x80) != 0;
    return (uint8_t)v;
}

static uint8_t op_adc(Spc *s, uint8_t x, uint8_t y)
{
    unsigned z = (unsigned)x + y + s->c;
    s->c = z > 0xFF;
    s->h = ((x ^ y ^ z) & 0x10) != 0;
    s->v = (~(x ^ y) & (x ^ z) & 0x80) != 0;
    return nz(s, z);
}

static uint8_t op_sbc(Spc *s, uint8_t x, uint8_t y)
{
    return op_adc(s, x, (uint8_t)~y);
}

static uint8_t op_and(Spc *s, uint8_t x, uint8_t y)
{
    return nz(s, x & y);
}

static uint8_t op_or(Spc *s, uint8_t x, uint8_t y)
{
    return nz(s, x | y);
}

static uint8_t op_eor(Spc *s, uint8_t x, uint8_t y)
{
    return nz(s, x ^ y);
}

static uint8_t op_cmp(Spc *s, uint8_t x, uint8_t y)
{
    int z = (int)x - (int)y;
    s->c = z >= 0;
    nz(s, (unsigned)z);
    return x;
}

static uint8_t op_ld(Spc *s, uint8_t x, uint8_t y)
{
    (void)x;
    return nz(s, y);
}

static uint8_t op_asl(Spc *s, uint8_t x)
{
    s->c = (x & 0x80) != 0;
    return nz(s, (unsigned)x << 1);
}

static uint8_t op_lsr(Spc *s, uint8_t x)
{
    s->c = x & 1;
    return nz(s, x >> 1);
}

static uint8_t op_rol(Spc *s, uint8_t x)
{
    unsigned carry = s->c;
    s->c = (x & 0x80) != 0;
    return nz(s, (unsigned)x << 1 | carry);
}

static uint8_t op_ror(Spc *s, uint8_t x)
{
    unsigned carry = s->c ? 0x80u : 0u;
    s->c = x & 1;
    return nz(s, carry | x >> 1);
}

static uint8_t op_inc(Spc *s, uint8_t x)
{
    return nz(s, x + 1u);
}

static uint8_t op_dec(Spc *s, uint8_t x)
{
    return nz(s, x - 1u);
}

static unsigned ya(Spc *s)
{
    return (unsigned)s->y << 8 | s->a;
}

static void set_ya(Spc *s, unsigned v)
{
    s->a = (uint8_t)v;
    s->y = (uint8_t)(v >> 8);
}

static uint8_t reg(Spc *s, int r)
{
    return r == RA ? s->a : r == RX ? s->x : s->y;
}

static void set_reg(Spc *s, int r, uint8_t v)
{
    if (r == RA) {
        s->a = v;
    } else if (r == RX) {
        s->x = v;
    } else {
        s->y = v;
    }
}

/* --- addressing modes ---------------------------------------------------------------------- */

static void absolute_read(Spc *s, Op2 op, int r)
{
    unsigned address = absolute(s);
    uint8_t data = rd(s, address);
    set_reg(s, r, op(s, reg(s, r), data));
}

static void absolute_modify(Spc *s, Op1 op)
{
    unsigned address = absolute(s);
    uint8_t data = rd(s, address);
    wr(s, address, op(s, data));
}

static void absolute_write(Spc *s, uint8_t data)
{
    unsigned address = absolute(s);
    rd(s, address);
    wr(s, address, data);
}

static void absolute_indexed_read(Spc *s, Op2 op, uint8_t index)
{
    unsigned address = absolute(s);
    uint8_t data;
    idle(s);
    data = rd(s, address + index);
    s->a = op(s, s->a, data);
}

static void absolute_indexed_write(Spc *s, uint8_t index)
{
    unsigned address = absolute(s);
    idle(s);
    rd(s, address + index);
    wr(s, address + index, s->a);
}

static void direct_read(Spc *s, Op2 op, int r)
{
    unsigned address = fetch(s);
    uint8_t data = load(s, address);
    set_reg(s, r, op(s, reg(s, r), data));
}

static void direct_modify(Spc *s, Op1 op)
{
    unsigned address = fetch(s);
    uint8_t data = load(s, address);
    store(s, address, op(s, data));
}

static void direct_write(Spc *s, uint8_t data)
{
    unsigned address = fetch(s);
    load(s, address);
    store(s, address, data);
}

static void direct_indexed_read(Spc *s, Op2 op, int r, uint8_t index)
{
    unsigned address = fetch(s);
    uint8_t data;
    idle(s);
    data = load(s, address + index);
    set_reg(s, r, op(s, reg(s, r), data));
}

static void direct_indexed_modify(Spc *s, Op1 op, uint8_t index)
{
    unsigned address = fetch(s);
    uint8_t data;
    idle(s);
    data = load(s, address + index);
    store(s, address + index, op(s, data));
}

static void direct_indexed_write(Spc *s, uint8_t data, uint8_t index)
{
    unsigned address = fetch(s);
    idle(s);
    load(s, address + index);
    store(s, address + index, data);
}

static void direct_direct_modify(Spc *s, Op2 op, int compare)
{
    unsigned source = fetch(s);
    uint8_t rhs = load(s, source);
    unsigned target = fetch(s);
    uint8_t lhs = load(s, target);
    lhs = op(s, lhs, rhs);
    if (compare) {
        idle(s);
    } else {
        store(s, target, lhs);
    }
}

static void direct_immediate_modify(Spc *s, Op2 op, int compare)
{
    uint8_t immediate = fetch(s);
    unsigned address = fetch(s);
    uint8_t data = load(s, address);
    data = op(s, data, immediate);
    if (compare) {
        idle(s);
    } else {
        store(s, address, data);
    }
}

static void immediate_read(Spc *s, Op2 op, int r)
{
    uint8_t data = fetch(s);
    set_reg(s, r, op(s, reg(s, r), data));
}

static void implied_modify(Spc *s, Op1 op, int r)
{
    rd(s, s->pc);
    set_reg(s, r, op(s, reg(s, r)));
}

static void indexed_indirect_read(Spc *s, Op2 op)
{
    unsigned indirect = fetch(s);
    unsigned address;
    idle(s);
    address = load(s, indirect + s->x);
    address |= (unsigned)load(s, indirect + s->x + 1) << 8;
    s->a = op(s, s->a, rd(s, address));
}

static void indexed_indirect_write(Spc *s)
{
    unsigned indirect = fetch(s);
    unsigned address;
    idle(s);
    address = load(s, indirect + s->x);
    address |= (unsigned)load(s, indirect + s->x + 1) << 8;
    rd(s, address);
    wr(s, address, s->a);
}

static void indirect_indexed_read(Spc *s, Op2 op)
{
    unsigned indirect = fetch(s);
    unsigned address;
    idle(s);
    address = load(s, indirect);
    address |= (unsigned)load(s, indirect + 1) << 8;
    s->a = op(s, s->a, rd(s, address + s->y));
}

static void indirect_indexed_write(Spc *s)
{
    unsigned indirect = fetch(s);
    unsigned address = load(s, indirect);
    address |= (unsigned)load(s, indirect + 1) << 8;
    idle(s);
    rd(s, address + s->y);
    wr(s, address + s->y, s->a);
}

static void indirect_x_read(Spc *s, Op2 op)
{
    uint8_t data;
    rd(s, s->pc);
    data = load(s, s->x);
    s->a = op(s, s->a, data);
}

static void indirect_x_indirect_y(Spc *s, Op2 op, int compare)
{
    uint8_t rhs, lhs;
    rd(s, s->pc);
    rhs = load(s, s->y);
    lhs = load(s, s->x);
    lhs = op(s, lhs, rhs);
    if (compare) {
        idle(s);
    } else {
        store(s, s->x, lhs);
    }
}

/* --- control flow -------------------------------------------------------------------------- */

static void jump_by(Spc *s, int8_t displacement)
{
    idle(s);
    idle(s);
    s->pc = (uint16_t)(s->pc + displacement);
}

static void branch(Spc *s, int take)
{
    int8_t displacement = (int8_t)fetch(s);
    if (take) {
        jump_by(s, displacement);
    }
}

static void branch_bit(Spc *s, int bit, int set)
{
    unsigned address = fetch(s);
    uint8_t data = load(s, address);
    int8_t displacement;
    idle(s);
    displacement = (int8_t)fetch(s);
    if (((data >> bit) & 1) == (set ? 1 : 0)) {
        jump_by(s, displacement);
    }
}

static void absolute_bit(Spc *s, int mode)
{
    unsigned address = absolute(s);
    int bit = (int)(address >> 13);
    uint8_t data, b;
    address &= 0x1FFF;
    data = rd(s, address);
    b = (data >> bit) & 1;
    switch (mode) {
    case 0:                 /* or1 c,m.b */
        idle(s);
        s->c |= b;
        break;
    case 1:                 /* or1 c,/m.b */
        idle(s);
        s->c |= !b;
        break;
    case 2:                 /* and1 c,m.b */
        s->c &= b;
        break;
    case 3:                 /* and1 c,/m.b */
        s->c &= !b;
        break;
    case 4:                 /* eor1 c,m.b */
        idle(s);
        s->c ^= b;
        break;
    case 5:                 /* mov1 c,m.b */
        s->c = b;
        break;
    case 6:                 /* mov1 m.b,c */
        idle(s);
        wr(s, address, s->c ? data | 1u << bit : data & ~(1u << bit));
        break;
    default:                /* not1 m.b */
        wr(s, address, data ^ 1u << bit);
        break;
    }
}

/* DIV YA,X, with the chip's results where the quotient does not fit in 9 bits. */
static void divide(Spc *s)
{
    unsigned v = ya(s), x = s->x;
    int k;
    rd(s, s->pc);
    for (k = 0; k < 10; k++) {
        idle(s);
    }
    s->h = (unsigned)(s->y & 15) >= (x & 15);
    s->v = (unsigned)s->y >= x;
    if (s->y < x << 1) {
        s->a = (uint8_t)(v / x);
        s->y = (uint8_t)(v % x);
    } else {
        s->a = (uint8_t)(255 - (v - (x << 9)) / (256 - x));
        s->y = (uint8_t)(x + (v - (x << 9)) % (256 - x));
    }
    nz(s, s->a);
}

/* --- PSW ------------------------------------------------------------------------------------ */

uint8_t sdevkit__spc700_psw(const sdevkit__spc700 *s)
{
    return (uint8_t)(s->c | s->z << 1 | s->i << 2 | s->h << 3 | s->b << 4 | s->p << 5 | s->v << 6 | s->n << 7);
}

void sdevkit__spc700_set_psw(sdevkit__spc700 *s, uint8_t v)
{
    s->c = v & 1;
    s->z = v >> 1 & 1;
    s->i = v >> 2 & 1;
    s->h = v >> 3 & 1;
    s->b = v >> 4 & 1;
    s->p = v >> 5 & 1;
    s->v = v >> 6 & 1;
    s->n = v >> 7 & 1;
}

/* --- one instruction ------------------------------------------------------------------------ */

/* Runs one instruction (or, stopped, two cycles of waiting). */
void sdevkit__spc700_step(sdevkit__spc700 *s)
{
    uint8_t op, data;
    unsigned address, hi, lo, v, k;
    int8_t displacement;

    if (s->stopped) {
        rd(s, s->pc);
        idle(s);
        return;
    }
    op = fetch(s);
    hi = op >> 4;           /* the bit operations and TCALL share a column: the bit or vector */
    switch (op & 0x1F) {
    case 0x01:
    case 0x11:              /* tcall n */
        rd(s, s->pc);
        idle(s);
        push(s, s->pc >> 8);
        push(s, s->pc & 0xFF);
        idle(s);
        address = 0xFFDE - 2 * hi;
        lo = rd(s, address);
        s->pc = (uint16_t)(lo | (unsigned)rd(s, address + 1) << 8);
        return;
    case 0x02:              /* set1 d.b */
        address = fetch(s);
        data = load(s, address);
        store(s, address, data | 1u << (hi >> 1));
        return;
    case 0x12:              /* clr1 d.b */
        address = fetch(s);
        data = load(s, address);
        store(s, address, data & ~(1u << (hi >> 1)));
        return;
    case 0x03:              /* bbs d.b,r */
        branch_bit(s, (int)(hi >> 1), 1);
        return;
    case 0x13:              /* bbc d.b,r */
        branch_bit(s, (int)(hi >> 1), 0);
        return;
    default:
        break;
    }
    switch (op) {
    case 0x00: rd(s, s->pc); break;                                    /* nop */
    case 0x04: direct_read(s, op_or, RA); break;
    case 0x05: absolute_read(s, op_or, RA); break;
    case 0x06: indirect_x_read(s, op_or); break;
    case 0x07: indexed_indirect_read(s, op_or); break;
    case 0x08: immediate_read(s, op_or, RA); break;
    case 0x09: direct_direct_modify(s, op_or, 0); break;
    case 0x0A: absolute_bit(s, 0); break;
    case 0x0B: direct_modify(s, op_asl); break;
    case 0x0C: absolute_modify(s, op_asl); break;
    case 0x0D:                                                          /* push psw */
        rd(s, s->pc);
        push(s, sdevkit__spc700_psw(s));
        idle(s);
        break;
    case 0x0E:
    case 0x4E:                                                          /* tset1 / tclr1 !a */
        address = absolute(s);
        data = rd(s, address);
        nz(s, (unsigned)s->a - data);
        rd(s, address);
        wr(s, address, op == 0x0E ? (unsigned)(data | s->a) : (unsigned)(data & ~s->a));
        break;
    case 0x0F:                                                          /* brk */
        rd(s, s->pc);
        push(s, s->pc >> 8);
        push(s, s->pc & 0xFF);
        push(s, sdevkit__spc700_psw(s));
        idle(s);
        lo = rd(s, 0xFFDE);
        s->pc = (uint16_t)(lo | (unsigned)rd(s, 0xFFDF) << 8);
        s->i = 0;
        s->b = 1;
        break;
    case 0x10: branch(s, !s->n); break;                                /* bpl */
    case 0x14: direct_indexed_read(s, op_or, RA, s->x); break;
    case 0x15: absolute_indexed_read(s, op_or, s->x); break;
    case 0x16: absolute_indexed_read(s, op_or, s->y); break;
    case 0x17: indirect_indexed_read(s, op_or); break;
    case 0x18: direct_immediate_modify(s, op_or, 0); break;
    case 0x19: indirect_x_indirect_y(s, op_or, 0); break;
    case 0x1A:
    case 0x3A:                                                          /* decw / incw d */
        address = fetch(s);
        v = (load(s, address) + (op == 0x1A ? 0xFFFFu : 1u)) & 0xFFFF;
        store(s, address, v);
        v = (v + ((unsigned)load(s, address + 1) << 8)) & 0xFFFF;
        store(s, address + 1, v >> 8);
        s->z = v == 0;
        s->n = (v & 0x8000) != 0;
        break;
    case 0x1B: direct_indexed_modify(s, op_asl, s->x); break;
    case 0x1C: implied_modify(s, op_asl, RA); break;
    case 0x1D: implied_modify(s, op_dec, RX); break;
    case 0x1E: absolute_read(s, op_cmp, RX); break;
    case 0x1F:                                                          /* jmp [!a+x] */
        address = absolute(s);
        idle(s);
        lo = rd(s, address + s->x);
        s->pc = (uint16_t)(lo | (unsigned)rd(s, address + s->x + 1) << 8);
        break;
    case 0x20: rd(s, s->pc); s->p = 0; break;                          /* clrp */
    case 0x24: direct_read(s, op_and, RA); break;
    case 0x25: absolute_read(s, op_and, RA); break;
    case 0x26: indirect_x_read(s, op_and); break;
    case 0x27: indexed_indirect_read(s, op_and); break;
    case 0x28: immediate_read(s, op_and, RA); break;
    case 0x29: direct_direct_modify(s, op_and, 0); break;
    case 0x2A: absolute_bit(s, 1); break;
    case 0x2B: direct_modify(s, op_rol); break;
    case 0x2C: absolute_modify(s, op_rol); break;
    case 0x2D: rd(s, s->pc); push(s, s->a); idle(s); break;            /* push a */
    case 0x2E:                                                          /* cbne d,r */
        address = fetch(s);
        data = load(s, address);
        idle(s);
        displacement = (int8_t)fetch(s);
        if (s->a != data) {
            jump_by(s, displacement);
        }
        break;
    case 0x2F: branch(s, 1); break;                                    /* bra */
    case 0x30: branch(s, s->n); break;                                 /* bmi */
    case 0x34: direct_indexed_read(s, op_and, RA, s->x); break;
    case 0x35: absolute_indexed_read(s, op_and, s->x); break;
    case 0x36: absolute_indexed_read(s, op_and, s->y); break;
    case 0x37: indirect_indexed_read(s, op_and); break;
    case 0x38: direct_immediate_modify(s, op_and, 0); break;
    case 0x39: indirect_x_indirect_y(s, op_and, 0); break;
    case 0x3B: direct_indexed_modify(s, op_rol, s->x); break;
    case 0x3C: implied_modify(s, op_rol, RA); break;
    case 0x3D: implied_modify(s, op_inc, RX); break;
    case 0x3E: direct_read(s, op_cmp, RX); break;
    case 0x3F:                                                          /* call !a */
        address = absolute(s);
        idle(s);
        push(s, s->pc >> 8);
        push(s, s->pc & 0xFF);
        idle(s);
        idle(s);
        s->pc = (uint16_t)address;
        break;
    case 0x40: rd(s, s->pc); s->p = 1; break;                          /* setp */
    case 0x44: direct_read(s, op_eor, RA); break;
    case 0x45: absolute_read(s, op_eor, RA); break;
    case 0x46: indirect_x_read(s, op_eor); break;
    case 0x47: indexed_indirect_read(s, op_eor); break;
    case 0x48: immediate_read(s, op_eor, RA); break;
    case 0x49: direct_direct_modify(s, op_eor, 0); break;
    case 0x4A: absolute_bit(s, 2); break;
    case 0x4B: direct_modify(s, op_lsr); break;
    case 0x4C: absolute_modify(s, op_lsr); break;
    case 0x4D: rd(s, s->pc); push(s, s->x); idle(s); break;            /* push x */
    case 0x4F:                                                          /* pcall u */
        address = fetch(s);
        idle(s);
        push(s, s->pc >> 8);
        push(s, s->pc & 0xFF);
        idle(s);
        s->pc = (uint16_t)(0xFF00 | address);
        break;
    case 0x50: branch(s, !s->v); break;                                /* bvc */
    case 0x54: direct_indexed_read(s, op_eor, RA, s->x); break;
    case 0x55: absolute_indexed_read(s, op_eor, s->x); break;
    case 0x56: absolute_indexed_read(s, op_eor, s->y); break;
    case 0x57: indirect_indexed_read(s, op_eor); break;
    case 0x58: direct_immediate_modify(s, op_eor, 0); break;
    case 0x59: indirect_x_indirect_y(s, op_eor, 0); break;
    case 0x5A:                                                          /* cmpw ya,d */
        address = fetch(s);
        v = load(s, address);
        v |= (unsigned)load(s, address + 1) << 8;
        {
            int z = (int)ya(s) - (int)v;
            s->c = z >= 0;
            s->z = (z & 0xFFFF) == 0;
            s->n = (z & 0x8000) != 0;
        }
        break;
    case 0x5B: direct_indexed_modify(s, op_lsr, s->x); break;
    case 0x5C: implied_modify(s, op_lsr, RA); break;
    case 0x5D: rd(s, s->pc); s->x = nz(s, s->a); break;                /* mov x,a */
    case 0x5E: absolute_read(s, op_cmp, RY); break;
    case 0x5F: s->pc = (uint16_t)absolute(s); break;                   /* jmp !a */
    case 0x60: rd(s, s->pc); s->c = 0; break;                          /* clrc */
    case 0x64: direct_read(s, op_cmp, RA); break;
    case 0x65: absolute_read(s, op_cmp, RA); break;
    case 0x66: indirect_x_read(s, op_cmp); break;
    case 0x67: indexed_indirect_read(s, op_cmp); break;
    case 0x68: immediate_read(s, op_cmp, RA); break;
    case 0x69: direct_direct_modify(s, op_cmp, 1); break;
    case 0x6A: absolute_bit(s, 3); break;
    case 0x6B: direct_modify(s, op_ror); break;
    case 0x6C: absolute_modify(s, op_ror); break;
    case 0x6D: rd(s, s->pc); push(s, s->y); idle(s); break;            /* push y */
    case 0x6E:                                                          /* dbnz d,r */
        address = fetch(s);
        data = (uint8_t)(load(s, address) - 1);
        store(s, address, data);
        displacement = (int8_t)fetch(s);
        if (data != 0) {
            jump_by(s, displacement);
        }
        break;
    case 0x6F:                                                          /* ret */
        rd(s, s->pc);
        idle(s);
        lo = pull(s);
        s->pc = (uint16_t)(lo | (unsigned)pull(s) << 8);
        break;
    case 0x70: branch(s, s->v); break;                                 /* bvs */
    case 0x74: direct_indexed_read(s, op_cmp, RA, s->x); break;
    case 0x75: absolute_indexed_read(s, op_cmp, s->x); break;
    case 0x76: absolute_indexed_read(s, op_cmp, s->y); break;
    case 0x77: indirect_indexed_read(s, op_cmp); break;
    case 0x78: direct_immediate_modify(s, op_cmp, 1); break;
    case 0x79: indirect_x_indirect_y(s, op_cmp, 1); break;
    case 0x7A:
    case 0x9A:                                                          /* addw / subw ya,d */
        address = fetch(s);
        v = load(s, address);
        idle(s);
        v |= (unsigned)load(s, address + 1) << 8;
        {
            unsigned x16 = ya(s), l, h;
            if (op == 0x7A) {
                s->c = 0;
                l = op_adc(s, (uint8_t)x16, (uint8_t)v);
                h = op_adc(s, (uint8_t)(x16 >> 8), (uint8_t)(v >> 8));
            } else {
                s->c = 1;
                l = op_sbc(s, (uint8_t)x16, (uint8_t)v);
                h = op_sbc(s, (uint8_t)(x16 >> 8), (uint8_t)(v >> 8));
            }
            set_ya(s, h << 8 | l);
            s->z = (h << 8 | l) == 0;
        }
        break;
    case 0x7B: direct_indexed_modify(s, op_ror, s->x); break;
    case 0x7C: implied_modify(s, op_ror, RA); break;
    case 0x7D: rd(s, s->pc); s->a = nz(s, s->x); break;                /* mov a,x */
    case 0x7E: direct_read(s, op_cmp, RY); break;
    case 0x7F:                                                          /* reti */
        rd(s, s->pc);
        idle(s);
        sdevkit__spc700_set_psw(s, pull(s));
        lo = pull(s);
        s->pc = (uint16_t)(lo | (unsigned)pull(s) << 8);
        break;
    case 0x80: rd(s, s->pc); s->c = 1; break;                          /* setc */
    case 0x84: direct_read(s, op_adc, RA); break;
    case 0x85: absolute_read(s, op_adc, RA); break;
    case 0x86: indirect_x_read(s, op_adc); break;
    case 0x87: indexed_indirect_read(s, op_adc); break;
    case 0x88: immediate_read(s, op_adc, RA); break;
    case 0x89: direct_direct_modify(s, op_adc, 0); break;
    case 0x8A: absolute_bit(s, 4); break;
    case 0x8B: direct_modify(s, op_dec); break;
    case 0x8C: absolute_modify(s, op_dec); break;
    case 0x8D: immediate_read(s, op_ld, RY); break;                    /* mov y,#i */
    case 0x8E: rd(s, s->pc); idle(s); sdevkit__spc700_set_psw(s, pull(s)); break;   /* pop psw */
    case 0x8F:                                                          /* mov d,#i */
        data = fetch(s);
        address = fetch(s);
        load(s, address);
        store(s, address, data);
        break;
    case 0x90: branch(s, !s->c); break;                                /* bcc */
    case 0x94: direct_indexed_read(s, op_adc, RA, s->x); break;
    case 0x95: absolute_indexed_read(s, op_adc, s->x); break;
    case 0x96: absolute_indexed_read(s, op_adc, s->y); break;
    case 0x97: indirect_indexed_read(s, op_adc); break;
    case 0x98: direct_immediate_modify(s, op_adc, 0); break;
    case 0x99: indirect_x_indirect_y(s, op_adc, 0); break;
    case 0x9B: direct_indexed_modify(s, op_dec, s->x); break;
    case 0x9C: implied_modify(s, op_dec, RA); break;
    case 0x9D: rd(s, s->pc); s->x = nz(s, s->sp); break;               /* mov x,sp */
    case 0x9E: divide(s); break;
    case 0x9F:                                                          /* xcn a */
        rd(s, s->pc);
        idle(s);
        idle(s);
        idle(s);
        s->a = nz(s, (unsigned)(s->a >> 4 | s->a << 4));
        break;
    case 0xA0: rd(s, s->pc); idle(s); s->i = 1; break;                 /* ei */
    case 0xA4: direct_read(s, op_sbc, RA); break;
    case 0xA5: absolute_read(s, op_sbc, RA); break;
    case 0xA6: indirect_x_read(s, op_sbc); break;
    case 0xA7: indexed_indirect_read(s, op_sbc); break;
    case 0xA8: immediate_read(s, op_sbc, RA); break;
    case 0xA9: direct_direct_modify(s, op_sbc, 0); break;
    case 0xAA: absolute_bit(s, 5); break;
    case 0xAB: direct_modify(s, op_inc); break;
    case 0xAC: absolute_modify(s, op_inc); break;
    case 0xAD: immediate_read(s, op_cmp, RY); break;
    case 0xAE: rd(s, s->pc); idle(s); s->a = pull(s); break;           /* pop a */
    case 0xAF:                                                          /* mov (x)+,a */
        rd(s, s->pc);
        idle(s);
        store(s, s->x, s->a);
        s->x = (uint8_t)(s->x + 1);
        break;
    case 0xB0: branch(s, s->c); break;                                 /* bcs */
    case 0xB4: direct_indexed_read(s, op_sbc, RA, s->x); break;
    case 0xB5: absolute_indexed_read(s, op_sbc, s->x); break;
    case 0xB6: absolute_indexed_read(s, op_sbc, s->y); break;
    case 0xB7: indirect_indexed_read(s, op_sbc); break;
    case 0xB8: direct_immediate_modify(s, op_sbc, 0); break;
    case 0xB9: indirect_x_indirect_y(s, op_sbc, 0); break;
    case 0xBA:                                                          /* movw ya,d */
        address = fetch(s);
        lo = load(s, address);
        idle(s);
        v = lo | (unsigned)load(s, address + 1) << 8;
        set_ya(s, v);
        s->z = v == 0;
        s->n = (v & 0x8000) != 0;
        break;
    case 0xBB: direct_indexed_modify(s, op_inc, s->x); break;
    case 0xBC: implied_modify(s, op_inc, RA); break;
    case 0xBD: rd(s, s->pc); s->sp = s->x; break;                      /* mov sp,x */
    case 0xBE:                                                          /* das */
        rd(s, s->pc);
        idle(s);
        if (!s->c || s->a > 0x99) {
            s->a = (uint8_t)(s->a - 0x60);
            s->c = 0;
        }
        if (!s->h || (s->a & 15) > 9) {
            s->a = (uint8_t)(s->a - 6);
        }
        nz(s, s->a);
        break;
    case 0xBF:                                                          /* mov a,(x)+ */
        rd(s, s->pc);
        s->a = nz(s, load(s, s->x));
        s->x = (uint8_t)(s->x + 1);
        idle(s);
        break;
    case 0xC0: rd(s, s->pc); idle(s); s->i = 0; break;                 /* di */
    case 0xC4: direct_write(s, s->a); break;
    case 0xC5: absolute_write(s, s->a); break;
    case 0xC6: rd(s, s->pc); load(s, s->x); store(s, s->x, s->a); break;   /* mov (x),a */
    case 0xC7: indexed_indirect_write(s); break;
    case 0xC8: immediate_read(s, op_cmp, RX); break;
    case 0xC9: absolute_write(s, s->x); break;
    case 0xCA: absolute_bit(s, 6); break;
    case 0xCB: direct_write(s, s->y); break;
    case 0xCC: absolute_write(s, s->y); break;
    case 0xCD: immediate_read(s, op_ld, RX); break;                    /* mov x,#i */
    case 0xCE: rd(s, s->pc); idle(s); s->x = pull(s); break;           /* pop x */
    case 0xCF:                                                          /* mul ya */
        rd(s, s->pc);
        for (k = 0; k < 7; k++) {
            idle(s);
        }
        set_ya(s, (unsigned)s->y * s->a);
        nz(s, s->y);
        break;
    case 0xD0: branch(s, !s->z); break;                                /* bne */
    case 0xD4: direct_indexed_write(s, s->a, s->x); break;
    case 0xD5: absolute_indexed_write(s, s->x); break;
    case 0xD6: absolute_indexed_write(s, s->y); break;
    case 0xD7: indirect_indexed_write(s); break;
    case 0xD8: direct_write(s, s->x); break;
    case 0xD9: direct_indexed_write(s, s->x, s->y); break;
    case 0xDA:                                                          /* movw d,ya */
        address = fetch(s);
        load(s, address);
        store(s, address, s->a);
        store(s, address + 1, s->y);
        break;
    case 0xDB: direct_indexed_write(s, s->y, s->x); break;
    case 0xDC: implied_modify(s, op_dec, RY); break;
    case 0xDD: rd(s, s->pc); s->a = nz(s, s->y); break;                /* mov a,y */
    case 0xDE:                                                          /* cbne d+x,r */
        address = fetch(s);
        idle(s);
        data = load(s, address + s->x);
        idle(s);
        displacement = (int8_t)fetch(s);
        if (s->a != data) {
            jump_by(s, displacement);
        }
        break;
    case 0xDF:                                                          /* daa */
        rd(s, s->pc);
        idle(s);
        if (s->c || s->a > 0x99) {
            s->a = (uint8_t)(s->a + 0x60);
            s->c = 1;
        }
        if (s->h || (s->a & 15) > 9) {
            s->a = (uint8_t)(s->a + 6);
        }
        nz(s, s->a);
        break;
    case 0xE0: rd(s, s->pc); s->v = 0; s->h = 0; break;                /* clrv */
    case 0xE4: direct_read(s, op_ld, RA); break;
    case 0xE5: absolute_read(s, op_ld, RA); break;
    case 0xE6: indirect_x_read(s, op_ld); break;
    case 0xE7: indexed_indirect_read(s, op_ld); break;
    case 0xE8: immediate_read(s, op_ld, RA); break;
    case 0xE9: absolute_read(s, op_ld, RX); break;
    case 0xEA: absolute_bit(s, 7); break;
    case 0xEB: direct_read(s, op_ld, RY); break;
    case 0xEC: absolute_read(s, op_ld, RY); break;
    case 0xED: rd(s, s->pc); idle(s); s->c = !s->c; break;             /* notc */
    case 0xEE: rd(s, s->pc); idle(s); s->y = pull(s); break;           /* pop y */
    case 0xEF:
    case 0xFF:                                                          /* sleep, stop: then it waits */
        for (k = 0; k < 3; k++) {
            rd(s, s->pc);
            idle(s);
        }
        s->stopped = 1;
        break;
    case 0xF0: branch(s, s->z); break;                                 /* beq */
    case 0xF4: direct_indexed_read(s, op_ld, RA, s->x); break;
    case 0xF5: absolute_indexed_read(s, op_ld, s->x); break;
    case 0xF6: absolute_indexed_read(s, op_ld, s->y); break;
    case 0xF7: indirect_indexed_read(s, op_ld); break;
    case 0xF8: direct_read(s, op_ld, RX); break;
    case 0xF9: direct_indexed_read(s, op_ld, RX, s->y); break;
    case 0xFA:                                                          /* mov dd,ds */
        address = fetch(s);
        data = load(s, address);
        address = fetch(s);
        store(s, address, data);
        break;
    case 0xFB: direct_indexed_read(s, op_ld, RY, s->x); break;
    case 0xFC: implied_modify(s, op_inc, RY); break;
    case 0xFD: rd(s, s->pc); s->y = nz(s, s->a); break;                /* mov y,a */
    case 0xFE:                                                          /* dbnz y,r */
        rd(s, s->pc);
        idle(s);
        displacement = (int8_t)fetch(s);
        s->y = (uint8_t)(s->y - 1);
        if (s->y != 0) {
            jump_by(s, displacement);
        }
        break;
    default:
        break;              /* every other opcode is decoded above */
    }
}
