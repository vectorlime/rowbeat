//! Songs on disk.

use std::fs;
use std::io::{self, Read};
use std::path::Path;

use crate::format;
use crate::module::{Kind, Module};
use crate::project;
use crate::recording::{self, Recording};
use crate::text;

/// Above any reasonable song, so that a wrongly chosen film is not read whole.
const SIZE_LIMIT: u64 = 128 << 20;

/// The tracker format a song is exported to.
pub fn extension(kind: Kind) -> &'static str {
    match kind {
        Kind::Mod => "mod",
        Kind::Xm { .. } => "xm",
        Kind::S3m => "s3m",
        Kind::It { .. } => "it",
    }
}

/// Whether the file is a song of Rowbeat itself, going by its name.
pub fn is_project(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(project::EXTENSION))
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(SIZE_LIMIT).read_to_end(&mut bytes))
        .map_err(|error| text::read_failed(&error))?;
    Ok(bytes)
}

/// A WAV, MP3 or Ogg Vorbis file. Errors are ready to be shown.
pub fn import(path: &Path) -> Result<Recording, String> {
    let extension = path.extension().and_then(|extension| extension.to_str());
    recording::read(read(path)?, extension).map_err(|error| text::recording_failed(&error))
}

/// A song of Rowbeat or of any tracker. Errors are ready to be shown.
pub fn load(path: &Path) -> Result<Module, String> {
    let bytes = read(path)?;
    let module = if project::is_project(&bytes) {
        project::read(&bytes)
    } else {
        format::read(&bytes)
    };
    module.map_err(|error| text::format_error(error).to_owned())
}

/// As a song of Rowbeat, which keeps the settings of the sounds.
pub fn save(module: &Module, path: &Path) -> Result<(), String> {
    write(project::write(module), path)
}

/// In the format of the song's tracker.
pub fn export(module: &Module, path: &Path) -> Result<(), String> {
    write(format::write(module), path)
}

fn write(bytes: Result<Vec<u8>, format::FormatError>, path: &Path) -> Result<(), String> {
    let bytes = bytes.map_err(|error| text::format_error(error).to_owned())?;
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
