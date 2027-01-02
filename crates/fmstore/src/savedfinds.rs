//! FND-08 v1.5.1: saved finds, kept by each account, and the file's recent
//! finds, node `02/5d/10`.
//!
//! - An account's saved finds are in its entry `17/01/05/<n>` (§2.4.1):
//!   `5e/0000/<k>` the find, built as a recent one, and `5d/0000/11/01` key
//!   `<k>` its name ([`save_in`] has the other keys). [`finds_of`] gives
//!   only those of the account asked for.
//! - A file with names in `02/5d/10/03` and no `5e` is BaseCraft's from
//!   before: those are the saved finds of every account, as they were then,
//!   and go to each of them at the first change.
//! - [`read_finds`]: the entries `06/<id>` (`06` key `00` = `01` + the
//!   request count, `06/<n>` one key per criterion `00` + occurrence
//!   [`id_value`] + field [`id_value`] → text XOR-5A, `05` the set of the
//!   requests' numbers, as in a step: FileMaker shows only the requests it
//!   names), `06` key `00` the last id, the recent order
//!   `01` (keys `01`…`18`, `02` + id, oldest first) and the names `03`
//!   (id → name XOR-5A) of those that come from a saved find.
//! - [`record_find`] (§2.2: a find identical to a listed one moves it to
//!   the top, else a new entry, labelled when a saved find was run; the
//!   order is capped at [`KEEP`]) and [`save_find`] (*Enregistrer la recherche active…*);
//!   [`update_saved_find`] (v1.1, the request editor of §2.3.1).
//! - [`menu`]: the menu *Recherches enregistrées* (§2.1) with a
//!   [`FindSession`]: *Effacer toutes les recherches récentes* hides the
//!   listed entries for the session only, the file is not changed.
//! - [`label`], [`summary`], [`manager`]: the labels and the two dialogs
//!   of §2.3.
//!
//! Choices, each 🔸 or silent in the spec:
//! - an omit request is stored as an empty key `00` in its request node,
//!   as in a step's stored requests (SCR-15 §2.3); the labels do not mark
//!   it;
//! - an entry pushed out of the 24 is removed, with its label;
//! - a find typed again matches only an entry without a label, and a saved
//!   find run again only its own;
//! - `5d/0000/11/18` key `18`, seen as 1 after a first delete, counts the
//!   deletes;
//! - up to 0.1.6 BaseCraft wrote the found count in `05`, and FileMaker
//!   showed no criteria: the first change to the finds sets it right
//!   ([`set_numbers`]);
//! - the request node key `FC` = `01 01` is written on new entries, an
//!   existing one is kept;
//! - within a request, the manager's summary joins criteria with ` ET `;
//! - saved finds are listed in the menu by creation order.

use std::collections::{BTreeMap, BTreeSet};

use crate::scripts::{FieldRef, StoredRequest};
use crate::stream::{FileError, FullKey, Key};
use crate::tables::{
    Items, collation_key, commit, get, id_value, items_under, join, key_number, marker,
    parse_id_value, parse_key_number,
};
use crate::text::{decode_text, encode_text};
use crate::tree::{ItemKey, ItemKind};
use crate::update::{Layout, UpdateError};

/// Entries kept in the recent order (§2.4).
pub const KEEP: usize = 24;
/// Recent finds shown in the menu (§2.1).
pub const SHOWN: usize = 10;
/// Perform Find (§2.5).
pub const PERFORM_FIND: u16 = 28;
/// Open Edit Saved Finds (§2.5).
pub const OPEN_EDIT_SAVED_FINDS: u16 = 149;
/// The manager's title.
pub const MANAGER_TITLE: &str = "Modifier les recherches enregistrées";
/// The save dialog's title.
pub const SAVE_TITLE: &str = "Spécifier les options de la recherche enregistrée";
/// The menu item that empties the recent list (session only).
pub const CLEAR_RECENT: &str = "Effacer toutes les recherches récentes";

const ENTRIES: u8 = 0x06;
const REQUESTS: u8 = 0x06;
const NUMBERS: u8 = 0x05;
const ORDER: u8 = 0x01;
const NAMES: u8 = 0x03;
const FC: u8 = 0xFC;
/// The first account of a new file, `Admin`.
pub const ADMIN: u32 = 2;
/// The nodes of an account's entry: its names, and its finds.
const OWN_NAMES: u8 = 0x5D;
const OWN_FINDS: u8 = 0x5E;

/// `02/5d/10`.
pub fn base() -> Vec<Key> {
    vec![vec![0x02], vec![0x5D], vec![0x10]]
}

fn at(rest: &[&[u8]]) -> FullKey {
    join(&base(), rest)
}

/// `17/01/05`.
fn accounts() -> Vec<Key> {
    vec![vec![0x17], vec![0x01], vec![0x05]]
}

/// The place of account `n`'s finds, as [`ENTRIES`] is the recent ones'.
fn own_finds(n: u32) -> FullKey {
    let n = key_number(n).unwrap_or_default();
    join(&accounts(), &[&n, &[OWN_FINDS], &[0, 0]])
}

/// `5d/0000/<rest>` of account `n`.
fn own(n: u32, rest: &[&[u8]]) -> FullKey {
    let n = key_number(n).unwrap_or_default();
    join(&join(&accounts(), &[&n, &[OWN_NAMES], &[0, 0]]), rest)
}

/// Entry `id` under `root`.
fn entry(root: &[Key], id: u32) -> FullKey {
    join(root, &[&key_number(id).unwrap_or_default()])
}

/// One find entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Find {
    pub id: u32,
    pub requests: Vec<StoredRequest>,
    /// A saved find's name, or the one a recent find was run under.
    pub name: Option<String>,
}

/// The file's recent finds, and an account's saved ones.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Finds {
    /// `06` key `00`.
    pub last_id: Option<u32>,
    pub finds: BTreeMap<u32, Find>,
    /// `01`: ids, oldest first.
    pub recent: Vec<u32>,
    /// The account's saved finds, by ids of their own.
    pub saved: BTreeMap<u32, Find>,
}

impl Finds {
    /// The saved finds, by creation order.
    pub fn saved(&self) -> impl Iterator<Item = &Find> {
        self.saved.values()
    }
}

/// The criterion key: `00` + occurrence + field, each an [`id_value`].
pub fn criterion_key(f: FieldRef) -> Key {
    let mut k = vec![0];
    k.extend(id_value(f.occurrence).unwrap_or_default());
    k.extend(id_value(f.field).unwrap_or_default());
    k
}

/// The field of a [`criterion_key`].
pub fn parse_criterion_key(k: &[u8]) -> Option<FieldRef> {
    let split = |b: &[u8]| -> Option<(u32, usize)> {
        let n = usize::from(*b.first()?);
        Some((parse_id_value(b.get(..=n)?)?, n + 1))
    };
    let rest = k.strip_prefix(&[0])?;
    let (occurrence, n) = split(rest)?;
    let (field, m) = split(&rest[n..])?;
    (n + m == rest.len()).then_some(FieldRef { occurrence, field })
}

/// The recent finds of `file`, and account `n`'s saved ones.
pub fn read_finds(file: &[u8], n: u32) -> Result<Finds, FileError> {
    Ok(finds_of(&node(file)?, n))
}

/// The values exactly `depth` keys below `p`.
fn under<'a>(
    m: &'a Items,
    p: &'a [Key],
    depth: usize,
) -> impl Iterator<Item = (&'a ItemKey, &'a Vec<u8>)> + 'a {
    m.iter()
        .filter(move |(k, _)| k.kind == ItemKind::Value)
        .filter(move |(k, _)| k.full.len() == p.len() + depth && k.full.starts_with(p))
}

/// What `file` keeps of finds, those of every account, for [`finds_of`],
/// [`save_in`], [`update_in`] and [`delete_in`]; [`write_changes`] puts them
/// back. Of an account's entry nothing else is taken.
pub fn node(file: &[u8]) -> Result<Items, FileError> {
    let mut all = items_under(file, &base())?;
    let (mut own, n) = (items_under(file, &accounts())?, accounts().len());
    // (Every account there is, whether the file marks its entry or not.)
    let there = own.keys().filter(|k| k.full.len() > n + 1);
    let there: BTreeSet<FullKey> = there.map(|k| k.full[..=n].to_vec()).collect();
    for at in &there {
        crate::tables::marker(&mut own, at);
    }
    own.retain(|k, _| match k.full.get(n + 1).map(Vec::as_slice) {
        Some([b]) => [OWN_NAMES, OWN_FINDS].contains(b),
        Some(_) => false,
        None => k.kind == ItemKind::Marker && k.full.len() == n + 1,
    });
    all.append(&mut own);
    Ok(all)
}

/// Whether the saved finds are BaseCraft's from before, in no account.
fn no_accounts(m: &Items) -> bool {
    let (a, names) = (accounts(), at(&[&[NAMES]]));
    let is_own = |k: &ItemKey| {
        k.full.starts_with(&a) && k.full.get(a.len() + 1).is_some_and(|b| b == &[OWN_FINDS])
    };
    !m.keys().any(is_own) && under(m, &names, 1).next().is_some()
}

/// Gives each account the saved finds that were in none, by the same ids.
fn give_to_accounts(m: &mut Items, who: u32) {
    if !no_accounts(m) {
        return;
    }
    let a = accounts();
    let ids = (m.keys()).filter(|k| k.full.len() == a.len() + 1 && k.full.starts_with(&a));
    let ids = ids.filter_map(|k| parse_key_number(k.full.last()?));
    let mut ids: BTreeSet<u32> = ids.collect();
    ids.insert(who);
    let finds = finds_of(m, who).saved;
    for n in ids {
        for f in finds.values() {
            let name = f.name.as_deref().unwrap_or_default();
            put_saved(m, n, f, name);
        }
    }
}

/// The manager's *OK*: what changed from `was` to `now` changes in `file`,
/// whose other finds, those made meanwhile too, stay.
/// ponytail: two finds added at once on both sides get the same id, and the
/// manager's wins; give it a new one if that is ever seen.
pub fn write_changes(
    file: &mut Vec<u8>,
    was: &Items,
    now: &Items,
    layout: Layout,
) -> Result<(), UpdateError> {
    edit(file, layout, |m| {
        m.retain(|k, _| now.contains_key(k) || !was.contains_key(k));
        let new = now.iter().filter(|(k, v)| was.get(*k) != Some(*v));
        m.extend(new.map(|(k, v)| (k.clone(), v.clone())));
    })
}

/// The recent finds of a [`node`], and account `n`'s saved ones.
pub fn finds_of(m: &Items, n: u32) -> Finds {
    let root = at(&[&[ENTRIES]]);
    let name = |full: FullKey| get(m, full).and_then(|v| decode_text(v).ok());
    let finds = entries(m, &root, |id| name(entry(&at(&[&[NAMES]]), id)));
    let mut saved = if no_accounts(m) {
        finds.clone()
    } else {
        entries(m, &own_finds(n), |id| {
            name(entry(&own(n, &[&[0x11], &[1]]), id))
        })
    };
    saved.retain(|_, f| f.name.is_some());
    let o = at(&[&[ORDER]]);
    let mut order: Vec<(u32, u32)> = under(m, &o, 1)
        .filter_map(|(k, v)| Some((parse_key_number(&k.full[o.len()])?, parse_id_value(v)?)))
        .collect();
    order.sort();
    Finds {
        last_id: last_id(m, &root),
        finds,
        recent: order.into_iter().map(|(_, id)| id).collect(),
        saved,
    }
}

/// The last id given under `root`.
fn last_id(m: &Items, root: &[Key]) -> Option<u32> {
    get(m, join(root, &[&[0]])).and_then(|v| parse_id_value(v))
}

/// The finds under `root`, each with its `name`.
fn entries(m: &Items, root: &[Key], name: impl Fn(u32) -> Option<String>) -> BTreeMap<u32, Find> {
    let ids: BTreeSet<u32> = m
        .keys()
        .filter(|k| k.full.starts_with(root))
        // Key `00` (the last id) is a value, not an entry.
        .filter(|k| k.full.len() > root.len() + usize::from(k.kind == ItemKind::Value))
        .filter_map(|k| parse_key_number(&k.full[root.len()]))
        .collect();
    let mut out = BTreeMap::new();
    for id in ids {
        let at_e = entry(root, id);
        let rq = join(&at_e, &[&[REQUESTS]]);
        let mut reqs: BTreeMap<u32, StoredRequest> = BTreeMap::new();
        for (k, v) in under(m, &rq, 2) {
            let Some(n) = parse_key_number(&k.full[rq.len()]) else {
                continue;
            };
            let r = reqs.entry(n).or_default();
            let key = &k.full[rq.len() + 1];
            if key == &[0] {
                r.omit = true;
            } else if let Some(f) = parse_criterion_key(key) {
                r.criteria.push((f, decode_text(v).unwrap_or_default()));
            }
        }
        out.insert(
            id,
            Find {
                id,
                requests: reqs.into_values().collect(),
                name: name(id),
            },
        );
    }
    out
}

/// Marks every node down to `p`.
fn markers(m: &mut Items, p: &[Key]) {
    for n in 1..=p.len() {
        marker(m, &p[..n]);
    }
}

fn put(m: &mut Items, full: FullKey, v: Vec<u8>) {
    markers(m, &full[..full.len() - 1]);
    m.insert(ItemKey::value(full), v);
}

/// The requests as stored: empty criteria dropped, then requests left
/// without criteria (FND-01 ignores them).
pub fn normalize(requests: &[StoredRequest]) -> Vec<StoredRequest> {
    requests
        .iter()
        .map(|r| StoredRequest {
            omit: r.omit,
            criteria: r
                .criteria
                .iter()
                .filter(|(_, t)| !t.is_empty())
                .cloned()
                .collect(),
        })
        .filter(|r| !r.criteria.is_empty())
        .collect()
}

/// Writes entry `f` under `root`, the last one given there.
fn add_entry(m: &mut Items, root: &[Key], f: &Find) {
    put(m, join(root, &[&[0]]), id_value(f.id).unwrap_or_default());
    let e = entry(root, f.id);
    write_requests(m, &e, &f.requests);
}

/// Writes the requests node `06` of entry `e`, replacing what was there.
fn write_requests(m: &mut Items, e: &[Key], requests: &[StoredRequest]) {
    let rq = join(e, &[&[REQUESTS]]);
    crate::tables::remove_under(m, &rq);
    put(
        m,
        join(&rq, &[&[0]]),
        id_value(requests.len() as u32).unwrap_or_default(),
    );
    for (i, r) in requests.iter().enumerate() {
        let n = join(&rq, &[&key_number(i as u32 + 1).unwrap_or_default()]);
        markers(m, &n);
        if r.omit {
            put(m, join(&n, &[&[0]]), vec![]);
        }
        for (f, text) in &r.criteria {
            put(m, join(&n, &[&criterion_key(*f)]), encode_text(text));
        }
        put(m, join(&n, &[&[FC]]), vec![1, 1]);
    }
    set_numbers(m, e);
}

/// Writes `05` of entry `e`: the set of the numbers of its requests.
fn set_numbers(m: &mut Items, e: &[Key]) {
    let (at, rq) = (join(e, &[&[NUMBERS]]), join(e, &[&[REQUESTS]]));
    let numbers: BTreeSet<u32> = (m.keys())
        .filter(|k| k.full.starts_with(&rq))
        // Key `00` (how many) is a value, not a request.
        .filter(|k| k.full.len() > rq.len() + usize::from(k.kind == ItemKind::Value))
        .filter_map(|k| parse_key_number(&k.full[rq.len()]))
        .collect();
    crate::tables::remove_under(m, &at);
    markers(m, &at);
    for (k, v) in crate::postings::set_entries(&numbers) {
        put(m, join(&at, &[&k]), v);
    }
}

/// [`set_numbers`] of every find, the recent ones and each account's.
fn set_all_numbers(m: &mut Items) {
    let (recent, a) = (at(&[&[ENTRIES]]), accounts());
    let is_find = |full: &[Key]| {
        (full.starts_with(&recent) && full.len() == recent.len() + 2)
            || (full.starts_with(&a)
                && full.len() == a.len() + 5
                && full[a.len() + 1] == [OWN_FINDS])
    };
    let finds: BTreeSet<FullKey> = (m.keys())
        .filter(|k| k.kind == ItemKind::Marker && is_find(&k.full))
        .filter(|k| k.full.last().is_some_and(|l| *l == [REQUESTS]))
        .map(|k| k.full[..k.full.len() - 1].to_vec())
        .collect();
    for e in finds {
        set_numbers(m, &e);
    }
}

/// Rewrites `01` as `recent` (oldest first), capped at [`KEEP`]; the
/// entries pushed out are removed, but for saved finds that are in no
/// account yet.
fn set_order(m: &mut Items, mut recent: Vec<u32>) {
    let (root, names) = (at(&[&[ENTRIES]]), at(&[&[NAMES]]));
    let only_here = no_accounts(m);
    let cut = recent.len().saturating_sub(KEEP);
    for id in recent.drain(..cut) {
        let name = ItemKey::value(entry(&names, id));
        if !(only_here && m.contains_key(&name)) {
            m.remove(&name);
            crate::tables::remove_under(m, &entry(&root, id));
        }
    }
    let o = at(&[&[ORDER]]);
    let old: Vec<ItemKey> = under(m, &o, 1).map(|(k, _)| k.clone()).collect();
    for k in old {
        m.remove(&k);
    }
    markers(m, &o);
    for (i, id) in recent.iter().enumerate() {
        let k = key_number(i as u32 + 1).unwrap_or_default();
        put(m, join(&o, &[&k]), id_value(*id).unwrap_or_default());
    }
}

/// §2.2 on `m`: a performed find, run from the saved find `label`; returns
/// its entry id.
pub fn record_in(m: &mut Items, requests: &[StoredRequest], label: Option<&str>) -> u32 {
    let (requests, root) = (normalize(requests), at(&[&[ENTRIES]]));
    let f = finds_of(m, ADMIN);
    let same = f.recent.iter().rev().copied().find(|id| {
        (f.finds.get(id)).is_some_and(|e| e.name.as_deref() == label && e.requests == requests)
    });
    // (A saved find in no account is a recent entry too, listed or not.)
    let kept = || {
        let mut all = f.finds.values();
        let e =
            all.find(|e| e.name.is_some() && e.name.as_deref() == label && e.requests == requests);
        e.map(|e| e.id)
    };
    let id = same.or_else(kept).unwrap_or_else(|| {
        let id = f.last_id.map_or(1, |l| l + 1);
        let new = Find {
            id,
            requests: requests.clone(),
            ..Find::default()
        };
        add_entry(m, &root, &new);
        if let Some(label) = label {
            put(m, entry(&at(&[&[NAMES]]), id), encode_text(label));
        }
        id
    });
    let mut recent = f.recent;
    recent.retain(|&r| r != id);
    recent.push(id);
    set_order(m, recent);
    id
}

fn edit<T>(
    file: &mut Vec<u8>,
    layout: Layout,
    f: impl FnOnce(&mut Items) -> T,
) -> Result<T, UpdateError> {
    let before = node(file)?;
    let mut m = before.clone();
    let out = f(&mut m);
    if m != before {
        set_all_numbers(&mut m);
        commit(file, &before, &m, layout)?;
    }
    Ok(out)
}

/// A find performed with `requests`, run from the saved find `label`: added at the top of the recent order, or moved
/// there when identical to a listed find. Returns the entry id.
pub fn record_find(
    file: &mut Vec<u8>,
    requests: &[StoredRequest],
    label: Option<&str>,
    layout: Layout,
) -> Result<u32, UpdateError> {
    edit(file, layout, |m| record_in(m, requests, label))
}

/// *Enregistrer* in [`SAVE_TITLE`]: a new find of account `n` named `name`.
/// Returns its id.
pub fn save_find(
    file: &mut Vec<u8>,
    n: u32,
    requests: &[StoredRequest],
    name: &str,
    layout: Layout,
) -> Result<u32, UpdateError> {
    edit(file, layout, |m| save_in(m, n, requests, name))
}

/// [`save_find`] on `m`.
pub fn save_in(m: &mut Items, n: u32, requests: &[StoredRequest], name: &str) -> u32 {
    give_to_accounts(m, n);
    let id = last_id(m, &own_finds(n)).map_or(1, |l| l + 1);
    let f = Find {
        id,
        requests: normalize(requests),
        name: None,
    };
    put_saved(m, n, &f, name);
    id
}

/// Writes saved find `f` of account `n` (§2.4.1): `5e` the find, `5d/0000`
/// key `03` empty, `11/01` the name, `11/03` the ids in the order made (key
/// `00` the last, those deleted since too), `11/18` empty, then
/// [`count_saved`].
fn put_saved(m: &mut Items, n: u32, f: &Find, name: &str) {
    add_entry(m, &own_finds(n), f);
    put(m, own(n, &[&[3]]), vec![]);
    put(m, entry(&own(n, &[&[0x11], &[1]]), f.id), encode_text(name));
    let order = own(n, &[&[0x11], &[3]]);
    let made = last_id(m, &order).unwrap_or(0) + 1;
    put(m, join(&order, &[&[0]]), id_value(made).unwrap_or_default());
    put(m, entry(&order, made), id_value(f.id).unwrap_or_default());
    markers(m, &own(n, &[&[0x11], &[0x18]]));
    count_saved(m, n);
}

/// `11` key `04` (🔸 its meaning, FileMaker reads a file without it): one less
/// than the saved finds there are, absent for 0.
fn count_saved(m: &mut Items, n: u32) {
    let more = under(m, &own(n, &[&[0x11], &[1]]), 1)
        .count()
        .saturating_sub(1);
    let at = own(n, &[&[0x11], &[4]]);
    if more == 0 {
        m.remove(&ItemKey::value(at));
    } else {
        put(m, at, (more as u32).to_be_bytes().to_vec());
    }
}

/// *Enregistrer* after the manager's *Modifier…* (§2.3.1): saved find `id`
/// of account `n` keeps its id, gets `name`, and its requests, when they
/// changed, are rewritten as a new entry's. `false` when it has no such find.
pub fn update_in(m: &mut Items, n: u32, id: u32, requests: &[StoredRequest], name: &str) -> bool {
    let Some(was) = finds_of(m, n).saved.remove(&id) else {
        return false;
    };
    let requests = normalize(requests);
    let (find, named) = (
        normalize(&was.requests) != requests,
        was.name.as_deref() != Some(name),
    );
    if find || named {
        give_to_accounts(m, n);
    }
    if find {
        write_requests(m, &entry(&own_finds(n), id), &requests);
    }
    if named {
        put(m, entry(&own(n, &[&[0x11], &[1]]), id), encode_text(name));
    }
    true
}

/// *Supprimer* in the manager: the name and the find go, the order and the
/// last id stay (§2.4.1). `false` when account `n` has no saved find `id`.
pub fn delete_in(m: &mut Items, n: u32, id: u32) -> bool {
    if !finds_of(m, n).saved.contains_key(&id) {
        return false;
    }
    give_to_accounts(m, n);
    m.remove(&ItemKey::value(entry(&own(n, &[&[0x11], &[1]]), id)));
    crate::tables::remove_under(m, &entry(&own_finds(n), id));
    count_saved(m, n);
    let gone = own(n, &[&[0x11], &[0x18], &[0x18]]);
    let was = get(m, gone.clone()).and_then(|v| Some(u32::from_be_bytes(v[..].try_into().ok()?)));
    put(
        m,
        gone,
        (was.unwrap_or(0).saturating_add(1)).to_be_bytes().to_vec(),
    );
    true
}

/// The criteria label (§2.2): ` ET ` within a request, `; OU ` between
/// requests. 🔸 omit requests and ranges are not marked.
pub fn criteria_label(requests: &[StoredRequest]) -> String {
    requests
        .iter()
        .map(|r| {
            r.criteria
                .iter()
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join(" ET ")
        })
        .collect::<Vec<_>>()
        .join("; OU ")
}

/// A recent find's label: the saved find's name it was run from, else
/// [`criteria_label`].
pub fn label(f: &Find) -> String {
    f.name
        .clone()
        .unwrap_or_else(|| criteria_label(&f.requests))
}

/// What the session hides of the stored recent list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindSession {
    pub hidden: BTreeSet<u32>,
}

impl FindSession {
    /// *Effacer toutes les recherches récentes*: the session only.
    pub fn clear_recent(&mut self, f: &Finds) {
        self.hidden.extend(f.recent.iter().copied());
    }

    /// Entry `id` was run again: shown again.
    pub fn shown(&mut self, id: u32) {
        self.hidden.remove(&id);
    }
}

/// The menu *Recherches enregistrées* (§2.1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Menu {
    /// (id, name), or empty for `<Aucun>`.
    pub saved: Vec<(u32, String)>,
    /// (id, label), most recent first, at most [`SHOWN`].
    pub recent: Vec<(u32, String)>,
    /// [`CLEAR_RECENT`] enabled.
    pub can_clear: bool,
}

pub fn menu(f: &Finds, s: &FindSession) -> Menu {
    let recent: Vec<_> = f
        .recent
        .iter()
        .rev()
        .filter(|id| !s.hidden.contains(id))
        .filter_map(|id| f.finds.get(id))
        .take(SHOWN)
        .map(|e| (e.id, label(e)))
        .collect();
    Menu {
        saved: f
            .saved()
            .map(|e| (e.id, e.name.clone().unwrap_or_default()))
            .collect(),
        can_clear: !recent.is_empty(),
        recent,
    }
}

/// The manager's summary (§2.3): `occ::field: [ text ]`, the occurrence on
/// the first criterion only; `; OU ` between requests. `names` gives
/// (occurrence name, field name).
pub fn summary(requests: &[StoredRequest], names: &dyn Fn(FieldRef) -> (String, String)) -> String {
    let mut first = true;
    requests
        .iter()
        .map(|r| {
            r.criteria
                .iter()
                .map(|(f, t)| {
                    let (occ, field) = names(*f);
                    let pre = if std::mem::take(&mut first) {
                        format!("{occ}::")
                    } else {
                        String::new()
                    };
                    format!("{pre}{field}: [ {t} ]")
                })
                .collect::<Vec<_>>()
                .join(" ET ")
        })
        .collect::<Vec<_>>()
        .join("; OU ")
}

/// *Afficher par :* in the manager.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ManagerOrder {
    Name,
    /// *ordre de création* (the default).
    #[default]
    Creation,
    /// *tri personnalisé*: these ids first (🔸 kept in memory), then the
    /// others by creation.
    Custom(Vec<u32>),
}

/// One row of the manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagerRow {
    pub id: u32,
    /// *Nom*.
    pub name: String,
    /// *Critères de requête de recherche (récapitulatif)*.
    pub summary: String,
}

/// The manager's rows (§2.3).
pub fn manager_rows(
    f: &Finds,
    order: &ManagerOrder,
    names: &dyn Fn(FieldRef) -> (String, String),
) -> Vec<ManagerRow> {
    let mut rows: Vec<ManagerRow> = f
        .saved()
        .map(|e| ManagerRow {
            id: e.id,
            name: e.name.clone().unwrap_or_default(),
            summary: summary(&e.requests, names),
        })
        .collect();
    match order {
        ManagerOrder::Name => rows.sort_by_cached_key(|r| collation_key(&r.name).0),
        ManagerOrder::Creation => {}
        ManagerOrder::Custom(ids) => {
            rows.sort_by_key(|r| ids.iter().position(|&i| i == r.id).unwrap_or(usize::MAX))
        }
    }
    rows
}

/// The occurrence and field names of `file` for [`summary`]; ids without a
/// name stay empty.
pub fn file_names(file: &[u8]) -> Result<impl Fn(FieldRef) -> (String, String), FileError> {
    let occs = crate::occurrences::read_occurrences(file)?;
    let mut fields: BTreeMap<(u32, u32), String> = BTreeMap::new();
    let mut occ_names = BTreeMap::new();
    for (id, o) in occs {
        if let Some(d) = o.def.as_ref() {
            for (fid, fd) in crate::fields::read_fields(file, d.table)?.fields {
                fields.insert((id, fid), fd.name);
            }
        }
        occ_names.insert(id, o.name);
    }
    Ok(move |f: FieldRef| {
        (
            occ_names.get(&f.occurrence).cloned().unwrap_or_default(),
            fields
                .get(&(f.occurrence, f.field))
                .cloned()
                .unwrap_or_default(),
        )
    })
}

/// The manager opened on `file` by account `n` (step 149, *Modifier les recherches
/// enregistrées…*).
pub fn manager(file: &[u8], n: u32, order: &ManagerOrder) -> Result<Vec<ManagerRow>, FileError> {
    let names = file_names(file)?;
    Ok(manager_rows(&read_finds(file, n)?, order, &names))
}

/// fmfind's requests (by field name) as stored ones, on occurrence `occ`
/// of table `table`; unknown fields are dropped.
pub fn by_name(
    file: &[u8],
    occ: u32,
    table: u32,
    requests: &[fmfind::Request],
) -> Result<Vec<StoredRequest>, FileError> {
    let ids: BTreeMap<String, u32> = crate::fields::read_fields(file, table)?
        .fields
        .into_iter()
        .map(|(id, f)| (f.name.to_lowercase(), id))
        .collect();
    Ok(requests
        .iter()
        .map(|r| StoredRequest {
            omit: r.omit,
            criteria: r
                .criteria
                .iter()
                .filter_map(|(n, t)| {
                    let field = *ids.get(&n.to_lowercase())?;
                    Some((
                        FieldRef {
                            occurrence: occ,
                            field,
                        },
                        t.clone(),
                    ))
                })
                .collect(),
        })
        .collect())
}
