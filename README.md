# Ferrilee

Portable file conversion for **Windows x64**, based on [Filee 2.6.0](https://github.com/KnifeLemon/Filee/releases/tag/v2.6.0). Ferrilee keeps Filee’s desktop app and CLI, with targeted changes to startup work and animated PNG encoding.

## Download

**v0.2.0-preview.1** · [Windows x64 CI download](https://github.com/ejafee/ferrilee/actions/runs/50004778236/artifacts/17096131418) · [GitHub Releases](https://github.com/ejafee/ferrilee/releases)

Sign in to GitHub while the repository is private. The CI download expires **18 Dec 2026, 4:32 pm Malaysia time**. It contains `Ferrilee-Windows-x64-unsigned.zip`; extract this inner ZIP to get the app. Use the app ZIP, not **Code → Download ZIP**. This is an unsigned portable preview, separate from official Filee releases.

```powershell
Get-FileHash .\Ferrilee-Windows-x64-unsigned.zip -Algorithm SHA256
```

Expected SHA-256: `1baddcdc4426e6e15051528adf082e50736249c619ad37066da202e3e5b93809`

## Try it

1. Close Filee and extract the entire app ZIP to a new writable folder, separate from any Filee installation.
2. Open `Filee.exe` without administrator rights. Choose **Start fresh** if offered an import. The executable keeps its upstream name; About identifies the build as Ferrilee.
3. Try converting a copy of a file. Check **Settings → Engines** if a format needs an optional engine, or run `.\filee-cli.exe --help` for CLI options.

## What’s changed

- **Isolated settings.** The preview uses `ferrilee-data/` by default and doesn’t update itself from Filee.
- **Deferred notifications.** The Windows notification window is created when needed rather than at startup.
- **Less APNG buffering.** The writer reuses a small set of frame buffers instead of holding all frames in memory. The separate Rust experiment is not bundled.

## Checks and limitations

Both [Windows x64 jobs](https://github.com/ejafee/ferrilee/actions/runs/50004778236) passed: **11,115 tests passed and zero failed; some cases were skipped**. The run also verified CLI conversions, bundled-engine smoke checks, and opening and quitting Settings. Interactive Explorer drag-and-drop, shell integration, actual installer behavior, and Windows idle RAM are not verified. No Windows idle-memory or startup-speed savings are claimed.

## Build source

See the [candidate build guide](candidate/README.md), [pinned manifest](candidate/manifest.json), and [QA guide](candidate/qa/README.md). The app and CLI build with .NET 10 and `-p:FerrileeCandidate=true`.

The [original Rust PNG-to-WebP prototype](https://github.com/ejafee/ferrilee/tree/a679df596417294acf797295a13d50a14a6e2d25) retains its source and download.

Based on Filee by Myeonggu Kim (KnifeLemon) and contributors. See the [upstream MIT license](candidate/UPSTREAM-LICENSE.txt) and [third-party notices](candidate/UPSTREAM-THIRD-PARTY-NOTICES.md).
