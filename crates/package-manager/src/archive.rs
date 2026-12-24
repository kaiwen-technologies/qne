//! `.wmod` inspection and extraction.
//!
//! This reads a deliberately small subset of ZIP instead of using a general
//! library: one disk, no ZIP64, no comments, no gaps, stored or deflate. A
//! general reader merges repeated names and tolerates data between entries,
//! and both let two tools disagree about what a package contains.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};

use flate2::{Crc, read::DeflateDecoder};
use qne_core::manifest::{self, is_safe_relative_path};

use crate::fsutil::failpoint;

/// Sizes a package may not exceed. Decompressed limits apply to the bytes
/// actually produced, not to what headers claim.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub package_bytes: u64,
    pub entries: usize,
    pub file_bytes: u64,
    pub total_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            package_bytes: 256 << 20,
            entries: 4096,
            file_bytes: 64 << 20,
            total_bytes: 512 << 20,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("not an accepted ZIP archive: {0}")]
    Format(&'static str),
    #[error("unsafe entry name {0:?}")]
    Name(String),
    #[error("entry name {0:?} collides with another")]
    Duplicate(String),
    #[error("entry {0:?} is a link or special file")]
    SpecialFile(String),
    #[error("encrypted entries are not allowed")]
    Encrypted,
    #[error("archive exceeds the {0} limit")]
    Limit(&'static str),
    #[error("entry {0:?} does not match its declared size or checksum")]
    Corrupt(String),
    #[error("manifest.json is missing")]
    NoManifest,
    #[error("extraction: {0}")]
    Io(#[from] io::Error),
}

struct Entry {
    name: String,
    directory: bool,
    method: u16,
    flags: u16,
    crc: u32,
    compressed: u64,
    size: u64,
    header_offset: u64,
    data_offset: u64,
}

const EOCD: u32 = 0x0605_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const LOCAL: u32 = 0x0403_4b50;
const DESCRIPTOR: u32 = 0x0807_4b50;
const HAS_DESCRIPTOR: u16 = 1 << 3;
const ENCRYPTED: u16 = 1 | 1 << 6 | 1 << 13;
/// Deflate level hints, data descriptor and UTF-8 names.
const ALLOWED_FLAGS: u16 = 1 << 1 | 1 << 2 | HAS_DESCRIPTOR | 1 << 11;

/// Validates the whole archive, extracts it into the new directory `into` and
/// returns the bytes of `manifest.json`. On error `into` may be partly filled;
/// it is staging and the caller discards it.
pub(crate) fn extract(
    package: &Path,
    into: &Path,
    limits: &Limits,
) -> Result<Vec<u8>, ArchiveError> {
    let mut file = File::open(package)?;
    let entries = index(&mut file, limits)?;
    check_names(&entries)?;
    fs::create_dir(into)?;
    let mut total = 0;
    let mut manifest = None;
    for entry in &entries {
        let target = into.join(entry.name.trim_end_matches('/'));
        if entry.directory {
            fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let is_manifest = entry.name == "manifest.json";
        let cap = if is_manifest {
            limits.file_bytes.min(manifest::MAX_BYTES as u64)
        } else {
            limits.file_bytes
        };
        let mut out = File::options().write(true).create_new(true).open(&target)?;
        let mut copy = is_manifest.then(Vec::new);
        let written = inflate(
            &mut file,
            entry,
            (cap, limits.total_bytes - total),
            &mut |chunk| {
                if let Some(copy) = &mut copy {
                    copy.extend_from_slice(chunk);
                }
                out.write_all(chunk)
            },
        )?;
        total += written;
        out.sync_all()?;
        manifest = manifest.or(copy);
        failpoint("install.extracting")?;
    }
    manifest.ok_or(ArchiveError::NoManifest)
}

/// Decompresses one entry into `sink`, counting real output.
fn inflate(
    file: &mut File,
    entry: &Entry,
    (file_cap, total_left): (u64, u64),
    sink: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> Result<u64, ArchiveError> {
    file.seek(SeekFrom::Start(entry.data_offset))?;
    let data = file.take(entry.compressed);
    let corrupt = || ArchiveError::Corrupt(entry.name.clone());
    let mut reader = match entry.method {
        0 => Source::Stored(data),
        _ => Source::Deflated(DeflateDecoder::new(data)),
    };
    let mut buffer = [0; 16 * 1024];
    let mut crc = Crc::new();
    let mut written = 0;
    loop {
        let count = match &mut reader {
            Source::Stored(r) => r.read(&mut buffer),
            Source::Deflated(r) => r.read(&mut buffer),
        }
        .map_err(|e| match e.kind() {
            io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData => corrupt(),
            _ => ArchiveError::Io(e),
        })?;
        if count == 0 {
            break;
        }
        written += count as u64;
        if written > file_cap {
            return Err(ArchiveError::Limit("file size"));
        }
        if written > total_left {
            return Err(ArchiveError::Limit("total size"));
        }
        crc.update(&buffer[..count]);
        sink(&buffer[..count])?;
    }
    let consumed = match &reader {
        Source::Stored(_) => written,
        Source::Deflated(r) => r.total_in(),
    };
    if written != entry.size || consumed != entry.compressed || crc.sum() != entry.crc {
        return Err(corrupt());
    }
    Ok(written)
}

enum Source<R: Read> {
    Stored(R),
    Deflated(DeflateDecoder<R>),
}

/// Little-endian fields of a fixed-size record.
struct Record(Vec<u8>);

impl Record {
    fn read(file: &mut File, offset: u64, len: usize) -> Result<Self, ArchiveError> {
        let mut bytes = vec![0; len];
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut bytes).map_err(|e| match e.kind() {
            io::ErrorKind::UnexpectedEof => ArchiveError::Format("truncated"),
            _ => e.into(),
        })?;
        Ok(Self(bytes))
    }

    fn u16(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.0[at], self.0[at + 1]])
    }

    fn u32(&self, at: usize) -> u32 {
        u32::from(self.u16(at)) | u32::from(self.u16(at + 2)) << 16
    }
}

/// Reads the central directory and checks every local header against it.
fn index(file: &mut File, limits: &Limits) -> Result<Vec<Entry>, ArchiveError> {
    use ArchiveError::{Encrypted, Format, Limit};

    let length = file.metadata()?.len();
    let end_at = length.checked_sub(22).ok_or(Format("too short"))?;
    let end = Record::read(file, end_at, 22)?;
    if end.u32(0) != EOCD || end.u16(20) != 0 {
        return Err(Format("no end record at the end, or a comment"));
    }
    let count = end.u16(10);
    if end.u16(4) != 0 || end.u16(6) != 0 || end.u16(8) != count {
        return Err(Format("multiple disks"));
    }
    let (size, start) = (u64::from(end.u32(12)), u64::from(end.u32(16)));
    if count == u16::MAX || start + size != end_at {
        return Err(Format("ZIP64 or data around the central directory"));
    }
    if usize::from(count) > limits.entries {
        return Err(Limit("entry count"));
    }

    let mut entries = Vec::with_capacity(count.into());
    let mut at = start;
    for _ in 0..count {
        let head = Record::read(file, at, 46)?;
        if head.u32(0) != CENTRAL {
            return Err(Format("bad central header"));
        }
        let flags = head.u16(8);
        let method = head.u16(10);
        if flags & ENCRYPTED != 0 || method == 99 {
            return Err(Encrypted);
        }
        if flags & !ALLOWED_FLAGS != 0 || !matches!(method, 0 | 8) {
            return Err(Format("unsupported flag or compression method"));
        }
        let name_len = usize::from(head.u16(28));
        let extra_len = usize::from(head.u16(30));
        if head.u16(32) != 0 || head.u16(34) != 0 {
            return Err(Format("entry comment or another disk"));
        }
        let variable = Record::read(file, at + 46, name_len + extra_len)?;
        check_extra(&variable.0[name_len..])?;
        let name = String::from_utf8(variable.0[..name_len].to_vec())
            .map_err(|_| ArchiveError::Name("not UTF-8".into()))?;
        let directory = name.ends_with('/');
        // Unix file type, where a writer recorded one: only files and folders.
        let mode = head.u32(38) >> 16 & 0o170_000;
        let expected = if directory { 0o040_000 } else { 0o100_000 };
        // 0x400 is the DOS attribute of a reparse point.
        if (mode != 0 && mode != expected) || head.u32(38) & 0x400 != 0 {
            return Err(ArchiveError::SpecialFile(name));
        }
        let entry = Entry {
            directory,
            method,
            flags,
            crc: head.u32(16),
            compressed: head.u32(20).into(),
            size: head.u32(24).into(),
            header_offset: head.u32(42).into(),
            data_offset: 0,
            name,
        };
        if entry.directory && (entry.size != 0 || entry.compressed != 0 || entry.crc != 0) {
            return Err(Format("directory entry with content"));
        }
        if entry.method == 0 && entry.compressed != entry.size {
            return Err(Format("stored entry with two sizes"));
        }
        // Early rejection of honest oversize; `inflate` enforces the real one.
        if entry.size > limits.file_bytes {
            return Err(Limit("file size"));
        }
        at += 46 + variable.0.len() as u64;
        entries.push(entry);
    }
    if at != end_at {
        return Err(Format("central directory has extra bytes"));
    }

    // Entries must tile the file: no hidden data, no overlap.
    entries.sort_by_key(|e| e.header_offset);
    let mut next = 0;
    for entry in &mut entries {
        if entry.header_offset != next {
            return Err(Format("gap or overlap between entries"));
        }
        let head = Record::read(file, next, 30)?;
        let name_len = usize::from(head.u16(26));
        let extra_len = usize::from(head.u16(28));
        let variable = Record::read(file, next + 30, name_len + extra_len)?;
        check_extra(&variable.0[name_len..])?;
        let described = entry.flags & HAS_DESCRIPTOR != 0;
        let sizes = [head.u32(14), head.u32(18), head.u32(22)];
        let central = [entry.crc, entry.compressed as u32, entry.size as u32];
        if head.u32(0) != LOCAL
            || head.u16(6) != entry.flags
            || head.u16(8) != entry.method
            || variable.0[..name_len] != *entry.name.as_bytes()
            || !(sizes == central || described && sizes == [0; 3])
        {
            return Err(Format("local header disagrees with central directory"));
        }
        entry.data_offset = next + 30 + variable.0.len() as u64;
        next = entry.data_offset + entry.compressed;
        if described {
            let room = start.saturating_sub(next).min(16) as usize;
            let tail = Record::read(file, next, room)?;
            let skip = if room >= 4 && tail.u32(0) == DESCRIPTOR {
                4
            } else {
                0
            };
            if room < skip + 12
                || [tail.u32(skip), tail.u32(skip + 4), tail.u32(skip + 8)] != central
            {
                return Err(Format("bad data descriptor"));
            }
            next += skip as u64 + 12;
        }
    }
    if next != start {
        return Err(Format("data between entries and central directory"));
    }
    Ok(entries)
}

/// Rejects extra fields that would change an entry's sizes or name for a reader
/// that honours them.
fn check_extra(mut extra: &[u8]) -> Result<(), ArchiveError> {
    let bad = ArchiveError::Format("ZIP64, alternate name or malformed extra field");
    while !extra.is_empty() {
        let [a, b, c, d, rest @ ..] = extra else {
            return Err(bad);
        };
        let id = u16::from_le_bytes([*a, *b]);
        let len = usize::from(u16::from_le_bytes([*c, *d]));
        if matches!(id, 0x0001 | 0x7075) || len > rest.len() {
            return Err(bad);
        }
        extra = &rest[len..];
    }
    Ok(())
}

/// Names must be safe on Windows and distinct there, parents included.
fn check_names(entries: &[Entry]) -> Result<(), ArchiveError> {
    // Lowercase path to (spelling, is a directory).
    let mut seen: BTreeMap<String, (&str, bool)> = BTreeMap::new();
    let mut explicit = std::collections::BTreeSet::new();
    for entry in entries {
        let path = entry.name.strip_suffix('/').unwrap_or(&entry.name);
        // Allows only ASCII, so lowercasing matches how Windows compares.
        if !is_safe_relative_path(path) {
            return Err(ArchiveError::Name(entry.name.clone()));
        }
        let duplicate = || ArchiveError::Duplicate(entry.name.clone());
        if !explicit.insert(path.to_ascii_lowercase()) {
            return Err(duplicate());
        }
        let parents = path.match_indices('/').map(|(i, _)| (&path[..i], true));
        for (part, directory) in parents.chain([(path, entry.directory)]) {
            let known = seen
                .entry(part.to_ascii_lowercase())
                .or_insert((part, directory));
            if *known != (part, directory) {
                return Err(duplicate());
            }
        }
    }
    Ok(())
}
