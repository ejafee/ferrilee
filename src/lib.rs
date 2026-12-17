//! Small, offline PNG → lossless WebP converter shared by the CLI and tray.
#![forbid(unsafe_code)]

use std::{
    error::Error,
    fmt,
    fs::{self, File},
    io::{self, BufReader},
    path::{Path, PathBuf},
};

use image_webp::{ColorType, WebPEncoder};
use tempfile::NamedTempFile;

// The idle tray need not allocate an image buffer. Bound work during a conversion
// separately: image-webp needs an extra RGBA image and compressed scratch space.
const MAX_PIXELS: u64 = 16_777_216;
const MAX_SIDE: u32 = 16_383;
const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Debug)]
pub enum ConversionError {
    Unsupported(&'static str),
    Decode(png::DecodingError),
    Encode(image_webp::EncodingError),
    Io(&'static str, io::Error),
}

impl fmt::Display for ConversionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(reason) => f.write_str(reason),
            Self::Decode(err) => write!(f, "Could not decode PNG: {err}"),
            Self::Encode(err) => write!(f, "Could not encode WebP: {err}"),
            Self::Io(action, err) => write!(f, "{action}: {err}"),
        }
    }
}

impl Error for ConversionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Decode(err) => Some(err),
            Self::Encode(err) => Some(err),
            Self::Io(_, err) => Some(err),
            Self::Unsupported(_) => None,
        }
    }
}

/// Save an adjacent, lossless WebP and return its path. A name collision uses
/// "photo (2).webp", "photo (3).webp", etc. The input is never modified.
///
/// Handles a single static PNG with up to 8 bits per channel. Animated images
/// and high-bit-depth samples are rejected rather than silently degraded.
/// Preserves embedded ICC and EXIF if present. Other PNG metadata is not copied.
pub fn convert_png_to_webp(input: &Path) -> Result<PathBuf, ConversionError> {
    use ConversionError::{Decode, Encode, Io, Unsupported};

    if !input
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    {
        return Err(Unsupported("Select a file with a .png extension."));
    }
    let metadata = fs::metadata(input).map_err(|e| Io("Cannot access the input", e))?;
    if !metadata.is_file() {
        return Err(Unsupported(
            "Select a regular PNG file, not a folder or device.",
        ));
    }
    if metadata.len() > MAX_FILE_BYTES {
        return Err(Unsupported("PNG exceeds 128 MiB. Try a smaller file."));
    }

    let source = File::open(input).map_err(|e| Io("Cannot open the PNG", e))?;
    let mut options = png::DecodeOptions::default();
    options.set_ignore_checksums(false);
    options.set_skip_ancillary_crc_failures(false);
    options.set_ignore_text_chunk(true);
    let mut decoder = png::Decoder::new_with_options(BufReader::new(source), options);
    decoder.set_limits(png::Limits {
        bytes: 8 * 1024 * 1024,
    });
    decoder.set_transformations(png::Transformations::EXPAND);

    // Reject oversized headers before allocating rows or a decoded image.
    let header = decoder.read_header_info().map_err(Decode)?;
    let (w, h) = (header.width, header.height);
    if w > MAX_SIDE || h > MAX_SIDE || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(Unsupported(
            "PNG is too large. Resize to at most 16,383 per side and 16,777,216 total pixels.",
        ));
    }
    if header.bit_depth == png::BitDepth::Sixteen {
        return Err(Unsupported(
            "16-bit PNG is not supported. Export an 8-bit copy to avoid losing precision.",
        ));
    }
    let mut reader = decoder.read_info().map_err(Decode)?;
    if reader.info().animation_control.is_some() {
        return Err(Unsupported(
            "Animated PNG is not supported. Choose a still image or export one frame.",
        ));
    }
    let size = reader
        .output_buffer_size()
        .ok_or(Unsupported("PNG is too large for this computer."))?;
    let mut pixels = vec![0; size];
    let frame = reader.next_frame(&mut pixels).map_err(Decode)?;
    // next_frame alone can succeed on a truncated file without the IEND chunk.
    reader.finish().map_err(Decode)?;
    let color = match frame.color_type {
        png::ColorType::Grayscale => ColorType::L8,
        png::ColorType::GrayscaleAlpha => ColorType::La8,
        png::ColorType::Rgb => ColorType::Rgb8,
        png::ColorType::Rgba => ColorType::Rgba8,
        png::ColorType::Indexed => return Err(Unsupported("Cannot expand this PNG palette.")),
    };

    let dir = input
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::Builder::new()
        .prefix(".ferrilee-")
        .suffix(".tmp")
        .tempfile_in(dir)
        .map_err(|e| {
            Io(
                "Cannot create a file beside the PNG; check folder permissions",
                e,
            )
        })?;
    let mut encoder = WebPEncoder::new(temp.as_file_mut());
    if let Some(icc) = &reader.info().icc_profile {
        encoder.set_icc_profile(icc.to_vec());
    }
    if let Some(exif) = &reader.info().exif_metadata {
        encoder.set_exif_metadata(exif.to_vec());
    }
    drop(reader);
    encoder
        .encode(
            &pixels[..frame.buffer_size()],
            frame.width,
            frame.height,
            color,
        )
        .map_err(Encode)?;
    temp.as_file()
        .sync_all()
        .map_err(|e| Io("Could not flush WebP to disk", e))?;
    publish(temp, input)
}

fn publish(mut temp: NamedTempFile, input: &Path) -> Result<PathBuf, ConversionError> {
    let stem = input
        .file_stem()
        .ok_or(ConversionError::Unsupported("Missing file name."))?;
    for number in 1..=10_000 {
        let mut name = stem.to_os_string();
        if number > 1 {
            name.push(format!(" ({number})"));
        }
        name.push(".webp");
        let candidate = input.with_file_name(name);
        // Do not rely on exists() then rename(): another process can claim the
        // name between those operations. Publication itself must refuse clobber.
        match temp.persist_noclobber(&candidate) {
            Ok(_) => return Ok(candidate),
            Err(e)
                if e.error.kind() == io::ErrorKind::AlreadyExists
                    || fs::symlink_metadata(&candidate).is_ok() =>
            {
                temp = e.file
            }
            Err(e) => {
                return Err(ConversionError::Io(
                    "Cannot save WebP beside the PNG",
                    e.error,
                ))
            }
        }
    }
    Err(ConversionError::Unsupported(
        "No free WebP name after 10,000 attempts. Rename the PNG and try again.",
    ))
}
