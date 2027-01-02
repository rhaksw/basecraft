//! REC-03c v1.1 vectors: the *Par défaut* suffix (§2.4), canonical
//! equivalence (§2.4a), characters above U+FFFF (§2.4b), contractions by
//! case (§2.6–2.7), accent order and French backward accents (§2.7).
#![allow(clippy::unwrap_used)]

use Language::*;
use fmcollate::{Language, index_key, sort_accents, sort_key, stored_key};

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2).unwrap(), 16).unwrap())
        .collect()
}

fn key(l: Language, s: &str) -> Option<Vec<u8>> {
    index_key(l, s).unwrap()
}

/// The `SortValues` order of `items` in `l`: key, accents, then input
/// order (a stable sort).
fn sorted<'a>(l: Language, items: &[&'a str]) -> Vec<&'a str> {
    let mut v = items.to_vec();
    v.sort_by_cached_key(|s| (sort_key(l, s).unwrap(), sort_accents(l, s)));
    v
}

fn words(s: &str) -> Vec<&str> {
    s.split(' ').collect()
}

#[test]
fn par_defaut_suffix() {
    // §2.4: the suffix after `0000`, by value.
    let cases = [
        ("é", "01 13"),
        ("aé", "01 0113"),
        ("éa", "0113 01"),
        ("éé", "0113 0113"),
        ("eé", "01 0113"),
        ("ée", "0113 01"),
        ("ae", ""),
        ("aA", ""),
        ("ss", ""),
        ("ǆ", "01 0122"),
        ("Ǆ", "01 0122"),
        ("ǅ", "01 0122"),
        ("ß", "013A 01"),
        ("ẞ", "013A 01"),
        ("öö", "0128 0128"),
        ("ä\u{301}", "01 28 13"),
        ("ệ", "01 51 1D"),
        ("ê\u{323}", "01 1D 51"),
        ("\u{30D}", "40"),
    ];
    for (s, suffix) in cases {
        let k = key(Default, s).unwrap();
        let primary = key(English, s).unwrap_or_else(|| vec![1]);
        let mut want = primary;
        want.extend([0, 0]);
        want.extend(hex(suffix));
        assert_eq!(k, want, "{s:?}");
    }
}

#[test]
fn canonical_equivalence() {
    // §2.4a.
    assert_eq!(key(German, "a\u{308}"), Some(hex("01 120F 126B")));
    assert_eq!(key(German, "a\u{308}"), key(German, "ä"));
    assert_eq!(key(Danish, "a\u{308}"), Some(hex("01 14AE")));
    assert_eq!(key(Danish, "A\u{30A}"), Some(hex("01 14B0")));
    assert_eq!(key(Danish, "A\u{30A}"), key(Danish, "Å"));
    for l in Language::ALL.into_iter().filter(|l| l.weighted()) {
        assert_eq!(key(l, "e\u{301}"), key(l, "é"), "{l:?}");
    }
    assert_eq!(key(English, "e\u{301}"), Some(hex("01 126B")));
    assert_eq!(key(Default, "e\u{301}"), Some(hex("01 126B 0000 0113")));
    // Two steps: `e` + U+0302 + U+0301 = `ế`.
    assert_eq!(key(Swedish, "o\u{308}"), key(Swedish, "ö"));
    assert_eq!(key(Vietnamese, "e\u{302}\u{301}"), key(Vietnamese, "ế"));
    // Greek and Cyrillic.
    assert_eq!(key(GreekMixed, "α\u{301}"), key(GreekMixed, "ά"));
    assert_eq!(key(Russian, "е\u{308}"), key(Russian, "ё"));
    // Arabic and Bengali (§2.8: NFC in every weighted language).
    assert_eq!(key(English, "\u{627}\u{653}"), Some(hex("01 18A3")));
    assert_eq!(key(English, "\u{9C7}\u{9BE}"), Some(hex("01 1C3A")));
    // *Unicode* keeps the code units.
    assert_eq!(key(Unicode, "e\u{301}"), Some(hex("01 0065 0301")));
}

#[test]
fn above_ffff() {
    // §2.4b.
    for l in Language::ALL.into_iter().filter(|l| l.weighted()) {
        let suffix = if l == Default { " 0000" } else { "" };
        assert_eq!(
            key(l, "😀"),
            Some(hex(&format!("01 FFE1 F600{suffix}"))),
            "{l:?}"
        );
        assert_eq!(
            key(l, "😁"),
            Some(hex(&format!("01 FFE1 F601{suffix}"))),
            "{l:?}"
        );
    }
    assert_eq!(key(Unicode, "😀"), Some(hex("01 D83D DE00")));
    assert_eq!(key(English, "𝐀"), Some(hex("01 120F")));
    assert_eq!(key(English, "𝐀"), key(English, "a"));
    assert_eq!(key(Default, "𝐀"), Some(hex("01 120F 0000")));
    assert_eq!(key(English, "𝐁"), Some(hex("01 1225")));
    // The other styles of the block fold alike.
    assert_eq!(key(English, "𝔷𝟗𝛂"), key(English, "z9α"));
}

#[test]
fn index_contractions() {
    // §2.6: Danish and Norwegian `aa`, all four case forms.
    for l in [Danish, Norwegian] {
        for s in ["aa", "Aa", "AA", "aA"] {
            assert_eq!(key(l, s), Some(hex("01 14B0")), "{l:?} {s}");
        }
        assert_eq!(key(l, "aå"), Some(hex("01 120F 14B0")));
        assert_eq!(key(l, "åa"), Some(hex("01 14B0 120F")));
    }
}

#[test]
fn sort_contractions() {
    // §2.7.
    let s = |l, t| sort_key(l, t).unwrap();
    for l in [Czech, Slovak] {
        for ch in ["ch", "CH", "Ch", "cH"] {
            assert!(s(l, "hz") < s(l, ch) && s(l, ch) < s(l, "i"), "{l:?} {ch}");
            assert_eq!(s(l, ch), s(l, "ch"));
        }
    }
    let st = SpanishTraditional;
    for ch in ["ch", "CH"] {
        assert!(s(st, "ci") < s(st, ch) && s(st, ch) < s(st, "d"), "{ch}");
    }
    for ch in ["Ch", "cH"] {
        assert_eq!(s(st, ch), key(st, ch), "{ch}");
        assert!(s(st, ch) < s(st, "ci"));
    }
    for ll in ["ll", "LL"] {
        assert!(s(st, "lz") < s(st, ll) && s(st, ll) < s(st, "m"), "{ll}");
    }
    for ll in ["Ll", "lL"] {
        assert_eq!(s(st, ll), key(st, ll), "{ll}");
    }
    for aa in ["aa", "AA", "Aa", "aA"] {
        assert!(s(Danish, "z") < s(Danish, aa));
        assert_eq!(s(Danish, aa), s(Danish, "å"));
    }
    assert!(s(Hungarian, "cz") < s(Hungarian, "cs") && s(Hungarian, "cs") < s(Hungarian, "d"));
    let hr = |t| s(Croatian, t);
    assert!(hr("dz") < hr("dž") && hr("lz") < hr("lj") && hr("nz") < hr("nj"));
    assert!(hr("lj") < hr("m") && hr("nj") < hr("o"));
    // Not in the index (§2.6).
    assert_eq!(key(Hungarian, "cs"), Some(hex("01 123D 1410")));
}

#[test]
fn accent_order() {
    // §2.7: `ê e è é ë E f ē`.
    let input = words("ê e è é ë E f ē");
    for l in [French, German, Swedish, English, Czech, Default] {
        assert_eq!(sorted(l, &input), words("e E é è ê ë ē f"), "{l:?}");
    }
    assert_eq!(sorted(Vietnamese, &input), words("é è ë ē e E ê f"));
}

#[test]
fn french_backward_accents() {
    let input = words("côté coté côte cote");
    assert_eq!(sorted(French, &input), words("cote côte coté côté"));
    assert_eq!(sorted(English, &input), words("cote coté côte côté"));
}

#[test]
fn above_ffff_sort() {
    // §2.7: English and Japanese, then Unicode_Raw.
    let input = words("😀 가 中 ア z ﬀ a 𝐀 1 \u{FFFD} , \u{FFFF}");
    let want = words("\u{FFFF} , \u{FFFD} 1 a 𝐀 ﬀ z ア 中 가 😀");
    assert_eq!(sorted(English, &input), want);
    assert_eq!(sorted(Japanese, &input), want);
    assert_eq!(
        sorted(Unicode, &input),
        words(", 1 a z ア 中 가 𝐀 😀 ﬀ \u{FFFD} \u{FFFF}")
    );
    // `UniqueValues`: 😀 and 😁 apart, 𝐀 = A = a.
    let k = |t| sort_key(English, t).unwrap();
    assert_ne!(k("😀"), k("😁"));
    assert!(k("𝐀") == k("A") && k("A") == k("a"));
}

/// NFC never turns a text that has a key into one that has none: its index
/// would be dropped.
#[test]
fn every_composition_has_a_key_where_its_parts_have() {
    let data = include_str!("../data/compositions.tsv");
    for line in data.lines().filter(|l| !l.starts_with('#')) {
        let c: Vec<char> = line
            .split('\t')
            .map(|x| char::from_u32(u32::from_str_radix(x, 16).unwrap()).unwrap())
            .collect();
        for l in Language::ALL {
            let [a, b, whole] = [c[0], c[1], c[2]].map(|c| index_key(l, &c.to_string()));
            assert!(
                whole.as_ref().is_ok_and(Option::is_some) || a.is_err() || b.is_err(),
                "{l:?} {line}: {whole:?}, parts {a:?} {b:?}"
            );
        }
    }
}

/// The keys of sorted record lists (FORMAT.md §13), stored by FileMaker Pro
/// 26.0.1 for records of an invented file sorted by a text in each language.
#[test]
fn sorted_lists() {
    for (l, s, k) in [
        (
            Default,
            "Straße",
            "01 1410 1433 13DA 120F 1410 1410 126B 0000 01010101013A0101",
        ),
        (Default, "l'eau", "01 1330 02EE 126B 120F 1453 0000"),
        (Default, "é\ra", "01 126B 0205 120F 0000 01130101"),
        (Default, "a\r\nb", "01 120F 0205 0202 1225 0000"),
        (Default, "a\u{2028}\u{2029}", "01 120F 0208 0209 0000"),
        (
            Default,
            "😀 smile",
            "01 FFE1 F600 020A 1410 135F 12EC 1330 126B 0000",
        ),
        (English, "Élan", "01 126B 1330 120F 136D 0000 0113010101"),
        (English, "coté", "01 123D 138E 1433 126B 0000 0101010113"),
        (French, "coté", "01 123D 138E 1433 126B 0000 1301010101"),
        // An `ä` is `ae` in German, which then comes after it.
        (German, "ärlig", "01 120F 126B 13DA 1330 12EC 12B0 0000"),
        (
            German,
            "aeble",
            "01 120F 126B 1225 1330 126B 0000 010102010101",
        ),
        (
            GermanDictionary,
            "ärlig",
            "01 120F 13DA 1330 12EC 12B0 0000 012801010101",
        ),
        // Letters with a weight of their own, alone or beside another one.
        (Spanish, "ñu", "01 136E 1453 0000"),
        (Danish, "æe", "01 14AE 126B 0000"),
        (Danish, "äe", "01 14AE 126B 0000 010301"),
        (Danish, "őe", "01 14AF 126B 0000 010401"),
        (Icelandic, "øe", "01 14E2 126B 0000 010201"),
        (Finnish, "øe", "01 14B0 126B 0000 010301"),
        (Swedish, "weé", "01 147B 126B 126B 0000 0102010113"),
        (SwedishCustom, "weé", "01 148D 126B 126B 0000 01010113"),
        (Estonian, "weé", "01 147B 126B 126B 0000 02010113"),
        (Latvian, "gyár", "01 12B0 1304 120F 13DA 0000 0102011301"),
        (Lithuanian, "čaj", "01 124F 124F 120F 1305 0000 02020101"),
        (Turkish, "İzmir", "01 12EC 14AD 135F 12EC 13DA 0000"),
        (Catalan, "ŀe", "01 1330 126B 0000 013A01"),
        // Two letters that sort as one.
        (Danish, "aae", "01 14B0 126B 0000 010301"),
        (Czech, "Che", "01 12D4 126B 0000"),
        (Catalan, "l·l", "01 1330 1330 0000 0201"),
        (Catalan, "ĿL", "01 1330 1330 0000 0201"),
        (SpanishTraditional, "llama", "01 1331 120F 135F 120F 0000"),
        (SpanishTraditional, "Che", "01 123D 12D3 126B 0000"),
        (Unicode, "rosé", "01 0072 006F 0073 00E9"),
    ] {
        assert_eq!(stored_key(l, s), Some(hex(k)), "{l:?} {s}");
    }
    // A long text's key ends at 201 bytes, its accents with it. In French,
    // where the accents stand backwards, at 200.
    let end = |l, (n, e): (usize, &str)| {
        let s = format!("{e}{}", "a".repeat(n));
        let (a, b) = (
            stored_key(l, &s).unwrap(),
            s.chars().rev().collect::<String>(),
        );
        (a.len(), stored_key(l, &b).unwrap().len())
    };
    assert_eq!(end(Default, (94, "é")), (201, 193));
    assert_eq!(end(French, (94, "é")), (193, 200));
    for l in [Default, French] {
        assert_eq!(end(l, (98, "")), (199, 199));
        assert_eq!(end(l, (98, "é")), (201, 201));
        assert_eq!(end(l, (102, "")), (201, 201));
    }
    // Not known: some languages' keys, some characters'.
    for (l, s) in [(Hungarian, "a"), (Default, "𠀀"), (Default, "🀀")] {
        assert_eq!(stored_key(l, s), None, "{l:?} {s}");
    }
}
