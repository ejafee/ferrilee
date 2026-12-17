#![forbid(unsafe_code)]

use std::{collections::HashSet, env, ffi::OsString, path::PathBuf, process::ExitCode};

use ferrilee::convert_png_to_webp;
use serde_json::json;

const HELP: &str = "\
Ferrilee: convert static PNG files to lossless WebP beside the original.

Usage:
  ferrilee <photo.png> [more.png ...]
  ferrilee convert <photo.png> [more.png ...] --to webp [--json] [--quiet]

Existing files are never replaced. If photo.webp exists, the next output
is photo (2).webp. Up to 8 bits per channel; animated PNG is unsupported.
Embedded ICC and EXIF may be retained. Other metadata is not copied.

  -t, --to    Choose webp (the only output format in this prototype).
  --json      Print a machine-readable result, including absolute paths.
  --quiet     Suppress normal output, but not JSON or error diagnostics.
  --          Treat remaining arguments as paths (including names starting with -).
  --help      Show this help.
  --version   Show version.

Exit codes: 0 = success, 1 = conversion failed, 2 = usage or missing input.";

struct Batch {
    files: Vec<PathBuf>,
    quiet: bool,
}

struct InputError {
    key: &'static str,
    message: String,
    missing: Vec<String>,
}

impl InputError {
    fn new(key: &'static str, message: impl Into<String>) -> Self {
        Self {
            key,
            message: message.into(),
            missing: Vec::new(),
        }
    }

    fn usage(message: impl Into<String>) -> Self {
        Self::new("cli.usage", message)
    }

    fn report(self, as_json: bool) -> ExitCode {
        if as_json {
            let mut doc = json!({ "error": self.message, "errorKey": self.key });
            if !self.missing.is_empty() {
                doc["paths"] = json!(self.missing);
            }
            println!("{doc}");
        } else {
            eprintln!(
                "ferrilee: {}\nRun 'ferrilee --help' for usage.",
                self.message
            );
        }
        ExitCode::from(2)
    }
}

fn parse(args: Vec<OsString>) -> Result<Batch, InputError> {
    let mut args = args.into_iter().peekable();
    if args.peek().is_some_and(|arg| arg == "convert") {
        args.next();
    }
    let mut inputs = Vec::new();
    let mut quiet = false;
    let mut literal = false;
    while let Some(arg) = args.next() {
        if !literal {
            match arg.to_str() {
                Some("--") => {
                    literal = true;
                    continue;
                }
                Some("--to" | "-t") => {
                    let value = args
                        .next()
                        .ok_or_else(|| InputError::usage("Expected webp after --to."))?;
                    if !value.eq_ignore_ascii_case("webp") && !value.eq_ignore_ascii_case(".webp") {
                        return Err(InputError::new(
                            "cli.unknown_format",
                            "Only --to webp is supported.",
                        ));
                    }
                    continue;
                }
                Some("--json") => continue,
                Some("--quiet") => {
                    quiet = true;
                    continue;
                }
                Some(flag) if flag.starts_with('-') => {
                    return Err(InputError::usage(format!(
                        "Unknown option: {flag}. Use -- before a filename starting with '-'."
                    )));
                }
                _ => {}
            }
        }
        inputs.push(PathBuf::from(arg));
    }
    if inputs.is_empty() {
        return Err(InputError::usage("Specify at least one PNG file."));
    }
    // Preflight all paths before writing; retain the original spelling of
    // missing arguments for Filee-style error reports. Keep input order.
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    let mut missing = Vec::new();
    for input in inputs {
        let file = std::path::absolute(&input).map_err(|e| InputError::usage(e.to_string()))?;
        match file.try_exists() {
            Ok(false) => missing.push(input.to_string_lossy().into_owned()),
            Err(e) => {
                return Err(InputError::usage(format!(
                    "Cannot access {}: {e}",
                    file.display()
                )))
            }
            Ok(true) => {
                let key = file.clone();
                #[cfg(windows)]
                let key = {
                    let mut normalized = key;
                    normalized.as_mut_os_string().make_ascii_lowercase();
                    normalized
                };
                if seen.insert(key) {
                    files.push(file);
                }
            }
        }
    }
    if let Some(first) = missing.first() {
        return Err(InputError {
            key: "cli.not_found",
            message: format!("not found: {first}"),
            missing,
        });
    }
    Ok(Batch { files, quiet })
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let help_arg = if args.first().is_some_and(|arg| arg == "convert") {
        args.get(1)
    } else {
        args.first()
    };
    match help_arg.and_then(|arg| arg.to_str()) {
        Some("help" | "-h" | "--help") => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Some("version" | "-V" | "--version") => {
            println!("ferrilee {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    let as_json = args
        .iter()
        .take_while(|a| *a != "--")
        .any(|arg| arg == "--json");
    let batch = match parse(args) {
        Ok(batch) => batch,
        Err(error) => return error.report(as_json),
    };

    let mut converted = 0usize;
    let mut failed = 0usize;
    let mut files = Vec::new();
    for file in batch.files {
        match convert_png_to_webp(&file) {
            Ok(output) => {
                converted += 1;
                if as_json {
                    files.push(json!({
                        "source": file.to_string_lossy(), "state": "done",
                        "outputs": [output.to_string_lossy()]
                    }));
                } else if !batch.quiet {
                    println!("ok    {} -> {}", file.display(), output.display());
                }
            }
            Err(error) => {
                failed += 1;
                if as_json {
                    files.push(json!({
                        "source": file.to_string_lossy(), "state": "failed",
                        "outputs": [], "error": error.to_string()
                    }));
                } else {
                    eprintln!("fail  {}: {error}", file.display());
                }
            }
        }
    }
    if as_json {
        println!(
            "{}",
            json!({
                "preset": "Lossless WebP", "target": "webp",
                "converted": converted, "skipped": 0, "failed": failed, "files": files
            })
        );
    }
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
