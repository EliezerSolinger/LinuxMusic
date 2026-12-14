# Electric bass: reference measurements from IDMT-SMT-Bass

Measured with `crates/lm-modeling-lab/examples/bass_reference.rs` on 2243 single-note recordings (failed or unusable: 97). Machine-readable copy: `crates/lm-modeling-lab/data/idmt_bass_measurements.json`. Values are median [25th, 75th percentile] over the notes of each group. Date: 2026-12-11.

## 1. Dataset content

| Code | Technique | Notes |
|---|---|---|
| FS | finger-style | 466 |
| PK | picked | 468 |
| MU | muted | 374 |
| SP | slap-pluck | 468 |
| ST | slap-thumb | 467 |

Three 4-string basses (k = 1 Fame Baphomet NTB 4, 2 Warwick 4, 3 Yamaha BB604 Jazz Bass 4), three pickup settings each (neck, neck+bridge, bridge), strings E1 A1 D2 G2, frets 0 to 12. Expression-style folders (vibrato, bending, harmonics, dead notes, slides) were not analysed here.

## 2. Headline numbers

### Inharmonicity B per string (all instruments, pooled)

| String | B median [IQR] | notes |
|---|---|---|
| E1 | 1.24e-4 [3.04e-6, 2.63e-4] | 580 |
| A1 | 1.44e-4 [8.37e-5, 2.37e-4] | 567 |
| D2 | 9.54e-5 [5.86e-5, 1.67e-4] | 558 |
| G2 | 5.38e-5 [3.19e-5, 9.43e-5] | 538 |

### T60 by partial, per technique (pooled over instruments and strings)

| Technique | T60 partial 1 (s) | partial 5 | partial 10 | partial 20 | pluck beta | transient (ms) |
|---|---|---|---|---|---|---|
| FS | 15.02 | 5.30 | 2.69 | 2.31 | 0.090 | 24 |
| PK | 13.03 | 5.67 | 2.62 | 1.62 | 0.103 | 50 |
| MU | 7.36 | 0.92 | 1.20 | 0.37 | 0.175 | 26 |
| SP | 14.47 | 5.51 | 2.53 | 1.37 | 0.125 | 44 |
| ST | 13.75 | 6.03 | 2.74 | 1.56 | 0.080 | 27 |

Pluck position beta by technique, median [IQR]:

| Technique | beta | fit residual (dB) | tilt (ln A per ln n) |
|---|---|---|---|
| FS | 0.090 [0.005, 0.160] | 4.92 [3.71, 6.38] | -2.17 [-2.90, -1.58] |
| PK | 0.103 [0.005, 0.185] | 5.01 [3.93, 6.22] | -1.23 [-1.83, -0.81] |
| MU | 0.175 [0.143, 0.210] | 2.26 [1.23, 3.15] | -1.38 [-2.37, -0.57] |
| SP | 0.125 [0.062, 0.217] | 4.86 [3.84, 6.38] | -1.03 [-1.57, -0.69] |
| ST | 0.080 [0.003, 0.198] | 5.44 [4.37, 6.65] | -1.28 [-1.97, -0.76] |

## 3. Tuning and intonation

Open-string tuning offset in cents against equal temperament, fret 0, all techniques, per instrument:

| Instrument | E1 | A1 | D2 | G2 |
|---|---|---|---|---|
| Fame Baphomet NTB 4 | -2.7 [-4.0, 7.7] | -2.3 [-3.9, -0.9] | -0.7 [-1.9, 0.4] | 0.9 [-1.2, 2.0] |
| Warwick 4 | -8.8 [-17.4, -1.6] | -8.6 [-9.6, -5.0] | -8.1 [-9.1, -2.1] | -4.7 [-5.4, -0.1] |
| Yamaha BB604 Jazz Bass 4 | -10.6 [-12.4, -5.8] | -5.6 [-10.0, -3.9] | -3.1 [-6.1, 0.2] | 0.9 [-1.9, 3.7] |

Intonation: median cents of the fitted f0 against the equal-tempered fretted note, pooled over instruments and techniques, at frets 0, 5, 7, 12:

| String | fret 0 | fret 5 | fret 7 | fret 12 |
|---|---|---|---|---|
| E1 | -5.8 | 2.6 | -2.9 | -6.9 |
| A1 | -5.1 | -10.3 | -5.5 | -2.3 |
| D2 | -2.6 | -3.6 | -1.6 | -7.8 |
| G2 | -0.1 | 0.5 | -1.9 | 2.1 |

## 4. Inharmonicity B per string and fret (pooled over instruments, techniques and pickups)

| String | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| E1 | 12.42 | 13.96 | 15.06 | 15.96 | 6.92 | 2.44 | 6.86 | 12.38 | 1.08 | 29.44 | 38.47 | 6.92 | 41.22 |
| A1 | 8.38 | 9.50 | 10.42 | 11.16 | 13.50 | 16.00 | 16.67 | 18.19 | 21.38 | 23.72 | 21.54 | 6.76 | 1.61 |
| D2 | 5.18 | 5.93 | 7.16 | 9.09 | 7.12 | 7.69 | 8.67 | 9.61 | 11.37 | 11.51 | 13.05 | 14.12 | 25.57 |
| G2 | 2.84 | 2.52 | 3.73 | 3.70 | 4.77 | 5.01 | 6.10 | 6.87 | 7.59 | 8.28 | 9.76 | 10.24 | 8.65 |

Values are B x 10^5 (median). 

## 5. Per instrument x string x technique

| Instr. | String | Tech. | Notes | Tuning (c, fret 0) | B (x10^-5) | Pluck beta | Tilt | Rise, peak minus onset on a 20 ms RMS (ms; NOT the attack estimator of section 9) | Transient (ms) | T60 p1 | T60 p2 | T60 p5 | T60 p10 | T60 p20 | slope ln T60/ln n | double frac p1 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | E1 | FS | 39 | -6.7 | 12.87 [1.69, 25.65] | 0.015 [0.003, 0.092] | -2.86 | 49.5 | 21 | 12.73 | 11.49 | 9.56 | 3.60 | 2.31 | -0.62 | 0.11 |
| 1 | E1 | PK | 39 | -2.8 | 18.38 [12.61, 39.48] | 0.098 [0.005, 0.208] | -1.01 | 160.4 | 45 | 12.44 | 11.54 | 9.98 | 2.69 | 2.24 | -0.77 | 0.08 |
| 1 | E1 | MU | 38 | 8.4 | 2.38 [-5.92, 12.63] | 0.175 [0.147, 0.208] | -1.26 | 36.9 | 16 | 8.11 | 3.19 | 0.95 | - | - | -1.38 | 0.08 |
| 1 | E1 | SP | 39 | -2.6 | 16.47 [2.43, 33.00] | 0.103 [0.062, 0.195] | -1.18 | 24.4 | 47 | 15.75 | 9.77 | 8.19 | 2.90 | 1.90 | -0.75 | 0.03 |
| 1 | E1 | ST | 39 | -4.0 | 18.35 [12.42, 29.04] | 0.065 [0.003, 0.163] | -1.21 | 10.5 | 24 | 15.92 | 10.98 | 7.11 | 3.30 | 2.31 | -0.72 | 0.18 |
| 1 | A1 | FS | 39 | -5.8 | 18.06 [12.15, 26.36] | 0.065 [0.005, 0.107] | -2.30 | 55.4 | 21 | 19.11 | 11.52 | 4.60 | 2.82 | 2.82 | -0.73 | 0.00 |
| 1 | A1 | PK | 39 | -2.3 | 20.16 [12.89, 29.81] | 0.075 [0.003, 0.212] | -1.45 | 86.6 | 46 | 17.75 | 11.67 | 5.57 | 2.37 | 2.22 | -0.84 | 0.00 |
| 1 | A1 | MU | 30 | -1.3 | 30.89 [-24.70, 163.44] | 0.177 [0.145, 0.212] | -1.23 | 42.4 | 22 | 10.88 | 1.76 | 0.99 | - | - | -1.47 | 0.04 |
| 1 | A1 | SP | 39 | -1.7 | 19.52 [12.96, 30.81] | 0.138 [0.062, 0.212] | -1.12 | 32.3 | 54 | 16.89 | 9.72 | 6.16 | 2.27 | 1.82 | -0.83 | 0.00 |
| 1 | A1 | ST | 38 | -2.9 | 18.19 [11.76, 29.44] | 0.077 [0.003, 0.170] | -1.57 | 13.5 | 34 | 16.53 | 11.81 | 6.57 | 2.99 | 2.25 | -0.78 | 0.00 |
| 1 | D2 | FS | 39 | -1.0 | 8.10 [5.44, 11.37] | 0.010 [0.003, 0.138] | -1.81 | 45.9 | 17 | 12.74 | 10.12 | 7.86 | 3.37 | 2.79 | -0.57 | 0.00 |
| 1 | D2 | PK | 39 | -0.4 | 6.74 [5.36, 11.30] | 0.083 [0.003, 0.165] | -1.14 | 81.8 | 50 | 12.37 | 11.53 | 6.61 | 2.67 | 2.56 | -0.65 | 0.06 |
| 1 | D2 | MU | 36 | -32.7 | 120.14 [51.75, 349.81] | 0.210 [0.158, 0.240] | -1.72 | 176.6 | 150 | 5.26 | 1.40 | 0.88 | - | - | -1.13 | 0.03 |
| 1 | D2 | SP | 39 | 0.4 | 7.30 [5.33, 11.00] | 0.088 [0.003, 0.200] | -0.92 | 19.9 | 57 | 13.89 | 10.56 | 9.57 | 2.51 | 1.81 | -0.76 | 0.00 |
| 1 | D2 | ST | 39 | -0.5 | 8.09 [5.36, 11.22] | 0.098 [0.003, 0.247] | -1.03 | 10.4 | 16 | 10.37 | 11.59 | 10.37 | 2.92 | 2.16 | -0.63 | 0.13 |
| 1 | G2 | FS | 38 | -1.2 | 5.79 [3.88, 6.77] | 0.095 [0.005, 0.152] | -2.07 | 33.9 | 23 | 13.19 | 20.46 | 4.63 | 2.64 | 2.23 | -0.74 | 0.06 |
| 1 | G2 | PK | 39 | 1.6 | 5.61 [4.12, 9.11] | 0.120 [0.005, 0.177] | -1.13 | 72.9 | 73 | 8.07 | 11.25 | 4.08 | 2.53 | 1.49 | -0.70 | 0.33 |
| 1 | G2 | MU | 20 | -46.5 | 257.23 [2.27, 576.90] | 0.193 [0.173, 0.212] | -1.43 | 238.3 | 232 | 5.95 | 1.54 | 0.73 | 1.30 | - | -0.67 | 0.10 |
| 1 | G2 | SP | 39 | 2.0 | 5.60 [4.18, 8.88] | 0.120 [0.070, 0.250] | -0.96 | 14.3 | 54 | 13.40 | 12.62 | 4.18 | 2.89 | 1.27 | -0.88 | 0.12 |
| 1 | G2 | ST | 39 | 2.0 | 5.48 [4.13, 8.43] | 0.072 [0.003, 0.173] | -1.07 | 9.9 | 23 | 11.06 | 11.39 | 4.11 | 3.10 | 1.36 | -0.76 | 0.21 |
| 2 | E1 | FS | 39 | -17.4 | 20.74 [15.83, 35.06] | 0.015 [0.005, 0.152] | -2.28 | 61.6 | 21 | 16.63 | 9.37 | 4.18 | 1.81 | - | -0.97 | 0.00 |
| 2 | E1 | PK | 39 | -19.0 | 20.49 [15.55, 35.78] | 0.075 [0.007, 0.182] | -1.61 | 130.0 | 30 | 13.00 | 8.80 | 4.73 | 1.92 | - | -0.73 | 0.06 |
| 2 | E1 | MU | 35 | -1.6 | 10.13 [-47.57, 109.56] | 0.165 [0.130, 0.193] | -0.99 | 42.8 | 17 | 6.47 | 3.38 | 1.03 | - | - | -1.23 | 0.16 |
| 2 | E1 | SP | 39 | -5.2 | 8.99 [0.86, 18.10] | 0.115 [0.075, 0.212] | -1.40 | 20.0 | 34 | 16.27 | 9.45 | 7.05 | 1.58 | 1.24 | -0.89 | 0.00 |
| 2 | E1 | ST | 39 | -1.0 | 7.17 [0.28, 27.36] | 0.065 [0.005, 0.152] | -1.54 | 10.5 | 22 | 13.28 | 9.67 | 6.10 | 1.90 | 0.81 | -0.90 | 0.08 |
| 2 | A1 | FS | 39 | -9.5 | 13.87 [8.38, 18.88] | 0.092 [0.010, 0.145] | -2.55 | 38.9 | 22 | 19.56 | 9.27 | 4.37 | 2.22 | 1.43 | -0.89 | 0.00 |
| 2 | A1 | PK | 39 | -9.6 | 13.50 [9.46, 21.89] | 0.062 [0.005, 0.155] | -1.72 | 91.5 | 24 | 18.90 | 9.52 | 4.76 | 2.78 | 1.20 | -0.95 | 0.00 |
| 2 | A1 | MU | 32 | -8.5 | 6.84 [-12.16, 169.71] | 0.177 [0.173, 0.212] | 0.02 | 40.2 | 17 | 9.50 | 1.53 | 0.67 | - | - | -1.64 | 0.03 |
| 2 | A1 | SP | 39 | -16.7 | 12.85 [9.89, 19.64] | 0.098 [0.072, 0.190] | -1.32 | 18.3 | 31 | 18.16 | 9.86 | 5.11 | 1.86 | 1.23 | -0.96 | 0.00 |
| 2 | A1 | ST | 39 | -2.7 | 14.28 [10.21, 19.68] | 0.077 [0.018, 0.177] | -1.49 | 10.7 | 21 | 15.12 | 9.57 | 5.48 | 2.31 | 1.50 | -0.81 | 0.00 |
| 2 | D2 | FS | 39 | -9.1 | 11.61 [8.05, 17.82] | 0.098 [0.007, 0.130] | -2.34 | 42.5 | 43 | 11.25 | 10.54 | 6.78 | 3.04 | 2.20 | -0.60 | 0.00 |
| 2 | D2 | PK | 39 | -8.8 | 12.68 [9.09, 18.20] | 0.145 [0.110, 0.210] | -1.61 | 69.7 | 55 | 10.24 | 11.17 | 5.67 | 3.00 | 1.75 | -0.67 | 0.07 |
| 2 | D2 | MU | 21 | -16.9 | 105.70 [-4.07, 329.15] | 0.188 [0.173, 0.208] | -1.00 | 41.7 | 31 | 6.12 | 1.89 | 0.70 | - | - | -1.36 | 0.11 |
| 2 | D2 | SP | 39 | -1.1 | 12.67 [8.98, 18.58] | 0.152 [0.072, 0.275] | -1.56 | 20.1 | 27 | 12.07 | 10.80 | 5.78 | 2.59 | 1.93 | -0.72 | 0.00 |
| 2 | D2 | ST | 39 | -2.7 | 11.93 [8.87, 17.92] | 0.100 [0.003, 0.297] | -1.66 | 10.0 | 20 | 8.89 | 9.11 | 5.04 | 2.59 | 1.86 | -0.61 | 0.00 |
| 2 | G2 | FS | 39 | -4.7 | 4.41 [3.06, 6.22] | 0.005 [0.003, 0.163] | -2.19 | 19.6 | 31 | 7.68 | 12.12 | 4.34 | 4.49 | 3.09 | -0.42 | 0.21 |
| 2 | G2 | PK | 39 | -5.4 | 4.41 [3.01, 6.21] | 0.062 [0.005, 0.165] | -1.97 | 81.7 | 61 | 9.28 | 7.71 | 4.52 | 4.30 | 2.65 | -0.48 | 0.10 |
| 2 | G2 | MU | 20 | -60.0 | 168.86 [-102.09, 789.54] | 0.240 [0.212, 0.242] | -1.87 | 253.4 | 115 | 3.77 | 1.20 | 0.57 | - | - | -1.22 | 0.38 |
| 2 | G2 | SP | 39 | 1.2 | 4.96 [3.05, 7.88] | 0.170 [0.068, 0.280] | -1.26 | 13.7 | 38 | 8.23 | 11.00 | 4.06 | 3.72 | 2.29 | -0.49 | 0.18 |
| 2 | G2 | ST | 39 | -0.4 | 4.29 [3.03, 6.28] | 0.077 [0.003, 0.223] | -1.75 | 10.1 | 20 | 6.76 | 8.89 | 4.17 | 4.48 | 2.40 | -0.41 | 0.18 |
| 3 | E1 | FS | 39 | -5.8 | 0.78 [-0.54, 11.54] | 0.103 [0.062, 0.220] | -2.51 | 52.9 | 22 | 12.63 | 10.68 | 5.59 | 2.29 | 0.97 | -0.83 | 0.11 |
| 3 | E1 | PK | 39 | -8.6 | 1.16 [-0.28, 10.62] | 0.085 [0.062, 0.143] | -1.29 | 155.1 | 64 | 13.60 | 11.87 | 7.74 | 1.97 | 0.92 | -0.93 | 0.12 |
| 3 | E1 | MU | 39 | -10.6 | 28.38 [-0.15, 90.36] | 0.160 [0.010, 0.208] | -1.71 | 41.1 | 14 | 8.58 | 4.90 | 1.42 | 1.78 | - | -0.77 | 0.05 |
| 3 | E1 | SP | 39 | -15.4 | 4.31 [-0.18, 14.96] | 0.155 [0.075, 0.315] | -1.21 | 25.7 | 45 | 12.79 | 8.66 | 5.11 | 2.47 | 0.81 | -0.82 | 0.06 |
| 3 | E1 | ST | 39 | -10.8 | 2.92 [0.28, 13.46] | 0.068 [0.003, 0.233] | -1.37 | 115.8 | 123 | 15.65 | 12.44 | 6.14 | 2.44 | 0.87 | -0.88 | 0.12 |
| 3 | A1 | FS | 39 | -5.6 | 8.24 [1.61, 15.99] | 0.130 [0.092, 0.180] | -1.99 | 46.9 | 23 | 17.92 | 10.73 | 6.91 | 3.22 | 0.97 | -0.93 | 0.00 |
| 3 | A1 | PK | 39 | -5.3 | 11.26 [8.18, 16.18] | 0.145 [0.077, 0.200] | -0.93 | 122.7 | 60 | 17.06 | 9.66 | 5.73 | 2.87 | 1.04 | -0.92 | 0.00 |
| 3 | A1 | MU | 38 | -19.3 | 89.11 [2.36, 180.00] | 0.168 [0.145, 0.203] | -0.88 | 40.9 | 15 | 8.00 | 1.81 | 0.96 | - | 0.37 | -0.94 | 0.00 |
| 3 | A1 | SP | 39 | -4.2 | 14.21 [8.02, 16.35] | 0.145 [0.062, 0.217] | -0.74 | 23.5 | 45 | 15.40 | 10.59 | 5.42 | 2.32 | 1.13 | -0.89 | 0.00 |
| 3 | A1 | ST | 39 | -6.9 | 11.04 [7.35, 15.01] | 0.143 [0.070, 0.283] | -1.02 | 28.3 | 40 | 16.34 | 7.53 | 6.38 | 3.08 | 1.22 | -0.82 | 0.15 |
| 3 | D2 | FS | 39 | -0.2 | 6.98 [1.84, 12.27] | 0.147 [0.075, 0.203] | -1.78 | 38.9 | 27 | 13.91 | 11.57 | 5.34 | 2.47 | 1.03 | -0.90 | 0.00 |
| 3 | D2 | PK | 39 | -0.9 | 6.00 [2.86, 11.51] | 0.125 [0.058, 0.215] | -0.81 | 77.8 | 91 | 15.29 | 12.45 | 6.28 | 2.40 | 1.08 | -0.98 | 0.03 |
| 3 | D2 | MU | 33 | -48.5 | 579.13 [95.84, 1635.40] | 0.188 [0.165, 0.210] | -1.81 | 202.6 | 191 | 4.46 | 1.15 | 0.83 | 0.90 | - | -0.64 | 0.29 |
| 3 | D2 | SP | 39 | -2.6 | 6.83 [4.74, 10.86] | 0.145 [0.060, 0.233] | -0.67 | 17.8 | 43 | 13.02 | 11.08 | 5.51 | 2.15 | 0.97 | -0.93 | 0.07 |
| 3 | D2 | ST | 39 | -3.7 | 5.97 [4.97, 10.51] | 0.080 [0.003, 0.177] | -1.11 | 27.7 | 44 | 15.98 | 13.49 | 6.96 | 2.40 | 1.27 | -0.91 | 0.00 |
| 3 | G2 | FS | 38 | 0.9 | 23.80 [1.69, 154.58] | 0.155 [0.052, 0.220] | -1.87 | 251.5 | 142 | 14.26 | 13.36 | 4.72 | 2.52 | 1.30 | -0.81 | 0.11 |
| 3 | G2 | PK | 39 | 3.7 | 4.36 [2.01, 21.21] | 0.098 [0.050, 0.203] | -0.89 | 63.9 | 41 | 11.00 | 9.54 | 4.93 | 2.53 | 1.35 | -0.77 | 0.22 |
| 3 | G2 | MU | 32 | 0.2 | 269.28 [5.84, 640.09] | 0.128 [0.105, 0.193] | -2.28 | 291.4 | 277 | 2.48 | 1.29 | 0.75 | 0.48 | - | -0.69 | 0.05 |
| 3 | G2 | SP | 39 | -2.2 | 5.40 [4.04, 9.27] | 0.105 [0.050, 0.168] | -0.70 | 15.1 | 51 | 8.24 | 7.08 | 5.37 | 2.62 | 1.11 | -0.69 | 0.08 |
| 3 | G2 | ST | 39 | 1.3 | 4.31 [2.00, 13.10] | 0.105 [0.005, 0.215] | -1.06 | 9.9 | 29 | 6.17 | 8.40 | 5.86 | 2.58 | 1.36 | -0.60 | 0.17 |

T60 in seconds, median; a dash means no note passed the 10 dB drop check at that order.

## 6. Method

- **Files and grouping.** Only the plucking-style folders PS/FS, PS/PK, PS/MU, PS/SP and PS/ST are used (the expression-style subclasses are not). Each file is one note: instrument k, pickup m, string, fret. The three pickup settings are pooled (13 frets x 3 pickups = 39 notes per instrument x string x technique). Expression styles are not in the table.
- **Onset and sustain.** Onset: 20 ms RMS envelope first reaching 2 % of its maximum, refined to the first sample above 10 % of the local peak (`detect_onset`). The sustain starts 100 ms after the envelope peak.
- **f0 and tuning.** YIN (30-400 Hz) guides the search only when it lands within 3 % of the equal-tempered note; otherwise the nominal frequency is the guess. The partial search (`estimate_inharmonicity`, up to 40 partials) refines f0. Tuning offset = cents of the fitted f0 against the equal-tempered note of the same string and fret (open strings: fret 0, E1 41.2034 Hz, A1 55.0 Hz, D2 73.4162 Hz, G2 97.9989 Hz).
- **Inharmonicity B.** Law f_n = n f0 sqrt(1 + B n^2) fitted by weighted regression on the accepted partials (`estimate_inharmonicity`). Reported: median and quartiles over the notes of each group.
- **Initial partial amplitudes and plucking position.** Each partial up to order 20 is modelled as an exponentially decaying sinusoid (frequency from the partial search, decay from its own T60) fitted jointly by least squares on the sustain (`fit_sustain`) and extrapolated back to the onset. The initial amplitude A_n is the model value at the onset. For an ideal string plucked at fraction beta of its length, A_n is proportional to |sin(n pi beta)| / n^2 (a comb with notches at n = 1/beta, 2/beta, ...). The fit grid is beta in [0.0025, 0.5], with ln A_n = c + tilt ln n + ln|sin(n pi beta)|, c and tilt free; partials within 0.1 of a notch are left out. beta is therefore an *effective* position: pickup, body and the non-ideal (finger, pick, slap) excitation shape are all folded into the tilt and the residual, so read beta together with `pluck_fit_db`. beta and 1 - beta are indistinguishable (the bridge and nut sides give the same comb).
- **T60 per partial.** `partial_t60` on the sustain (weighted log-linear fit of the envelope of each partial, double-exponential check by AIC). Kept only where the envelope falls at least 10 dB over the fit segment. `double_decay_fraction` is the share of notes where the double decay is preferred. The log-log slope of T60 against the partial order summarises how the loss grows with frequency: the loss-filter target.
- **Attack (old columns).** `rise_ms`: envelope peak minus onset of a 20 ms RMS envelope; it is not comparable with any render measured another way, the attack of record is section 9 (one estimator, `analysis::attack`, for recordings and renders). `transient_ms`: the sustain model is subtracted from the note (`extract_transient`, 0.5 s) and the time from the onset until the residual envelope (2 ms RMS) falls 20 dB under its own maximum. This depends on the sustain model being good in the attack, so treat it as an upper-level indicator.
- **Muted technique.** Its faster decay appears directly in the T60 columns for MU (compare the same instrument and string with FS).
- **Aggregation.** Median with the 25th and 75th percentiles; `n` is the count of notes that gave a value (T60 counts are smaller: partials with a drop under 10 dB are dropped).
- **Analysis code.** Uses only `lm-modeling-lab::analysis` (wav, inharm, t60, transient). Nothing from the audio is stored: the JSON and the tables are aggregates.

## 8. Limits

- Single recordings through the instruments' pickups (direct feel, no microphone stated), so pickup and preamp colouration is inside every measured value. The three pickup settings are pooled.
- Plucking position from amplitudes is an effective value (see method); it is a tuning target for the comb, not a physical measurement of the contact point.
- Bass tuning is taken from the equal-tempered reference; the recordings may carry their own offset (the tuning column shows it).
- Sustain model and transient are approximations; the transient length is an indicator.

## 7. Dataset, attribution and licence

- **Dataset.** IDMT-SMT-Bass, version 1.1 (May 2011), Jakob Abesser, Fraunhofer IDMT (contact datasets@idmt.fraunhofer.de). Single-note recordings, 44.1 kHz, 24-bit, mono. Acknowledgements in the dataset's own description: Michael Stein and Ralf Hess for the instruments; GlobalMusic2One (BMBF) and Songs2See funding. Related papers: Abesser, Lukashevich, Schuller, ICASSP 2010 (plucking and expression styles); Abesser, Dittmar, Schuller, AES Semantic Audio 2011 (frequency modulation techniques).
- **Licence: conflicting statements.** The description PDF shipped in the archive (IDMT-SMT-Bass-Description.pdf) says the dataset is provided for evaluation purposes under **CC BY-SA 4.0**. The earlier research note `docs/instrument-datasets.md` records **CC BY-NC-ND 4.0** as verified from the Zenodo record (7188892). The two must be resolved before any redistribution. Until then the stricter reading (NC-ND: no commercial use, no derivatives) is the one to respect. This document contains only aggregated numbers (medians and quartiles), no audio and no per-file data, and is used for private fitting and comparison.
- **Attribution.** Abesser, J. (2011). IDMT-SMT-Bass, v1.1. Fraunhofer IDMT.


## 9. Attack and brightness: one estimator for the recordings and the renders (2026-12-14)

**Correction.** The "Rise" column of section 5 (peak minus onset on a 20 ms RMS envelope, median about 46 ms for fingerstyle and 82 ms for picks) and the bench's older rise (10 to 90 % of a 5 ms RMS envelope) were two different quantities; comparing them was apples to oranges. A 5 ms RMS window turns an instant attack into a 4.0 ms rise by itself (0.8 x the window), so a render "rise" of 3.8 ms was the floor of the window, not a measurement. The "about 22 ms" pick figure had no source in this document and is dropped.

**Estimator** (`crates/lm-modeling-lab/src/analysis/attack.rs`, used by `bass_precision_v0 --measure` on both sides). Envelope: magnitude of the analytic signal (Hilbert, by FFT) of the first second, smoothed by a 1 ms mean (estimator floor 0.8 ms; a 41 Hz fundamental still cannot rise faster than about a quarter period, 6 ms). Levels are found backwards from the envelope peak: t10 is the last time under 10 % of the peak, t90 the first time at 90 %, the onset the last time under 2 %. Rise = t90 - t10; to-peak = peak - t10. Noise before the note and clicks cannot move it (unit tests: ramps of known 10-90 % time at 41 to 196 Hz, instant attack, noise). Brightness = mean level of partials 8 to 20 minus partials 1 to 3, 30 to 230 ms after the onset of the same estimator.

IDMT-SMT-Bass, median [IQR], all four strings, frets 0 to 12, three basses and three pickup settings (468 notes per technique):

| Technique | rise (ms) | to-peak (ms) | brightness 8-20 vs 1-3 (dB) |
|---|---|---|---|
| FS | 6.3 [3.3, 12.6] | 8.1 [4.2, 19.9] | -48.1 [-57.4, -41.3] |
| PK | 2.9 [2.0, 4.4] | 3.6 [2.7, 5.1] | -32.9 [-42.1, -24.1] |
| ST | 2.3 [2.0, 2.8] | 2.9 [2.5, 3.5] | -31.2 [-40.3, -24.7] |

Per string (rise ms / brightness dB): FS E1 15.5 / -51.5, A1 5.0 / -49.7, D2 6.9 / -46.4, G2 4.4 / -45.9; PK E1 4.1 / -37.6, A1 3.0 / -32.1, D2 2.3 / -31.8, G2 1.9 / -31.7; ST E1 3.1 / -35.8, A1 2.4 / -32.1, D2 2.2 / -30.7, G2 2.0 / -27.9. Paired (same bass, pickup, string, fret) finger minus pick brightness: -14.8 [-18.3, -10.6] dB, the finger darker in 452 of 468 pairs. For E1 and A1 only (the set of the older bench): FS brightness -50.4 dB (the earlier -45.7 dB figure came from the 5 ms-RMS onset, which sits earlier on slow attacks and so moves the 30-230 ms window).

Precision v0 renders, same estimator and the same strings and frets (velocity 0.7, playing noises off), after the P2/P3/P4 changes:

| Technique | rise (ms) | to-peak (ms) | brightness (dB) | recorded brightness (dB) |
|---|---|---|---|---|
| finger | 6.3 [3.4, 10.7] | 8.9 [5.2, 20.3] | -46.9 [-48.8, -43.1] | -48.1 |
| pick | 4.3 [2.9, 16.3] | 6.2 [4.2, 18.2] | -30.7 [-37.1, -24.8] | -32.9 |
| slap | 5.1 [3.8, 7.8] | 6.2 [4.8, 8.9] | -32.6 [-36.3, -26.8] | -31.2 |

Known gaps: the render's fingerstyle brightness falls with the string number (E1 -42.9, G2 -51.3) while the recordings are flat to slightly brighter on the high strings (-51.5 to -45.9); the pick's rise has a second mode near 16 ms (the 15 ms drag shows ahead of the strike on some notes) so its median 4.3 ms is above the recorded 2.9 ms; the slap's rise (5.1 ms) is twice the recorded 2.3 ms.
