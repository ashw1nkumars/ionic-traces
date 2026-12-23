# Benchmarks

Simulated time advanced per second of wall-clock time while stepping a circuit live (open-ended transient, no output). Higher is faster; the interactive editor needs 1 s per second to run in real time.

Measured with `scripts/bench.sh 2` on: Apple M4, rustc 1.96.0 (ac68faa20 2026-05-25), node v20.18.1. Each circuit is warmed up for 0.2 s, then timed for 2 s. Numbers depend on the machine; rerun the script to reproduce.

## Native (release build)

| circuit | simulated time per wall second | internal steps per second |
|---|---|---|
| astable_multivibrator | 49.22 ms | 2.531e5 |
| ce_amplifier | 903.97 ms | 4.520e5 |
| cmos_inverter | 5.39 us | 5.406e5 |
| halfwave_rectifier | 119.55 ms | 5.977e5 |
| rc_charge | 21.79 s | 1.151e6 |
| ring_oscillator | 986.57 ns | 9.866e4 |
| rlc_ringing | 157.62 ms | 7.898e5 |
| sallen_key_lowpass | 2.52 s | 5.034e5 |

## WebAssembly (release build, Node)

| circuit | simulated time per wall second |
|---|---|
| astable_multivibrator | 10.50 ms |
| ce_amplifier | 276.95 ms |
| cmos_inverter | 2.46 us |
| halfwave_rectifier | 104.20 ms |
| rc_charge | 14.70 s |
| ring_oscillator | 364.92 ns |
| rlc_ringing | 109.78 ms |
| sallen_key_lowpass | 1.83 s |
