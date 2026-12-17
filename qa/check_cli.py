"""Black-box checks for Ferrilee. Never points the converter at personal files."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from PIL import Image, features


def require(value, message):
    if not value:
        raise AssertionError(message)


def make_inputs(folder):
    """Build small deterministic fixtures, including alpha and rejected formats."""
    p = folder / "photo.png"
    rgba = Image.new("RGBA", (19, 13))
    rgba.putdata([(13*x, 19*y, 7*(x+y), (0, 1, 63, 128, 240, 255)[(x+y) % 6])
                  for y in range(13) for x in range(19)])
    rgba.save(p)
    rgba.convert("RGB").save(folder / "photo 2 (図).PNG")
    rgba.convert("L").save(folder / "gray.png")
    palette = Image.new("P", (4, 2))
    palette.putpalette([255, 0, 0, 0, 255, 0, 0, 0, 255, 42, 26, 15])
    palette.putdata([0, 1, 2, 3, 2, 1, 3, 0])
    palette.save(folder / "palette.png", transparency=bytes([0, 42, 171, 255]))
    Image.new("I;16", (3, 2), 65530).save(folder / "sixteen.png")
    rgba.save(folder / "animated.png", save_all=True,
              append_images=[Image.new("RGBA", rgba.size, "orange")], duration=100, loop=0)
    rgba.convert("RGB").save(folder / "not-png.png", format="JPEG")
    (folder / "corrupt.png").write_bytes(p.read_bytes()[:42])


def snapshot(folder):
    # Includes all nested files, so stray outputs and partial writes also fail.
    return {f.relative_to(folder): f.read_bytes() for f in folder.rglob("*") if f.is_file()}


def invoke(exe, directory, *args, status=0):
    env = dict(os.environ, FILEE_DATA_DIR=str(directory.parent / "filee-profile"))
    proc = subprocess.run([str(exe), *args], cwd=directory, env=env, capture_output=True, timeout=45)
    require(proc.returncode == status, f"{args}: exit {proc.returncode}, expected {status}; "
            f"stderr={proc.stderr[:400]!r}, stdout={proc.stdout[:400]!r}")
    return proc.stdout


def convert(exe, folder, *inputs, status=0):
    raw = invoke(exe, folder, "convert", *inputs, "--to", "webp", "--json", "--quiet",
                 status=status)
    return json.loads(raw.decode("utf-8-sig"))


def validate_report(report, folder, pairs):
    require((report["converted"], report["skipped"], report["failed"]) == (len(pairs), 0, 0),
            f"wrong JSON counts: {report}")
    require(len(report["files"]) == len(pairs), f"wrong JSON result count: {report}")
    for row, (input_name, output_name) in zip(report["files"], pairs):
        require(row["state"] == "done", f"wrong JSON state: {row}")
        require(Path(row["source"]) == folder / input_name, f"incorrect source: {row}")
        require(list(map(Path, row["outputs"])) == [folder / output_name], f"bad path: {row}")


def check_images(folder, before, pairs, exact=True):
    after = snapshot(folder)
    outputs = {Path(output_name) for _, output_name in pairs}
    require(len(outputs) == len(pairs), "two conversions reported the same file")
    require(not outputs.intersection(before), "attempted to overwrite an existing file")
    require(after.keys() == before.keys() | outputs,
            f"unexpected files or missing outputs: {after.keys() ^ (before.keys() | outputs)}")
    for name in before:
        require(before[name] == after[name], f"input or pre-existing output changed: {name}")
    for source, output in pairs:
        with Image.open(folder / source) as a, Image.open(folder / output) as b:
            require(b.format == "WEBP" and b.size == a.size and b.n_frames == 1,
                    f"{output} is not a single WebP matching the source dimensions")
            src, dst = a.convert("RGBA"), b.convert("RGBA")
            require(src.getchannel("A").tobytes() == dst.getchannel("A").tobytes(),
                    f"{output} changed alpha")
            diffs = [abs(s - d) for i in range(src.width) for j in range(src.height)
                     if src.getpixel((i, j))[3] != 0
                     for s, d in zip(src.getpixel((i, j))[:3], dst.getpixel((i, j))[:3])]
            if exact:
                require(not any(diffs), f"{output} changed visible RGB (max error {max(diffs)})")
            else:
                print(f"  Filee reference {output}: mean absolute visible RGB difference "
                      f"{sum(diffs) / max(1, len(diffs)):.2f}/255 (informational)")


def check_metadata(exe, folder):
    exif = Image.Exif()
    exif[274] = 6
    exif[305] = "Ferrilee test"
    options = {"exif": exif}
    if features.check("littlecms2"):
        from PIL import ImageCms
        options["icc_profile"] = ImageCms.ImageCmsProfile(ImageCms.createProfile("sRGB")).tobytes()
    with Image.open(folder / "photo.png") as image:
        image.save(folder / "metadata.png", **options)
    before = snapshot(folder)
    convert(exe, folder, "metadata.png")
    check_images(folder, before, [("metadata.png", "metadata.webp")])
    with Image.open(folder / "metadata.webp") as converted:
        require(all(converted.getexif().get(k) == v for k, v in exif.items()), "lost EXIF tags")
        if "icc_profile" in options:
            require(converted.info.get("icc_profile") == options["icc_profile"], "altered ICC profile")
            print("  PASS: retained EXIF orientation, software and sRGB ICC profile")
        else:
            print("  PASS: retained EXIF; ICC check skipped (no LittleCMS in this Pillow build)")


def run(exe, folder, reference=False):
    # Run only the common contract on an explicitly supplied Filee CLI.
    for name in ("photo.webp", "photo (2).webp"):
        before = snapshot(folder)
        pairs = [("photo.png", name)]
        report = convert(exe, folder, "photo.png")
        if not reference:
            validate_report(report, folder, pairs)
        check_images(folder, before, pairs, exact=not reference)
    print("  PASS: convert, decode, alpha, source integrity, collision suffix")
    if reference:
        return

    before = snapshot(folder)
    pairs = [(name, Path(name).with_suffix(".webp").name)
             for name in ("gray.png", "palette.png", "photo 2 (図).PNG")]
    report = convert(exe, folder, *(src for src, _ in pairs))
    validate_report(report, folder, pairs)
    check_images(folder, before, pairs)
    print("  PASS: batch, palette transparency, grayscale, spaces, Unicode, .PNG")

    check_metadata(exe, folder)
    Image.new("1", (16384, 1)).save(folder / "wide.png")
    Image.new("1", (4097, 4096)).save(folder / "large.png")
    before = snapshot(folder)
    for name in ("sixteen.png", "animated.png", "not-png.png", "corrupt.png", "wide.png", "large.png"):
        report = convert(exe, folder, name, status=1)
        require((report["converted"], report["failed"]) == (0, 1),
                f"wrong failure counts for {name}: {report}")
        require(len(report["files"]) == 1 and report["files"][0]["state"] == "failed"
                and report["files"][0].get("error") and not report["files"][0].get("outputs"),
                f"unclear failure result: {report}")
        require(snapshot(folder) == before, f"failed conversion affected files: {name}")
    invoke(exe, folder, "convert", "photo.png", "absent.png", "--to", "webp", status=2)
    invoke(exe, folder, "convert", "photo.png", "--to", "bogus", status=2)
    require(snapshot(folder) == before, "usage errors affected files")
    print("  PASS: rejected 16-bit, APNG, fake/truncated PNG, oversize, missing input, bad target")

    report = convert(exe, folder, "corrupt.png", "gray.png", status=1)
    require((report["failed"], report["converted"]) == (1, 1)
            and [row["state"] for row in report["files"]] == ["failed", "done"],
            f"wrong mixed batch status: {report}")
    check_images(folder, before, [("gray.png", "gray (2).webp")])
    print("  PASS: mixed batch reports failure while saving the valid image")
    before = snapshot(folder)

    # Cover the short CLI form and a real multi-process name race.
    with ThreadPoolExecutor(max_workers=3) as pool:
        list(pool.map(lambda _: invoke(exe, folder, "photo.png"), range(3)))
    check_images(folder, before, [("photo.png", f"photo ({n}).webp") for n in range(3, 6)])
    print("  PASS: short command, three concurrent conversions, no lost or replaced files")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", nargs="?", type=Path, help="Ferrilee CLI executable, not the tray")
    parser.add_argument("--filee", type=Path, help="also run shared checks against filee-cli.exe")
    parser.add_argument("--fixtures", type=Path, metavar="NEW_DIR", help="create inputs only")
    args = parser.parse_args()
    if not features.check("webp"):
        parser.error("install a Pillow build with WebP support")
    if args.fixtures:
        if args.exe or args.filee:
            parser.error("--fixtures is a standalone command")
        args.fixtures.mkdir(exist_ok=False)
        make_inputs(args.fixtures)
        print(f"Created disposable inputs in {args.fixtures.resolve()}")
        return
    if not args.exe:
        parser.error("specify a Ferrilee CLI executable or --fixtures NEW_DIR")
    for binary, reference in ((args.exe, False), (args.filee, True)):
        if not binary:
            continue
        binary = binary.resolve(strict=True)
        if not binary.is_file():
            parser.error(f"expected an executable file: {binary}")
        print(f"Checking {binary}")
        with TemporaryDirectory(prefix="Ferrilee QA ") as tmp:
            directory = Path(tmp).resolve() / "data"
            directory.mkdir()
            (directory.parent / "filee-profile").mkdir()
            make_inputs(directory)
            run(binary, directory, reference)
    if not args.filee:
        print("No Filee control supplied. These results test Ferrilee, not full Filee parity.")


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, OSError, ValueError, KeyError, subprocess.SubprocessError) as exc:
        sys.exit(f"FAIL: {exc}")
