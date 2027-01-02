//! REC-01 v1.2 on a table of 100 000 records, through `Database::save`
//! (the bulk path of import and the app): create, save, reopen, delete
//! some, add some, save, reopen. The record-id set `t/0D` keeps the
//! spec's entries (V19, V24) and the counter its key-number form.

// Helpers outside #[test] functions may unwrap, expect and panic too.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use engine::Database;
use fmp12::schema::DataType;
use fmp12::schema_edit::{Editor, FieldSpec};
use fmstore::postings::{RecordSet, is_valid, set_ids, set_items};

/// The table's `t/0D` entries and record ids as `fmstore` reads them.
fn on_disk(f: &fmp12::File, t: u32) -> (RecordSet, Vec<u32>, u32) {
    let p13 = [fmp12::save::path_elem(t), vec![13]];
    let set = fmp12::save::read_record_set(f.bytes(), &p13)
        .unwrap()
        .unwrap();
    let ids = fmstore::records::record_ids(f.bytes(), t).unwrap();
    let last = fmstore::records::last_record_id(f.bytes(), t).unwrap();
    (set, ids, last)
}

fn shape(s: &RecordSet) -> Vec<(Vec<u8>, usize)> {
    set_items(s)
        .into_iter()
        .map(|(k, v)| (k, v.len()))
        .collect()
}

/// A file with records 1 … `n` of a text field, saved through
/// `Database::save`, and the table and field ids.
fn create(n: u32) -> (fmp12::File, u32, u32) {
    let blank = fmp12::schema_edit::new_file("T").unwrap();
    let mut ed = Editor::open(&fmp12::File::from_bytes(blank).unwrap()).unwrap();
    let t = ed.table_id("T").unwrap();
    let f = ed
        .add_field(t, &FieldSpec::new("Name", DataType::Text))
        .unwrap();
    let file = fmp12::File::from_bytes(ed.finish().unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let tb = db.tables.iter_mut().find(|x| x.id == t).unwrap();
    for i in 0..n {
        let r = tb.new_record();
        tb.records[r].values.insert(f, format!("n{i}"));
    }
    (
        fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap(),
        t,
        f,
    )
}

/// Reopens `file`, deletes `gone`, adds `add` records, saves; checks the
/// set on disk against the record nodes and the records read back.
fn edit(file: &fmp12::File, t: u32, f: u32, gone: &BTreeSet<u32>, add: u32) -> fmp12::File {
    let mut db = Database::load(file).unwrap();
    let tb = db.tables.iter_mut().find(|x| x.id == t).unwrap();
    let n = tb.records.len() as u32;
    assert_eq!(tb.records[n as usize - 1].values[&f], format!("n{}", n - 1));
    tb.records.retain(|r| !gone.contains(&r.id));
    for i in 0..add {
        let r = tb.new_record();
        tb.records[r].values.insert(f, format!("new{i}"));
    }
    let out = fmp12::File::from_bytes(db.save(file).unwrap()).unwrap();
    let (set, ids, last) = on_disk(&out, t);
    assert!(is_valid(&set));
    let want: BTreeSet<u32> = (1..=n + add).filter(|x| !gone.contains(x)).collect();
    assert_eq!(set_ids(&set), want);
    assert_eq!(ids.iter().copied().collect::<BTreeSet<u32>>(), want);
    assert_eq!(last, n + add);
    let db = Database::load(&out).unwrap();
    let tb = db.tables.iter().find(|x| x.id == t).unwrap();
    assert_eq!(tb.records.len(), want.len());
    if add > 0 {
        let v = &tb.records.last().unwrap().values[&f];
        assert_eq!(*v, format!("new{}", add - 1));
    }
    out
}

/// Past the 3-byte record keys (16 512) and several pieces, in the
/// default run: V20's deletion in the middle, then the end, then adds.
#[test]
fn seventeen_thousand_records_round_trip() {
    let (file, t, f) = create(17_000);
    let (set, ids, last) = on_disk(&file, t);
    assert_eq!(set, fmstore::postings::grid_set(&(1..=17_000).collect()));
    assert_eq!((ids.len(), last), (17_000, 17_000));
    let gone: BTreeSet<u32> = (4000..=11_999).chain(16_990..=17_000).collect();
    let file = edit(&file, t, f, &gone, 50);
    let sh = shape(&on_disk(&file, t).0);
    // V20: `8F00` 4 bytes, `9E80` gone, `AE60` 484 bytes.
    assert!(sh.contains(&(vec![0x8F, 0x00], 4)));
    assert!(sh.contains(&(vec![0xAE, 0x60], 484)));
    assert!(!sh.iter().any(|(k, _)| *k == [0x9E, 0x80]));
}

/// REC-01 v1.5 §2.2.2 (V36, V37, V43): from 2 113 664 on a record's key has
/// four bytes, and the record is read, found and changed as the others.
#[test]
fn records_past_two_million_ids() {
    let (file, t, f) = create(3);
    let mut db = Database::load(&file).unwrap();
    let add = |db: &mut Database, n: usize| {
        let tb = db.tables.iter_mut().find(|x| x.id == t).unwrap();
        for _ in 0..n {
            let r = tb.new_record();
            tb.records[r].values.insert(f, "zz".into());
        }
    };
    let tb = db.tables.iter_mut().find(|x| x.id == t).unwrap();
    let r = tb.new_record();
    tb.records[r].id = 2_113_659;
    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    add(&mut db, 41);
    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let table = fmp12::save::path_elem(t);
    let at = |path: &[Vec<u8>], key: &[u8]| fmstore::tree::lookup(file.bytes(), path, key);
    let counter = at(std::slice::from_ref(&table), &[0]).unwrap().unwrap();
    assert_eq!(counter, [4, 0xE0, 0, 0, 0x24]);
    let node = |key: &[u8]| [table.clone(), vec![5], key.to_vec()];
    for key in [
        &[0xDF, 0xFF, 0xFF][..],
        &[0xE0, 0, 0, 0],
        &[0xE0, 0, 0, 0x24],
    ] {
        let held = fmstore::tree::scan_under(file.bytes(), &node(key)).unwrap();
        assert!(!held.is_empty(), "{key:02X?}");
    }
    let mut db = Database::load(&file).unwrap();
    let ids = |db: &Database| -> Vec<u32> {
        let tb = db.tables.iter().find(|x| x.id == t).unwrap();
        tb.records.iter().map(|r| r.id).collect()
    };
    let mut want: Vec<u32> = (1..=3).chain(2_113_659..=2_113_700).collect();
    assert_eq!(ids(&db), want);
    let found = |db: &Database| {
        let req = engine::Request {
            criteria: vec![(f, "==zz".into())],
            omit: false,
        };
        engine::find(db, t, &[req]).unwrap().len()
    };
    assert_eq!(found(&db), 41);
    add(&mut db, 1);
    db.delete_record(t, 10);
    want.remove(10);
    want.push(2_113_701);
    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let db = Database::load(&file).unwrap();
    assert_eq!((ids(&db), found(&db)), (want, 41));
}

/// `cargo test -p engine --release --test large_tables -- --ignored`
/// (3 minutes in a release build, 7 in a debug one: the save path, not
/// the record set, costs the time).
#[test]
#[ignore = "100 000 records; run with --release --ignored"]
fn hundred_thousand_records_round_trip() {
    let (file, t, f) = create(100_000);
    // V19: 26 entries on the 3 968 grid, the last at 99 200 of 104 bytes.
    let (set, ids, last) = on_disk(&file, t);
    let sh = shape(&set);
    assert_eq!(sh.len(), 26);
    assert_eq!(sh[25], (vec![0xC1, 0x43, 0x00], 104));
    assert!(sh[..25].iter().all(|(_, l)| *l == 496));
    assert_eq!(ids.len(), 100_000);
    assert_eq!(set_ids(&set), ids.iter().copied().collect());
    assert_eq!(last, 100_000);
    let counter = fmstore::tree::lookup(file.bytes(), &[fmp12::save::path_elem(t)], &[0])
        .unwrap()
        .unwrap();
    assert_eq!(counter, [0x03, 0xC1, 0x46, 0x20]);
    // Delete 50 000–50 099 and 99 970–100 000 (V24), add 500.
    let gone: BTreeSet<u32> = (50_000..=50_099).chain(99_970..=100_000).collect();
    let file = edit(&file, t, f, &gone, 500);
    // V24: piece 47 616 keeps its two empty words; no piece is re-cut.
    // The 99 200 piece, trimmed to 25 words (99 999), then grows by rule 1
    // with 100 001 … 100 500 (41 words).
    let sh = shape(&on_disk(&file, t).0);
    assert_eq!(sh.len(), 26);
    assert!(sh.contains(&(vec![0xC0, 0x79, 0x80], 496)));
    assert_eq!(sh[25], (vec![0xC1, 0x43, 0x00], 164));
}
