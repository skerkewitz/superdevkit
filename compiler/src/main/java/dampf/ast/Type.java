package dampf.ast;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/**
 * C types. Integer types have the meaning they have with gcc/clang on x86-64:
 * char 8, short 16, int 32 bit. That is what makes dampf's results bit-identical to the PC.
 *
 * <p>Sizes are dampf's, not the PC's: a pointer takes 4 bytes (16-bit address, bank, and a zero
 * byte, see docs/memory-map.md) and structs have no padding. Only {@code sizeof} can see the
 * difference.
 */
public sealed interface Type {
    /**
     * The size gcc gives the type on x86-64 (the PC build): pointers are 8 bytes there, and
     * struct fields are aligned to their own alignment, the struct to its largest. dampf itself
     * uses 4-byte pointers and no padding ({@link #size()}).
     */
    static long pcSize(Type t) {
        return switch (t) {
            case Pointer p -> 8;
            case Int i when i.enumDef() != null && i.enumDef().fixedUnderlyingType() -> i.size();
            case Int i when i.enumDef() != null -> 4;
            case Array a -> pcSize(a.element()) * Math.max(a.length(), 0);
            case Struct s -> {
                long offset = 0;
                long align = 1;
                for (Field f : s.def().fields()) {
                    long fa = pcAlign(f.type());
                    offset = (offset + fa - 1) / fa * fa + pcSize(f.type());
                    align = Math.max(align, fa);
                }
                yield (offset + align - 1) / align * align;
            }
            default -> t.size();
        };
    }

    /** The alignment gcc gives the type on x86-64. */
    static long pcAlign(Type t) {
        return switch (t) {
            case Pointer p -> 8;
            case Array a -> pcAlign(a.element());
            case Struct s -> s.def().fields().stream().mapToLong(f -> pcAlign(f.type())).max().orElse(1);
            case Int i when i.enumDef() != null && i.enumDef().fixedUnderlyingType() -> Math.max(1, i.size());
            case Int i when i.enumDef() != null -> 4;
            case Int i -> Math.max(1, i.size());
            default -> Math.max(1, t.size());
        };
    }

    /** Size in bytes on the SNES. */
    int size();

    record Void() implements Type {
        @Override
        public int size() {
            return 0;
        }

        @Override
        public String toString() {
            return "void";
        }
    }

    /**
     * An integer type. {@code enumDef} is set for an enum type: the object then has the width
     * that holds all of its enumerators ({@link EnumDef#storage}), and its value is promoted to
     * the enum's type on the PC, unsigned int or int ({@link #promote}). {@code plainChar} marks
     * plain {@code char}, which is text: the front end lets a value of it only be copied and
     * compared with {@code ==} and {@code !=}, so that its signedness (signed on x86-64, unsigned
     * on ARM) never shows (docs/subset.md, ADR-6FM063YZ). For everything else, equality too, it is
     * {@code int8_t}, as on x86-64; an enum type is equal only to itself.
     */
    record Int(int bits, boolean signed, EnumDef enumDef, boolean plainChar) implements Type {
        public Int(int bits, boolean signed) {
            this(bits, signed, null, false);
        }

        public Int(int bits, boolean signed, EnumDef enumDef) {
            this(bits, signed, enumDef, false);
        }

        public Int(int bits, boolean signed, boolean plainChar) {
            this(bits, signed, null, plainChar);
        }

        @Override
        public boolean equals(Object o) {
            return o instanceof Int i && i.bits == bits && i.signed == signed && Objects.equals(i.enumDef, enumDef);
        }

        @Override
        public int hashCode() {
            return Objects.hash(bits, signed, enumDef);
        }

        @Override
        public int size() {
            return bits / 8;
        }

        public long min() {
            return signed ? -(1L << (bits - 1)) : 0;
        }

        public long max() {
            return signed ? (1L << (bits - 1)) - 1 : (1L << bits) - 1;
        }

        /** Wraps a value into this type, as a conversion to it does on the PC. */
        public long wrap(long v) {
            long mask = (1L << bits) - 1;
            long u = v & mask;
            return signed && u > max() ? u - (1L << bits) : u;
        }

        @Override
        public String toString() {
            return plainChar ? "char" : enumDef != null ? enumDef.toString() : (signed ? "int" : "uint") + bits + "_t";
        }
    }

    /**
     * A pointer: 4 bytes, the address in the low word, the bank in the third byte.
     * {@code volatileTarget}: it points to {@code volatile} memory (an I/O register), which an
     * optimizer must neither cache nor remove accesses to.
     */
    record Pointer(Type target, boolean volatileTarget) implements Type {
        public Pointer(Type target) {
            this(target, false);
        }

        @Override
        public int size() {
            return 4;
        }

        @Override
        public String toString() {
            return (volatileTarget ? "volatile " : "") + target + " *";
        }
    }

    /** An array; {@code length} is -1 while unknown ({@code extern uint8_t x[];}). */
    record Array(Type element, int length) implements Type {
        @Override
        public int size() {
            return element.size() * Math.max(length, 0);
        }

        @Override
        public String toString() {
            return element + "[" + (length < 0 ? "" : length) + "]";
        }
    }

    record Struct(StructDef def) implements Type {
        @Override
        public int size() {
            return def.size();
        }

        @Override
        public String toString() {
            return "struct " + def.name();
        }
    }

    /** One field of a struct, at a byte offset (dampf packs structs without padding). */
    record Field(String name, Type type, int offset) {}

    /**
     * A struct's fields. Filled in when the definition is complete. Two definitions are equal
     * if their fields are: the same struct defined in a header that several files include.
     */
    final class StructDef {
        private final String name;
        private final List<Field> fields = new ArrayList<>();
        private boolean complete;

        public StructDef(String name) {
            this.name = name;
        }

        public String name() {
            return name;
        }

        public List<Field> fields() {
            return fields;
        }

        public boolean complete() {
            return complete;
        }

        public void complete(List<Field> list) {
            fields.addAll(list);
            complete = true;
        }

        public Field field(String n) {
            return fields.stream().filter(f -> f.name().equals(n)).findFirst().orElse(null);
        }

        public int size() {
            return fields.isEmpty() ? 0 : fields.getLast().offset() + fields.getLast().type().size();
        }

        @Override
        public boolean equals(Object o) {
            if (!(o instanceof StructDef d) || !name.equals(d.name) || fields.size() != d.fields.size()) {
                return false;
            }
            for (int i = 0; i < fields.size(); i++) {
                Field a = fields.get(i);
                Field b = d.fields.get(i);
                // compare field types by name only: a struct can point to itself
                if (!a.name().equals(b.name()) || a.offset() != b.offset() || !a.type().toString().equals(b.type().toString())) {
                    return false;
                }
            }
            return true;
        }

        @Override
        public int hashCode() {
            return Objects.hash(name, fields.size());
        }
    }

    /**
     * An enum's enumerators. Two definitions are equal if their tags and enumerators are: the
     * same enum defined in a header that several files include. An enum object is stored in the
     * smallest of 8, 16 and 32 bits that holds all enumerators, unsigned if none is negative
     * (ADR-6FKZFDJ3); the checker allows only enumerators and values of the enum to be stored
     * into one, so it holds the value the PC's 4 bytes would.
     */
    final class EnumDef {
        private final String name;
        private final Map<String, Long> enumerators;
        private final long min;
        private final long max;
        private final Int storage;
        private final boolean fixedUnderlyingType;
        private String alias;

        /** {@code name}: the tag, or a name made from the position for an enum without one. */
        public EnumDef(String name, Map<String, Long> enumerators) {
            this(name, enumerators, null);
        }

        /**
         * {@code explicitStorage}: the underlying type if the enum was declared with one
         * (C23 {@code enum E : T { ... }}), else {@code null} and the storage is chosen as
         * the narrowest signed or unsigned type that holds every enumerator.
         */
        public EnumDef(String name, Map<String, Long> enumerators, Int explicitStorage) {
            this.name = name;
            this.enumerators = Map.copyOf(enumerators);
            min = enumerators.values().stream().mapToLong(Long::longValue).min().orElse(0);
            max = enumerators.values().stream().mapToLong(Long::longValue).max().orElse(0);
            if (explicitStorage != null) {
                storage = new Int(explicitStorage.bits(), explicitStorage.signed(), this);
                fixedUnderlyingType = true;
            } else {
                int bits = min >= 0 ? (max <= 0xFF ? 8 : max <= 0xFFFF ? 16 : 32)
                        : (min >= -0x80 && max <= 0x7F ? 8 : min >= -0x8000 && max <= 0x7FFF ? 16 : 32);
                storage = new Int(bits, min < 0, this);
                fixedUnderlyingType = false;
            }
        }

        /** True if the enum was declared with a C23 underlying type (dampf and gcc agree on the size). */
        public boolean fixedUnderlyingType() {
            return fixedUnderlyingType;
        }

        public String name() {
            return name;
        }

        /** The type of an object of this enum. */
        public Int storage() {
            return storage;
        }

        /** The enum's type on the PC (gcc): unsigned int if no enumerator is negative, else int. */
        public Int valueType() {
            return min < 0 ? I32 : U32;
        }

        public long min() {
            return min;
        }

        public long max() {
            return max;
        }

        public boolean hasValue(long v) {
            return enumerators.containsValue(v);
        }

        /** The name of a typedef for an enum without a tag, for messages. */
        public void alias(String typedefName) {
            if (alias == null) {
                alias = typedefName;
            }
        }

        @Override
        public boolean equals(Object o) {
            return o instanceof EnumDef d && name.equals(d.name) && enumerators.equals(d.enumerators);
        }

        @Override
        public int hashCode() {
            return Objects.hash(name, enumerators);
        }

        @Override
        public String toString() {
            return name.startsWith("<") && alias != null ? alias : "enum " + name;
        }
    }

    Void VOID = new Void();
    Int I8 = new Int(8, true);
    /** Plain {@code char}: {@link #I8} for the code generators, text for the front end. */
    Int CHAR = new Int(8, true, true);
    Int U8 = new Int(8, false);
    Int I16 = new Int(16, true);
    Int U16 = new Int(16, false);
    /** C's {@code int}: the type of integer constants and the target of the integer promotions. */
    Int I32 = new Int(32, true);
    Int U32 = new Int(32, false);
    /** {@code size_t}. It is 64 bit on the PC; sizes and indexes in game code fit 32 bits. */
    Int SIZE = U32;

    /**
     * The integer promotions: everything narrower than int becomes int; an enum value becomes
     * the enum's type on the PC, whatever the width of its object.
     */
    static Int promote(Int t) {
        if (t.enumDef() != null) {
            return t.enumDef().valueType();
        }
        return t.bits() < 32 ? I32 : t;
    }

    /** The usual arithmetic conversions for two operands (there is no type wider than 32 bit). */
    static Int common(Int a, Int b) {
        Int pa = promote(a);
        Int pb = promote(b);
        return !pa.signed() || !pb.signed() ? U32 : I32;
    }

    static boolean isScalar(Type t) {
        return t instanceof Int || t instanceof Pointer;
    }
}
