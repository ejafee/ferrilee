# Ferrilee QA

Use a **disposable local folder**, not an original photo library or a sync folder. Nothing in these checks needs administrator rights. Use the CLI, not the tray, for automated checks.

## 1. Verify the command line

In the project root on Windows, with Python 3.10+ and a Pillow build supporting WebP:

```powershell
py -m pip install Pillow
py qa/check_cli.py .\target\release\ferrilee.exe
```

Point the command at the actual CLI path if using a prebuilt package, a cross-target build, or debug mode. Linux example: `python3 qa/check_cli.py target/release/ferrilee`. This is a test dependency, not a runtime requirement. A failure prints diagnostics and exits nonzero. Inputs and outputs are created in disposable directories; the CLI is run as a separate process, not imported as a Rust library.

The checker compares dimensions, all alpha samples, and every visible RGB channel using Pillow's independent WebP decoder. Fully transparent RGB is ignored. It checks JSON paths and outcomes, collisions (including concurrent runs), source integrity, error handling, EXIF and, if Pillow provides LittleCMS, ICC. Size-limit fixtures are small compressed single-bit PNGs. It does not benchmark conversion speed or certify Filee parity.

For an optional control, append `--filee C:\Filee\filee-cli.exe` using a trusted installation of Filee 2.6.0 in a test profile. The checker sets a temporary `FILEE_DATA_DIR` and runs only two ordinary conversions against Filee; it verifies preservation, geometry, alpha and names, and reports visible RGB error rather than demanding lossless color from Filee's default lossy preset. The original application's handling of its own settings is not sandboxed. Do not run two apps against the same files concurrently for this comparison. See [parity notes](../docs/PARITY.md) for the separate Rust-Anything replay workflow.

## 2. Windows Explorer acceptance

For a quick test copy the bundled `samples\photo.png` to an empty local folder. For the complete set of examples, run `py qa/check_cli.py --fixtures demo-inputs` (the destination must not exist). If Python isn't installed, a disposable copy of a small transparent 8-bit PNG is enough for the basic drag test. Run the GUI at the same ordinary privilege level as Explorer, with Filee and other drag tools closed. Use the actual supported Windows build, not an emulated shell.

| Check | Pass condition |
|---|---|
| Start `ferrilee-tray.exe` | Tray icon appears (possibly in the overflow menu); Explorer keeps focus. |
| Hold Ctrl, drag `photo.png` from Explorer, then drop onto the WebP segment | The ring accepts the file, shows a copy action, dismisses on drop, and creates `photo.webp` in the source folder. Open the file to verify it renders. The original is still present and byte-identical. |
| Repeat, including starting the drag before pressing Ctrl | The first WebP is intact, and a successful second conversion creates `photo (2).webp`. Note if late Ctrl differs. |
| Press Esc, release over the center, or drop outside the overlay | No unwanted conversion or stuck overlay. Releasing Ctrl alone does **not** cancel an activated gesture. Native Explorer may copy or move a drop outside the ring. |
| Pause via tray, try Ctrl-drag, then resume and repeat | No capture while paused. Conversion works again after resuming. |
| Drag normally without Ctrl; Ctrl-drag text; select multiple files; try a non-PNG | No conversion. Ordinary Explorer gestures still work, including normal copying to a different test folder. |
| Try `corrupt.png`, `animated.png`, `sixteen.png`, then a valid PNG again | No bogus WebP or leftover partial file. A clear failure is preferable to silent rejection; the next valid conversion works. |
| Test on a scaled display and a monitor left of primary, when available | Menu and active hit area stay aligned near screen edges; no permanent overlay. |
| Exit through the tray | The icon and process disappear; ordinary drags still work. |

Use `Get-FileHash .\demo-inputs\photo.png` before and after to verify the source, and hash the first WebP before the second drop. A successful cross-compile does **not** verify these observations.

## 3. Measure idle cost on the same Windows computer

Compare release builds on AC power using the same screen scaling, PNG, folder type and power plan. Avoid downloads and background maintenance. Finish onboarding once, exit the app, and ensure no other instance is active. Expand the tray so the icon is visible. Run one app per trial, exit it through the tray, then use a fresh folder of the same inputs for the other. Adapt paths below. Do not weaken execution policy to run a script.

```powershell
.\qa\measure.ps1 -App C:\Filee\Filee.exe -SaveAs .\filee-1.csv
.\qa\measure.ps1 -App .\target\release\ferrilee-tray.exe -SaveAs .\ferrilee-1.csv
```

Press Enter when the tray icon appears. After five idle minutes, convert one image, then immediately press Enter once the WebP exists. The script samples again after another five minutes. Alternate test order across at least three trials, saving to new filenames. Compare medians of the **same** phase and metric. `-SettleSeconds 10` is only a smoke test.

- `ApproxReadySeconds` includes human reaction time; do not interpret small differences as a startup win.
- `WorkingSetMiB` measures resident pages; `PrivateMiB` measures private committed memory. Filee can trim its working set after idle, so report both. A sub-20 MiB working set is a stretch target, not a verified result.
- `IdleCpuPercentOfOneCore` uses CPU time over the last 30 idle seconds, not machine-wide utilization. Tray-ready and immediate post-conversion samples intentionally have no idle CPU value.
- Only the original process is measured, not child processes, transient peak memory or conversion duration. If a launcher hands off to another process, use the real GUI executable. Share the four rows per trial with the Windows build number, app versions and any observed drag failures.
