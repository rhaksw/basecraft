//! A file opens as FileMaker left it (FORMAT.md §13): the records last
//! found, still sorted, on the same current record; every record when
//! following FileMaker's list could hide one. BaseCraft never writes that
//! list: [`leave`] does, for FileMaker.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use egui_kittest::kittest::{NodeT, Queryable};
use fmp12::schema::DataType;
use fmp12::schema_edit::{Editor, FieldSpec, new_file};
use fmp12::scripts::SortOrder;
use fmstore::tree::ItemKey;

use super::*;
use crate::ui_tests::{harness_for, restrict};

/// The occurrences of the one table, and its fields after a new table's.
const PEOPLE: u32 = 129;
const OTHERS: u32 = 130;
const NAME: u32 = 6;
const CITY: u32 = 7;

/// P1 to P6 (records 1 to 6), of the cities F to A.
fn people() -> Vec<u8> {
    let mut file = fmp12::File::from_bytes(new_file("People").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    for (id, n) in [(NAME, "Name"), (CITY, "City")] {
        let f = FieldSpec::new(n, DataType::Text);
        assert_eq!(db.add_field(&mut file, t, &f).unwrap(), id);
    }
    let others = db.edit_schema(&mut file, |ed| ed.add_occurrence(t, "Others"));
    assert_eq!((db.occurrences[0].id, others.unwrap()), (PEOPLE, OTHERS));
    for i in 1..=6 {
        add(&mut db, &format!("P{i}"), &char::from(b'G' - i).to_string());
    }
    db.save(&file).unwrap()
}

fn add(db: &mut Database, name: &str, city: &str) {
    let t = db.tables[0].id;
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(NAME, name.into()), (CITY, city.into())]);
}

/// `file` changed and saved by BaseCraft.
fn edited(file: &[u8], change: impl FnOnce(&mut Database)) -> Vec<u8> {
    let file = fmp12::File::from_bytes(file.to_vec()).unwrap();
    let mut db = Database::load(&file).unwrap();
    change(&mut db);
    db.save(&file).unwrap()
}

/// The node of occurrence `to`'s record list, `[TO].[7].[1]`.
fn node(to: u32) -> Vec<Vec<u8>> {
    vec![vec![0xD0, 0, (to - 128) as u8], vec![7], vec![1]]
}

/// Writes `items` (their keys below that node) as FileMaker's.
fn put(file: &mut Vec<u8>, to: u32, items: Vec<(Vec<Vec<u8>>, Vec<u8>)>) {
    let item = |(k, v)| (ItemKey::value([node(to), k].concat()), Some(v));
    let items = items.into_iter().map(item).collect();
    fmstore::update::commit(file, &items, Default::default()).unwrap();
}

/// A sort order of occurrence `to`: by City, ascending.
fn by_city(to: u32) -> Vec<u8> {
    let to = fmstore::tables::parse_key_number(&node(to)[0]).unwrap();
    let mut b = vec![0, 0, 0, 1];
    let e = fmstore::scripts::SortEntry::new(to, CITY, false);
    e.encode(&mut b).unwrap();
    b
}

/// What FileMaker leaves of occurrence `to`: the ids of the records found
/// (none, but key FF, when all show), whether they are sorted, the current
/// one, and the last sort order in any case.
fn leave(file: &mut Vec<u8>, to: u32, found: &[u32], sorted: bool, current: u32) {
    let mut items = vec![
        (vec![vec![2]], vec![u8::from(sorted)]),
        (vec![vec![3]], fmp12::save::counter_value(current)),
        (vec![vec![10]], by_city(to)),
    ];
    if found.is_empty() {
        items.push((vec![vec![0xFF]], vec![]));
    }
    let found = found.iter().copied().collect();
    for (k, v) in fmstore::index::set_entries(&found) {
        items.push((vec![vec![5], k], v));
    }
    put(file, to, items);
}

fn open(file: &[u8]) -> App {
    let mut app = App::default();
    app.open("People".into(), file.to_vec());
    assert!(app.error.is_none() && !app.dirty);
    app
}

/// What occurrence `to` shows: its records in order, the current one
/// starred, and whether they are sorted.
fn shown(app: &mut App, to: u32) -> String {
    let o = Occ(to);
    let found = app.found(o).clone();
    let at = app.current.get(&o).copied().unwrap_or(0);
    let t = &app.doc.as_ref().unwrap().db.tables[0];
    let mut s = String::new();
    for (i, r) in found.iter().enumerate() {
        s += t.raw(*r, NAME).unwrap();
        s += if i == at { "* " } else { " " };
    }
    let sorted = app.sorted.get(&o) == Some(&true);
    s + if sorted { "sorted" } else { "unsorted" }
}

/// The same for People once `file` is opened.
fn opened(file: &[u8]) -> String {
    shown(&mut open(file), PEOPLE)
}

/// Found and sorted: the toolbar and the Sort Records dialog know it as
/// after a sort made here.
#[test]
fn the_records_found_open_sorted_on_the_same_one() {
    let mut f = people();
    leave(&mut f, PEOPLE, &[2, 3, 6], true, 3);
    let mut app = open(&f);
    assert_eq!(shown(&mut app, PEOPLE), "P6 P3* P2 sorted");
    let mut h = harness_for(app);
    h.run_steps(3);
    let painted = crate::lay02_tests::painted(&h);
    for s in [
        format!("3 {}", toolbar::tx("Found")),
        format!("6 {} ({})", tr("Total"), tr("Sorted")),
    ] {
        assert!(painted.contains(&s), "{s}: {painted:?}");
    }
    let app = h.state_mut();
    app.open_sort(false);
    let order = app.m5.sort.take().unwrap().order;
    assert_eq!(order, [(CITY, SortOrder::Ascending)]);
}

/// The dialog's two boxes are in the sort order's count. They show as they
/// were left; one sorts a person of no city last, and without the other a
/// person whose city changes stays in place.
#[test]
fn the_sort_dialogs_boxes_open_as_they_were() {
    use egui::accesskit::Toggled;
    const BOXES: [&str; 2] = [
        "Keep records in sorted order",
        "Sort empty records last in ascending order",
    ];
    let of = |db: &mut Database, r, city: &str| {
        db.set_values(db.tables[0].id, r, &[(CITY, city.into())]);
    };
    let people = edited(&people(), |db| of(db, 1, ""));
    for (byte, boxes, opened, changed) in [
        (0, [true, false], "P2 P6 P3* sorted", "P2 P3* P6 sorted"),
        (1, [false, false], "P2 P6 P3* sorted", "P2 P6 P3* sorted"),
        (2, [true, true], "P6 P3* P2 sorted", "P3* P6 P2 sorted"),
        (3, [false, true], "P6 P3* P2 sorted", "P6 P3* P2 sorted"),
    ] {
        let mut f = people.clone();
        leave(&mut f, PEOPLE, &[2, 3, 6], true, 3);
        let mut order = by_city(PEOPLE);
        order[1] = byte;
        put(&mut f, PEOPLE, vec![(vec![vec![10]], order)]);
        let mut app = open(&f);
        assert_eq!(shown(&mut app, PEOPLE), opened, "{byte}");
        app.open_sort(false);
        let mut h = harness_for(app);
        h.run_steps(3);
        let on = |b| h.get_by_label(browse::t(b)).accesskit_node().toggled();
        assert_eq!(BOXES.map(|b| on(b) == Some(Toggled::True)), boxes, "{byte}");
        let app = h.state_mut();
        of(&mut app.doc.as_mut().unwrap().db, 5, "Z");
        app.keep_sort();
        assert_eq!(shown(app, PEOPLE), changed, "{byte}");
    }
}

/// 🔸 The records are sorted again, where FileMaker keeps the order it left:
/// a semi-sorted set, and one sorted by a field deleted since.
#[test]
fn the_order_is_made_again() {
    let mut f = people();
    leave(&mut f, PEOPLE, &[2, 3, 6], true, 3);
    put(&mut f, PEOPLE, vec![(vec![vec![2]], vec![2])]);
    assert_eq!(opened(&f), "P6 P3* P2 sorted");
    let f = fmp12::File::from_bytes(f).unwrap();
    let mut ed = Editor::open(&f).unwrap();
    ed.delete_field(ed.table_id("People").unwrap(), CITY)
        .unwrap();
    assert_eq!(opened(&ed.finish().unwrap()), "P2 P3* P6 unsorted");
}

/// The sort order stays in the file once unsorted: it is the dialog's only.
#[test]
fn an_unsorted_set_opens_unsorted() {
    let mut f = people();
    leave(&mut f, PEOPLE, &[2, 3, 6], false, 3);
    let mut app = open(&f);
    assert_eq!(shown(&mut app, PEOPLE), "P2 P3* P6 unsorted");
    app.open_sort(false);
    let order = app.m5.sort.unwrap().order;
    assert_eq!(order, [(CITY, SortOrder::Ascending)]);
}

#[test]
fn every_record_shows_when_none_was_left_out() {
    for (sorted, want) in [
        (true, "P6 P5 P4* P3 P2 P1 sorted"),
        (false, "P1 P2 P3 P4* P5 P6 unsorted"),
    ] {
        let mut f = people();
        leave(&mut f, PEOPLE, &[], sorted, 4);
        assert_eq!(opened(&f), want);
    }
    // No list at all, or one of no record found: neither ids nor key FF.
    let mut f = people();
    assert_eq!(opened(&f), "P1* P2 P3 P4 P5 P6 unsorted");
    let none = vec![(vec![vec![2]], vec![0]), (vec![vec![3]], vec![1, 0])];
    put(&mut f, PEOPLE, none);
    assert_eq!(opened(&f), "P1* P2 P3 P4 P5 P6 unsorted");
}

/// The newest-record rule holds: the newest record is in the set, so none
/// was added since. A record deleted since is left out of it.
#[test]
fn a_deleted_record_leaves_the_set() {
    let mut f = people();
    leave(&mut f, PEOPLE, &[2, 3, 6], true, 3);
    let delete = |r| {
        let f = edited(&f, |db| {
            db.delete_record(db.tables[0].id, r);
        });
        opened(&f)
    };
    // One that was not found, then the current one: the first one is then.
    assert_eq!(delete(0), "P6 P3* P2 sorted");
    assert_eq!(delete(2), "P6* P2 sorted");
    // The newest one: P5 now is, and the set does not hold it.
    assert_eq!(delete(5), "P5 P4 P3* P2 P1 sorted");
}

/// The newest-record rule does not hold: a record BaseCraft added since is
/// not in the list, which it leaves as it was; every record shows, in the
/// same order and on the same current one.
#[test]
fn a_record_added_since_shows() {
    let mut f = people();
    leave(&mut f, PEOPLE, &[2, 3, 6], true, 3);
    let g = edited(&f, |db| add(db, "P7", "CC"));
    let list = |f: &[u8]| fmstore::tree::scan_under(f, &node(PEOPLE)).unwrap();
    assert_eq!(list(&f), list(&g));
    assert_eq!(opened(&g), "P6 P5 P4 P7 P3* P2 P1 sorted");
    // The newest record may as well have been left out by the find.
    let mut f = people();
    leave(&mut f, PEOPLE, &[2, 3], false, 3);
    assert_eq!(opened(&f), "P1 P2 P3* P4 P5 P6 unsorted");
}

/// A damaged list is as none.
#[test]
fn a_damaged_list_is_not_followed() {
    let cut = by_city(PEOPLE)[..12].to_vec();
    let two = [&[0, 0, 0, 2], &by_city(PEOPLE)[4..]].concat();
    for (key, value) in [
        // Records: no key number, not on a multiple of 32, not whole words.
        (vec![vec![5], vec![0x80]], vec![]),
        (vec![vec![5], vec![7]], vec![0, 0, 0, 1]),
        (vec![vec![5], vec![32]], vec![0, 0, 1]),
        // The sort order: cut, one entry short, no order at all.
        (vec![vec![10]], cut),
        (vec![vec![10]], two),
        (vec![vec![10]], vec![0xFF; 9]),
    ] {
        let mut f = people();
        leave(&mut f, PEOPLE, &[2, 3, 6], true, 3);
        put(&mut f, PEOPLE, vec![(key.clone(), value)]);
        assert_eq!(opened(&f), "P1* P2 P3 P4 P5 P6 unsorted", "{key:?}");
    }
    // An unknown current record: the first.
    let mut f = people();
    leave(&mut f, PEOPLE, &[2, 3, 6], true, 3);
    put(&mut f, PEOPLE, vec![(vec![vec![3]], vec![0xFF])]);
    assert_eq!(opened(&f), "P6* P3 P2 sorted");
}

/// Each occurrence has its own list; the layout File Options name opens,
/// and the file's opening script finds the records there.
#[test]
fn each_occurrence_opens_on_its_own_list() {
    use fmstore::file_options::{FileOptions, write_file_options};
    let mut f = fmp12::File::from_bytes(people()).unwrap();
    let mut db = Database::load(&f).unwrap();
    let layout = db.edit_schema(&mut f, |ed| ed.new_layout(OTHERS, "Others"));
    let mut f = f.bytes().to_vec();
    let o = FileOptions {
        open_layout: Some(layout.unwrap()),
        on_first_window_open: Some(90),
        ..FileOptions::default()
    };
    write_file_options(&mut f, &o, Default::default()).unwrap();
    leave(&mut f, PEOPLE, &[2, 3, 6], true, 3);
    leave(&mut f, OTHERS, &[1, 5, 6], false, 5);
    let mut app = open(&f);
    assert_eq!(shown(&mut app, PEOPLE), "P6 P3* P2 sorted");
    assert_eq!(shown(&mut app, OTHERS), "P1 P5* P6 unsorted");
    let seen = "Get ( FoundCount ) & \" \" & Get ( RecordID )";
    crate::trigger_tests::script(&mut app, 90, "seen", seen, None);
    let mut h = harness_for(app);
    h.run_steps(4);
    assert_eq!(crate::trigger_tests::global(&h, "$$seen"), "3 5");
    // Both are left as they were by the script.
    assert_eq!(shown(h.state_mut(), PEOPLE), "P6 P3* P2 sorted");
    assert_eq!(shown(h.state_mut(), OTHERS), "P1 P5* P6 unsorted");
}

/// An account that may not see City learns nothing of its order.
#[test]
fn a_hidden_field_does_not_sort() {
    let mut f = people();
    leave(&mut f, PEOPLE, &[2, 3, 6], true, 3);
    let mut app = open(&f);
    let t = app.doc.as_ref().unwrap().db.tables[0].id;
    restrict(&mut app, |s| {
        let a = s.tables.entry(t).or_default();
        a.fields.insert(CITY, fmp12::security::NO_ACCESS);
    });
    let d = app.doc.take().unwrap();
    app.opened("People".into(), d.db, d.file);
    assert!(shown(&mut app, PEOPLE).starts_with("P2 P3* P6 "));
}

/// An occurrence given another table loses its list, which is of the
/// former one; renamed, it keeps it.
#[test]
fn another_table_drops_the_list() {
    let mut f = people();
    leave(&mut f, OTHERS, &[2, 6], true, 2);
    let f = fmp12::File::from_bytes(f).unwrap();
    let list = |table: Option<&str>| {
        let mut ed = Editor::open(&f).unwrap();
        let (other, ..) = ed.add_table("Other").unwrap();
        let t = table.map_or(other, |n| ed.table_id(n).unwrap());
        ed.set_occurrence_table(OTHERS, t, "Again").unwrap();
        fmstore::tree::scan_under(&ed.finish().unwrap(), &node(OTHERS)[..2]).unwrap()
    };
    assert!(!list(Some("People")).is_empty());
    assert_eq!(list(None), []);
}
