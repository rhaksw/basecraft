//! Runs every CAL-10b §3 vector of `cal10b.tsv` (made by `extract_cal10b.py`
//! from the spec), in fr-FR and en-US, and prints a per-function summary.
//!
//! Each expression is evaluated as by `Evaluate` (§3 *Method*): the visible
//! text of the result and its `EvaluationError` are compared.

use cal01::{MemoryContext, evaluate};
use std::collections::BTreeMap;

/// The visible text, with the spec's marks for return, line feed and tab;
/// a lone surrogate shows as `�`.
fn visible(t: &str) -> String {
    t.chars()
        .map(|c| match c {
            '\r' => '⏎',
            '\n' => '␊',
            '\t' => '⇥',
            c if (0x10_F800..=0x10_FFFF).contains(&(c as u32)) => '\u{FFFD}',
            c => c,
        })
        .collect()
}

fn check(locale: &str, src: &str, text: &str, error: &str) -> Result<(), String> {
    let loc = if locale == "fr" {
        fmlocale::fr_fr()
    } else {
        fmlocale::en_us()
    };
    let mut ctx = MemoryContext {
        current_year: 2026,
        ..MemoryContext::default()
    };
    let out = evaluate(src, loc, &mut ctx);
    let got = (visible(&out.text(loc)), out.error.to_string());
    if got.0 == text && got.1 == error {
        Ok(())
    } else {
        Err(format!("got {got:?}"))
    }
}

/// The §2.3 examples of v1.0.2 and REC-03c's LX01–07 and §2.7
/// contractions, which are not in the §3 tables.
#[test]
fn v102_examples() {
    let cases = [
        (r#"SortValues("2¶x¶¶1¶y";-2)"#, "x⏎y⏎2⏎1⏎⏎"),
        (r#"SortValues("y¶x¶2¶¶1";-2)"#, "y⏎x⏎2⏎1⏎⏎"),
        (r#"SortValues("x¶¶12:00¶9:00";-4)"#, "x⏎12:00⏎9:00⏎⏎"),
        (r#"SortValues("a¶b";1;"Klingon")"#, "?"),
        (r#"SortValues("a¶b";1;" English ")"#, "?"),
        (r#"SortValues("a¶b";1;"Français")"#, "?"),
        (r#"SortValues("a¶b";1;"Default")"#, "?"),
        (r#"SortValues("a¶b";1;"Unicode")"#, "?"),
        (r#"SortValues("b¶a";1;"")"#, "a⏎b⏎"),
        (r#"SortValues("b¶a";1;"unicode_raw")"#, "a⏎b⏎"),
        (r#"SortValues("i¶ch¶hz¶h";1;"Czech")"#, "h⏎hz⏎ch⏎i⏎"),
        (
            r#"SortValues("d¶ch¶ci¶c";1;"Spanish_Traditional")"#,
            "c⏎ci⏎ch⏎d⏎",
        ),
        (
            r#"SortValues("m¶ll¶lz¶l";1;"Spanish_Traditional")"#,
            "l⏎lz⏎ll⏎m⏎",
        ),
        (r#"SortValues("ch¶d";1;"Spanish")"#, "ch⏎d⏎"),
    ];
    for (src, want) in cases {
        // An unknown locale is `?` with error 0 (CAL-10b §2.3).
        assert_eq!(check("fr", src, want, "0"), Ok(()), "{src}");
    }
}

/// `SortValues` puts texts in the order of sorted records, as FileMaker Pro
/// 26.0.1 on a Mac does. What that order takes for the same stays as it was,
/// also texts that differ only after their hundredth letter; `UniqueValues`
/// tells those apart.
#[test]
fn values_in_the_order_of_records() {
    let long = "a".repeat(100);
    let cases = [
        (
            r#"SortValues("Mueller¶Müller¶Muller";1;"German")"#.to_string(),
            "Müller⏎Mueller⏎Muller⏎".to_string(),
        ),
        (
            r#"SortValues("Aaben¶Åben¶aa¶å";1;"Danish")"#.to_string(),
            "å⏎aa⏎Åben⏎Aaben⏎".to_string(),
        ),
        (
            r#"SortValues("İzmir¶izmir¶isi";1;"Turkish")"#.to_string(),
            "isi⏎İzmir⏎izmir⏎".to_string(),
        ),
        (
            format!(r#"SortValues("{long}c¶{long}b¶a")"#),
            format!("a⏎{long}c⏎{long}b⏎"),
        ),
        (
            format!(r#"UniqueValues("{long}c¶{long}b¶{long}B")"#),
            format!("{long}c⏎{long}b⏎"),
        ),
    ];
    for (src, want) in cases {
        assert_eq!(check("fr", &src, &want, "0"), Ok(()), "{src}");
    }
}

#[test]
fn cal10b_vectors() {
    let tsv = include_str!("cal10b.tsv");
    let mut summary: BTreeMap<&str, [u32; 2]> = BTreeMap::new();
    let mut failures = Vec::new();
    for line in tsv.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        let entry = summary.entry(f[0]).or_default();
        match check(f[2], f[3], f[4], f[5]) {
            Ok(()) => entry[0] += 1,
            Err(why) => {
                entry[1] += 1;
                failures.push(format!(
                    "{} {} {:?}: expected {:?} err {}, {why}",
                    f[1], f[2], f[3], f[4], f[5]
                ));
            }
        }
    }
    println!("CAL-10b vectors, fr-FR and en-US (function: passed / failed)");
    for (g, [p, fl]) in &summary {
        println!("  {g}: {p} / {fl}");
    }
    for f in &failures {
        println!("FAIL {f}");
    }
    assert!(failures.is_empty(), "{} vectors failed", failures.len());
}
