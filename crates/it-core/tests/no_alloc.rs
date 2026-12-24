//! The per-step path must not allocate once the simulation is set up.
//! The warm-up runs a few source periods so the solver's re-pivot buffers
//! have reached the size the circuit needs.
//!
//! Allocations are counted per thread: the test harness runs these tests in
//! parallel threads, and a single shared counter also counted the other
//! tests' set-up, which made them fail now and then in CI.

use it_core::live::Live;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    // `const` and a `Cell` with no destructor: safe to touch from inside the
    // allocator, and it never allocates itself.
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
}

fn bump() {
    // `try_with`: the thread may be tearing down its locals.
    let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
}

fn allocations_so_far() -> usize {
    ALLOCS.with(|c| c.get())
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        bump();
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        bump();
        System.realloc(p, l, n)
    }
}

#[global_allocator]
static A: Counting = Counting;

fn allocations_while_stepping(netlist: &str, warmup: f64, run: f64) -> usize {
    let mut s = Live::new(netlist, 0.0).unwrap();
    s.advance(warmup, usize::MAX).unwrap();
    let before = allocations_so_far();
    let adv = s.advance(run, usize::MAX).unwrap();
    assert!(adv > 0.0);
    allocations_so_far() - before
}

#[test]
fn rc_circuit_steps_without_allocating() {
    let n = "rc\nV1 in 0 SIN(0 5 1k)\nR1 in out 1k\nC1 out 0 1u\nL1 out x 1m\nR2 x 0 100\n";
    assert_eq!(allocations_while_stepping(n, 2e-3, 5e-3), 0);
}

#[test]
fn rectifier_steps_without_allocating() {
    let n = "rect\nV1 in 0 SIN(0 5 1k)\nD1 in out dm\nC1 out 0 4.7u\nRL out 0 2.2k\n.model dm D(IS=1e-14 CJO=2p TT=5n)\n";
    assert_eq!(allocations_while_stepping(n, 12e-3, 5e-3), 0);
}

#[test]
fn amplifier_steps_without_allocating() {
    let n = "ce\nVcc vcc 0 12\nVin in 0 SIN(0 0.02 5k)\nCin in b 10u\nR1 vcc b 47k\nR2 b 0 10k\nRc vcc c 2.2k\nRe e 0 1k\nQ1 c b e qn\nM1 c2 c 0 0 nm W=10u L=1u\nRd vcc c2 10k\n.model qn NPN(IS=2e-15 BF=150 CJE=5p)\n.model nm NMOS(VTO=0.7 KP=100u CGSO=1n)\n";
    assert_eq!(allocations_while_stepping(n, 4e-3, 2e-3), 0);
}
