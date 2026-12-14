| Workload | Statements | Nodes mounted | Updates per stream | Update p50 | Update p95 | GTK apply p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| flat | 200 | 200 | 6 | 3.38 ms | 25.84 ms | 25.38 ms |
| nested | 200 | 200 | 4 | 4.08 ms | 19.43 ms | 18.95 ms |
| form | 196 | 132 | 5 | 12.48 ms | 22.00 ms | 20.54 ms |
| table-like | 200 | 996 | 6 | 8.95 ms | 28.88 ms | 28.00 ms |
| chart-like | 200 | 794 | 10 | 21.17 ms | 34.76 ms | 22.14 ms |
| flat | 900 | 900 | 13 | 11.32 ms | 74.55 ms | 72.52 ms |
| nested | 900 | 900 | 6 | 20.25 ms | 67.08 ms | 59.91 ms |
| form | 898 | 600 | 8 | 29.37 ms | 63.83 ms | 57.82 ms |
| table-like | 900 | 4496 | 18 | 27.09 ms | 63.69 ms | 61.23 ms |
| chart-like | 900 | 874 | 12 | 80.72 ms | 114.59 ms | 59.00 ms |
| flat | 2000 | 2000 | 18 | 24.93 ms | 99.40 ms | 95.34 ms |
| nested | 2000 | 2000 | 10 | 38.10 ms | 116.36 ms | 109.27 ms |
| form | 1996 | 1332 | 11 | 55.83 ms | 79.36 ms | 70.12 ms |
| table-like | 2000 | 9996 | 10 | 91.08 ms | 167.19 ms | 106.05 ms |
| chart-like | 2000 | 398 | 19 | 96.88 ms | 134.07 ms | 114.64 ms |
