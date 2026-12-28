#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use qne_core::ModuleId;
use qne_module_data::{Error, Limits, MAX_KEY_LENGTH, Page, SCHEMA, Usage};
use qne_storage::{Database, DatabaseKey};

struct Data {
    database: Database,
    _dir: tempfile::TempDir,
}

fn id(value: &str) -> ModuleId {
    value.parse().unwrap()
}

impl Data {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let key = DatabaseKey::generate().unwrap();
        let database = Database::create(&dir.path().join("a.db"), &key, &[SCHEMA]).unwrap();
        Self {
            database,
            _dir: dir,
        }
    }

    fn write_with(
        &self,
        module: &str,
        changes: &[(&str, Option<&str>)],
        limits: Limits,
    ) -> Result<(), Error> {
        let module = id(module);
        let changes: BTreeMap<_, _> = (changes.iter())
            .map(|(key, value)| ((*key).to_owned(), value.map(str::to_owned)))
            .collect();
        self.database
            .write(move |tx| qne_module_data::write(tx, &module, &changes, limits))
    }

    fn write(&self, module: &str, changes: &[(&str, Option<&str>)]) -> Result<(), Error> {
        self.write_with(module, changes, Limits::default())
    }

    fn get(&self, module: &str, key: &str) -> Option<String> {
        self.database
            .read(|c| qne_module_data::get(c, &id(module), key))
            .unwrap()
    }

    fn page(&self, module: &str, prefix: &str, after: Option<&str>) -> Page {
        self.database
            .read(|c| qne_module_data::page(c, &id(module), prefix, after))
            .unwrap()
    }

    fn keys(&self, module: &str, prefix: &str) -> Vec<String> {
        let items = self.page(module, prefix, None).items;
        items.into_iter().map(|(key, _)| key).collect()
    }

    fn change<T: Send + 'static>(
        &self,
        run: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<T, Error> + Send + 'static,
    ) -> T {
        self.database.write(move |tx| run(tx)).unwrap()
    }

    fn snapshots(&self, module: &str) -> Vec<u64> {
        self.database
            .read(|c| qne_module_data::snapshots(c, &id(module)))
            .unwrap()
    }

    fn stored(&self) -> Vec<(String, i64)> {
        let stored = self.database.read(qne_module_data::stored).unwrap();
        (stored.into_iter())
            .map(|(id, bytes)| (id.as_str().to_owned(), bytes))
            .collect()
    }

    /// The recorded usage, after comparing it with what is there.
    fn usage(&self, module: &str) -> Usage {
        self.database
            .read(|c| {
                let recorded = qne_module_data::usage(c, &id(module))?;
                let counted = c.query_row(
                    "SELECT count(*), coalesce(sum(octet_length(key) + octet_length(value)), 0)
                     FROM module_item WHERE module = ?1",
                    [module],
                    |row| {
                        Ok(Usage {
                            items: row.get(0)?,
                            bytes: row.get(1)?,
                        })
                    },
                )?;
                assert_eq!(recorded, counted);
                Ok::<_, Error>(recorded)
            })
            .unwrap()
    }
}

#[test]
fn a_module_reads_what_it_wrote_and_nothing_of_another() {
    let data = Data::new();
    data.write("test.one", &[("a", Some("1")), ("b", Some("çiçek"))])
        .unwrap();
    // An ID that starts like the other one.
    data.write("test.one-more", &[("a", Some("other"))])
        .unwrap();
    assert_eq!(data.get("test.one", "b").as_deref(), Some("çiçek"));
    assert_eq!(data.get("test.one", "c"), None);
    assert_eq!(data.get("test.one-more", "b"), None);

    data.write("test.one", &[("a", None), ("b", Some("2")), ("c", None)])
        .unwrap();
    assert_eq!(data.keys("test.one", ""), ["b"]);
    assert_eq!(data.get("test.one", "b").as_deref(), Some("2"));
    assert_eq!(data.get("test.one-more", "a").as_deref(), Some("other"));
    data.usage("test.one");
}

#[test]
fn a_write_happens_completely_or_not_at_all() {
    let data = Data::new();
    data.write("test.one", &[("a", Some("1"))]).unwrap();
    let wrong = data.write("test.one", &[("a", Some("2")), ("b b", Some("2"))]);
    assert!(matches!(wrong, Err(Error::InvalidKey)));
    assert_eq!(data.get("test.one", "a").as_deref(), Some("1"));
    assert_eq!(data.usage("test.one").items, 1);
}

#[test]
fn a_prefix_finds_exactly_the_keys_that_start_with_it() {
    let data = Data::new();
    let keys = [
        "note.1", "note.10", "note.2", "note", "notes", "z", "Note.1",
    ];
    let changes: Vec<_> = keys.iter().map(|key| (*key, Some("x"))).collect();
    data.write("test.one", &changes).unwrap();
    assert_eq!(
        data.keys("test.one", "note."),
        ["note.1", "note.10", "note.2"]
    );
    assert_eq!(data.keys("test.one", "").len(), keys.len());
    // Not wildcards of SQL.
    assert_eq!(data.keys("test.one", "note_"), [""; 0]);
}

#[test]
fn keys_that_could_be_read_differently_are_refused() {
    let data = Data::new();
    let long = "a".repeat(MAX_KEY_LENGTH + 1);
    for key in ["", "a b", "ı", "a%", "a\0", "a\u{7f}", &long] {
        let refused = data.write("test.one", &[(key, Some("1"))]);
        assert!(matches!(refused, Err(Error::InvalidKey)), "{key:?}");
        let refused = data
            .database
            .read(|c| qne_module_data::get(c, &id("test.one"), key));
        assert!(matches!(refused, Err(Error::InvalidKey)), "{key:?}");
    }
    data.write("test.one", &[(&long[1..], Some("1"))]).unwrap();
    assert_eq!(data.keys("test.one", &long[1..]).len(), 1);
}

#[test]
fn pages_together_hold_every_item_once() {
    let data = Data::new();
    // The large ones end a page by size, the many small ones by number.
    let large = "x".repeat(200 * 1024);
    let huge = "y".repeat(600 * 1024);
    let mut wanted = Vec::new();
    for n in 0..2500 {
        let value = match n {
            0..5 => large.clone(),
            5 => huge.clone(),
            _ => n.to_string(),
        };
        wanted.push((format!("k{n:04}"), value));
    }
    let changes: Vec<_> = (wanted.iter())
        .map(|(key, value)| (key.as_str(), Some(value.as_str())))
        .collect();
    data.write("test.one", &changes).unwrap();

    let (mut found, mut pages) = (Vec::new(), 0);
    loop {
        let after = found.last().map(|(key, _): &(String, String)| key.clone());
        let page = data.page("test.one", "k", after.as_deref());
        assert!(!page.items.is_empty());
        found.extend(page.items);
        pages += 1;
        if !page.more {
            break;
        }
    }
    assert!(found == wanted);
    assert!((6..=8).contains(&pages), "{pages}");
}

#[test]
fn a_full_module_can_still_remove_and_shrink() {
    let data = Data::new();
    let limits = Limits {
        items: 3,
        bytes: 20,
    };
    let write = |changes: &[_]| data.write_with("test.one", changes, limits);
    write(&[("a", Some("123456")), ("b", Some("123456"))]).unwrap();
    // 14 of 20 bytes.
    assert!(matches!(write(&[("c", Some("123456"))]), Err(Error::Full)));
    write(&[("c", Some("12345"))]).unwrap();
    assert!(matches!(write(&[("d", Some(""))]), Err(Error::Full)));
    assert!(matches!(write(&[("a", Some("1234567"))]), Err(Error::Full)));
    assert_eq!(
        data.usage("test.one"),
        Usage {
            items: 3,
            bytes: 20
        }
    );
    // Making room and using it in one write.
    write(&[("a", None), ("d", Some("123456"))]).unwrap();

    // Over a limit that has become smaller.
    let less = Limits { items: 1, bytes: 5 };
    data.write_with("test.one", &[("b", Some("1"))], less)
        .unwrap();
    data.write_with("test.one", &[("b", None)], less).unwrap();
    let grows = data.write_with("test.one", &[("c", Some("1234567"))], less);
    assert!(matches!(grows, Err(Error::Full)));
    // Another module has its own limit.
    data.write_with("test.two", &[("a", Some("1"))], less)
        .unwrap();
    data.usage("test.one");
}

#[test]
fn a_snapshot_brings_back_exactly_what_was_there() {
    let data = Data::new();
    data.write("test.one", &[("a", Some("old")), ("b", Some("old"))])
        .unwrap();
    data.write("test.two", &[("a", Some("other"))]).unwrap();
    data.change(|tx| qne_module_data::preserve(tx, &id("test.one"), 7));
    data.write("test.one", &[("a", Some("new")), ("b", None)])
        .unwrap();
    data.write("test.one", &[("c", Some("new"))]).unwrap();

    for _ in 0..2 {
        assert!(data.change(|tx| qne_module_data::restore(tx, &id("test.one"), 7)));
        let items = data.page("test.one", "", None).items;
        assert_eq!(
            items,
            [("a", "old"), ("b", "old")].map(|(k, v)| (k.into(), v.into()))
        );
        assert_eq!(data.usage("test.one").items, 2);
    }
    assert!(!data.change(|tx| qne_module_data::restore(tx, &id("test.one"), 8)));
    assert_eq!(data.usage("test.one").items, 2);
    assert_eq!(data.get("test.two", "a").as_deref(), Some("other"));
    assert!(data.snapshots("test.two").is_empty());

    // Taken again, it holds what is there now.
    data.write("test.one", &[("a", Some("newer"))]).unwrap();
    data.change(|tx| qne_module_data::preserve(tx, &id("test.one"), 7));
    data.write("test.one", &[("a", None)]).unwrap();
    data.change(|tx| qne_module_data::restore(tx, &id("test.one"), 7));
    assert_eq!(data.get("test.one", "a").as_deref(), Some("newer"));
    assert_eq!(data.snapshots("test.one"), [7]);
}

#[test]
fn a_snapshot_of_nothing_brings_back_nothing() {
    let data = Data::new();
    data.change(|tx| qne_module_data::preserve(tx, &id("test.one"), 1));
    assert_eq!(data.snapshots("test.one"), [1]);
    assert!(data.stored().is_empty(), "no data of the user is kept");
    data.write("test.one", &[("a", Some("1"))]).unwrap();
    assert!(data.change(|tx| qne_module_data::restore(tx, &id("test.one"), 1)));
    assert_eq!(data.usage("test.one"), Usage::default());
}

#[test]
fn what_is_deleted_leaves_no_row_and_the_rest_alone() {
    let data = Data::new();
    for module in ["test.one", "test.two"] {
        data.write(module, &[("a", Some("123"))]).unwrap();
        for number in [1, 2] {
            data.change(move |tx| qne_module_data::preserve(tx, &id(module), number));
        }
    }
    data.change(|tx| qne_module_data::erase(tx, &id("test.one")));
    assert_eq!(
        data.stored(),
        [("test.one".into(), 8), ("test.two".into(), 12)]
    );
    data.change(|tx| qne_module_data::discard(tx, &id("test.one"), 1));
    data.change(|tx| qne_module_data::discard(tx, &id("test.one"), 1));
    assert_eq!(data.snapshots("test.one"), [2]);
    data.change(|tx| qne_module_data::discard(tx, &id("test.one"), 2));
    assert_eq!(data.stored(), [("test.two".into(), 12)]);
    for table in [
        "module_item",
        "module_usage",
        "module_snapshot",
        "module_snapshot_item",
    ] {
        let left: u32 = data
            .database
            .read(|c| {
                let sql = format!("SELECT count(*) FROM {table} WHERE module = 'test.one'");
                Ok::<_, Error>(c.query_row(&sql, [], |row| row.get(0))?)
            })
            .unwrap();
        assert_eq!(left, 0, "{table}");
    }
}

/// SQLite's own limit on the file stands for a full disk; the disk of the computer is not filled.
#[test]
fn a_full_disk_changes_nothing_and_says_so() {
    let data = Data::new();
    data.write("test.one", &[("a", Some("1"))]).unwrap();
    data.change(|tx| {
        let pages: u32 = tx.query_row("PRAGMA page_count", [], |row| row.get(0))?;
        tx.query_row(
            &format!("PRAGMA max_page_count = {}", pages + 2),
            [],
            |_| Ok(()),
        )?;
        Ok(())
    });
    let large = "x".repeat(100_000);
    let full = data.write("test.one", &[("a", None), ("b", Some(&large))]);
    assert!(matches!(full, Err(Error::Full)), "{full:?}");
    assert_eq!(data.get("test.one", "a").as_deref(), Some("1"));
    assert_eq!(data.usage("test.one").items, 1);
}

#[test]
fn a_backup_says_what_wrote_the_data_and_holds_no_snapshots() {
    let data = Data::new();
    data.write("test.one", &[("a", Some("1"))]).unwrap();
    data.write("test.two", &[("a", Some("2"))]).unwrap();
    data.change(|tx| qne_module_data::preserve(tx, &id("test.one"), 1));
    let describe = |made, version: &str| {
        let origin = qne_module_data::Origin {
            publisher: "someone".into(),
            version: version.into(),
            data_schema: 2,
        };
        // One module has no data, so the backup need not name it.
        let origins = [
            (id("test.one"), origin.clone()),
            (id("test.none"), origin.clone()),
        ];
        data.change(move |tx| qne_module_data::describe(tx, made, &origins.into()));
        origin
    };
    let described = || {
        data.database
            .read(|c| qne_module_data::description(c, [].into()))
            .unwrap()
    };
    assert_eq!(described(), None);
    for (made, version) in [(5, "1.0.0"), (6, "1.1.0")] {
        let origin = describe(made, version);
        let backup = described().unwrap();
        assert_eq!(backup.made, made);
        let expected = [(id("test.one"), Some(origin)), (id("test.two"), None)];
        assert_eq!(backup.modules, expected.into());
    }
    assert!(data.snapshots("test.one").is_empty());
    data.change(qne_module_data::forget_description);
    assert_eq!(described(), None);
    assert_eq!(data.get("test.one", "a").as_deref(), Some("1"));
}
