# Benchmarks

Simulated time advanced per second of wall-clock time while stepping a circuit live (open-ended transient, no output). Higher is faster; the interactive editor needs 1 s per second to run in real time. The last column counts sparse LU factorizations during the timed run: full (new pivot order), numeric (pivot order reused) and re-pivot (a numeric refactor rejected for a small pivot, then redone in full).

Measured with `scripts/bench.sh 2` on: Apple M4, rustc 1.96.0 (ac68faa20 2026-05-25), node v20.18.1. Each circuit is warmed up for 0.2 s, then timed for 2 s. Numbers depend on the machine; rerun the script to reproduce.

## Native (release build)

| circuit | simulated time per wall second | internal steps per second | LU full / numeric / re-pivot |
|---|---|---|---|
| astable_multivibrator | 197.10 ms | 1.013e6 | 0 / 8132286 / 0 |
| ce_amplifier | 3.53 s | 1.766e6 | 0 / 8833679 / 0 |
| cmos_inverter | 24.56 us | 2.462e6 | 0 / 10036255 / 0 |
| halfwave_rectifier | 749.79 ms | 3.749e6 | 0 / 16891351 / 0 |
| rc_charge | 129.89 s | 6.871e6 | 0 / 27487030 / 0 |
| ring_oscillator | 5.92 us | 5.920e5 | 0 / 3802262 / 0 |
| rlc_ringing | 827.52 ms | 4.153e6 | 0 / 16614950 / 0 |
| sallen_key_lowpass | 11.92 s | 2.383e6 | 0 / 9534000 / 0 |

## WebAssembly (release build, Node)

| circuit | simulated time per wall second |
|---|---|
| astable_multivibrator | 97.13 ms |
| ce_amplifier | 1.88 s |
| cmos_inverter | 13.96 us |
| halfwave_rectifier | 402.78 ms |
| rc_charge | 68.29 s |
| ring_oscillator | 3.35 us |
| rlc_ringing | 523.77 ms |
| sallen_key_lowpass | 8.39 s |
