# Ferrilee APNG experiment

This optimizes one writer in **Filee v2.6.0**; it does not replace Filee, any
codec, or the desktop app. Reference: KnifeLemon/Filee commit
c85d7a8846fbca556c258a0f047dd044bc5fd525, src/Filee.Engines/Magick/Apng.cs.
The original code used for control tests retains Filee's MIT license.

## Two independent patches

- **Adopt the managed memory change.** Apply patches/0001-roll-apng-frame-buffers.patch
  to clean v2.6.0. The writer holds at most two RGBA snapshots and cloned frames
  plus the temporary crop being encoded, instead of buffering one for every
  frame. It patches the final acTL frame count and CRC in the existing seekable
  MemoryStream, then saves its already populated logical bytes without a
  ToArray copy. The encoded output remains in memory and the caller still holds
  the original frame collection. This change is not about desktop idle RAM.
- **Keep Rust optional.** Patches/0002-opt-in-rust-apng-delta.patch goes on top
  of 0001 only when testing Rust. Its versioned FFI call borrows pinned byte
  arrays without copies, compares all RGBA bytes, and uses an AVX2 runtime
  check with a portable Rust fallback. Filee uses the original managed method
  if the optional library/support is absent or the call refuses. The app only
  loads the library from its own directory; no PATH or working-directory search.

Both patches retain the same ImageMagick codecs, frame composition,
transparency, color/metadata, output paths, frame delays, looping, sequence
numbers, dispose/blend behavior, and the existing reader. The final path is
untouched until encoding completes, including on cancellation.

## Reproduce

Rust 1.88+ and .NET 10 are required. The smoke harness locks Filee's exact
Magick.NET 15.0.0 dependency. Use only disposable fixture paths.

    cargo test --locked --release
    cargo clippy --locked --all-targets -- -D warnings
    cargo build --locked --release
    dotnet build bench/Benchmark.csproj -c Release
    dotnet restore apng-smoke/ApngSmoke.csproj --locked-mode
    dotnet build apng-smoke/ApngSmoke.csproj -c Release --no-restore

For native-mode testing, copy the library for the host CPU into each host's
bin/Release/net10.0 directory. It is ferrilee_apng_delta.dll on Windows,
libferrilee_apng_delta.so on Linux, or libferrilee_apng_delta.dylib on macOS.
Set the environment variable FERRILEE_APNG_DELTA=1, then run:

    dotnet bench/bin/Release/net10.0/Benchmark.dll
    dotnet apng-smoke/bin/Release/net10.0/ApngSmoke.dll

Retest missing/disabled library with FERRILEE_APNG_DELTA=0:

    dotnet bench/bin/Release/net10.0/Benchmark.dll --fallback
    dotnet apng-smoke/bin/Release/net10.0/ApngSmoke.dll

For the optional full app experiment, build the patched derivative with
-p:FerrileeApngDeltaNativeLibrary=<absolute path to local, trusted,
architecture-correct library>, then run with FERRILEE_APNG_DELTA=1. Do not ship
the DLL by default or treat Linux and cross-compile tests as Windows runtime
validation. Apply normal runtime-notice and code-signing procedures if shipping.

## Measurements

Use a fresh process for each run, specifying a new temporary output filename.
Set FERRILEE_APNG_DELTA=0 for baseline and rolling, 1 for native:

    dotnet apng-smoke/bin/Release/net10.0/ApngSmoke.dll --measure baseline before.apng
    dotnet apng-smoke/bin/Release/net10.0/ApngSmoke.dll --measure rolling after.apng
    dotnet apng-smoke/bin/Release/net10.0/ApngSmoke.dll --measure native native.apng
    python3 compare_apng.py before.apng after.apng native.apng

The whole-route tests generate 64 frames at 1280×720 with a small moving patch.
They report process working set before encoding, process peak working set, writer
wall time and output size/hash. ImageMagick retains a wall-clock tIME timestamp,
so compare_apng.py checks every CRC and compares all chunks and encoded payloads
except that timestamp. The separate fixture checks compare decoded frames,
animation delays, frame/loop counts, disposal, blending, crops and CRCs.
The microbenchmark measures the Filee loop, an algorithmically comparable
managed control, and the full Rust P/Invoke call using the same RGBA canvases.

See RESULTS.md for what was measured and what still needs a Windows run.
