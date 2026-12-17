# Ferrilee

A Rust prototype for one [Filee](https://github.com/KnifeLemon/Filee) workflow: hold **Ctrl**, drag a PNG in Windows Explorer, then drop it on a ring to save a **lossless WebP** beside the original.

The first milestone is a reliable gesture and a smaller idle footprint. **The gesture still needs a real Windows test. RAM savings have not been measured.** This build covers a single conversion, not Filee's full format library.

## Try the Windows x64 build

[**Download Ferrilee for Windows x64**](https://github.com/ejafee/ferrilee/raw/refs/heads/main/downloads/ferrilee-windows-x64.zip) · [SHA-256 checksum](https://github.com/ejafee/ferrilee/blob/main/downloads/ferrilee-windows-x64.zip.sha256)

This is a portable, **unsigned prototype**. No installer or admin rights are required. Check the archive with `Get-FileHash .\ferrilee-windows-x64.zip -Algorithm SHA256` before extracting it. Use the download above, not GitHub’s repository-wide **Code → Download ZIP**.

1. Extract the entire ZIP. Copy `samples\photo.png` into an empty, writable local folder. Close Filee or any other app using the same gesture.
2. Start **`ferrilee-tray.exe`** normally, without administrator rights. Look for a mint ring in the notification area, including the hidden icons. There is no main window.
3. In Explorer, hold **Ctrl** and left-drag that one PNG. Move away from the center of the floating circle. When the **WebP** ring turns mint and says **Release**, let go of the mouse.
4. Look for `photo.webp` beside the unchanged `photo.png`. Repeat the drop and check for `photo (2).webp`. The folder is the best way to check: Windows can suppress tray notifications.
5. Try **Esc** or drop on the center marked **Cancel**. Neither should produce a file. Outside the circle, Explorer can still perform an ordinary move or copy.

Click the tray icon to pause or resume Ctrl-drag, or choose **Exit Ferrilee** once the conversion finishes. If the ring doesn't appear, try the same file from the command line below. That separates gesture problems from image conversion problems.

## Command line

In PowerShell, from the extracted ZIP folder:

```powershell
.\ferrilee.exe .\samples\photo.png
.\ferrilee.exe convert .\samples\photo.png --to webp --json --quiet
```

Both commands write a file. Pass several paths to the CLI for a batch. Existing output names get a numeric suffix rather than being overwritten. Exit codes: `0` success, `1` conversion failure, `2` invalid usage or missing input. Use `--help` for more options.

## What this build handles

- **Input:** a static PNG with up to 8 bits per channel, including palette, grayscale and transparency. Animated PNG and 16-bit samples are rejected. Limits: 128 MiB input, 16,383 pixels per side and 16,777,216 pixels total.
- **Output:** local, lossless WebP. The result can be larger than the PNG. Embedded ICC and EXIF may be retained, including location data. This is not a metadata scrubber.
- **Tray:** one PNG and one job at a time, from Explorer or the Windows desktop. Use a local drive-letter path rather than a network share, a browser image or a virtual file.
- **Implementation:** the CLI and tray share the same Rust converter. The tray uses native Win32 drawing, mouse input and OLE drag-and-drop. Filee, .NET, FFmpeg and Rust Anything are not required to convert an image.

## Build and test from source

Use [stable Rust](https://rust-lang.org/tools/install/) and the [MSVC C++ build tools and Windows SDK](https://rust-lang.github.io/rustup/installation/windows-msvc.html) on Windows x64. From the directory containing `Cargo.toml`:

```powershell
cargo test --locked
cargo build --release --locked --bins
.\target\release\ferrilee.exe --help
.\target\release\ferrilee-tray.exe
```

On Linux, use `cargo test --locked` and `cargo build --release --locked --bin ferrilee` for the CLI. Cross-compiling for Windows puts the executables in a target-specific subfolder. Compilation alone does not test Explorer, screen scaling or notifications.

## Verify the experiment

- [QA and benchmarks](qa/README.md): check decoded pixels, file safety and cancellation. Compare Filee and Ferrilee on the same PC after five minutes idle and again after a conversion. Report both working set and private memory. Under 20 MB idle is a stretch goal, not a measured result.
- [Behavior comparison](docs/PARITY.md): reproduce the CLI checks using [Rust Anything](https://github.com/erkamyaman/rust-anything) and a separately supplied Filee reference. Filee's default WebP is lossy, so matching the workflow does not imply byte-identical files.

Ferrilee is an independent experiment inspired by [Filee by Myeonggu Kim (KnifeLemon) and contributors](https://github.com/KnifeLemon/Filee). The migration approach draws on [Rust Anything by Erkam Yaman](https://github.com/erkamyaman/rust-anything). This isn't an official build of either project. See the [third-party notices](THIRD-PARTY-NOTICES.txt) for dependency licenses.

## License

Ferrilee is released under the [MIT License](LICENSE). Dependencies and runtime components retain their respective licenses. The Windows ZIP includes toolchain notices under `runtime-notices/`.
