//! Signs in sorts, as FileMaker Pro 26.0.1 on a Mac sorts them.

#![allow(clippy::unwrap_used)]

use fmfind::sort::{Order, SortKey, SortSpec, sort};
use fmfind::summary::groups;
use fmfind::{FieldType, Language, MemTable, RecordId, Table};

/// `values`, one a record, sorted by their field.
fn sorted<'a>(ty: FieldType, lang: Language, order: Order, values: &[&'a str]) -> Vec<&'a str> {
    grouped(ty, lang, order, values).concat()
}

/// The same in groups, as a sub-summary part counts them.
fn grouped<'a>(
    ty: FieldType,
    lang: Language,
    order: Order,
    values: &[&'a str],
) -> Vec<Vec<&'a str>> {
    let mut t = MemTable::new(fmlocale::fr_fr());
    t.add_field("f", ty, lang);
    for (id, v) in (0..).zip(values) {
        t.add_record(id, &[("f", v)]);
    }
    let by = SortSpec::new(vec![SortKey::new("f", order)]);
    let ids: Vec<RecordId> = sort(&t, &(), &t.records(), &by).unwrap();
    let sorted: Vec<&str> = ids.iter().map(|&id| values[id as usize]).collect();
    let runs = groups(&t, &ids, &by.keys, "f").unwrap();
    runs.into_iter().map(|r| sorted[r].to_vec()).collect()
}

const WEIGHTED: [Language; 3] = [Language::English, Language::French, Language::Default];

/// What is before the first word doesn't count: these cats are alike, and
/// keep the order of their records. Inside a text, signs count.
#[test]
fn signs_before_the_first_word() {
    for lang in WEIGHTED {
        let values = [
            "dog", "(cat", "zebra", "\"ant\"", "cat", "- cat", "bat", "@cat", "“cat", "$5", "4",
            "6",
        ];
        assert_eq!(
            sorted(FieldType::Text, lang, Order::Ascending, &values),
            [
                "4", "$5", "6", "\"ant\"", "bat", "(cat", "cat", "- cat", "@cat", "“cat", "dog",
                "zebra",
            ],
            "{lang:?}"
        );
        let values = [
            "mousetrap",
            "mouse@trap",
            "mouse-trap",
            "mouse trap",
            "mouse",
        ];
        assert_eq!(
            sorted(FieldType::Text, lang, Order::Ascending, &values),
            [
                "mouse",
                "mouse trap",
                "mouse-trap",
                "mouse@trap",
                "mousetrap"
            ],
            "{lang:?}"
        );
    }
}

/// The first word counts only in the first line. Spaces that join words
/// count as well. *Unicode* passes over two kinds of spaces only.
#[test]
fn where_the_first_word_is_looked_for() {
    let values = [
        "cat",
        "\rcat",
        "-\ncat",
        "(cat)\rdog",
        "★cat",
        "\u{a0}cat",
        "",
        "\tcat",
        "1",
        "\u{3000}cat",
    ];
    for lang in WEIGHTED {
        assert_eq!(
            sorted(FieldType::Text, lang, Order::Ascending, &values),
            [
                "\rcat",
                "-\ncat",
                "",
                "\u{a0}cat",
                "1",
                "cat",
                "★cat",
                "\tcat",
                "\u{3000}cat",
                "(cat)\rdog",
            ],
            "{lang:?}"
        );
    }
    assert_eq!(
        sorted(
            FieldType::Text,
            Language::Unicode,
            Order::Ascending,
            &values
        ),
        [
            "\rcat",
            "",
            "\tcat",
            "(cat)\rdog",
            "-\ncat",
            "1",
            "cat",
            "\u{3000}cat",
            "\u{a0}cat",
            "★cat",
        ]
    );
}

/// A value without any word is among the empty ones, whatever the field's
/// type. What isn't a date or a number comes after the others, all alike.
#[test]
fn values_without_a_word() {
    for lang in WEIGHTED {
        let values = ["b", "?", "", "a", "-", "..."];
        let up = sorted(FieldType::Text, lang, Order::Ascending, &values);
        assert_eq!(up, ["?", "", "-", "...", "a", "b"], "{lang:?}");
        let down = sorted(FieldType::Text, lang, Order::Descending, &values);
        assert_eq!(down, ["b", "a", "?", "", "-", "..."], "{lang:?}");
    }
    let values = ["x1", "05/03/2020", "?", "abc", "01/01/2021", "", "-"];
    let up = sorted(
        FieldType::Date,
        Language::Default,
        Order::Ascending,
        &values,
    );
    assert_eq!(up, ["?", "", "-", "05/03/2020", "01/01/2021", "x1", "abc"]);
    let down = sorted(
        FieldType::Date,
        Language::Default,
        Order::Descending,
        &values,
    );
    assert_eq!(
        down,
        ["x1", "abc", "01/01/2021", "05/03/2020", "?", "", "-"]
    );
    let values = ["5", "?", "xy", "-3", "", ".", "ab"];
    let up = sorted(
        FieldType::Number,
        Language::Default,
        Order::Ascending,
        &values,
    );
    assert_eq!(up, ["?", "", ".", "-3", "5", "xy", "ab"]);
}

/// Values that sort alike are one group: `- cat` and `cat`, but not `(cat)`,
/// because the sign after the word counts.
#[test]
fn groups_of_values_with_signs() {
    let values = ["(cat)", "cat", "?", "- cat", "câts", "", "Cat", "cats"];
    for lang in WEIGHTED {
        let got = grouped(FieldType::Text, lang, Order::Ascending, &values);
        assert_eq!(
            got,
            [
                vec!["?", ""],
                vec!["cat", "- cat", "Cat"],
                vec!["(cat)"],
                vec!["cats"],
                vec!["câts"],
            ],
            "{lang:?}"
        );
    }
    let values = ["abc", "2", "-", "xyz", "1", "", "01"];
    let got = grouped(
        FieldType::Number,
        Language::Default,
        Order::Ascending,
        &values,
    );
    assert_eq!(
        got,
        [
            vec!["-", ""],
            vec!["1", "01"],
            vec!["2"],
            vec!["abc", "xyz"],
        ]
    );
}

/// A value belongs to the entry of a value list that is the same text,
/// signs included, whatever the case and the accents; to the last one when
/// there are several. An entry without any word stands for all such values,
/// one that isn't a number for all that aren't. Each is one group.
#[test]
fn value_lists() {
    let list = |l: &[&str]| Order::ValueList(l.iter().map(|s| s.to_string()).collect());
    let values = [
        "cats", "(cat)", "cât", "- cat", "?", "(dog", "Cat", "", "dog", "  cat",
    ];
    // (In *Par défaut* an accent still makes another value: not measured.)
    for lang in [Language::English, Language::French] {
        let got = grouped(FieldType::Text, lang, list(&["cat", "dog", "Cat"]), &values);
        assert_eq!(
            got,
            [
                vec!["dog"],
                vec!["cât", "Cat"],
                vec!["?", ""],
                vec!["- cat", "  cat"],
                vec!["(cat)"],
                vec!["cats"],
                vec!["(dog"],
            ],
            "{lang:?}"
        );
        let got = grouped(
            FieldType::Text,
            lang,
            list(&["(dog", "?", "  cat"]),
            &values,
        );
        assert_eq!(
            got,
            [
                vec!["(dog"],
                vec!["?", ""],
                vec!["  cat"],
                vec!["- cat", "Cat"],
                vec!["cât"],
                vec!["(cat)"],
                vec!["cats"],
                vec!["dog"],
            ],
            "{lang:?}"
        );
    }
    let values = ["1", "abc", "2", "", "xyz", "?", "01"];
    let got = grouped(
        FieldType::Number,
        Language::Default,
        list(&["xyz", "2", "abc"]),
        &values,
    );
    assert_eq!(
        got,
        [
            vec!["2"],
            vec!["abc", "xyz"],
            vec!["", "?"],
            vec!["1", "01"],
        ]
    );
}

/// Letters with accents in the order and the groups FileMaker gives them: a
/// language's own letters before their other spellings (« ü » before « ue »
/// in German, « å » before « aa » in Danish), and in one group what it takes
/// for the same (« i » and « İ » in Turkish).
#[test]
fn letters_with_accents() {
    let cases = [
        (
            Language::German,
            "Müller Goethe ae Mueller mueller Aepfel Strasse Muller Göthe ä Mu\u{308}ller müller \
             Äpfel strasse Göethe a Apfel Ae Gothe Straße",
            "a | ä | ae Ae | Äpfel | Aepfel | Apfel | Göethe | Göthe | Goethe | Gothe | \
             Müller Mu\u{308}ller müller | Mueller mueller | Muller | Strasse strasse | Straße",
        ),
        (
            Language::Danish,
            "Åben öre ÿver Aaben ähte zebra Ǽgte AABEN őre aa åben æhte yver ǽgte aAben Øre å \
             øre üver Ægte ægte œre a",
            "a | œre | yver | üver | ÿver | zebra | Ægte ægte | Ǽgte ǽgte | æhte | ähte | \
             Øre øre | öre | őre | å | aa | Åben åben | Aaben AABEN aAben",
        ),
        (
            Language::Turkish,
            "İZMİR ı sal izmir ISI cam ol IZMIR I gam İzmir Isı Çam ül ısı İ ğam i şal ul isi \
             çam öl",
            "cam | Çam çam | gam | ğam | ı I | ISI Isı ısı | IZMIR | İ i | isi | \
             İZMİR izmir İzmir | ol | öl | sal | şal | ul | ül",
        ),
        (
            Language::French,
            "côté œuf ete cote ăe æe c Côté oeuf éte côte Ắe aee l'eau ắe Œuf eté coté ẳe été \
             leau âe ǽe ç",
            "Ắe ắe | ăe | âe | ẳe | aee | æe | ǽe | c | ç | cote | côte | coté | côté Côté | \
             ete | éte | eté | été | l'eau | leau | oeuf | œuf Œuf",
        ),
        (
            Language::Icelandic,
            "ÆÐA á æða þ öða œða ð øða Á Æða d Öða",
            "á Á | d | ð | þ | ÆÐA æða Æða | œða | öða Öða | øða",
        ),
        (
            Language::Catalan,
            "paral·lel parallel PARAĿLEL ŀ paral-lel la paraŀlel l PARAL·LEL",
            "l | ŀ | la | paral-lel | parallel | paral·lel PARAĿLEL paraŀlel PARAL·LEL",
        ),
    ];
    for (lang, values, expected) in cases {
        let values: Vec<&str> = values.split(' ').collect();
        let shown = |order| {
            let groups = grouped(FieldType::Text, lang, order, &values);
            groups.iter().map(|g| g.join(" ")).collect::<Vec<_>>()
        };
        let up = shown(Order::Ascending);
        assert_eq!(up.join(" | "), expected, "{lang:?}");
        let down: Vec<String> = up.into_iter().rev().collect();
        assert_eq!(shown(Order::Descending), down, "{lang:?}");
    }
}

/// FileMaker compares the first hundred letters. Texts that differ only
/// after them are alike, and keep the order of their records.
#[test]
fn long_texts() {
    let of = |n: usize, end: &str| "a".repeat(n) + end;
    let values = [
        of(130, "c"),
        of(99, "c"),
        of(130, "b"),
        of(98, "c"),
        of(100, "b"),
        of(98, "b"),
        of(100, "c"),
        of(99, "b"),
    ];
    let v: Vec<&str> = values.iter().map(String::as_str).collect();
    for lang in [Language::Default, Language::French, Language::Unicode] {
        assert_eq!(
            grouped(FieldType::Text, lang, Order::Ascending, &v),
            [
                vec![v[0], v[2], v[4], v[6]],
                vec![v[7]],
                vec![v[1]],
                vec![v[5]],
                vec![v[3]],
            ],
            "{lang:?}"
        );
    }
}

/// Inside a text, a line break comes after a tab and before a space.
#[test]
fn line_breaks_in_a_text() {
    let values = [
        "xy",
        "x y",
        "x\u{2029}y",
        "x\ré",
        "x-y",
        "x\u{2028}y",
        "x\ry",
        "x\ty",
        "x",
        "x\ny",
        "x\r\ry",
    ];
    for lang in WEIGHTED {
        assert_eq!(
            sorted(FieldType::Text, lang, Order::Ascending, &values),
            [
                "x",
                "x\ty",
                "x\ny",
                "x\r\ry",
                "x\ré",
                "x\ry",
                "x\u{2028}y",
                "x\u{2029}y",
                "x y",
                "x-y",
                "xy",
            ],
            "{lang:?}"
        );
    }
}

/// A character that is missing in the tables changes nothing for the other
/// texts, whatever the language, and has its place among them: an ideograph
/// above U+FFFF comes after the others, a private character after all letters.
/// Musical signs don't count.
#[test]
fn characters_outside_the_tables() {
    for lang in Language::ALL {
        let values = ["z𠮷", "za", "b", "ab"];
        assert_eq!(
            sorted(FieldType::Text, lang, Order::Ascending, &values),
            ["ab", "b", "za", "z𠮷"],
            "{lang:?}"
        );
    }
    for lang in WEIGHTED {
        let values = ["\u{f0001}e", "😀e", "\u{e000}e", "가", "𠮷野屋", "漢", "e"];
        let mut up = sorted(FieldType::Text, lang, Order::Ascending, &values);
        up.reverse();
        assert_eq!(up, values, "{lang:?}");
        let values = ["ac", "a𝄞b", "𝄞ab", "ab", "aa"];
        assert_eq!(
            grouped(FieldType::Text, lang, Order::Ascending, &values),
            [vec!["aa"], vec!["a𝄞b", "𝄞ab", "ab"], vec!["ac"]],
            "{lang:?}"
        );
    }
}
