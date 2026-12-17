# Ferrilee vs. Filee: first conversion

**Question:** Can a small Windows tray app preserve the Ctrl-drag-to-WebP workflow and use less memory while waiting? This is a test plan and source audit, not a claim of equivalent output or a measured speedup.

Reference releases: [Filee 2.6.0](https://github.com/KnifeLemon/Filee/releases/tag/v2.6.0) (`c85d7a8846fb`) and [Rust Anything 6.1.0](https://github.com/erkamyaman/rust-anything/releases/tag/v6.1.0) (`489969b887e6`). The links below point to the release sources, not a moving branch. Record the actual binary versions in any results.

## What should match?

| Check | Filee reference | Ferrilee experiment |
|---|---|---|
| Explorer | The [floating menu](https://github.com/KnifeLemon/Filee/blob/v2.6.0/docs/ARCHITECTURE.md#L32-L57) opens before the files are known. A successful drop signals **Copy**, never Move. | Hold Ctrl, drag a local PNG, release over WebP. Explorer keeps the original; the app writes a new WebP beside it. |
| Name collision | [Default conflict policy](https://github.com/KnifeLemon/Filee/blob/v2.6.0/src/Filee.Core/Presets/OutputRule.cs#L77-L82): [choose the next unused suffix](https://github.com/KnifeLemon/Filee/blob/v2.6.0/src/Filee.Core/Presets/OutputPathResolver.cs#L47-L67), starting at ` (2)`. | Run twice on `photo.png`: expect `photo.webp`, then `photo (2).webp`. Preserve the first result even with concurrent jobs. |
| CLI | [Filee CLI](https://github.com/KnifeLemon/Filee/blob/v2.6.0/src/Filee.Cli/Cli.cs#L64-L109) uses `--json --quiet` for a single result on stdout without progress events. | Check exit status, paths, counts and file states. Compare the actual folder too. Error wording and preset labels need not match to test the workflow. |
| Encoding | [Filee defaults](https://github.com/KnifeLemon/Filee/blob/v2.6.0/src/Filee.Core/Presets/Preset.cs#L856-L861) use quality 90 for `--to webp`; [lossless is optional](https://github.com/KnifeLemon/Filee/blob/v2.6.0/src/Filee.Engines/Magick/ImageEncoder.cs#L464-L492). | **Lossless only** for static PNGs up to 8 bits/channel. Verify dimensions, alpha and visible RGB against the PNG. File size and encoded bytes can differ. |
| Unusual images | Filee [auto-orients](https://github.com/KnifeLemon/Filee/blob/v2.6.0/src/Filee.Engines/Magick/ImageEncoder.cs#L323-L339) and [detects animation even under a .png extension](https://github.com/KnifeLemon/Filee/blob/v2.6.0/src/Filee.Engines/Magick/MagickImageConverter.cs#L147-L150). | Reject APNG and 16-bit input instead of flattening or silently reducing precision. Do not assume equivalent orientation, metadata or color management. EXIF can include location data. |

Filee's [exit codes](https://github.com/KnifeLemon/Filee/blob/v2.6.0/src/Filee.Cli/Cli.cs#L1-L23): **0** no failures (including skips), **1** conversion failed or cancelled, **2** usage or missing input, **3** no eligible files, e.g. an empty folder. A glob with no matches counts as missing, not an empty folder. Ferrilee does not implement Filee's folder scanner.

## Run two different comparisons

**1. Does it do the job?** From the Ferrilee project root, use Python 3.10+ with a WebP-capable Pillow build. Supply your own trusted Filee CLI. On Windows, `Filee.exe` is the GUI; [`filee-cli.exe` is the CLI](https://github.com/KnifeLemon/Filee/blob/v2.6.0/src/Filee.Cli/Program.cs#L1-L8). Adapt the paths to your release binaries.

```powershell
$ref = (Resolve-Path 'C:\Tools\Filee\filee-cli.exe' -ErrorAction Stop).Path
$rust = (Resolve-Path '.\target\release\ferrilee.exe' -ErrorAction Stop).Path
python .\qa\check_cli.py $rust --filee $ref
```

[The semantic checks](../qa/check_cli.py) use synthetic images. The Filee control only covers the shared subset. Dropping `--filee $ref` tests Ferrilee alone, not parity.

**2. What differs exactly?** Apply Rust Anything's [record/replay workflow](https://github.com/erkamyaman/rust-anything/blob/v6.1.0/docs/whole-apps.md#L87-L173) to the CLI. Its [C# bridge](https://github.com/erkamyaman/rust-anything/blob/v6.1.0/skills/rust-anything/languages/csharp.md#L1-L9) targets selected static methods, not the asynchronous job queue, Avalonia or Explorer drag events. This experiment exercises real processes, not an artificial translation of the GUI.

Use a trusted `rust-anything` on PATH and the same PowerShell session. The commands below create a **new temporary recording**. [`FILEE_DATA_DIR`](https://github.com/KnifeLemon/Filee/blob/v2.6.0/src/Filee.Core/Settings/UserDataStore.cs#L29-L47) isolates Filee's profile. Never record personal files: the cases retain inputs, outputs and local paths.

```powershell
$lab = Join-Path ([IO.Path]::GetTempPath()) ("Ferrilee-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $lab -ErrorAction Stop | Out-Null
Copy-Item -LiteralPath $rust -Destination (Join-Path $lab 'candidate.exe') -ErrorAction Stop
python .\qa\check_cli.py --fixtures (Join-Path $lab 'data')
if ($LASTEXITCODE -ne 0) { throw 'Fixture generation failed' }
$prior = $env:FILEE_DATA_DIR
Push-Location -LiteralPath $lab -ErrorAction Stop
try {
    $env:FILEE_DATA_DIR = Join-Path $lab 'profile'
    @'
{"name":"photo","args":["convert","data/photo.png","--to","webp","--json","--quiet"]}
{"name":"collision","args":["convert","data/photo.png","--to","webp","--json","--quiet"],"files":{"data/photo.webp":"preserve me"}}
{"name":"missing","args":["convert","data/missing.png","--to","webp","--json","--quiet"]}
{"name":"damaged","args":["convert","data/corrupt.png","--to","webp","--json","--quiet"]}
{"name":"animation","args":["convert","data/animated.png","--to","webp","--json","--quiet"]}
'@ | Set-Content -Encoding ascii -Path cases.jsonl -ErrorAction Stop
    rust-anything app record . --fresh data --inputs cases.jsonl --no-traps -- $ref
    if ($LASTEXITCODE -ne 0) { throw 'Recording failed' }
    rust-anything app replay .
    if ($LASTEXITCODE -ne 0) { throw 'Filee did not replay its own recording' }
    if (-not (Test-Path -LiteralPath 'rust/app-cases/photo.out/data/photo.webp')) {
        throw 'Missing reference WebP: inspect the Filee run before comparing'
    }
    rust-anything app replay . --build ./candidate.exe
    Write-Host "Candidate replay exit code: $LASTEXITCODE"
    Write-Host "Inspect $lab\rust\app-cases\replay-report.md"
} finally {
    $env:FILEE_DATA_DIR = $prior
    Pop-Location
}
```

`--fresh data` restores the fixtures for each run; `--no-traps` keeps this first pass to the five named cases. Inspect Filee's recorded stdout and written files before trusting any score. Replay compares streams, file contents, paths and removals. **Differences are expected**, including the lossless encoder and the APNG refusal. Keep those visible; do not waive mismatches just to get a green result. A passing CLI replay would still say nothing about the tray.

## Windows acceptance and memory

1. Run only one tray app at a time. Use an ordinary Explorer window and a disposable fixture. Confirm Ctrl-drag, repeat conversion, Ctrl pressed **after** drag starts and ordinary drag without Ctrl. Check focus, Escape, dropping outside the ring, unsupported input, a read-only destination and monitors with different scaling. No cancelled or rejected conversion may leave a partial output. Check normal Explorer behavior on ordinary drags.
2. Run [the measurement script](../qa/measure.ps1) separately on `Filee.exe` and `ferrilee-tray.exe`, with the same settings, machine and PNG. Compare at launch, after five minutes idle, immediately after conversion and five minutes later. Repeat three times and compare medians. Report time until the tray icon appears as approximate, not a precision startup trace.
3. Filee [releases caches and collects garbage after 30 quiet seconds](https://github.com/KnifeLemon/Filee/blob/v2.6.0/src/Filee.App/Services/MemoryTrimmer.cs#L14-L100) and [trims its Windows working set](https://github.com/KnifeLemon/Filee/blob/v2.6.0/src/Filee.Platform.Windows/ProcessMemory.cs#L8-L13). Report **resident working set** and **private committed bytes** separately in MiB, plus idle CPU as a percentage of one core. Under 20 MB idle is a stretch goal, not a result. Do not compare a CLI's peak usage to a tray's idle usage.

## Beyond this experiment

If the native gesture is reliable and the memory comparison is favorable, next test quality/metadata controls, more image routes, output rules, presets, progress/cancellation and watch folders. Filee also has document, archive, media and many other engines, plus installers, integrations and multiple operating systems. None follows from matching this single conversion. For media, evaluate a separately supplied FFmpeg instead of bundling it into the idle tray.

[Filee](https://github.com/KnifeLemon/Filee/blob/v2.6.0/LICENSE) and [Rust Anything](https://github.com/erkamyaman/rust-anything/blob/v6.1.0/LICENSE-MIT) are MIT-licensed. Retain the appropriate copyright and license text if distributing substantial copied portions. Filee's [third-party notices](https://github.com/KnifeLemon/Filee/blob/v2.6.0/THIRD-PARTY-NOTICES.md) cover separate licenses for fonts, icons, engines and libraries, including a GPL-enabled Windows FFmpeg build. Use distinct artwork and check the shipped Rust dependencies separately.
