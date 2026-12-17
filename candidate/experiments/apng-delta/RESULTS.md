# APNG experiment results (Linux cloud, 17 Dec 2026)

**Adopt the rolling-memory writer. Keep the Rust implementation opt-in.**
Do not describe the whole Filee desktop app as lighter based on these tests.
The app and Windows runtime were not measured here.

## Real APNG writer

Control is Filee v2.6.0 commit c85d7a8846fbca556c258a0f047dd044bc5fd525, using
the original APNG writer with Magick.NET 15.0.0 and .NET 10.0.16. Candidate
has identical codecs, output layout and decode behavior. Linux x64 AMD EPYC 7763.

Three fresh-process runs per variant, 64 generated frames at 1280×720 with a
moving patch. The process already has the original frame collection in memory:

| Backend | Median peak working set | Range | Median before writing |
|---|---:|---:|---:|
| Filee v2.6.0 baseline | 458.5 MiB | 458.5–458.6 MiB | 216.4 MiB |
| Rolling C#, no Rust | 252.0 MiB | 248.7–252.4 MiB | 216.5 MiB |
| Rolling with Rust comparator | 252.3 MiB | 249.6–279.4 MiB | 216.5 MiB |

The rolling managed option reduced observed process peak by 206.5 MiB, or
45.0%, on this fixture. The load before writing was essentially unchanged.
That reduction comes from shorter lifetimes for frames and buffers, not a
switch to Rust. No changes are made to the already-held input frame collection.
These are not idle memory numbers; the whole APNG output remains buffered.
Concurrent cloud workloads made whole-route wall timings too noisy to claim
an elapsed-time improvement. Raw results: runs/whole-apng-linux.csv.

All nine output files were 10,685 bytes, matching in every chunk except the
timestamp embedded by ImageMagick. Normalized SHA-256:
3e611b86d41a6f7195a83e76f0f2d83db4576f21cdd606d6cab653a8f5e56a20.

## Rust delta only

For each frame pair the native kernel reads two pinned byte arrays and emits a
20-byte rectangle plus change flag. It is not an APNG encoder or codec. Median
times on the Linux cloud machine, representative 4K frame pairs, in µs:

| Pattern | Upstream C# | Comparable managed algorithm | Rust via P/Invoke |
|---|---:|---:|---:|
| Identical | 6,229 | 8,503 | 5,481 |
| Central patch | 10,502 | 15,432 | 6,687 |
| Sparse opposite edges | 5,829 | 391 | 264 |
| Horizontal band | 6,531 | 7,701 | 5,429 |
| Full change | 97.9 | 0.069 | 0.139 |

Input contents matter. The large improvement over old code on opposite-edge
changes is mostly algorithmic; in that same case the Rust wrapper was about
1.5× faster than a comparable C# implementation. The Rust wrapper takes an
extra ~0.07 µs compared with the faster C# control for full changes. These
measure only the crop calculation, not animation I/O, ImageMagick or the app.
Even had the Rust call been free, it would not explain the managed peak-memory
improvement above. Full native result tables: bench-linux.txt.

## Correctness evidence and limits

- Managed baseline, optimized managed algorithm and Rust agree in 6,000
  seeded differential cases through the .NET boundary, plus Rust's
  exhaustive small seam/tail tests for AVX2 and portable paths.
- Seven real animation cases per writer route checked duplicate and differing
  tick rates, cropped deltas, mixed dimensions/alpha, embedded EXIF, frame
  counts, loop metadata, sequence numbers, CRCs, and multi-chunk fdAT. Each was
  checked with the Rust option on and off and decoded by Filee's unmodified
  reader. Early and late cancellation preserved the destination correctly.
- Missing/corrupt/older-ABI native libraries and disabled native mode all fall
  back to managed. Rust has no external crates. The optional Windows x64 DLL
  cross-build exported ferrilee_apng_delta_v1, but running/benchmarking it
  on stock Windows with desktop signing policies remains a separate check.
- This is one source path. No claims about full-app startup, installer size,
  overall idle memory or performance on the target Windows machine.
