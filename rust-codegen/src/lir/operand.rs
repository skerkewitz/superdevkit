//! Typed LIR operand — Rust port of `dampf.lir.LOperand` (ADR-6F8NBFAQ).
//!
//! Lets a pass ask of an instruction's operand what it needs (does it read a frame place,
//! which one, is it indexed) without parsing text each time. [`LOperand::text`] produces
//! the ca65 text, [`LOperand::parse`] reads it back; for every operand dampf writes the two
//! agree. Anything else stays [`Raw`](LOperand::Raw).

/// The symbol every frame place is written with.
pub const FRAME: &str = "dampf_frame";

/// The accumulator addressing mode written as `"a"` (e.g. `asl a`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Acc;

/// Whose a frame place is: word `word` of a MIR value (or a callee's parameter), the incoming
/// place of a φ (`incoming = true`), or byte `word` of a frame slot. `key` identifies the MIR
/// object; two owners are equal iff `key`, `incoming` and `word` match exactly. Not part of
/// `LOperand` equality (two memory places at the same address are the same operand).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Owner {
    pub key: String,
    pub incoming: bool,
    pub word: i32,
}

/// Addressing-size prefix of a memory operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Width {
    None,
    /// `z:` — direct page.
    Dp,
    /// `a:` — absolute.
    Abs,
    /// `f:` — long.
    Long,
}

impl Width {
    pub fn prefix(self) -> &'static str {
        match self {
            Width::None => "",
            Width::Dp => "z:",
            Width::Abs => "a:",
            Width::Long => "f:",
        }
    }
}

/// Index register suffix of a memory operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Index {
    None,
    X,
    Y,
}

impl Index {
    pub fn suffix(self) -> &'static str {
        match self {
            Index::None => "",
            Index::X => ",x",
            Index::Y => ",y",
        }
    }
}

/// `#expr` — an immediate.
#[derive(Debug, Clone)]
pub struct Imm {
    pub expr: String,
    pub owner: Option<Owner>,
}

impl Imm {
    pub fn new(expr: impl Into<String>) -> Self {
        Self { expr: expr.into(), owner: None }
    }

    pub fn text(&self) -> String {
        format!("#{}", self.expr)
    }

    /// Value if the immediate is `$XXXX`; `None` for an expression.
    pub fn value(&self) -> Option<u64> {
        if self.expr.starts_with('$') && self.expr.len() > 1 {
            u64::from_str_radix(&self.expr[1..], 16).ok()
        } else {
            None
        }
    }
}

impl PartialEq for Imm {
    fn eq(&self, other: &Self) -> bool { self.expr == other.expr }
}
impl Eq for Imm {}
impl std::hash::Hash for Imm {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) { self.expr.hash(h); }
}

/// A memory operand: `[f:]base[+offset][,x|,y]` or indirect `[base+offset],y`.
///
/// Frame places use the base [`FRAME`] with their byte offset, written with the `+0` even for
/// offset zero. `owner` is not part of equality.
#[derive(Debug, Clone)]
pub struct Mem {
    pub width: Width,
    pub base: String,
    pub offset: i32,
    pub index: Index,
    pub indirect: bool,
    pub owner: Option<Owner>,
}

impl Mem {
    pub fn new(width: Width, base: impl Into<String>, offset: i32, index: Index, indirect: bool) -> Self {
        Self { width, base: base.into(), offset, index, indirect, owner: None }
    }

    /// The same operand with an owner.
    pub fn owned(mut self, owner: Owner) -> Self { self.owner = Some(owner); self }

    /// The same operand k bytes further on.
    pub fn plus(&self, k: i32) -> Self {
        let owner = self.owner.as_ref().map(|o| Owner { key: o.key.clone(), incoming: o.incoming, word: o.word + k });
        Self { width: self.width, base: self.base.clone(), offset: self.offset + k, index: self.index, indirect: self.indirect, owner }
    }

    /// The same address indexed by another register.
    pub fn indexed(&self, by: Index) -> Self {
        Self { index: by, ..self.clone() }
    }

    /// Whether the base is [`FRAME`] (or an interrupt context's absolute one `dampf_frame_*`).
    pub fn frame(&self) -> bool {
        self.base == FRAME || self.base.starts_with(&format!("{FRAME}_"))
    }

    /// The direct frame place this operand is, or -1 if it is not directly a frame place.
    pub fn frame_offset(&self) -> i32 {
        if self.frame() && self.index == Index::None && !self.indirect {
            self.offset
        } else {
            -1
        }
    }

    pub fn text(&self) -> String {
        let place = if self.offset != 0 || self.frame() {
            format!("{}+{}", self.base, self.offset)
        } else {
            self.base.clone()
        };
        if self.indirect {
            format!("[{}]{}", place, self.index.suffix())
        } else {
            format!("{}{}{}", self.width.prefix(), place, self.index.suffix())
        }
    }
}

impl PartialEq for Mem {
    fn eq(&self, other: &Self) -> bool {
        self.width == other.width
            && self.base == other.base
            && self.offset == other.offset
            && self.index == other.index
            && self.indirect == other.indirect
    }
}
impl Eq for Mem {}
impl std::hash::Hash for Mem {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.width.hash(h);
        self.base.hash(h);
        self.offset.hash(h);
        self.index.hash(h);
        self.indirect.hash(h);
    }
}

/// A branch, jump or call target — a label.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Label {
    pub name: String,
}

impl Label {
    pub fn new(name: impl Into<String>) -> Self { Self { name: name.into() } }
    pub fn text(&self) -> String { self.name.clone() }
}

/// An operand that does not fit a typed form; its ca65 text verbatim.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Raw {
    pub text: String,
}

/// The operand of an LIR instruction (ADR-6F8NBFAQ).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LOperand {
    Acc(Acc),
    Imm(Imm),
    Mem(Mem),
    Label(Label),
    Raw(Raw),
}

impl LOperand {
    /// Parse the operand text ca65 writes next to `mnemonic`. The parser falls back to [`Raw`] for
    /// anything that does not round-trip through `text()`.
    pub fn parse(mnemonic: &str, text: &str) -> LOperand {
        let parsed = Self::parse_inner(mnemonic, text);
        if parsed.text() == text { parsed } else { LOperand::Raw(Raw { text: text.to_string() }) }
    }

    fn parse_inner(mnemonic: &str, text: &str) -> LOperand {
        if text == "a" {
            return LOperand::Acc(Acc);
        }
        if let Some(rest) = text.strip_prefix('#') {
            return LOperand::Imm(Imm::new(rest));
        }
        if is_branch_or_jump(mnemonic) && !text.starts_with('(') && !text.starts_with('[') {
            return LOperand::Label(Label::new(text));
        }
        if let Some(mem) = parse_mem(text) {
            return LOperand::Mem(mem);
        }
        if let Some(mem) = parse_indirect(text) {
            return LOperand::Mem(mem);
        }
        LOperand::Raw(Raw { text: text.to_string() })
    }

    pub fn text(&self) -> String {
        match self {
            LOperand::Acc(_) => "a".to_string(),
            LOperand::Imm(i) => i.text(),
            LOperand::Mem(m) => m.text(),
            LOperand::Label(l) => l.text(),
            LOperand::Raw(r) => r.text.clone(),
        }
    }

    pub fn as_mem(&self) -> Option<&Mem> {
        if let LOperand::Mem(m) = self { Some(m) } else { None }
    }

    pub fn as_imm(&self) -> Option<&Imm> {
        if let LOperand::Imm(i) = self { Some(i) } else { None }
    }

    pub fn as_label(&self) -> Option<&Label> {
        if let LOperand::Label(l) = self { Some(l) } else { None }
    }
}

fn is_branch_or_jump(mnemonic: &str) -> bool {
    matches!(mnemonic,
        "bra" | "brl" | "beq" | "bne" | "bcc" | "bcs" | "bmi" | "bpl" | "bvc" | "bvs"
        | "jmp" | "jml" | "jsl" | "jsr")
}

fn parse_mem(text: &str) -> Option<Mem> {
    let bytes = text.as_bytes();
    let mut i = 0;
    let width = if bytes.len() >= 2 && bytes[1] == b':' {
        match bytes[0] {
            b'z' => { i = 2; Width::Dp }
            b'a' => { i = 2; Width::Abs }
            b'f' => { i = 2; Width::Long }
            _ => Width::None,
        }
    } else {
        Width::None
    };

    let sym_start = i;
    if !byte_is_sym_start(bytes.get(i)?) {
        return None;
    }
    i += 1;
    while i < bytes.len() && byte_is_sym_cont(bytes[i]) {
        i += 1;
    }
    let sym = &text[sym_start..i];

    let mut offset: i32 = 0;
    if i < bytes.len() && bytes[i] == b'+' {
        i += 1;
        let d_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == d_start {
            return None;
        }
        offset = text[d_start..i].parse().ok()?;
    }

    let index = if i < bytes.len() {
        let rest = &text[i..];
        if rest == ",x" { Index::X }
        else if rest == ",y" { Index::Y }
        else { return None; }
    } else {
        Index::None
    };

    Some(Mem { width, base: sym.to_string(), offset, index, indirect: false, owner: None })
}

fn parse_indirect(text: &str) -> Option<Mem> {
    let rest = text.strip_prefix('[')?;
    let end = rest.find(']')?;
    let inner = &rest[..end];
    let tail = &rest[end + 1..];

    let bytes = inner.as_bytes();
    if !byte_is_sym_start(bytes.first()?) {
        return None;
    }
    let mut i = 1;
    while i < bytes.len() && byte_is_sym_cont(bytes[i]) {
        i += 1;
    }
    let sym = &inner[..i];
    let mut offset: i32 = 0;
    if i < bytes.len() && bytes[i] == b'+' {
        i += 1;
        let d_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == d_start { return None; }
        offset = inner[d_start..i].parse().ok()?;
    }
    if i != bytes.len() {
        return None;
    }

    let index = if tail.is_empty() { Index::None }
        else if tail == ",y" { Index::Y }
        else { return None; };

    Some(Mem { width: Width::None, base: sym.to_string(), offset, index, indirect: true, owner: None })
}

fn byte_is_sym_start(b: &u8) -> bool {
    matches!(b, b'A'..=b'Z' | b'a'..=b'z' | b'_' | b'$')
}

fn byte_is_sym_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(mn: &str, t: &str) -> LOperand { LOperand::parse(mn, t) }

    #[test]
    fn parse_acc_imm() {
        assert_eq!(p("asl", "a"), LOperand::Acc(Acc));
        assert_eq!(p("lda", "#$0010"), LOperand::Imm(Imm::new("$0010")));
    }

    #[test]
    fn parse_mem_direct_absolute_long() {
        assert_eq!(p("lda", "z:dampf_frame+0").as_mem().unwrap().width, Width::Dp);
        assert_eq!(p("lda", "a:_g").as_mem().unwrap().width, Width::Abs);
        assert_eq!(p("lda", "f:_g").as_mem().unwrap().width, Width::Long);
        assert_eq!(p("lda", "_g").as_mem().unwrap().width, Width::None);
    }

    #[test]
    fn parse_mem_with_offset_and_index() {
        let m = p("lda", "z:dampf_frame+4,x");
        let mem = m.as_mem().unwrap();
        assert_eq!(mem.base, "dampf_frame");
        assert_eq!(mem.offset, 4);
        assert_eq!(mem.index, Index::X);
        assert!(mem.frame());
        assert_eq!(mem.frame_offset(), -1); // indexed, not a direct frame place
    }

    #[test]
    fn parse_indirect_with_y() {
        let m = p("lda", "[dampf_ptr],y");
        let mem = m.as_mem().unwrap();
        assert_eq!(mem.base, "dampf_ptr");
        assert_eq!(mem.offset, 0);
        assert_eq!(mem.index, Index::Y);
        assert!(mem.indirect);
    }

    #[test]
    fn parse_label_for_branches() {
        assert_eq!(p("bne", "@L0"), LOperand::Label(Label::new("@L0")));
        assert_eq!(p("jsl", "dampf_mul16"), LOperand::Label(Label::new("dampf_mul16")));
    }

    #[test]
    fn roundtrip_text() {
        for (mn, t) in [
            ("lda", "a"),
            ("lda", "#$0010"),
            ("lda", "_g"),
            ("lda", "z:dampf_frame+0"),
            ("lda", "a:_g"),
            ("lda", "f:_g"),
            ("lda", "z:dampf_frame+4,x"),
            ("lda", "_t,y"),
            ("sta", "[dampf_ptr],y"),
            ("bne", "@L0"),
        ] {
            let op = LOperand::parse(mn, t);
            assert_eq!(op.text(), t, "mn={mn} t={t}");
        }
    }

    #[test]
    fn frame_offset_direct_only() {
        let direct = Mem::new(Width::Dp, "dampf_frame", 2, Index::None, false);
        assert_eq!(direct.frame_offset(), 2);
        let indexed = Mem::new(Width::Dp, "dampf_frame", 2, Index::X, false);
        assert_eq!(indexed.frame_offset(), -1);
    }

    #[test]
    fn mem_plus_moves_owner_word() {
        let m = Mem::new(Width::Dp, "dampf_frame", 0, Index::None, false)
            .owned(Owner { key: "v".to_string(), incoming: false, word: 0 });
        let m2 = m.plus(2);
        assert_eq!(m2.offset, 2);
        assert_eq!(m2.owner.as_ref().unwrap().word, 2);
    }

    #[test]
    fn imm_value() {
        assert_eq!(Imm::new("$00FF").value(), Some(0x00FF));
        assert_eq!(Imm::new(".loword(_x)").value(), None);
    }

    #[test]
    fn eq_ignores_owner() {
        let a = Mem::new(Width::Dp, "dampf_frame", 0, Index::None, false);
        let b = a.clone().owned(Owner { key: "k".to_string(), incoming: false, word: 0 });
        assert_eq!(a, b);
    }

    #[test]
    fn unparseable_is_raw() {
        let op = LOperand::parse("jmp", "(.loword(table),x)");
        match op {
            LOperand::Raw(r) => assert_eq!(r.text, "(.loword(table),x)"),
            other => panic!("expected Raw, got {other:?}"),
        }
    }
}
