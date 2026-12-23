# Verification report

`ionic verify verification/circuits` ran 56 netlists (56 analyses) through ionic-traces and `ngspice-47` and compared every node voltage and branch current ngspice saved.

**56 of 56 analyses pass.**

| Analysis | Passed | Total |
|---|---|---|
| op | 22 | 22 |
| dc | 6 | 6 |
| tran | 16 | 16 |
| ac | 12 | 12 |
| all | 56 | 56 |

## Tolerances

- DC and operating point: 0.1% of the larger value, or 1e-6 V (1e-9 A for currents).
- Transient: 1e-3 V (1e-6 A for currents) or 1% of the ngspice signal's range, on the merged time grid of both simulators with linear interpolation.
- AC: magnitude within 0.1 dB and phase within 1 degree, at ngspice's frequency points.
- Oscillators: frequency within 2% and peak-to-peak amplitude within 5% (5th to 95th percentile, second half of the run). Point-by-point comparison is meaningless for an oscillator because a tiny frequency difference accumulates into a large phase error.
- "Worst error / tolerance" is the largest ratio over all points of a vector; a vector passes at 1.0 or below.

## Results

| Circuit | Analysis | Vectors | Points | Worst error / tolerance | Result |
|---|---|---|---|---|---|
| ac_ce_amp | ac | 8 | 161 | 0.219 (v(e)) | pass |
| ac_diffpair | ac | 11 | 121 | 0.125 (i(vin)) | pass |
| ac_integrator | ac | 5 | 151 | 0.000 (v(inv)) | pass |
| ac_lc_tank | ac | 2 | 301 | 0.000 (v(a)) | pass |
| ac_mos_cs | ac | 8 | 141 | 0.000 (v(gg)) | pass |
| ac_rc_highpass | ac | 3 | 101 | 0.000 (i(v1)) | pass |
| ac_rc_lowpass | ac | 3 | 101 | 0.000 (v(out)) | pass |
| ac_rlc_bandpass | ac | 5 | 121 | 0.000 (v(out)) | pass |
| ac_sallen_key_hp | ac | 6 | 161 | 0.000 (i(e1)) | pass |
| ac_sallen_key_lp | ac | 6 | 161 | 0.000 (i(e1)) | pass |
| ac_twin_t | ac | 5 | 151 | 0.000 (v(out)) | pass |
| ac_varactor | ac | 6 | 231 | 0.000 (i(vb)) | pass |
| bjt_ce_op | op | 5 | 1 | 0.005 (v(e)) | pass |
| bjt_ce_tran | tran | 8 | 1010 | 0.121 (i(vin)) | pass |
| bjt_diffpair | dc | 11 | 41 | 0.023 (v(e)) | pass |
| bjt_mirror | op | 4 | 1 | 0.000 (v(ref)) | pass |
| bjt_output_curve | dc | 3 | 101 | 0.583 (v(b)) | pass |
| bjt_pnp_op | op | 4 | 1 | 0.000 (v(e)) | pass |
| dio_bridge_ac | tran | 5 | 32004 | 0.014 (i(v1)) | pass |
| dio_bridge_dc | op | 5 | 1 | 0.001 (v(outn)) | pass |
| dio_clipper_dc | dc | 5 | 121 | 0.880 (i(v1)) | pass |
| dio_clipper_tran | tran | 7 | 1210 | 0.320 (i(vc)) | pass |
| dio_forward | op | 3 | 1 | 0.000 (i(v1)) | pass |
| dio_halfwave | tran | 3 | 50004 | 0.013 (i(v1)) | pass |
| dio_iv_sweep | dc | 3 | 141 | 0.858 (i(v1)) | pass |
| dio_series_rs | op | 3 | 1 | 0.003 (v(a)) | pass |
| lin_cccs | op | 5 | 1 | 0.000 (i(vs)) | pass |
| lin_ccvs | op | 6 | 1 | 0.000 (i(vs)) | pass |
| lin_current_sources | op | 3 | 1 | 0.000 (v(a)) | pass |
| lin_divider | op | 3 | 1 | 0.000 (i(v1)) | pass |
| lin_inductor_dc | op | 6 | 1 | 0.000 (i(v1)) | pass |
| lin_ladder | op | 7 | 1 | 0.000 (i(v1)) | pass |
| lin_opamp_inverting | op | 5 | 1 | 0.000 (i(e1)) | pass |
| lin_r2r | op | 12 | 1 | 0.000 (i(v0)) | pass |
| lin_subckt | op | 6 | 1 | 0.000 (v(b)) | pass |
| lin_superposition | op | 5 | 1 | 0.000 (i(v2)) | pass |
| lin_vccs | op | 4 | 1 | 0.000 (v(out2)) | pass |
| lin_vcvs | op | 6 | 1 | 0.000 (i(v1)) | pass |
| lin_wheatstone | op | 4 | 1 | 0.000 (v(b)) | pass |
| mos_cmos_inverter_dc | dc | 5 | 101 | 0.560 (v(out)) | pass |
| mos_inverter_tran | tran | 6 | 30033 | 0.307 (i(vin)) | pass |
| mos_mirror | op | 5 | 1 | 0.000 (i(vo)) | pass |
| mos_nmos_op | op | 5 | 1 | 0.000 (v(d)) | pass |
| mos_output_curves | dc | 4 | 101 | 0.000 (i(vd)) | pass |
| mos_pmos_op | op | 5 | 1 | 0.000 (i(vdd)) | pass |
| osc_bjt_astable | tran | 1 | 3 | 0.014 (v(c1)) | pass |
| osc_cmos_ring5 | tran | 1 | 29 | 0.002 (v(n1)) | pass |
| tran_lc_tank | tran | 2 | 1213 | 0.142 (i(l1)) | pass |
| tran_pwl | tran | 3 | 982 | 0.010 (i(v1)) | pass |
| tran_rc_charge | tran | 3 | 540 | 0.002 (v(out)) | pass |
| tran_rc_pulse | tran | 3 | 1347 | 0.010 (v(out)) | pass |
| tran_rl_step | tran | 4 | 1024 | 0.035 (v(a)) | pass |
| tran_rlc_critical | tran | 5 | 1227 | 0.408 (i(v1)) | pass |
| tran_rlc_overdamped | tran | 5 | 2027 | 0.844 (i(v1)) | pass |
| tran_rlc_underdamped | tran | 5 | 4029 | 0.026 (i(v1)) | pass |
| tran_sine_rc | tran | 3 | 813 | 0.325 (i(v1)) | pass |

## Oscillator measurements

- `osc_bjt_astable` `v(c1)`: ngspice vs ionic, frequency 1.4727e3 Hz vs 1.4724e3 Hz (0.02%), amplitude 4.9199 V vs 4.9165 V (0.07%)
- `osc_cmos_ring5` `v(n1)`: ngspice vs ionic, frequency 1.4684e9 Hz vs 1.4685e9 Hz (0.00%), amplitude 3.4017 V vs 3.4020 V (0.01%)
