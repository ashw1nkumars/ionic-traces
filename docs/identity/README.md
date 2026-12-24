# Identity reel

`reel.svg` is the motion identity of ionic-traces: 11 scenes in 27.9 seconds, looping. It is drawn
in code (SVG and CSS, no video, no script), so GitHub plays it inline. `reel.mp4` is the same reel
at 1920x1080 and 30 fps for sharing, `reel-2560.mp4` the same again at 2560x1440 for large and
Retina screens, and `poster.png` is its closing frame. With reduced motion turned on, the SVG shows
the closing frame as a still.

Scenes:
1. Wordmark: the ohm mark types on.
2. Lockups on paper and on ink.
3. The solve chain: netlist parser, modified nodal analysis, sparse LU, Newton-Raphson, DC / transient / AC.
4. Live schematic of `examples/rc_charge.cir`: wires take the color of their voltage, dots follow the current.
5. Sparse LU: an illustrative 12 x 12 pattern fills in, pivots in yellow, fill-in outlined.
6. Scope: v(in) and the analytic RC response of `examples/rc_charge.cir` over its 20 ms `.tran`.
7. Verified against ngspice: the pass table and a scroll of circuit names.
8. CLI commands and editor keys.
9. Measured speed.
10. Spec sheet.
11. Lockup with the tagline.

Every figure in the reel comes from this repository: the netlist `examples/rc_charge.cir`
(1k, 1u, 0 to 5 V pulse, `.tran 20u 20m`), `verification/REPORT.md` (56 of 56, per-analysis
counts, circuit names, ngspice 47), `README.md` (274 vectors, 89 Rust and 53 web tests, commands,
editor keys, crate names), `docs/BENCHMARKS.md` (129.89 s for rc_charge, native) and
`web/src/tokens.css` (the voltage color ramp). The LU pattern is illustrative, and the scope curve
is the analytic RC solution with tau = R1 C1 = 1 ms, not simulator output; both are labeled in the reel.

Type is Geist Mono (SIL Open Font License 1.1), converted to outlines.
