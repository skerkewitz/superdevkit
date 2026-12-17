package dampf.backend;

import dampf.mir.Block;
import dampf.mir.Instr;
import dampf.mir.MFunction;
import dampf.mir.MType;
import dampf.mir.Ranges;
import dampf.mir.Value;
import java.util.ArrayList;
import java.util.BitSet;
import java.util.HashMap;
import java.util.HashSet;
import java.util.IdentityHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Where the values of one function live in its frame, and which instructions the code generator
 * folds into others. Values whose lifetimes do not overlap share a place: liveness over the
 * blocks, an interference graph, and greedy colouring by byte ranges.
 *
 * <p>What the code generator does that the analysis has to know:
 * <ul>
 * <li>A comparison only its block's branch uses is evaluated at the branch ("fused"), so its
 *     operands are used there.</li>
 * <li>A load or store at {@code ptradd p, c} (a constant 0..32767) reads p itself; such a ptradd
 *     that only loads and stores use is not computed at all ("folded").</li>
 * <li>The predecessors of a block write its φs' "incoming" places, which the block copies on
 *     entry; the places are coloured on the code, where the copies coalesce, so the incoming
 *     place is predicted on the φ's own.</li>
 * <li>A cast that only copies bytes ({@link #transparent}) has no place; its users read its
 *     source.</li>
 * <li>An instruction with a 2-word result may write its first word before it has read all its
 *     operands, so such a result never shares a place with an operand of the same instruction.
 *     A 1-word result is stored once, after every read.</li>
 * <li>A φ and its operands prefer the same place (then the copies are no code).</li>
 * </ul>
 * Parameters (written by the caller) and memory slots (their address may be anywhere) get places
 * of their own. The places are a prediction: selection decides with them (whether a value is
 * stepped in place, whether a pointer lies in the direct page), and {@link PlaceColouring} gives
 * the addresses on the code it wrote (ADR-6F8NBG4P).
 */
final class FrameLayout {
    final Set<Instr> fused = new HashSet<>();
    final Set<Instr> folded = new HashSet<>();
    /** Offsets in the frame: parameters, slots and values. */
    final Map<Object, Integer> offset = new IdentityHashMap<>();
    final Map<Instr.Phi, Integer> incoming = new IdentityHashMap<>();
    int size;
    /** The end of the parameters and slots: the places the code colours begin there. */
    int slotsEnd;

    private final MFunction f;
    private final List<Value> values = new ArrayList<>();
    private final Map<Value, Integer> index = new IdentityHashMap<>();

    /** The value ranges of the function (indexed addressing needs a non-negative index). */
    final Ranges ranges;

    FrameLayout(MFunction f, Ranges ranges) {
        this.f = f;
        this.ranges = ranges;
        findFolds();
        findSteps();
        for (Value.Param p : f.params()) {
            offset.put(p, size);
            size += bytes(p.type());
        }
        for (Value.Slot s : f.slots()) {
            offset.put(s, size);
            size += Math.max(1, s.size());
        }
        slotsEnd = size;
        for (Block b : f.blocks()) {
            for (Instr i : b.instrs()) {
                if (needsPlace(i)) {
                    index.put(i, values.size());
                    values.add(i);
                }
            }
        }
        liveOut = liveOut();
        colour(interference());
        // a φ's incoming place is predicted on its own place: the copies coalesce (B2)
        for (Block b : f.blocks()) {
            for (Instr i : b.instrs()) {
                if (i instanceof Instr.Phi p && offset.containsKey(p)) {
                    incoming.put(p, offset.get(p));
                }
            }
        }
    }

    private Map<Block, BitSet> liveOut;
    private final Map<Block, BitSet> liveIn = new HashMap<>();

    static int bytes(MType t) {
        return t.size <= 2 ? 2 : 4;
    }

    private boolean needsPlace(Instr i) {
        return i.type() != MType.VOID && !fused.contains(i) && !folded.contains(i) && !steps.containsKey(i);
    }

    // ------------------------------------------------------------------ what the code generator folds

    /**
     * Where a load or store goes: base (a pointer, or a global or frame slot) plus a constant,
     * plus an index (an i16 in X) if the base is a global or slot indexed by a value.
     */
    record Address(Value base, int offset, Value index) {}

    Address address(Value v) {
        Value base = v;
        int offset = 0;
        if (v instanceof Instr.PtrAdd p && foldable(p)) {
            base = p.op(0);
            offset = (int) p.op(1).type().signed(((Value.Const) p.op(1)).bits());
        }
        // a pointer plus an index only where the sum is not computed: a computed sum is read as
        // [sum],y, since its index may have been handed on in A into it and never stored
        if (base instanceof Instr.PtrAdd q && (indexable(q) || offset == 0 && pointerIndexable(q) && folded.contains(q))) {
            OffsetIndex s = offsetIndex(q);
            if (s != null) {
                return new Address(q.op(0), offset + s.offset(), s.index());
            }
            return new Address(q.op(0), offset, q.op(1));
        }
        ConstAddress c = constAddress(base);
        if (c != null && c.index() != null && !folded.contains(c.sum())) {
            // the sum is computed (another user reads it): X takes it, and its index may have
            // been forwarded into it, never stored
            return new Address(new Value.Const(MType.I32, 0), offset, c.sum());
        }
        if (c != null) {
            return new Address(new Value.Const(MType.I32, c.address()), offset, c.index());
        }
        return new Address(base, offset, null);
    }

    /**
     * The index of a global indexed by a value plus a constant, {@code a[i + 1]}: the constant goes
     * into the operand ({@code sta a+1,x}) and X holds i, so the sum is never computed. X adds as
     * an unsigned 16-bit number in both forms, so they reach the same byte exactly when i + k
     * cannot pass $FFFF: the unsigned range of i shows it. Only a positive k: a negative one would
     * put the operand before the symbol. Only where the sum is folded (never computed): a sum that
     * is computed may have taken i handed on in A, and i's place was never written.
     */
    record OffsetIndex(Value index, int offset) {}

    OffsetIndex offsetIndex(Instr.PtrAdd q) {
        return q.op(1) instanceof Instr.Bin b && folded.contains(b) ? offsetSum(q) : null;
    }

    /** offsetIndex's form, whether or not the sum is folded. */
    private OffsetIndex offsetSum(Instr.PtrAdd q) {
        if (!(q.op(0) instanceof Value.GlobalAddr) || !(q.op(1) instanceof Instr.Bin b) || b.op != Instr.BinOp.ADD
                || b.type() != MType.I16 || (b.op(0) instanceof Value.Const) == (b.op(1) instanceof Value.Const)) {
            return null;
        }
        long k = MType.I16.signed(((Value.Const) (b.op(0) instanceof Value.Const ? b.op(0) : b.op(1))).bits());
        Value i = b.op(0) instanceof Value.Const ? b.op(1) : b.op(0);
        if (k <= 0 || i.type() != MType.I16) {
            return null;
        }
        Ranges.Range r = ranges.atUnsigned(i, b.block());
        return r != null && r.hi() + k <= 0xFFFF ? new OffsetIndex(i, (int) k) : null;
    }

    /** What X holds for an indexed access through q: the index, or the value under its constant. */
    Value indexOf(Instr.PtrAdd q) {
        OffsetIndex s = offsetIndex(q);
        return s != null ? s.index() : q.op(1);
    }

    /**
     * A pointer made from a number, {@code (volatile uint8_t *)0x210B} (a hardware register):
     * {@code inttoptr} of a constant, or of a constant plus a 16-bit index that is never negative
     * and stays in the same bank ({@code REG8(0x210B + i)}). The access goes to that address
     * directly (long addressing, with X for the index) instead of through dampf_ptr. The base is
     * then a constant in the Address. {@code sum}: the instruction that adds them (null without an index).
     */
    record ConstAddress(long address, Value index, Instr sum) {}

    ConstAddress constAddress(Value v) {
        if (!(v instanceof Instr.Cast c) || c.kind != Instr.CastKind.INTTOPTR) {
            return null;
        }
        Value x = c.op(0);
        boolean signed = false;
        while (x instanceof Instr.Cast z && (z.kind == Instr.CastKind.ZEXT || z.kind == Instr.CastKind.SEXT)) {
            signed |= z.kind == Instr.CastKind.SEXT;
            x = z.op(0);
        }
        if (x instanceof Value.Const k) {
            long a = k.bits() & 0xFFFFFFL;
            return a == k.bits() ? new ConstAddress(a, null, null) : null;
        }
        if (x instanceof Instr.Bin b && b.op == Instr.BinOp.ADD && b.type() == MType.I16
                && (b.op(0) instanceof Value.Const) != (b.op(1) instanceof Value.Const)) {
            Value.Const k = (Value.Const) (b.op(0) instanceof Value.Const ? b.op(0) : b.op(1));
            Value index = b.op(0) instanceof Value.Const ? b.op(1) : b.op(0);
            Ranges.Range r = ranges.at(index, b.block());
            // the sum never wraps, and with a sign extension (C's int arithmetic) it is never
            // negative either, so the extension adds nothing
            if (r != null && r.lo() >= 0 && k.bits() + r.hi() <= (signed ? 0x7FFF : 0xFFFF)) {
                return new ConstAddress(k.bits(), index, b);
            }
        }
        return null;
    }

    /**
     * A global or frame slot plus a 16-bit value that is never negative: X can hold it for
     * {@code lda symbol,x} (X adds as an unsigned number, so a negative offset would carry into the
     * bank). The value is never negative when the ranges show it, or when the sum is only read as
     * the address of loads and stores ({@link #onlyAccessed}): an access outside its object is
     * undefined in C, so the offset lies in 0..size (ADR-6F8NBESR).
     */
    boolean indexable(Instr.PtrAdd q) {
        if (!(q.op(0) instanceof Value.GlobalAddr || q.op(0) instanceof Value.SlotAddr)
                || q.op(1) instanceof Value.Const || q.op(1).type() != MType.I16) {
            return false;
        }
        Ranges.Range r = ranges.at(q.op(1), q.block());
        return r != null && r.lo() >= 0 || onlyAccessed(q);
    }

    /**
     * Whether q is read only as the address of loads and stores, directly or through a constant
     * ptradd of at most 0 (a field after the index would let a valid access have a negative index,
     * a[i].y at i * 4 = -2).
     */
    private boolean onlyAccessed(Instr.PtrAdd q) {
        Boolean known = accessedOnly.get(q);
        if (known != null) {
            return known;
        }
        if (users == null) {
            users = new HashMap<>();
            for (Block b : f.blocks()) {
                for (Instr i : b.instrs()) {
                    for (Value v : i.operands()) {
                        if (v instanceof Instr d) {
                            users.computeIfAbsent(d, x -> new ArrayList<>()).add(i);
                        }
                    }
                }
            }
        }
        boolean ok = true;
        for (Instr u : users.getOrDefault(q, List.of())) {
            ok &= access(u, q) || u instanceof Instr.PtrAdd p && p.op(0) == q && p.op(1) instanceof Value.Const k
                    && k.type().signed(k.bits()) <= 0 && users.getOrDefault(p, List.of()).stream().allMatch(w -> access(w, p));
        }
        accessedOnly.put(q, ok);
        return ok;
    }

    /** Whether u is a load or store at address a (not one that stores a). */
    private static boolean access(Instr u, Value a) {
        return u instanceof Instr.Load && u.op(0) == a || u instanceof Instr.Store && u.op(0) == a && u.op(1) != a;
    }

    private Map<Instr, List<Instr>> users;
    private final Map<Instr, Boolean> accessedOnly = new HashMap<>();

    /**
     * A pointer plus a 16-bit value that is never negative: {@code [dp],y} with the value in Y,
     * the sum never computed. Y adds as an unsigned number and carries into the bank, so a
     * negative offset would leave the object's bank; a nonnegative one stays in the object, which
     * never crosses a bank. The pointer is a value with a place of its own: a sum used as the
     * base of another sum is never folded (findFolds counts that as another use), and a pointer
     * made from a number is excluded.
     */
    boolean pointerIndexable(Instr.PtrAdd q) {
        Value p = q.op(0);
        if (!(p instanceof Instr || p instanceof Value.Param) || constAddress(p) != null
                || p instanceof Instr i && transparent(i)
                || q.op(1) instanceof Value.Const || q.op(1).type() != MType.I16) {
            return false;
        }
        Ranges.Range r = ranges.at(q.op(1), q.block());
        return r != null && r.lo() >= 0;
    }

    static boolean foldable(Instr.PtrAdd p) {
        if (!(p.op(1) instanceof Value.Const k)) {
            return false;
        }
        long o = p.op(1).type().signed(k.bits());
        return o >= 0 && o < 0x8000;   // negative: Y would carry into the bank
    }

    private void findFolds() {
        Map<Instr, Integer> uses = new HashMap<>();
        Set<Instr> otherUse = new HashSet<>();
        for (Block b : f.blocks()) {
            for (Instr i : b.instrs()) {
                for (int k = 0; k < i.operands().size(); k++) {
                    if (i.op(k) instanceof Instr d) {
                        uses.merge(d, 1, Integer::sum);
                        boolean asAddress = k == 0 && (i instanceof Instr.Load || i instanceof Instr.Store);
                        if (d instanceof Instr.PtrAdd && !asAddress) {
                            otherUse.add(d);
                        }
                    }
                }
            }
        }
        for (Block b : f.blocks()) {
            if (b.terminator() instanceof Instr.Branch br && br.op(0) instanceof Instr.Cmp c && c.block() == b
                    && uses.get(c) == 1) {
                fused.add(c);
            }
            for (Instr i : b.instrs()) {
                if (i instanceof Instr.PtrAdd p && foldable(p) && !otherUse.contains(p) || transparent(i)) {
                    folded.add(i);
                }
            }
        }
        // a global indexed by a value, used only as the address of loads and stores (directly or
        // plus a constant): the accesses index with X, the sum is never computed
        Map<Instr, Boolean> onlyAddresses = new HashMap<>();
        for (Block b : f.blocks()) {
            for (Instr i : b.instrs()) {
                for (int k = 0; k < i.operands().size(); k++) {
                    if (i.op(k) instanceof Instr.PtrAdd q && (indexable(q) || pointerIndexable(q))) {
                        // through a pointer only directly: Y holds the index, there is no room
                        // for a constant on top
                        boolean ok = k == 0 && (i instanceof Instr.Load || i instanceof Instr.Store)
                                || indexable(q) && i instanceof Instr.PtrAdd p && k == 0 && folded.contains(p);
                        onlyAddresses.merge(q, ok, Boolean::logicalAnd);
                    }
                }
            }
        }
        onlyAddresses.forEach((q, ok) -> {
            if (ok) {
                folded.add(q);
            }
        });
        // an index plus a constant used only by such folded sums (a[i + 1], a[i + 2]): the
        // accesses take the constant into the operand and X holds i, the sum is never computed
        Map<Instr, Boolean> offsetSums = new HashMap<>();
        for (Block b : f.blocks()) {
            for (Instr i : b.instrs()) {
                for (int k = 0; k < i.operands().size(); k++) {
                    if (i.op(k) instanceof Instr.Bin d && d.op == Instr.BinOp.ADD) {
                        boolean ok = k == 1 && i instanceof Instr.PtrAdd q && folded.contains(q) && indexable(q)
                                && offsetSum(q) != null;
                        offsetSums.merge(d, ok, Boolean::logicalAnd);
                    }
                }
            }
        }
        offsetSums.forEach((d, ok) -> {
            if (ok) {
                folded.add(d);
            }
        });
        // a constant plus an index made into a pointer (REG8(0x210B + i)), used only as an
        // address: the accesses index with X from the constant, the sum is never computed
        Map<Instr, Boolean> sums = new HashMap<>();
        for (Block b : f.blocks()) {
            for (Instr i : b.instrs()) {
                if (!(i instanceof Instr.Cast c) || c.kind != Instr.CastKind.INTTOPTR) {
                    continue;
                }
                ConstAddress a = constAddress(c);
                if (a == null || a.index() == null) {
                    continue;
                }
                Value x = c.op(0);
                List<Instr> chain = new ArrayList<>();
                while (x instanceof Instr.Cast z && (z.kind == Instr.CastKind.ZEXT || z.kind == Instr.CastKind.SEXT)) {
                    chain.add(z);
                    x = z.op(0);
                }
                chain.add((Instr) x);
                chain.add(c);
                for (Instr d : chain) {
                    sums.merge(d, true, Boolean::logicalAnd);
                }
            }
        }
        // each link of such a chain may have no other use than the next link, or (the cast) addresses.
        // The next link is always a cast: a sum that takes d as its index (REG8(h + 1) next to
        // REG8(h)) needs d's value in X, so d is computed
        for (Block b : f.blocks()) {
            for (Instr i : b.instrs()) {
                for (int k = 0; k < i.operands().size(); k++) {
                    if (i.op(k) instanceof Instr d && sums.containsKey(d)) {
                        boolean link = sums.containsKey(i) && i instanceof Instr.Cast
                                && !(d instanceof Instr.Cast c && c.kind == Instr.CastKind.INTTOPTR);
                        boolean address = k == 0 && (i instanceof Instr.Load || i instanceof Instr.Store)
                                || i instanceof Instr.PtrAdd p && k == 0 && folded.contains(p);
                        if (!link && !address) {
                            sums.put(d, false);
                        }
                    }
                }
            }
        }
        sums.forEach((d, ok) -> {
            if (ok) {
                folded.add(d);
            }
        });
    }

    // ------------------------------------------------------------------ steps in memory

    /**
     * The steps done in memory: {@code x + 1} or {@code x - 1} of the value x an i8 or i16
     * variable holds, stored right back into the variable, become one INC or DEC of the variable
     * (in 8 bits for an i8), mapped to the store they replace. The variable may be an element at
     * an index ({@code a[i]--}): INC and DEC index with X. The step has no place: besides the
     * store it may only be read by a comparison with 0 that the block's branch makes right after
     * the store ({@link #stepTest}), and the branch takes the flags of the INC or DEC. A load of the
     * variable that only such steps read is folded (never done).
     */
    final Map<Instr, Instr.Store> steps = new HashMap<>();
    final Set<Instr> stepStores = new HashSet<>();

    private void findSteps() {
        Map<Instr, List<Instr>> readers = new HashMap<>();
        for (Block b : f.blocks()) {
            for (Instr i : b.instrs()) {
                for (Value v : i.operands()) {
                    if (v instanceof Instr d) {
                        readers.computeIfAbsent(d, x -> new ArrayList<>()).add(i);
                    }
                }
            }
        }
        for (Block b : f.blocks()) {
            List<Instr> code = b.instrs();
            for (int k = 0; k + 1 < code.size(); k++) {
                if (code.get(k) instanceof Instr.Bin a && code.get(k + 1) instanceof Instr.Store s && step(a, s)
                        && readers.get(a).stream().allMatch(u -> u == s || stepTest(u, a, s))) {
                    steps.put(a, s);
                    stepStores.add(s);
                }
            }
        }
        for (Block b : f.blocks()) {
            for (Instr a : b.instrs()) {
                if (steps.containsKey(a) && readers.get((Instr) a.op(0)).stream().allMatch(steps::containsKey)) {
                    folded.add((Instr) a.op(0));   // the load: only steps in memory read it
                }
            }
        }
    }

    /**
     * Whether a, followed by the store s, is a step by 1 in memory: a is x + 1 or x - 1 of the
     * value x a non-volatile load read from a variable, s stores a back there (not volatile
     * either), and nothing may have written the variable between the load and a ({@link #unchanged}).
     */
    private boolean step(Instr.Bin a, Instr.Store s) {
        if (a.op != Instr.BinOp.ADD || a.type() != MType.I8 && a.type() != MType.I16 || !(a.op(1) instanceof Value.Const c)
                || Math.abs(a.type().signed(c.bits())) != 1 || !(a.op(0) instanceof Instr.Load l) || l.isVolatile
                || l.type() != a.type() || s.isVolatile || s.op(1) != a) {
            return false;
        }
        Address at = address(l.op(0));
        Address to = address(s.op(0));
        return variable(at) && variable(to) && sameObject(at.base(), to.base()) && at.offset() == to.offset()
                && java.util.Objects.equals(at.index(), to.index()) && unchanged(l, a, at);
    }

    /** A global or a frame slot, at a constant offset or indexed by a value: INC and DEC reach it without a pointer. */
    private static boolean variable(Address at) {
        return at.base() instanceof Value.GlobalAddr || at.base() instanceof Value.SlotAddr;
    }

    /** The same global (by its symbol) or the same frame slot. */
    private static boolean sameObject(Value x, Value y) {
        if (x instanceof Value.SlotAddr p && y instanceof Value.SlotAddr q) {
            return p.slot() == q.slot();
        }
        return x instanceof Value.GlobalAddr && x.equals(y);
    }

    /**
     * Whether u compares the step a with 0 as the flags of INC and DEC tell, and is fused with the
     * branch that ends the block right after the store s: Z for == and !=, N (the sign in a's
     * width) for a signed &lt; 0 and &gt;= 0. For an element at an index, no successor of the block
     * has φs: their copies could load X for a loop's counter, and the test could not load the
     * element again.
     */
    private boolean stepTest(Instr u, Instr a, Instr.Store s) {
        if (!(u instanceof Instr.Cmp c) || !fused.contains(c) || c.op(0) != a || !(c.op(1) instanceof Value.Const k)
                || k.bits() != 0) {
            return false;
        }
        boolean flags = switch (c.pred) {
            case EQ, NE, SLT, SGE -> true;
            default -> false;
        };
        List<Instr> code = s.block().instrs();
        int k0 = code.indexOf(s);
        if (address(s.op(0)).index() != null) {
            for (Block next : s.block().terminator().successors()) {
                if (!next.instrs().isEmpty() && next.instrs().getFirst() instanceof Instr.Phi) {
                    return false;
                }
            }
        }
        return flags && c.block() == s.block() && k0 + 3 == code.size() && code.get(k0 + 1) == c;
    }

    /**
     * Whether nothing may write the variable at {@code at} between the load l and the step a: back
     * from a through blocks with one predecessor each to l's block (at most 16 blocks), no call, no
     * copy and no store that may reach the variable.
     */
    private boolean unchanged(Instr.Load l, Instr a, Address at) {
        int size = l.type().size;
        Block b = a.block();
        int end = b.instrs().indexOf(a);
        for (int n = 0; n < 16; n++) {
            List<Instr> code = b.instrs();
            int start = b == l.block() ? code.indexOf(l) + 1 : 0;
            for (int k = start; k < end; k++) {
                if (mayWrite(code.get(k), at, size)) {
                    return false;
                }
            }
            if (b == l.block()) {
                return true;
            }
            if (b.preds().size() != 1) {
                return false;
            }
            b = b.preds().getFirst();
            end = b.instrs().size();
        }
        return false;
    }

    /** Whether i may write one of the {@code size} bytes of the variable at {@code at}. */
    private boolean mayWrite(Instr i, Address at, int size) {
        if (i instanceof Instr.Call || i instanceof Instr.Copy) {
            return true;
        }
        if (!(i instanceof Instr.Store s)) {
            return false;
        }
        Address to = address(s.op(0));
        if (!(to.base() instanceof Value.GlobalAddr || to.base() instanceof Value.SlotAddr)) {
            return true;   // through a pointer, or to a number: anywhere
        }
        if (!sameObject(to.base(), at.base())) {
            return false;
        }
        return to.index() != null || at.index() != null
                || to.offset() < at.offset() + size && at.offset() < to.offset() + s.op(1).type().size;
    }

    /**
     * A cast whose bytes are its source's: zero extension (values are kept zero-extended in their
     * places, and the missing high word reads as 0), truncation to i16 (the low word), and the
     * casts between i32 and pointers. It gets no place and no code; its users read the source.
     */
    static boolean transparent(Instr i) {
        return i instanceof Instr.Cast c && switch (c.kind) {
            case ZEXT, PTRTOINT, INTTOPTR -> true;
            case TRUNC -> c.type() == MType.I16;
            case SEXT -> false;
        };
    }

    // ------------------------------------------------------------------ liveness

    /** The values the code for instruction i reads (where it reads them). */
    private void reads(Instr i, BitSet out) {
        if (fused.contains(i) || folded.contains(i) || i instanceof Instr.Phi) {
            return;   // read where they are used, or at the end of the predecessors
        }
        if (stepStores.contains(i)) {
            return;   // the step wrote the variable
        }
        if (steps.containsKey(i)) {
            // INC or DEC on the variable itself: no value is read from a place but the index
            Address at = address(steps.get(i).op(0));
            if (at.index() != null) {
                read(at.index(), out);
            }
            return;
        }
        for (int k = 0; k < i.operands().size(); k++) {
            Value v = i.op(k);
            if (k == 0 && (i instanceof Instr.Load || i instanceof Instr.Store)) {
                // the load or store reads the base and the index itself and adds the constant
                Address a = address(v);
                read(a.base(), out);
                if (a.index() != null) {
                    read(a.index(), out);
                }
                continue;
            }
            read(v, out);
        }
    }

    private void read(Value v, BitSet out) {
        if (v instanceof Instr d && (fused.contains(d) || folded.contains(d))) {
            for (int k = 0; k < d.operands().size(); k++) {
                read(d.op(k), out);
            }
            return;
        }
        Integer x = index.get(v);
        if (x != null) {
            out.set(x);
        }
    }

    private Map<Block, BitSet> liveOut() {
        Map<Block, BitSet> in = new HashMap<>();
        Map<Block, BitSet> out = new HashMap<>();
        for (Block b : f.blocks()) {
            in.put(b, new BitSet());
            out.put(b, new BitSet());
        }
        boolean changed = true;
        while (changed) {
            changed = false;
            for (int k = f.blocks().size() - 1; k >= 0; k--) {
                Block b = f.blocks().get(k);
                BitSet live = exitLive(b, in);
                out.put(b, (BitSet) live.clone());
                List<Instr> is = b.instrs();
                for (int j = is.size() - 1; j >= 0; j--) {
                    Instr i = is.get(j);
                    Integer d = index.get(i);
                    if (d != null) {
                        live.clear(d);
                    }
                    reads(i, live);
                }
                if (!live.equals(in.get(b))) {
                    in.put(b, live);
                    changed = true;
                }
            }
        }
        liveIn.putAll(in);
        return out;
    }

    /** Live at the end of b: what the successors need, and the operands of their φs for this edge. */
    private BitSet exitLive(Block b, Map<Block, BitSet> in) {
        BitSet live = new BitSet();
        Instr t = b.terminator();
        if (t == null) {
            return live;
        }
        for (Block s : new LinkedHashSet<>(t.successors())) {
            BitSet si = (BitSet) in.get(s).clone();
            for (Instr i : s.instrs()) {
                if (i instanceof Instr.Phi p) {
                    Integer d = index.get(p);
                    if (d != null) {
                        si.clear(d);
                    }
                    for (int k = 0; k < p.from.size(); k++) {
                        if (p.from.get(k) == b) {
                            read(p.op(k), live);
                        }
                    }
                }
            }
            live.or(si);
        }
        return live;
    }

    // ------------------------------------------------------------------ interference and colouring

    private BitSet[] interference() {
        BitSet[] g = new BitSet[values.size()];
        for (int k = 0; k < g.length; k++) {
            g[k] = new BitSet();
        }
        Map<Block, BitSet> out = liveOut;
        for (Block b : f.blocks()) {
            BitSet live = (BitSet) out.get(b).clone();
            List<Instr> is = b.instrs();
            for (int j = is.size() - 1; j >= 0; j--) {
                Instr i = is.get(j);
                if (i instanceof Instr.Phi) {
                    break;
                }
                BitSet used = new BitSet();
                reads(i, used);
                Integer d = index.get(i);
                if (d != null) {
                    interfere(g, d, live);
                    if (bytes(i.type()) == 4) {
                        interfere(g, d, used);   // written word by word, maybe before the last read
                    }
                    live.clear(d);
                }
                live.or(used);
            }
            // the φs are copied in from their incoming places on entry, one after the other
            List<Integer> phis = phis(b);
            for (int p : phis) {
                interfere(g, p, live);
                for (int q : phis) {
                    if (p != q) {
                        g[p].set(q);
                        g[q].set(p);
                    }
                }
            }
        }
        return g;
    }

    private List<Integer> phis(Block b) {
        List<Integer> l = new ArrayList<>();
        for (Instr i : b.instrs()) {
            if (i instanceof Instr.Phi p && index.containsKey(p)) {
                l.add(index.get(p));
            }
        }
        return l;
    }

    private static void interfere(BitSet[] g, int d, BitSet others) {
        for (int x = others.nextSetBit(0); x >= 0; x = others.nextSetBit(x + 1)) {
            if (x != d) {
                g[d].set(x);
                g[x].set(d);
            }
        }
    }

    /** Whether [o, o + len) is free of every coloured value that interferes with v. */
    private boolean fits(BitSet[] g, int[] at, int v, int o, int len) {
        for (int x = g[v].nextSetBit(0); x >= 0; x = g[v].nextSetBit(x + 1)) {
            int xl = bytes(values.get(x).type());
            if (at[x] >= 0 && at[x] < o + len && o < at[x] + xl) {
                return false;
            }
        }
        return true;
    }

    /** The values that would like the same place: a φ and its operands. */
    private Map<Integer, List<Integer>> affinities() {
        Map<Integer, List<Integer>> a = new HashMap<>();
        for (Block b : f.blocks()) {
            for (Instr i : b.instrs()) {
                if (i instanceof Instr.Phi p && index.containsKey(p)) {
                    for (Value v : p.operands()) {
                        Integer x = index.get(v);
                        if (x != null && bytes(v.type()) == bytes(p.type())) {
                            a.computeIfAbsent(index.get(p), k -> new ArrayList<>()).add(x);
                            a.computeIfAbsent(x, k -> new ArrayList<>()).add(index.get(p));
                        }
                    }
                }
            }
        }
        return a;
    }

    /** Gives every value the lowest offset that no interfering value covers (a partner's, if free). */
    private void colour(BitSet[] g) {
        int base = size;
        int[] at = new int[values.size()];
        java.util.Arrays.fill(at, -1);
        Map<Integer, List<Integer>> partners = affinities();
        int top = 0;
        for (int v = 0; v < values.size(); v++) {
            int len = bytes(values.get(v).type());
            Integer preferred = null;
            for (int x : partners.getOrDefault(v, List.of())) {
                if (at[x] >= 0 && fits(g, at, v, at[x], len)) {
                    preferred = at[x];
                    break;
                }
            }
            if (preferred != null) {
                at[v] = preferred;
                top = Math.max(top, preferred + len);
                offset.put(values.get(v), base + preferred);
                continue;
            }
            int o = 0;
            boolean moved = true;
            while (moved) {
                moved = false;
                for (int x = g[v].nextSetBit(0); x >= 0; x = g[v].nextSetBit(x + 1)) {
                    int xl = bytes(values.get(x).type());
                    if (at[x] >= 0 && at[x] < o + len && o < at[x] + xl) {
                        o = at[x] + xl;
                        moved = true;
                    }
                }
            }
            at[v] = o;
            top = Math.max(top, o + len);
            offset.put(values.get(v), base + o);
        }
        size = base + top;
    }
}
