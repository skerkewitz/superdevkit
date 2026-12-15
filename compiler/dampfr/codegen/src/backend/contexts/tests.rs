//! The places of the contexts are those Java's `ContextAreas` gives (`InterruptContextsTest`).

use dampfr_mir::pass_limit::PassLimit;
use super::*;
use crate::backend::mir_codegen::emit_module_functions;
use crate::lir::{LFunction, LOperand, Width};
use crate::target::master_cycles::Code;
use dampfr_frontend::collections::HashMap;
use Interrupt::{IRQ, NMI};

#[test]
fn each_context_takes_whole_pages_under_the_stack() {
    let of = |frames: &[(Interrupt, i32)]| pages(&frames.iter().copied().collect()).unwrap();
    assert_eq!(of(&[(NMI, 0), (IRQ, 0xE0)]), Pages::from([(NMI, 0x1D00), (IRQ, 0x1C00)]));
    assert_eq!(of(&[(IRQ, 0xE1)]), Pages::from([(IRQ, 0x1C00)]));
    assert_eq!(of(&[(NMI, 0x100), (IRQ, 0)]), Pages::from([(NMI, 0x1C00), (IRQ, 0x1B00)]));
    assert_eq!(main_end(&Pages::new()), snes::STACK);
    assert_eq!(describe(&of(&[(NMI, 0), (IRQ, 0)])), "$1C00-$1DFF (NMI $1D00, IRQ $1C00)");
}

#[test]
fn a_contexts_frames_may_not_reach_the_first_page() {
    let most = snes::STACK - snes::FRAME_START - snes::DIRECT_PAGE;
    assert_eq!(pages(&BTreeMap::from([(IRQ, most)])), Ok(Pages::from([(IRQ, snes::DIRECT_PAGE)])));
    assert_eq!(pages(&BTreeMap::from([(IRQ, most + 1)])),
        Err("the frames of the IRQ context need 7393 bytes, more than low RAM has".to_string()));
}

fn program(src: &str) -> (Module, Contexts) {
    let tokens = dampfr_frontend::lex::lex(src, std::sync::Arc::new("t.c".to_string())).unwrap_or_else(|e| panic!("lex: {}", e.msg));
    let mut program = dampfr_frontend::parse::parse(tokens).unwrap_or_else(|e| panic!("parse: {}", e.msg));
    dampfr_frontend::check::check(&mut program).unwrap_or_else(|e| panic!("check: {}", e.msg));
    let contexts = dampfr_mir::context_copies::run(&mut program, "test_main").expect("not refused");
    (dampfr_mir::lower::lower(&program), contexts)
}

/// Every place a function's operands name, as the CPU reaches it: what is written with the direct
/// page register lies in the context's page, what is absolute in the area of the symbol.
fn bytes_named(f: &LFunction, context: Option<Interrupt>, pages: &Pages) -> Vec<(i32, String)> {
    let page = |symbol: &str| match symbol {
        "dampf_frame" => 0,
        "dampf_frame_nmi" => pages[&NMI],
        "dampf_frame_irq" => pages[&IRQ],
        other => panic!("no frame symbol: {other}"),
    };
    let mut out = Vec::new();
    for i in f.instrs() {
        match i.op() {
            Some(LOperand::Mem(m)) if m.frame() => {
                let by_register = m.width == Width::Dp || m.indirect;
                let base = if by_register { context.map_or(0, |c| pages[&c]) } else { page(&m.base) };
                assert!(!by_register || m.base == FRAME, "{}", m.text());
                out.push((base + snes::FRAME_START + m.offset, m.text()));
            }
            Some(LOperand::Imm(k)) if k.expr.contains(FRAME) => {
                let inner = k.expr.strip_prefix(".loword(").and_then(|e| e.strip_suffix(')')).expect("the address of a frame place");
                let (symbol, offset) = inner.split_once('+').expect("with its offset");
                out.push((page(symbol) + snes::FRAME_START + offset.parse::<i32>().unwrap(), k.expr.clone()));
            }
            _ => {}
        }
    }
    out
}

/// A handler interrupts the main code anywhere: no place its context names may be one of another
/// context, of the main code, or of the scratch registers; and its code never uses the multiplier,
/// in which the main code may have a product.
///
/// `optimised`: as dampf compiles. Without the optimizer nothing is inlined, and more of the frames
/// lies beyond the direct page.
fn check_apart(src: &str, optimised: bool) -> Vec<LFunction> {
    let (mut module, contexts) = program(src);
    if optimised {
        let roots: Vec<&str> = std::iter::once("_test_main").chain(contexts.handlers.values().map(String::as_str)).collect();
        dampfr_mir::reachable::run(&mut module, &roots);
        dampfr_mir::optimizer::run(&mut module);
    }
    let emitted = emit_module_functions(&module, &Code::fast(), &contexts, &HashMap::default(), &PassLimit::none()).expect("compiles");
    let mut above = snes::STACK;
    let mut areas = BTreeMap::new();
    for (c, page) in &emitted.pages {
        areas.insert(Some(*c), page + snes::FRAME_START..above);
        above = *page;
    }
    areas.insert(None, snes::FRAME_START..above);
    for f in emitted.functions.iter().flatten() {
        let context = contexts.of.get(f.name()).copied();
        for (at, operand) in bytes_named(f, context, &emitted.pages) {
            assert!(areas[&context].contains(&at), "{} ({context:?}) names {operand}, ${at:04X}, outside {:X?}", f.name(), areas[&context]);
        }
        for i in f.instrs() {
            let operand = i.operand.as_deref().unwrap_or("");
            let multiplier = ["4202", "4203", "4216"].iter().any(|r| operand.ends_with(r)) || matches!(operand, "dampf_mul16" | "dampf_mul32");
            assert!(context.is_none() || !multiplier, "{} ({context:?}) has {} {operand}", f.name(), i.mnemonic);
        }
    }
    emitted.functions.into_iter().flatten().collect()
}

fn text(f: &LFunction) -> String {
    f.instrs().iter().map(|i| format!("{} {}", i.mnemonic, i.operand.as_deref().unwrap_or(""))).collect::<Vec<_>>().join("\n")
}

const SHARED: &str = "
uint16_t g[4];
uint32_t h;
static uint32_t scale(const uint16_t *p, uint16_t k) {
    return (uint32_t)p[k] * p[0] + (uint16_t)((uint16_t)(uint8_t)p[1] * (uint8_t)k);
}
static uint32_t sum(uint16_t seed) {
    uint16_t t[150]; uint16_t i; uint32_t s = seed;
    for (i = 0; i < 150; i++) { t[i] = (uint16_t)(seed + i); }
    for (i = 0; i < 150; i++) { s += scale(t, (uint16_t)(i & 63u)); }
    return s;
}
[[dampf::interrupt(irq)]] void on_irq(void) { h = sum(g[0]); }
[[dampf::interrupt(nmi)]] void on_nmi(void) { uint16_t v[2]; v[0] = g[1]; v[1] = 3; h = scale(v, 1); }
void test_main(void) { h = sum(1) + scale(g, 2); }
";

#[test]
fn no_context_names_a_place_of_another_or_the_multiplier() {
    let functions = check_apart(SHARED, false);
    let names: Vec<&str> = functions.iter().map(|f| f.name()).collect();
    assert_eq!(names, ["_scale", "_sum", "_on_irq", "_on_nmi", "_test_main", "__nmi_scale", "__irq_sum", "__irq_scale"]);
    let text = |name: &str| text(functions.iter().find(|f| f.name() == name).unwrap());
    // the same C in two contexts: the array beyond the direct page, and the multiplications
    assert!(text("_sum").contains("dampf_frame+") && !text("_sum").contains("dampf_frame_"));
    assert!(text("__irq_sum").contains("a:dampf_frame_irq+") && text("__irq_sum").contains(".loword(dampf_frame_irq+"));
    assert!(text("_scale").contains("jsl dampf_mul32\n") && !text("_scale").contains("_soft"));
    assert!(text("__irq_scale").contains("jsl dampf_mul32_soft") && text("__nmi_scale").contains("jsl dampf_mul32_soft"));
}

#[test]
fn optimised_contexts_stay_apart_as_well() {
    let functions = check_apart(SHARED, true);
    let has = |operand: &str| functions.iter().map(text).any(|t| t.contains(operand));
    // the product of two bytes: the CPU's multiplier in the main code, in software in a handler
    assert!(has("4203") && has("dampf_mul16_soft"));
}

#[test]
fn a_call_into_another_context_is_refused() {
    let (module, mut contexts) = program(SHARED);
    contexts.of.insert("__irq_scale".to_string(), NMI);
    match emit_module_functions(&module, &Code::fast(), &contexts, &HashMap::default(), &PassLimit::none()) {
        Err(e) => assert_eq!(e.to_string(), "__irq_sum (IRQ) calls __irq_scale of another context"),
        Ok(_) => panic!("compiled"),
    }
}

#[test]
fn the_program_exports_its_handlers_and_their_pages() {
    let (_, contexts) = program(SHARED);
    let pages = Pages::from([(NMI, 0x1D00), (IRQ, 0x1B00)]);
    assert_eq!(frame_equates(&pages), "dampf_frame_nmi = $1D20\ndampf_frame_irq = $1B20\n");
    assert_eq!(handler_exports(&contexts, &pages), "        .export dampf_nmi_handler, dampf_nmi_dp
dampf_nmi_handler = _on_nmi             ; the runtime's NMI entry calls this
dampf_nmi_dp = $1D00                   ; with the direct page here

        .export dampf_irq_handler, dampf_irq_dp
dampf_irq_handler = _on_irq             ; the runtime's IRQ entry calls this
dampf_irq_dp = $1B00                   ; with the direct page here

");
}
