use std::{
    fs,
    io::{Cursor, Write},
};

use zip::{ZipWriter, write::SimpleFileOptions};

use super::kit::{Entry, zip};
use crate::{ArchiveError, Limits, archive::extract};

const SMALL: Limits = Limits {
    package_bytes: 1 << 20,
    entries: 8,
    file_bytes: 64 * 1024,
    total_bytes: 100 * 1024,
};

/// Extracts into `<tmp>/staging` and checks that nothing else appeared.
fn open(bytes: &[u8]) -> Result<Vec<u8>, ArchiveError> {
    let dir = tempfile::tempdir().unwrap();
    let package = dir.path().join("package.wmod");
    fs::write(&package, bytes).unwrap();
    let result = extract(&package, &dir.path().join("staging"), &SMALL);
    let outside: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|name| name != "package.wmod" && name != "staging")
        .collect();
    assert!(outside.is_empty(), "wrote outside staging: {outside:?}");
    result
}

fn manifest() -> Entry {
    Entry::new("manifest.json", b"{}")
}

fn with(entry: Entry) -> Result<Vec<u8>, ArchiveError> {
    open(&zip(&[manifest(), entry]))
}

#[test]
fn a_plain_archive_is_extracted() {
    let mut described = Entry::new("ui/b.js", &[b'b'; 4000]).deflated();
    described.flags = 8;
    let bytes = zip(&[
        manifest(),
        Entry::new("ui/", b""),
        Entry::new("ui/a.txt", b"a"),
        described,
    ]);
    assert_eq!(open(&bytes).unwrap(), b"{}");
}

#[test]
fn archives_from_another_writer_are_accepted() {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file("manifest.json", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(b"{}").unwrap();
    writer
        .add_directory("ui", SimpleFileOptions::default())
        .unwrap();
    writer
        .start_file("ui/index.html", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(&[b'x'; 5000]).unwrap();
    assert_eq!(open(&writer.finish().unwrap().into_inner()).unwrap(), b"{}");

    // Streaming output, which uses data descriptors.
    let mut writer = ZipWriter::new_stream(Vec::new());
    writer
        .start_file("manifest.json", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(b"{}").unwrap();
    assert_eq!(open(&writer.finish().unwrap().into_inner()).unwrap(), b"{}");
}

#[test]
fn unsafe_names_are_rejected() {
    for name in [
        "../escape",
        "a/../../escape",
        "a/./b",
        "/etc/passwd",
        "C:/windows/x",
        "C:x",
        "//server/share/x",
        "\\\\server\\share\\x",
        "a\\..\\..\\x",
        "a//b",
        "nul",
        "a/CON.txt",
        "com1",
        "LPT9.log",
        "file.txt:stream",
        "trailing.",
        "trailing ",
        "PROGRA~1",
        "a\0b",
        "ünicode",
        "",
    ] {
        let result = with(Entry::new(name, b"x"));
        assert!(
            matches!(result, Err(ArchiveError::Name(_))),
            "{name:?}: {result:?}"
        );
    }
}

#[test]
fn names_that_collide_on_windows_are_rejected() {
    for (first, second) in [
        ("a.js", "a.js"),
        ("a.js", "A.JS"),
        ("ui/a", "UI/b"),
        ("ui", "ui/a"),
        ("ui/a", "ui"),
        ("ui/", "Ui/"),
        ("ui", "ui/"),
        ("manifest.json", "MANIFEST.JSON"),
    ] {
        let bytes = zip(&[manifest(), Entry::new(first, b""), Entry::new(second, b"")]);
        let result = open(&bytes);
        assert!(
            matches!(result, Err(ArchiveError::Duplicate(_))),
            "{first} {second}: {result:?}"
        );
    }
}

#[test]
fn links_and_special_files_are_rejected() {
    // Unix symlink, FIFO, socket, character and block device, a directory mode
    // on a file, and a DOS reparse point.
    for attributes in [
        0o120_777 << 16,
        0o010_644 << 16,
        0o140_644 << 16,
        0o020_644 << 16,
        0o060_644 << 16,
        0o040_755 << 16,
        0x400,
    ] {
        let mut entry = Entry::new("link", b"../../x");
        entry.attributes = attributes;
        let result = with(entry);
        assert!(
            matches!(result, Err(ArchiveError::SpecialFile(_))),
            "{attributes:o}: {result:?}"
        );
    }
    let mut regular = Entry::new("file", b"x");
    regular.attributes = 0o100_644 << 16;
    with(regular).unwrap();
}

#[test]
fn encryption_and_unknown_methods_are_rejected() {
    for flags in [1, 1 << 6, 1 << 13] {
        let mut entry = Entry::new("secret", b"x");
        entry.flags = flags;
        assert!(matches!(with(entry), Err(ArchiveError::Encrypted)));
    }
    let mut aes = Entry::new("secret", b"x");
    aes.method = 99;
    assert!(matches!(with(aes), Err(ArchiveError::Encrypted)));
    let mut bzip2 = Entry::new("x", b"x");
    bzip2.method = 12;
    assert!(matches!(with(bzip2), Err(ArchiveError::Format(_))));
}

#[test]
fn limits_apply_to_the_bytes_actually_produced() {
    let bomb = vec![0; 10 << 20];
    // Honest headers are rejected early.
    let honest = Entry::new("bomb", &bomb).deflated();
    assert!(matches!(
        with(honest),
        Err(ArchiveError::Limit("file size"))
    ));
    // Lying headers are caught while decompressing.
    let mut liar = Entry::new("bomb", &bomb).deflated();
    liar.declared_size = Some(10);
    assert!(matches!(with(liar), Err(ArchiveError::Limit("file size"))));

    let half = vec![0; 60 * 1024];
    for declared in [None, Some(1)] {
        let mut entries = [
            manifest(),
            Entry::new("a", &half).deflated(),
            Entry::new("b", &half).deflated(),
        ];
        entries[2].declared_size = declared;
        let result = open(&zip(&entries));
        assert!(
            matches!(result, Err(ArchiveError::Limit("total size"))),
            "{result:?}"
        );
    }

    let many: Vec<_> = (0..9).map(|i| Entry::new(&format!("f{i}"), b"")).collect();
    assert!(matches!(
        open(&zip(&many)),
        Err(ArchiveError::Limit("entry count"))
    ));

    let manifest_bomb = Entry::new("manifest.json", &[b' '; 300 * 1024]).deflated();
    assert!(matches!(
        open(&zip(&[manifest_bomb])),
        Err(ArchiveError::Limit("file size"))
    ));
}

#[test]
fn content_must_match_its_headers() {
    let mut short = Entry::new("a", b"hello");
    short.declared_size = Some(4);
    assert!(with(short).is_err());

    let mut longer = Entry::new("a", b"hello").deflated();
    longer.declared_size = Some(50);
    assert!(matches!(with(longer), Err(ArchiveError::Corrupt(_))));

    let mut checksum = Entry::new("a", b"hello");
    checksum.crc = Some(1);
    assert!(matches!(with(checksum), Err(ArchiveError::Corrupt(_))));

    let mut renamed = Entry::new("safe.txt", b"x");
    renamed.local_name = Some("../evil!".into());
    assert!(matches!(with(renamed), Err(ArchiveError::Format(_))));
}

#[test]
fn hidden_and_ambiguous_structure_is_rejected() {
    let good = zip(&[manifest()]);
    open(&good).unwrap();

    let mut prefixed = b"MZ".to_vec();
    prefixed.extend(&good);
    let mut trailing = good.clone();
    trailing.push(0);
    let mut commented = good.clone();
    let end = commented.len();
    commented[end - 2] = 1;
    commented.push(b'c');

    // An entry that the central directory does not list.
    let hidden = zip(&[Entry::new("hidden", b"x"), manifest()]);
    let listed = zip(&[manifest()]);
    let central_at = |bytes: &[u8]| {
        u32::from_le_bytes(bytes[bytes.len() - 6..bytes.len() - 2].try_into().unwrap()) as usize
    };
    let mut gap = hidden[..central_at(&hidden)].to_vec();
    let shift = gap.len() - central_at(&listed);
    let gap_start = gap.len() as u32;
    let mut tail = listed[central_at(&listed)..].to_vec();
    tail[42..46].copy_from_slice(&(shift as u32).to_le_bytes());
    let end = tail.len();
    tail[end - 6..end - 2].copy_from_slice(&gap_start.to_le_bytes());
    gap.extend(tail);

    let mut zip64 = Entry::new("a", b"x");
    zip64.extra = vec![1, 0, 0, 0];
    let mut unicode_name = Entry::new("a", b"x");
    unicode_name.extra = vec![0x75, 0x70, 0, 0];

    for (name, bytes) in [
        ("empty", Vec::new()),
        ("not a zip", b"hello world, this is not a zip file".to_vec()),
        ("prefix", prefixed),
        ("trailing", trailing),
        ("comment", commented),
        ("unlisted entry", gap),
        ("zip64", zip(&[manifest(), zip64])),
        ("alternate name", zip(&[manifest(), unicode_name])),
    ] {
        let result = open(&bytes);
        assert!(
            matches!(result, Err(ArchiveError::Format(_))),
            "{name}: {result:?}"
        );
    }

    assert!(matches!(
        open(&zip(&[Entry::new("a", b"")])),
        Err(ArchiveError::NoManifest)
    ));
    assert!(matches!(
        open(&zip(&[Entry::new("sub/manifest.json", b"{}")])),
        Err(ArchiveError::NoManifest)
    ));
}

/// Damaged input must produce errors, never a panic.
#[test]
fn every_single_byte_corruption_is_handled() {
    let mut described = Entry::new("b", b"bbbbbbbbbbbb").deflated();
    described.flags = 8;
    let good = zip(&[manifest(), described]);
    let dir = tempfile::tempdir().unwrap();
    let package = dir.path().join("package.wmod");
    let staging = dir.path().join("staging");
    let attempt = |bytes: &[u8]| {
        fs::write(&package, bytes).unwrap();
        let _ = extract(&package, &staging, &SMALL);
        let _ = fs::remove_dir_all(&staging);
    };
    for at in 0..good.len() {
        let mut bad = good.clone();
        bad[at] ^= 0xff;
        attempt(&bad);
        attempt(&good[..at]);
    }
}
