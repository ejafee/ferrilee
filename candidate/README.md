# Ferrilee full-feature candidate

This source overlay is separate from the Rust PNG-to-WebP prototype. It
derives from [Filee v2.6.0](https://github.com/KnifeLemon/Filee/tree/c85d7a8846fbca556c258a0f047dd044bc5fd525)
and retains the [upstream license](UPSTREAM-LICENSE.txt), [third-party
notices](UPSTREAM-THIRD-PARTY-NOTICES.md), and engine manifests.
Use `python candidate/assemble.py --verify-only`, then assemble from an
independent verified upstream checkout. No compiled prototype or release
has changed. Native Windows parity and resource measurements are pending.

- Isolate the portable candidate and its manual app-update channel.
- Defer Windows toast startup, with `FILEE_EAGER_TOAST=1` as a diagnostic rollback.
- Roll APNG buffers in managed code; keep the existing codecs and behavior.
- Add parity and performance measurement tools in [QA](qa/README.md).
