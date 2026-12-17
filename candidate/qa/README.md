# Filee 2.6.0 parity and performance lab

**Goal:** keep Filee's existing offline features, default conversions, Explorer/tray behavior, setup, and engine availability while using fewer resources. This is a release gate and measurement tool, not a checklist with automatic pass marks. A working CLI sample does not validate the GUI, Windows packaging integration, or every codec.

**Baseline:** [Filee v2.6.0](https://github.com/KnifeLemon/Filee/releases/tag/v2.6.0), source commit `c85d7a8846fbca556c258a0f047dd044bc5fd525`. For Windows x64 use `Filee-2.6.0-win-Portable.zip`, SHA-256 `2ef292df94144f5951c81c5f8c1f8bb801a23f6b1ca04d5ec5c74f82c11d6d5f`, and separately `Filee-2.6.0-win-Setup.exe`, SHA-256 `0c65b1ca3a73ae07a5030ec725e9ccccd48fc2fd0162f421cff25727950854e2`. These are different deliverables. The official portable is **176,279,462 bytes** transferred, **371,465,692 bytes** logical unpacked file sizes, and **486 files**. Logical unpacked bytes are not allocated disk space. Use matching architecture and release build configuration. ARM64 is a separate lab, not mixed into the x64 A/B.

## Portable ZIP and CLI checks

Use a clean, disposable Windows test user or VM. Do not point these scripts at your installed Filee profile, an existing job folder, or personal material. Verify downloaded hashes against the [official v2.6.0 release](https://github.com/KnifeLemon/Filee/releases/tag/v2.6.0). Use trusted builds; running the harness does not sandbox any executable. Get Python 3.10+; Pillow and PyMuPDF provide independent decoded image and rendered PDF comparison. Install these and psutil (for process-tree sampling) **before going offline**, from sources you trust. The scripts themselves do not download dependencies, modify your network, touch your existing profile or repo, or install the app.

```powershell
py -m pip install Pillow PyMuPDF psutil
py .\compare.py --baseline C:\Lab\baseline\filee-cli.exe --candidate C:\Lab\candidate\filee-cli.exe `
  --baseline-zip C:\Lab\Filee-2.6.0-win-Portable.zip --candidate-zip C:\Lab\Filee-candidate-win-Portable.zip `
  --out C:\Lab\smoke-01 --timeout 120 --benchmark-pairs 3
```

Use `--quick` for an initial subset or `--only pdf-split --only archive-extract` for named cases. Full conversion smoke with the representative route list is a release precheck; `--routes all` checks the entire reported routing matrix, which runs a fresh CLI invocation for each source format and is considerably slower. Use `--self-check` to run the public build twice as a harness calibration. A self-check is not a candidate test. Missing baseline dependencies are not a pass.

- **Catalog:** compares the full reported format/preset list, source → target routes (including missing engines), offered engines, and readiness plus system/own copy. A listed route or executable is not proof the engine works.
- **Actual outputs:** synthetic cases exercise the default image encoder, JPEG quality, Unicode/globs, conflicts, source immutability, date preservation, JSON outcomes/events, PDF selection/split/merge, archives, DOCX/HWPX, CSV/Excel, data, subtitles, contacts/calendar, e-mail attachments, EPUB, Obsidian Canvas, vectors, models, preview-only G-code, and optional engine routes. Exact bytes or normalized semantics are compared. The independent PDF check compares geometry, text, page pixels at 96 dpi, links, outline, and stable metadata when PyMuPDF is present. The date check covers **mtime** only. Review creation-time and visual/accessibility behavior separately.
- **Packaging:** inventories matching x64 ZIPs without extracting; buckets explain which changes drove size. Checks GUI/CLI entry points and shim, portable marker, Explorer integration artifacts, bundled 7-Zip/rhwp and their shipped notices. Lists removed/added/changed files. Removed runtime `.dll` files can mean single-file repacking or broken behavior; only native smoke/engine tests resolve that. Check signatures, licensing, install/upgrade/uninstall and native library compatibility separately.
- **Timing:** active measurements use the same three-image batch and verify outputs. Alternating A/B then B/A reduces order bias but does not reset disk caches. Process-tree peaks are sampled lower bounds and working sets may double-count shared pages. Results do not establish tray idle savings. Baseline blockers or candidate diffs suppress active benchmarks.
- **Outputs:** `report.json` records status, diffs, blockers, package deltas and payload fingerprints. Individual result JSON, file outputs and route inventories are under the result directory. Exit 0 means current comparison passed, **not** all features verified. Exit 1 means a candidate mismatch; exit 3 means a baseline/setup blocker. Keep NOT RUN cases visible. Test in a clean account/VM with identical settings and engine versions; ambient PATH and programs installed in known locations are still detectable.

### Optional engines, offline profiles

Run at least twice in distinct result folders: pristine (bundled engines only, no reused profile) and provisioned (same optional engines/models/resources). An air-gapped or network-disabled test VM without additional engine installations is the only way to show results were not supported by host tools or downloads. `--offline-attested` records your verification; it does **not** disconnect anything. Settings and update checks can use the internet unless disabled or blocked.

The [CLI help](https://github.com/KnifeLemon/Filee/blob/v2.6.0/src/Filee.Cli/Help.cs#L66-L90) and [offline engine documentation](https://github.com/KnifeLemon/Filee/blob/v2.6.0/docs/ENGINES.md#optional-engines) define `engines download <id> -o <folder>` on a connected staging test machine. Stage only this version's official engine files; on the isolated VM the harness uses local files only on explicit `--offline-files`. Filee verifies pinned size and SHA-256. Do not pass a live engine folder or a profile with personal settings. Allow ample space, especially for LibreOffice. Get authorization before downloading or installing third-party software externally.

```powershell
py .\compare.py --baseline C:\Lab\baseline\filee-cli.exe --candidate C:\Lab\candidate\filee-cli.exe `
  --out C:\Lab\offline-ffmpeg-01 --offline-attested `
  --offline-files ffmpeg=C:\Lab\staged-ffmpeg --require-engine ffmpeg --timeout 900
```

Repeat for other supported engines as relevant. Use the official GUI to exercise tools not covered by the generic CLI: specific OCR languages, speech-to-text models, image upscaling, metadata edits without re-encoding, user engine paths, failed checksum rollback, and removing Filee's downloaded copy without touching a system copy. A successful output is not proof of a specific engine route if fallback exists; verify the selected route and version in logs or native tests.

## GUI / shell acceptance

Use a normal Explorer window and ordinary matching privilege level. Close competing drag utilities and the other Filee build. True portable mode disables installed shell/startup registration, so test setup builds separately in disposable Windows accounts. Opt into only the integration under test.

| Family | Compare baseline and candidate |
|---|---|
| Startup/settings | First run Start fresh, decline import, compare defaults; tray readiness; Home, settings, engines, library, history and presets; change and restart; export/import of synthetic presets; keyboard shortcuts, tray pause/exit, profile migration. |
| Windows shell | Exact Ctrl-drag and donut; click/drop, multiselect and mixed types; cancel/Esc/outside; focus restoration; Explorer tabs and Desktop; screen-edge and mixed DPI; ordinary drag still works; COPY not MOVE. Installed: context menus, MSIX/classic fallback, startup/cleanup for this copy only. |
| Job lifecycle | Progress, ETA, completion/first toast, repeated jobs, cancel before/while active, errors, missing engines, existing-file dialogue, permissions, locked files, two concurrent jobs; Watch folder restart and no reprocessing of outputs. No unwanted source edits or remnants. |
| Tools | PDF preview/page tools, crop/rotate/metadata, movement and exact seeks, OCR models, Markdown/office and multimedia, archives, fonts, rare/16-bit files and capabilities not covered by the smoke cases. |
| Installer | Clean install, upgrade/rollback and uninstall, space/Unicode paths, missing runtime behavior, versions/signature, and offline engines. Do not install into the user's actual Windows account to test. |

### Measure the same desktop build on the same PC

Match Windows build/architecture, profiler settings, display scaling, power plan, input/output folder type, presets, optional engine versions and fonts. Use the same ordinary drag workflow and file for each trial. Reject runs with errors, different routing, invalid outputs, or unmatched background load. Alternate AB/BA across at least three measured trials each. Keep cold after comparable reboots separate from warm. Copy an untouched fixture for each trial:

```powershell
py .\fixtures.py C:\Lab\fixtures
New-Item -ItemType Directory C:\Lab\gui-results
.\measure-gui.ps1 -App C:\Lab\baseline\Filee.exe -Lab C:\Lab\gui-results -Label Baseline -PrepareOnly
.\measure-gui.ps1 -App C:\Lab\candidate\Filee.exe -Lab C:\Lab\gui-results -Label Candidate -PrepareOnly
.\measure-gui.ps1 -App C:\Lab\baseline\Filee.exe -Lab C:\Lab\gui-results -Label Baseline -Trial 1
.\measure-gui.ps1 -App C:\Lab\candidate\Filee.exe -Lab C:\Lab\gui-results -Label Candidate -Trial 1
```

Exit via the tray between each command. Use equivalent engines in the separate prepared profiles. Compare working set (resident), private commit, idle CPU as percent of **one** core, and handle/thread counts. Filee [trims its working set](https://github.com/KnifeLemon/Filee/blob/v2.6.0/src/Filee.App/Services/MemoryTrimmer.cs) after about 30 quiet seconds; four phases sample tray ready, 5 min idle, just converted, and 5 min idle after conversion. Manual tray/gesture timings include reaction time; confirm small changes with recorded timestamps or a suitable Windows trace if authorized. GUI snapshots do not establish job peak memory; use active comparison separately.

For candidates that support `FILEE_EAGER_TOAST=1`, use **the same candidate binary** on two equivalently prepared labels with and without `-EagerToast`. Check first conversion progress and first toast as well as tray readiness; moving the wait from start to the first job is not automatically a win. Record resulting outputs, per-phase medians/ranges, any first-toast delays and native acceptance failures. Without repeated native runs, say **not measured**, not “lighter.”

## Source-side checks

Keep the upstream [matching SDK](https://github.com/KnifeLemon/Filee/blob/v2.6.0/global.json) and [.NET Windows x64 test patterns](https://github.com/KnifeLemon/Filee/blob/v2.6.0/.github/workflows/build.yml). Stage needed engine dependencies after authorization in an isolated environment. Use these commands as developer actions; this harness never executes them automatically:

```powershell
dotnet test tests/Filee.App.Tests -c Release --blame-crash --blame-hang-timeout 5m --logger trx --results-directory QA-TestResults/app
dotnet test Filee.slnx -c Release --filter 'FullyQualifiedName!~Filee.App.Tests' --logger trx --results-directory QA-TestResults/rest
```

Set `FILEE_TEST_EXIFTOOL` to the intended ExifTool, and `FILEE_TEST_FFMPEG=required` with `FILEE_TEST_FFMPEG_FOLDER` to the paired Filee-supplied FFmpeg folder for exact-seek/video, as [upstream CI](https://github.com/KnifeLemon/Filee/blob/v2.6.0/.github/workflows/ci.yml) does. Tests that early-return without an engine do not validate it. Collect outcomes and skipped/early-return coverage per project: App (rendering/dialogs/progress), CLI (options/catalog/JSON/exit status), Core (routing/presets/jobs/watch), Engines (resource, media/PDF, portable discovery), Platform (Windows shell integration), Setup (runtime checks, rollback/uninstall). In a clean test system run upstream setup sandbox checks after verifying the pinned scripts. Add candidate-specific tests rather than replacing upstream coverage. Rust-Anything CLI replay is complementary and needs separate provenance/authorization; a replay pass cannot certify the GUI or entire app.
