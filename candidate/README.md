# Ferrilee full-feature Windows candidate (pre-release source overlay)

This source overlay is separate from the Rust PNG-to-WebP prototype. The
candidate preserves the pinned upstream Filee v2.6.0 application and
conversion routes, with narrowly reviewed patches for portable identity and
app updates, deferred Windows toast startup, and rolling APNG frame buffers.
It is not yet an official/released build or a native Windows performance
claim.

## Reproduce the exact source tree

1. Fetch [Filee's v2.6.0 source](https://github.com/KnifeLemon/Filee/tree/c85d7a8846fbca556c258a0f047dd044bc5fd525)
   in a separate Git object store. Pin the commit SHA in `manifest.json`
   rather than trusting a mutable branch. Preserve the original license.
2. From the repository directory containing `candidate/`, run:

   ```powershell
   python candidate/assemble.py --verify-only
   python candidate/assemble.py --upstream path/to/verified-filee-repo --output path/to/new-ferrilee-build
   ```

   The output must be new; the script never writes to the input checkout or
   downloads, builds, installs or pushes anything. It checks the pinned
   commit and tree, patch bytes and exact scope. Only `include` patches
   apply; the reported integrated Git tree identifies the result.
3. Use `docs/FERRILEE-CANDIDATE.md` in the assembled source and use
   `-p:FerrileeCandidate=true` for both the app and CLI. Do not use
   `FileeRelease=true`, official signing or the official Setup builder.
   Record the reported integrated tree in the build and benchmark output.
4. Use the same Filee x64 portable controls, settings and engines when making
   Windows comparisons. [QA steps](qa/README.md) cover fixtures, repeatable
   CLI checks and locally measured GUI resource use. Native Explorer/donut tests
   and startup/idle measurements are separate from automated CLI comparison.
   `FILEE_EAGER_TOAST=1` rolls back just lazy Windows notification construction
   for diagnosis. Don't report a Windows speed or footprint gain from a Linux
   build or a microbenchmark alone.

## Excluded from the default candidate

- [Experimental Rust APNG delta](experiments/apng-delta/README.md): source,
  harness and a separate opt-in patch only; there is no DLL in this overlay.
  The managed change is the default, and no runtime's FFI mode is activated
  unless a locally built architecture-matched library and explicit opt-in
  are provided during a separate experiment. Both licenses are included.
- `reference/baseline-sidecars-audit.patch`: local review helper for the exact
  official upstream archive only. Not applied to or runnable against this
  derivative. Do not copy it into Windows packaging by default.
- No official installation/startup or Explorer package registrations,
  native builds, generated sample or benchmark artifacts, credential data,
  upstream Git config/history/workflows or GitHub runner/workflow activation.
  A private download should be hosted as an approved release asset after full
  tests, not committed as a giant Git file; the upstream Windows portable
  comparison ZIP alone is over 100 MiB.

## Source and credit

Filee, Copyright (c) 2026 Myeonggu Kim (KnifeLemon) and Filee contributors.
The source checkout preserves the [upstream MIT license](UPSTREAM-LICENSE.txt) and
[third-party notices](UPSTREAM-THIRD-PARTY-NOTICES.md); dependency and engine licenses remain separate. Ferrilee's
candidate overlay does not imply endorsement by Filee's maintainers.
