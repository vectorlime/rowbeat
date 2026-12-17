//! Songs on disk.

use std::fs;
use std::io::{self, Read};
use std::path::Path;

use crate::format;
use crate::module::{Kind, Module};
use crate::text;

/// Above any reasonable song, so that a wrongly chosen film is not read whole.
const SIZE_LIMIT: u64 = 128 << 20;

pub fn extension(kind: Kind) -> &'static str {
    match kind {
        Kind::Mod => "mod",
        Kind::Xm { .. } => "xm",
        Kind::S3m => "s3m",
        Kind::It { .. } => "it",
    }
}

/// Errors are ready to be shown.
pub fn load(path: &Path) -> Result<Module, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(SIZE_LIMIT).read_to_end(&mut bytes))
        .map_err(|error| text::read_failed(&error))?;
    format::read(&bytes).map_err(|error| text::format_error(error).to_owned())
}

pub fn save(module: &Module, path: &Path) -> Result<(), String> {
    let bytes = format::write(module).map_err(|error| text::format_error(error).to_owned())?;
    replace(path, &bytes).map_err(|error| text::write_failed(&error))
}

/// Writes next to the old file first: a failure halfway must not destroy it.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".saving");
    let draft = path.with_file_name(name);
    fs::write(&draft, bytes)?;
    fs::rename(&draft, path)
}
