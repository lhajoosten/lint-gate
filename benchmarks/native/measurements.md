# Local measurements

Read [the methodology and limitations](README.md) before comparing rows. Times are milliseconds. First is one process-cold run. Warm is the median of the subsequent runs and range is the warm minimum and maximum. MiB is the largest measured command RSS. See the [raw samples](results) for exact values, scope hashes, stage timings and machine load.

## One changed function through Source

| Project | Binary | First wall | Warm wall | Warm range | First CPU | Warm CPU | First MiB | Warm MiB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| lint-gate | before | 2148.8 | 1060.9 | 650.7–1396.6 | 2054.8 | 953.4 | 11.6 | 11.5 |
| lint-gate | after | 1076.6 | 516.0 | 489.9–612.4 | 1399.7 | 733.3 | 16.3 | 15.7 |
| rivet | before | 1432.9 | 3997.3 | 3534.5–4885.2 | 1293.7 | 3429.7 | 14.2 | 14.0 |
| rivet | after | 632.2 | 661.5 | 556.8–1059.9 | 1040.0 | 1431.7 | 18.7 | 18.4 |
| python-sample | before | 715.1 | 638.2 | 636.7–749.2 | 620.8 | 601.6 | 7.0 | 7.0 |
| python-sample | after | 363.1 | 262.2 | 199.8–317.3 | 547.1 | 343.9 | 8.6 | 9.2 |
| product-tree | before | 15294.1 | 20668.1 | 17539.0–27072.8 | 14141.1 | 17738.3 | 33.7 | 33.8 |
| product-tree | after | 2737.3 | 4579.9 | 4081.8–12725.1 | 6320.5 | 10339.2 | 40.7 | 40.4 |

### Source stage profile

A separate instrumented pass per binary. Parallel spans can overlap. A dash means no instrumentation for that stage.

| Project | Build | Total | Merge | Inventory | Policy | Copy | Discovery | Read | Parse | Score | Match |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| lint-gate | before | 973.2 | — | — | — | — | 1.6 | 17.7 | 297.2 | 233.3 | 0.0 |
| lint-gate | after | 761.5 | 201.4 | 41.4 | 22.6 | 219.0 | 2.1 | 5.5 | 399.4 | 210.6 | 0.0 |
| rivet | before | 2068.9 | — | — | — | — | 4.7 | 41.6 | 1016.0 | 468.7 | 0.1 |
| rivet | after | 471.5 | 44.9 | 23.2 | 8.6 | 127.7 | 2.1 | 8.9 | 556.6 | 217.3 | 0.0 |
| python-sample | before | 1219.2 | — | — | — | — | 0.4 | 15.8 | 537.0 | 180.2 | 0.0 |
| python-sample | after | 434.3 | 106.1 | 101.1 | 14.2 | 53.3 | 2.2 | 1.1 | 231.8 | 90.5 | 0.0 |
| product-tree | before | 37410.4 | — | — | — | — | 57.6 | 965.6 | 15788.7 | 14252.0 | 0.1 |
| product-tree | after | 7725.7 | 188.9 | 239.9 | 73.5 | 999.2 | 56.8 | 346.2 | 8299.1 | 8399.1 | 0.0 |

### Independent PR repeat

The same two releases and pairs of trees were run again in another load window. This time there are five warm pairs. The first table remains the primary sample. The repeat tests sensitivity to load and sample count.

| Project | Binary | First wall | Warm wall | Warm range | First CPU | Warm CPU | First MiB | Warm MiB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| lint-gate | before | 2419.6 | 1113.0 | 909.7–2896.7 | 2288.9 | 955.3 | 11.5 | 11.6 |
| lint-gate | after | 401.5 | 433.4 | 318.0–760.4 | 626.3 | 734.3 | 16.2 | 15.7 |
| rivet | before | 1829.8 | 1542.5 | 975.5–3950.7 | 1709.6 | 1487.7 | 14.2 | 14.0 |
| rivet | after | 523.7 | 525.0 | 372.5–749.4 | 1070.0 | 897.7 | 18.5 | 18.7 |
| python-sample | before | 298.4 | 724.0 | 394.3–1485.5 | 285.4 | 630.2 | 7.1 | 6.9 |
| python-sample | after | 150.1 | 242.2 | 112.5–364.0 | 198.3 | 364.2 | 9.1 | 8.9 |
| product-tree | before | 5149.8 | 14480.4 | 6382.4–19956.7 | 4747.6 | 14016.2 | 33.6 | 32.7 |
| product-tree | after | 3071.6 | 2031.2 | 1542.7–2900.9 | 6158.0 | 3442.1 | 39.9 | 40.3 |

## Same-tree comparisons

| Project | Binary | First wall | Warm wall | Warm range | First CPU | Warm CPU | First MiB | Warm MiB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| lint-gate | before | 3009.5 | 1573.5 | 1238.2–2523.6 | 2834.3 | 1507.1 | 11.5 | 11.6 |
| lint-gate | after | 793.9 | 310.7 | 248.8–569.5 | 1628.9 | 652.6 | 15.7 | 15.1 |
| rivet | before | 4648.3 | 3451.3 | 2255.6–4515.5 | 4369.4 | 3381.8 | 13.8 | 14.0 |
| rivet | after | 855.4 | 420.3 | 388.1–529.2 | 2088.5 | 1244.2 | 18.4 | 18.6 |
| python-sample | before | 1688.3 | 405.5 | 368.1–1182.2 | 1294.6 | 388.9 | 6.9 | 6.8 |
| python-sample | after | 227.0 | 199.8 | 150.5–265.6 | 427.8 | 347.4 | 8.6 | 8.7 |
| product-tree | before | 8162.8 | 9837.7 | 6976.5–12224.9 | 8106.7 | 9789.0 | 33.9 | 33.6 |
| product-tree | after | 2472.4 | 1993.7 | 1816.2–2560.0 | 7555.7 | 6453.7 | 39.6 | 39.7 |

## Standalone scans

| Project | Binary | First wall | Warm wall | Warm range | First CPU | Warm CPU | First MiB | Warm MiB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| lint-gate | before | 2087.0 | 1237.8 | 672.9–1563.1 | 926.8 | 841.8 | 10.2 | 10.2 |
| lint-gate | after | 812.8 | 621.4 | 540.4–761.4 | 1014.5 | 1053.8 | 14.0 | 13.9 |
| rivet | before | 1441.7 | 1633.4 | 654.1–2589.3 | 1336.7 | 1477.2 | 12.5 | 12.5 |
| rivet | after | 477.3 | 721.0 | 563.9–975.1 | 1316.5 | 1642.7 | 17.1 | 17.0 |
| python-sample | before | 204.9 | 396.9 | 319.7–490.2 | 174.5 | 343.6 | 6.6 | 6.6 |
| python-sample | after | 162.6 | 158.9 | 139.2–225.3 | 262.0 | 352.9 | 8.7 | 8.4 |
| product-tree | before | 7766.9 | 8558.8 | 2390.8–10196.4 | 7479.8 | 6417.4 | 19.9 | 20.2 |
| product-tree | after | 2103.1 | 1736.2 | 1502.0–2398.6 | 7117.2 | 6310.5 | 26.8 | 26.5 |

## CLI version only

| Project | Binary | First wall | Warm wall | Warm range | First CPU | Warm CPU | First MiB | Warm MiB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| lint-gate | before | 79.7 | 35.8 | 7.8–94.4 | 25.0 | 7.3 | 3.7 | 3.7 |
| lint-gate | after | 32.0 | 66.9 | 16.3–321.3 | 14.0 | 20.7 | 3.6 | 3.6 |
| rivet | before | 14.0 | 18.3 | 11.5–24.2 | 10.8 | 16.7 | 3.6 | 3.7 |
| rivet | after | 17.7 | 18.4 | 12.5–32.9 | 15.8 | 10.3 | 3.4 | 3.6 |
| python-sample | before | 13.5 | 11.3 | 8.2–16.7 | 8.4 | 6.8 | 3.8 | 3.7 |
| python-sample | after | 24.5 | 9.7 | 9.4–14.4 | 12.3 | 7.9 | 3.4 | 3.6 |
| product-tree | before | 7.8 | 9.7 | 6.7–11.8 | 3.3 | 8.5 | 3.8 | 3.7 |
| product-tree | after | 12.3 | 9.2 | 6.1–9.9 | 3.5 | 7.8 | 3.6 | 3.6 |

## Native and combined checks on reviewed snapshots

| Project | Source files | Source findings | Old exit | Combined exit | Native findings | Incomplete checks |
| --- | --- | --- | --- | --- | --- | --- |
| lint-gate | 34 | 0 | 0 | 1 (blocking) | 1 × clippy::byte_char_slices, 2 × clippy::chunks_exact_to_as_chunks, 2 × clippy::collapsible_if | — |
| rivet | 66 | 0 | 0 | 0 (passed) | — | — |
| python-sample | 28 | 0 | 0 | 2 (incomplete) | — | 2 × import-not-found |
| product-tree | 579 | 0 | 0 | 0 (passed) | — | — |

Each status applies only to the engine subset and files in the [scope description](README.md#native-coverage-limits). The separate type-aware Product Tree probe and both Python graph previews returned 2.

### Combined pipeline outside the native interval

Subtract the nested native interval within each individual sample before calculating medians. Wall time and CPU include planning, local test signing, the source comparison and verification. MiB is the larger of the preview and verification peaks. It excludes native commands and signing.

| Project | First wall | Warm wall | Warm range | First CPU | Warm CPU | First MiB | Warm MiB |
| --- | --- | --- | --- | --- | --- | --- | --- |
| lint-gate | 6324.5 | 1963.5 | 756.5–2841.8 | 3473.0 | 2395.4 | 16.1 | 15.5 |
| rivet | 608.4 | 470.9 | 433.7–535.8 | 1200.5 | 943.0 | 18.8 | 18.9 |
| python-sample | 481.1 | 380.2 | 293.9–586.6 | 699.9 | 513.6 | 9.3 | 9.5 |
| product-tree | 5297.6 | 6344.8 | 4589.3–7212.3 | 14734.0 | 14182.2 | 40.2 | 41.0 |

### Phase measurements

| Project | Phase | First wall | Warm wall | Warm range | First CPU | Warm CPU | First MiB | Warm MiB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| lint-gate | existing | 583.1 | 4241.1 | 3479.9–4274.5 | 572.5 | 3271.9 | 11.7 | 11.6 |
| lint-gate | native | 413183.6 | 56201.7 | 55742.3–67856.6 | 607128.7 | 94256.0 | 308.2 | 309.2 |
| lint-gate | preview | 149.4 | 248.6 | 210.0–655.6 | 79.2 | 194.9 | 6.7 | 6.4 |
| lint-gate | verify | 5569.4 | 1183.5 | 370.5–2289.9 | 3057.5 | 1712.9 | 16.1 | 15.5 |
| lint-gate | combined | 419508.1 | 59043.6 | 57705.8–68613.2 | 610601.7 | 96626.8 | 308.2 | 309.2 |
| rivet | existing | 1371.6 | 1560.6 | 669.1–1955.7 | 1367.0 | 1557.3 | 14.2 | 13.8 |
| rivet | native | 453403.8 | 1014.8 | 810.1–1083.8 | 880233.3 | 963.0 | 611.3 | 56.7 |
| rivet | preview | 108.8 | 58.1 | 33.3–59.7 | 99.5 | 56.6 | 6.1 | 6.4 |
| rivet | verify | 394.0 | 370.8 | 362.5–386.4 | 996.1 | 846.9 | 18.8 | 18.9 |
| rivet | combined | 454012.2 | 1550.6 | 1243.8–1554.8 | 881433.8 | 1993.9 | 611.3 | 56.7 |
| python-sample | existing | 294.2 | 397.0 | 384.4–544.7 | 294.0 | 386.9 | 7.0 | 6.8 |
| python-sample | native | 3464.6 | 3743.8 | 3383.7–5700.9 | 3566.5 | 5509.2 | 90.0 | 89.9 |
| python-sample | preview | 41.5 | 71.2 | 59.6–126.8 | 38.2 | 69.3 | 6.7 | 6.7 |
| python-sample | verify | 352.2 | 234.5 | 193.7–414.9 | 580.6 | 367.8 | 9.3 | 9.5 |
| python-sample | combined | 3945.6 | 4124.0 | 3677.6–6287.5 | 4266.4 | 6022.8 | 90.0 | 89.9 |
| product-tree | existing | 7651.5 | 19436.7 | 14440.4–20218.6 | 7624.7 | 18379.1 | 33.8 | 33.2 |
| product-tree | native | 16237.4 | 21665.4 | 17100.6–24078.1 | 25444.0 | 38523.7 | 260.2 | 260.6 |
| product-tree | preview | 106.7 | 174.0 | 97.5–187.6 | 97.8 | 161.1 | 6.8 | 6.5 |
| product-tree | verify | 5140.2 | 5987.2 | 4417.9–6777.9 | 14580.6 | 13772.5 | 40.2 | 41.0 |
| product-tree | combined | 21535.0 | 28877.7 | 21689.9–30422.9 | 40178.0 | 52705.9 | 260.2 | 260.6 |

### Individual native processes

Initialization includes version checks, config preparation and the independent Cargo target inventory where needed. Command samples exclude this initialization.

| Project | Engine | Files | Exit | First init | Warm init | First wall | Warm wall | Warm range | First CPU | Warm CPU | First MiB | Warm MiB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| lint-gate | clippy | 50 | 101 | 623.6 | 505.0 | 411406.3 | 55490.6 | 53370.1–67492.1 | 606148.1 | 91886.1 | 308.2 | 309.2 |
| rivet | clippy | 65 | 0 | 662.7 | 251.5 | 452686.6 | 681.8 | 595.6–697.4 | 879515.2 | 663.5 | 611.3 | 56.7 |
| python-sample | import-linter | 28 | 0 | 1043.5 | 566.1 | 1108.0 | 869.9 | 533.1–1460.7 | 1060.6 | 884.4 | 28.1 | 28.3 |
| python-sample | ruff | 28 | 0 | 27.8 | 13.0 | 70.0 | 100.0 | 62.7–383.7 | 77.2 | 121.3 | 17.7 | 18.0 |
| python-sample | ty | 28 | 1 | 78.2 | 21.0 | 1116.6 | 1801.5 | 1343.4–2483.1 | 1582.5 | 3006.2 | 90.0 | 89.9 |
| product-tree | oxlint | 288 | 0 | 990.5 | 308.7 | 2440.7 | 2292.1 | 1386.4–2569.8 | 3595.7 | 3471.9 | 143.7 | 143.0 |
| product-tree | ruff | 291 | 0 | 17.5 | 52.3 | 252.7 | 802.3 | 479.4–877.6 | 405.8 | 1375.2 | 21.3 | 21.0 |
| product-tree | ty | 291 | 0 | 56.3 | 36.0 | 12423.5 | 16802.8 | 13971.1–20914.4 | 20515.2 | 31661.4 | 260.2 | 260.6 |

## Seeded defects and healthy controls

| Case | Expected | Native | Existing | Combined | Additional labels |
| --- | --- | --- | --- | --- | --- |
| native-python-healthy | 0 | 0 | 0 | 0 | 0 |
| native-python-violations | 4 | 4 | 0 | 4 | 0 |
| native-protected-healthy | 0 | 0 | 0 | 0 | 0 |
| native-protected-violations | 2 | 2 | 0 | 2 | 0 |
| clean-healthy | 0 | 0 | 0 | 0 | 0 |
| clean-violations | 14 | 11 | 1 | 14 | 0 |
| modular-healthy | 0 | 0 | 0 | 0 | 0 |
| modular-violations | 9 | 7 | 1 | 9 | 0 |

| Case | Phase | First wall | Warm wall | Warm range | First CPU | Warm CPU | First MiB | Warm MiB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| native-python-healthy | existing | 11.9 | 34.6 | 34.0–52.8 | 10.1 | 23.4 | 5.7 | 5.7 |
| native-python-healthy | native | 5003.5 | 4529.8 | 3192.9–9353.1 | 5115.2 | 4579.8 | 27.7 | 27.8 |
| native-python-healthy | plan | 71.8 | 150.6 | 109.2–184.4 | 68.2 | 118.1 | 6.6 | 6.6 |
| native-python-healthy | test_signature | 146.4 | 50.5 | 13.9–51.0 | 102.9 | 31.6 | 4.4 | 4.4 |
| native-python-healthy | verify | 226.9 | 316.6 | 292.3–407.0 | 164.7 | 236.6 | 7.2 | 7.2 |
| native-python-healthy | combined | 5678.1 | 5237.3 | 3680.8–9924.1 | 5642.2 | 5058.6 | 27.7 | 27.8 |
| native-python-violations | existing | 14.7 | 18.3 | 16.5–55.9 | 12.8 | 15.0 | 5.8 | 5.8 |
| native-python-violations | native | 6338.0 | 3164.3 | 2346.9–6123.0 | 5054.8 | 3369.5 | 27.6 | 27.4 |
| native-python-violations | plan | 87.0 | 115.6 | 99.7–277.3 | 69.1 | 98.2 | 6.6 | 6.6 |
| native-python-violations | test_signature | 31.6 | 28.2 | 24.3–33.0 | 22.3 | 24.7 | 4.4 | 4.4 |
| native-python-violations | verify | 763.6 | 107.5 | 94.4–160.1 | 502.9 | 88.9 | 7.2 | 7.2 |
| native-python-violations | combined | 7496.2 | 3450.7 | 2592.8–6692.7 | 5870.6 | 3608.5 | 27.6 | 27.4 |
| native-protected-healthy | existing | 28.8 | 19.3 | 16.9–58.1 | 14.5 | 19.1 | 5.8 | 5.7 |
| native-protected-healthy | native | 3937.8 | 2858.5 | 2670.0–3696.2 | 3960.0 | 3063.5 | 27.6 | 27.6 |
| native-protected-healthy | plan | 95.2 | 140.3 | 133.4–156.3 | 84.0 | 123.2 | 6.5 | 6.4 |
| native-protected-healthy | test_signature | 38.5 | 43.6 | 27.9–46.5 | 34.6 | 29.4 | 4.4 | 4.4 |
| native-protected-healthy | verify | 138.9 | 196.2 | 166.4–223.2 | 114.2 | 177.1 | 7.1 | 7.4 |
| native-protected-healthy | combined | 4242.0 | 3459.9 | 3263.1–4055.7 | 4225.0 | 3405.4 | 27.6 | 27.6 |
| native-protected-violations | existing | 12.4 | 6.4 | 5.9–9.9 | 11.7 | 4.9 | 5.7 | 5.8 |
| native-protected-violations | native | 1054.2 | 4302.0 | 3729.6–4523.1 | 1118.9 | 4218.5 | 27.6 | 27.4 |
| native-protected-violations | plan | 184.9 | 104.8 | 95.4–148.9 | 143.0 | 81.5 | 6.7 | 6.5 |
| native-protected-violations | test_signature | 33.5 | 25.3 | 9.5–52.6 | 33.2 | 22.9 | 4.4 | 4.4 |
| native-protected-violations | verify | 189.1 | 174.3 | 107.4–189.5 | 164.8 | 121.0 | 7.2 | 7.2 |
| native-protected-violations | combined | 1488.6 | 4716.5 | 3990.2–4844.0 | 1487.0 | 4557.1 | 27.6 | 27.4 |
| clean-healthy | existing | 25.7 | 19.8 | 8.1–224.8 | 17.1 | 19.0 | 8.4 | 8.2 |
| clean-healthy | native | 14401.5 | 8876.8 | 5456.2–10001.6 | 23813.0 | 16944.7 | 89.1 | 93.7 |
| clean-healthy | plan | 102.1 | 87.7 | 65.6–126.3 | 89.7 | 75.9 | 6.8 | 6.5 |
| clean-healthy | test_signature | 34.1 | 91.7 | 15.5–116.7 | 15.7 | 91.0 | 4.4 | 4.4 |
| clean-healthy | verify | 92.4 | 256.6 | 96.8–329.5 | 71.8 | 235.5 | 9.8 | 9.7 |
| clean-healthy | combined | 14663.4 | 9398.8 | 5772.4–10641.8 | 24025.5 | 17470.4 | 89.1 | 93.7 |
| clean-violations | existing | 58.8 | 23.8 | 13.5–98.8 | 50.2 | 22.2 | 8.6 | 8.5 |
| clean-violations | native | 9901.3 | 9335.1 | 8942.1–9673.1 | 16182.7 | 17681.4 | 96.2 | 96.3 |
| clean-violations | plan | 172.7 | 113.7 | 111.2–176.6 | 159.8 | 101.9 | 6.4 | 6.5 |
| clean-violations | test_signature | 50.4 | 48.2 | 20.7–64.4 | 34.8 | 45.7 | 4.2 | 4.4 |
| clean-violations | verify | 338.7 | 282.5 | 275.1–356.2 | 246.0 | 227.0 | 10.1 | 10.2 |
| clean-violations | combined | 10530.1 | 9860.9 | 9435.1–10262.5 | 16674.3 | 18104.7 | 96.2 | 96.3 |
| modular-healthy | existing | 12.7 | 18.7 | 14.0–18.9 | 12.5 | 15.6 | 8.3 | 8.3 |
| modular-healthy | native | 8446.6 | 5578.4 | 5407.9–6562.2 | 15504.2 | 11314.2 | 95.0 | 90.1 |
| modular-healthy | plan | 89.2 | 69.9 | 56.8–81.2 | 74.3 | 67.6 | 6.5 | 6.5 |
| modular-healthy | test_signature | 40.9 | 19.9 | 14.0–36.6 | 33.9 | 19.4 | 4.4 | 4.4 |
| modular-healthy | verify | 109.8 | 107.8 | 99.6–126.7 | 86.4 | 93.2 | 9.6 | 9.7 |
| modular-healthy | combined | 8734.0 | 5802.8 | 5651.4–6759.9 | 15746.8 | 11524.2 | 95.0 | 90.1 |
| modular-violations | existing | 14.3 | 16.7 | 14.9–26.8 | 13.9 | 16.2 | 8.7 | 8.5 |
| modular-violations | native | 5365.6 | 6772.4 | 6757.9–9192.7 | 10108.0 | 12015.7 | 91.5 | 94.9 |
| modular-violations | plan | 67.8 | 104.5 | 59.8–112.3 | 61.2 | 91.7 | 6.3 | 6.4 |
| modular-violations | test_signature | 57.3 | 35.7 | 18.1–41.2 | 55.8 | 31.6 | 4.4 | 4.4 |
| modular-violations | verify | 176.8 | 139.7 | 104.2–156.1 | 140.6 | 124.1 | 10.0 | 10.1 |
| modular-violations | combined | 5687.8 | 7075.5 | 6962.3–9557.6 | 10385.8 | 12283.1 | 91.5 | 94.9 |

## Engine startup and architecture jobs

| Action | Command | First wall | Warm wall | Warm range | First CPU | Warm CPU | First MiB | Warm MiB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| startup | cargo-metadata | 24.9 | 24.9 | 20.5–38.8 | 24.7 | 24.0 | 11.3 | 11.2 |
| startup | clippy | 85.4 | 111.0 | 73.2–279.4 | 83.0 | 107.0 | 25.9 | 25.9 |
| startup | dependency-cruiser | 838.0 | 987.8 | 633.3–2436.8 | 994.7 | 1078.9 | 83.0 | 82.7 |
| startup | git | 8.3 | 6.2 | 4.3–11.7 | 8.1 | 5.1 | 1.2 | 1.2 |
| startup | import-linter | 1149.1 | 1673.2 | 478.7–4069.5 | 1123.9 | 1636.2 | 24.6 | 24.7 |
| startup | node | 21.4 | 15.1 | 13.9–18.8 | 21.0 | 14.8 | 17.5 | 17.4 |
| startup | oxlint | 115.9 | 191.6 | 105.4–310.7 | 124.0 | 194.6 | 59.3 | 59.6 |
| startup | python3.14 | 13.4 | 7.2 | 4.2–9.7 | 10.3 | 5.0 | 3.0 | 3.0 |
| startup | ruff | 12.2 | 13.1 | 6.4–20.3 | 9.9 | 12.6 | 5.8 | 5.8 |
| startup | tsrs | 1130.1 | 516.1 | 232.3–1220.1 | 1310.5 | 505.2 | 50.5 | 50.8 |
| startup | ty | 22.6 | 21.5 | 13.2–34.6 | 15.1 | 19.6 | 6.7 | 6.7 |
| graph | cargo-metadata | 508.0 | 645.7 | 280.8–1160.6 | 489.9 | 624.0 | 32.0 | 31.9 |
| graph | dependency-cruiser | 4152.6 | 4351.9 | 1404.1–5278.6 | 4536.3 | 5219.3 | 96.0 | 96.4 |
| graph | import-linter | 845.4 | 1579.3 | 1565.3–4654.1 | 825.0 | 1545.3 | 27.5 | 27.6 |

## Scanner worker comparison

Warm medians across both execution orders. Each order has one excluded first run followed by five warm pairs with alternating binary order. The last column counts pairs in which the shared queue had lower wall time. See [the recorded builds and workloads](results/scheduling.json).

| Project | Command | Static wall | Queue wall | Static CPU | Queue CPU | Static MiB | Queue MiB | Queue faster |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| lint-gate | source-scan | 534.5 | 439.8 | 737.3 | 677.2 | 15.2 | 16.2 | 7/10 |
| rivet | source-scan | 475.6 | 417.4 | 904.5 | 792.6 | 19.1 | 18.8 | 7/10 |
| python-sample | source-scan | 202.3 | 179.0 | 230.7 | 241.7 | 9.2 | 9.4 | 6/10 |
| product-tree | source-scan | 2856.3 | 1541.9 | 4965.2 | 3605.4 | 45.5 | 40.8 | 10/10 |
| lint-gate | scan | 243.2 | 144.6 | 481.8 | 408.5 | 14.1 | 14.6 | 8/10 |
| rivet | scan | 464.0 | 259.1 | 736.1 | 757.5 | 17.3 | 17.2 | 9/10 |
| python-sample | scan | 150.9 | 72.2 | 200.4 | 145.7 | 8.6 | 8.8 | 7/10 |
| product-tree | scan | 2036.8 | 827.3 | 3632.8 | 2736.0 | 30.2 | 27.3 | 9/10 |
| lint-gate | compare | 273.3 | 194.2 | 556.5 | 498.5 | 15.2 | 15.8 | 9/10 |
| rivet | compare | 541.6 | 359.5 | 995.7 | 864.7 | 18.9 | 18.8 | 9/10 |
| python-sample | compare | 104.2 | 69.9 | 166.7 | 146.8 | 9.0 | 9.2 | 6/10 |
| product-tree | compare | 2514.4 | 1546.9 | 4704.7 | 4403.1 | 45.1 | 40.0 | 9/10 |

## Earlier one-file PR measurements

These two samples compare the same original binary with `4e504b3109a6cfcd2b4df647cb30278b07334ee7`. The last Rust change since this earlier run concerned the opt-in Cargo verifier. The Source scanner produced exactly the same bytes across all four series. Keep the samples separate to see the effect of host variability. See [the earlier records](results/pr_history.json) for binary digests and load averages.

| Project | Binary | First wall | Warm wall | Warm range | First CPU | Warm CPU | First MiB | Warm MiB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| lint-gate | before | 690.6 | 1010.1 | 760.9–2196.1 | 649.0 | 860.0 | 11.2 | 11.2 |
| lint-gate | after | 182.0 | 334.0 | 288.3–627.3 | 359.3 | 666.0 | 15.6 | 16.1 |
| rivet | before | 1108.0 | 1300.9 | 1037.5–1470.5 | 1062.5 | 1233.2 | 13.9 | 13.9 |
| rivet | after | 418.9 | 422.6 | 334.4–801.5 | 964.8 | 862.9 | 19.2 | 19.3 |
| python-sample | before | 252.2 | 513.2 | 286.8–565.2 | 239.6 | 310.1 | 6.8 | 6.8 |
| python-sample | after | 99.2 | 169.7 | 134.7–572.9 | 155.2 | 318.5 | 9.2 | 9.3 |
| product-tree | before | 6237.1 | 6575.8 | 6550.6–7010.6 | 5963.2 | 6163.9 | 33.7 | 33.6 |
| product-tree | after | 2619.3 | 2212.7 | 1519.9–2606.6 | 7368.5 | 5068.0 | 40.6 | 40.5 |

### Independent repeat on the earlier build

| Project | Binary | First wall | Warm wall | Warm range | First CPU | Warm CPU | First MiB | Warm MiB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| lint-gate | before | 1245.6 | 2244.9 | 1317.7–3311.4 | 1106.3 | 1321.5 | 11.4 | 11.3 |
| lint-gate | after | 660.4 | 802.8 | 644.4–4369.1 | 697.7 | 687.6 | 15.3 | 15.4 |
| rivet | before | 2085.1 | 1614.9 | 1000.2–3802.7 | 1424.0 | 1502.7 | 13.8 | 13.9 |
| rivet | after | 673.4 | 383.8 | 307.7–465.2 | 789.9 | 752.2 | 17.7 | 18.4 |
| python-sample | before | 520.1 | 744.5 | 301.6–1028.3 | 373.7 | 677.0 | 6.7 | 6.7 |
| python-sample | after | 204.1 | 184.0 | 136.7–556.5 | 234.6 | 208.7 | 8.5 | 8.9 |
| product-tree | before | 9117.7 | 6043.4 | 4207.3–9734.8 | 8513.5 | 5580.6 | 33.4 | 33.6 |
| product-tree | after | 2967.7 | 2064.1 | 1348.6–4365.9 | 6091.4 | 4254.2 | 38.9 | 39.8 |

## Earlier experiment with batched protected reads

This experiment uses the two historical development builds identified in the [methodology](README.md).

| Fixture | Command | Build | First wall | Warm wall | Warm range | First CPU | Warm CPU | First MiB | Warm MiB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| native-python | plan | before | 202.7 | 408.2 | 101.8–423.3 | 190.7 | 349.3 | 6.2 | 6.2 |
| native-python | plan | after | 162.8 | 122.1 | 81.1–192.9 | 146.1 | 101.7 | 6.8 | 6.7 |
| native-python | check | before | 368.7 | 373.7 | 318.6–544.2 | 346.6 | 368.3 | 7.2 | 7.0 |
| native-python | check | after | 110.5 | 180.7 | 130.9–410.3 | 106.3 | 169.9 | 7.2 | 7.3 |
| clean | plan | before | 246.8 | 296.0 | 233.4–432.2 | 230.1 | 278.5 | 6.0 | 6.3 |
| clean | plan | after | 59.7 | 79.8 | 51.4–170.0 | 60.9 | 78.5 | 6.6 | 6.6 |
| clean | check | before | 204.0 | 380.4 | 310.2–800.2 | 186.5 | 338.6 | 9.9 | 10.1 |
| clean | check | after | 164.5 | 232.8 | 185.3–445.9 | 157.0 | 239.2 | 10.2 | 10.5 |
| modular | plan | before | 128.6 | 111.2 | 103.5–214.2 | 123.8 | 109.5 | 6.6 | 6.3 |
| modular | plan | after | 63.8 | 69.4 | 54.7–131.8 | 60.6 | 69.7 | 6.7 | 6.6 |
| modular | check | before | 326.8 | 196.9 | 131.2–260.4 | 315.8 | 185.8 | 9.9 | 9.8 |
| modular | check | after | 94.2 | 106.8 | 80.4–148.2 | 81.0 | 103.6 | 10.6 | 10.3 |
