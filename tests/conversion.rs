//! Tests use the same API as the tray and the actual compiled CLI executable.
use std::{
    collections::HashSet,
    fs::{self, File},
    io::BufReader,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Barrier},
    thread,
};

use ferrilee::{convert_png_to_webp, ConversionError};
use image_webp::WebPDecoder;
use png::{BitDepth, ColorType, Encoder};
use serde_json::{json, Value};
use tempfile::tempdir;

fn png(path: &Path, color: ColorType, depth: BitDepth, data: &[u8]) {
    let mut encoder = Encoder::new(File::create(path).unwrap(), 2, 1);
    encoder.set_color(color);
    encoder.set_depth(depth);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(data).unwrap();
    writer.finish().unwrap();
}

fn sample(path: &Path) {
    png(
        path,
        ColorType::Rgba,
        BitDepth::Eight,
        &[255, 30, 5, 110, 7, 29, 39, 0],
    );
}

fn decode(output: &Path) -> Vec<u8> {
    let mut webp = WebPDecoder::new(BufReader::new(File::open(output).unwrap())).unwrap();
    assert_eq!(webp.dimensions(), (2, 1));
    let mut bytes = vec![0; webp.output_buffer_size().unwrap()];
    webp.read_image(&mut bytes).unwrap();
    bytes
}

fn cli(directory: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_ferrilee"))
        .current_dir(directory)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn png_pixels_round_trip_including_rgb_behind_transparency() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("多色 demo.final.PNG");
    sample(&source);
    let before = fs::read(&source).unwrap();
    let output = convert_png_to_webp(&source).unwrap();
    assert_eq!(output, dir.path().join("多色 demo.final.webp"));
    assert_eq!(decode(&output), [255, 30, 5, 110, 7, 29, 39, 0]);
    assert_eq!(fs::read(source).unwrap(), before);
}

#[test]
fn grayscale_and_palette_expand_without_color_loss() {
    let dir = tempdir().unwrap();
    let gray = dir.path().join("gray.png");
    png(&gray, ColorType::Grayscale, BitDepth::One, &[0b0100_0000]);
    assert_eq!(
        decode(&convert_png_to_webp(&gray).unwrap()),
        [0, 0, 0, 255, 255, 255]
    );

    let alpha = dir.path().join("gray-alpha.png");
    png(
        &alpha,
        ColorType::GrayscaleAlpha,
        BitDepth::Eight,
        &[17, 20, 99, 255],
    );
    assert_eq!(
        decode(&convert_png_to_webp(&alpha).unwrap()),
        [17, 17, 17, 20, 99, 99, 99, 255]
    );

    let palette = dir.path().join("palette.png");
    let mut encoder = Encoder::new(File::create(&palette).unwrap(), 2, 1);
    encoder.set_color(ColorType::Indexed);
    encoder.set_depth(BitDepth::One);
    encoder.set_palette(vec![1, 2, 3, 20, 21, 22]);
    encoder.set_trns(vec![37, 127]);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[0b0100_0000]).unwrap();
    writer.finish().unwrap();
    assert_eq!(
        decode(&convert_png_to_webp(&palette).unwrap()),
        [1, 2, 3, 37, 20, 21, 22, 127]
    );
}

#[test]
fn collisions_preserve_existing_file_and_directory() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("image.png");
    sample(&source);
    let first = source.with_extension("webp");
    fs::write(&first, b"keep").unwrap();
    fs::create_dir(dir.path().join("image (2).webp")).unwrap();
    let output = convert_png_to_webp(&source).unwrap();
    assert_eq!(output, dir.path().join("image (3).webp"));
    assert_eq!(fs::read(first).unwrap(), b"keep");
    assert!(dir.path().join("image (2).webp").is_dir());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 4);
}

#[test]
fn concurrent_saves_do_not_clobber_or_leave_temporary_files() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("same.png");
    sample(&source);
    let start = Arc::new(Barrier::new(4));
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let input = source.clone();
            let start = Arc::clone(&start);
            thread::spawn(move || {
                start.wait();
                convert_png_to_webp(&input).unwrap()
            })
        })
        .collect();
    let outputs: HashSet<_> = workers.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(outputs.len(), 4);
    for number in 1..=4 {
        let name = if number == 1 {
            "same.webp".to_owned()
        } else {
            format!("same ({number}).webp")
        };
        let path = dir.path().join(name);
        assert!(outputs.contains(&path));
        assert_eq!(decode(&path), [255, 30, 5, 110, 7, 29, 39, 0]);
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 5);
}

#[test]
fn rejects_damaged_png_missing_iend_and_wrong_extension() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("broken.png");
    fs::write(&source, b"this is not a PNG").unwrap();
    assert!(matches!(
        convert_png_to_webp(&source),
        Err(ConversionError::Decode(_))
    ));
    sample(&source);
    let mut bytes = fs::read(&source).unwrap();
    bytes.truncate(bytes.len() - 12);
    fs::write(&source, &bytes).unwrap();
    assert!(matches!(
        convert_png_to_webp(&source),
        Err(ConversionError::Decode(_))
    ));
    let fake = dir.path().join("wrong.jpg");
    sample(&fake);
    assert!(matches!(
        convert_png_to_webp(&fake),
        Err(ConversionError::Unsupported(_))
    ));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn rejects_animated_and_sixteen_bit_instead_of_silently_discarding_data() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("hi.png");
    png(
        &source,
        ColorType::Grayscale,
        BitDepth::Sixteen,
        &[0, 1, 2, 3],
    );
    assert!(convert_png_to_webp(&source)
        .unwrap_err()
        .to_string()
        .contains("16-bit"));
    let anim = dir.path().join("two-frames.png");
    let mut encoder = Encoder::new(File::create(&anim).unwrap(), 2, 1);
    encoder.set_animated(2, 0).unwrap();
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[12, 13]).unwrap();
    writer.write_image_data(&[14, 15]).unwrap();
    writer.finish().unwrap();
    assert!(convert_png_to_webp(&anim)
        .unwrap_err()
        .to_string()
        .contains("Animated"));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn filee_style_json_reports_an_absolute_source_output_and_no_progress_noise() {
    let dir = tempdir().unwrap();
    sample(&dir.path().join("photo.png"));
    let out = cli(
        dir.path(),
        &["convert", "photo.png", "--to", "webp", "--json", "--quiet"],
    );
    assert!(out.status.success());
    assert!(out.stderr.is_empty());
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["target"], "webp");
    assert_eq!(doc["converted"], 1);
    assert_eq!(doc["skipped"], 0);
    assert_eq!(doc["failed"], 0);
    let entry = &doc["files"][0];
    assert_eq!(entry["state"], "done");
    assert_eq!(
        PathBuf::from(entry["source"].as_str().unwrap()),
        dir.path().join("photo.png")
    );
    assert_eq!(entry["outputs"], json!([dir.path().join("photo.webp")]));
}

#[test]
fn cli_preflights_every_path_and_rejects_unknown_flags_before_writing() {
    let dir = tempdir().unwrap();
    sample(&dir.path().join("one.png"));
    for args in [
        &[][..],
        &[
            "convert",
            "one.png",
            "missing.png",
            "--to",
            "webp",
            "--json",
        ],
        &["one.png", "--overwrite"],
        &["one.png", "--to", "jpeg"],
        &["one.png", "--to"],
    ] {
        let out = cli(dir.path(), args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(!dir.path().join("one.webp").exists());
    }
}

#[test]
fn cli_can_handle_dash_names_quietly_and_reports_partial_failure() {
    let dir = tempdir().unwrap();
    sample(&dir.path().join("-odd.png"));
    let out = cli(dir.path(), &["--quiet", "--", "-odd.png"]);
    assert!(out.status.success());
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
    assert!(dir.path().join("-odd.webp").is_file());
    fs::write(dir.path().join("bad.png"), b"not png").unwrap();
    let out = cli(
        dir.path(),
        &["convert", "--json", "--quiet", "--", "bad.png", "-odd.png"],
    );
    assert_eq!(out.status.code(), Some(1));
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["converted"], 1);
    assert_eq!(doc["failed"], 1);
    assert_eq!(doc["files"][0]["state"], "failed");
    assert!(doc["files"][0]["error"].is_string());
    assert_eq!(doc["files"][0]["outputs"], json!([]));
    assert!(dir.path().join("-odd (2).webp").is_file());
}

#[test]
fn cli_filee_errors_keep_original_paths_and_explain_unsupported_options() {
    let dir = tempdir().unwrap();
    let out = cli(
        dir.path(),
        &[
            "convert",
            "none.png",
            "empty.png",
            "-t",
            ".WeBp",
            "--quiet",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stderr.is_empty());
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        doc,
        json!({"error":"not found: none.png","errorKey":"cli.not_found","paths":["none.png","empty.png"]})
    );
    for (args, key) in [
        (
            vec!["one.png", "--json", "-t", "jpeg"],
            "cli.unknown_format",
        ),
        (vec!["one.png", "--json", "--overwrite"], "cli.usage"),
    ] {
        let out = cli(dir.path(), &args);
        assert_eq!(out.status.code(), Some(2));
        let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(doc["errorKey"], key);
    }
}

#[test]
fn cli_deduplicates_paths_within_a_batch_but_not_across_invocations() {
    let dir = tempdir().unwrap();
    sample(&dir.path().join("same.png"));
    let out = cli(
        dir.path(),
        &["convert", "same.png", "./same.png", "-t", ".WeBp", "--json"],
    );
    assert!(out.status.success());
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["converted"], 1);
    assert!(dir.path().join("same.webp").is_file());
    assert!(!dir.path().join("same (2).webp").exists());
    assert!(cli(dir.path(), &["same.png"]).status.success());
    assert!(dir.path().join("same (2).webp").is_file());
}

#[test]
fn rejects_large_dimensions_before_allocation_and_invalid_checksum() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("limits.png");
    let encoder = Encoder::new(File::create(&source).unwrap(), 16_384, 1);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[0; 16_384]).unwrap();
    writer.finish().unwrap();
    assert!(convert_png_to_webp(&source)
        .unwrap_err()
        .to_string()
        .contains("too large"));
    sample(&source);
    let mut bytes = fs::read(&source).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&source, bytes).unwrap();
    assert!(matches!(
        convert_png_to_webp(&source),
        Err(ConversionError::Decode(_))
    ));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn dangling_symlink_is_not_followed_replaced_or_written_through() {
    let dir = tempdir().unwrap();
    let source = dir.path().join("image.png");
    sample(&source);
    let first = source.with_extension("webp");
    let destination = dir.path().join("outside");
    std::os::unix::fs::symlink(&destination, &first).unwrap();
    let output = convert_png_to_webp(&source).unwrap();
    assert_eq!(output, dir.path().join("image (2).webp"));
    assert_eq!(fs::read_link(first).unwrap(), destination);
    assert!(!destination.exists());
}
