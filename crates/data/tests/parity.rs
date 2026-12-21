//! Holds the engine to the numbers Chummer itself wrote into its test
//! characters: every attribute's total and the character's essence.

use std::path::{Path, PathBuf};

use chummer_core::catalog::Catalog;
use chummer_core::character::Character;
use chummer_core::engine::{compute, Sheet};
use chummer_data::*;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn each(mut f: impl FnMut(&str, &Character, &Sheet)) {
    let catalog: Catalog = load_catalog(&root().join("Chummer/data")).unwrap();
    let files = list_characters(&root().join("Chummer.Tests/TestFiles"));
    assert_eq!(files.len(), 34);
    for path in files {
        let ch = load_character(&path).unwrap();
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let mut settings = settings_for(&catalog, &ch).0;
        // These three were made with house rules that files of their age do
        // not record: they only say "default.xml". Averaging cyberlimbs over
        // 5 limbs explains every attribute of the first two, and essence
        // that is not rounded explains the 1.74500 of the third.
        match name.as_str() {
            "Bastion" | "Blindfire" => settings.limb_count = 5,
            "Fuzzy-chargen" => settings.dont_round_essence = true,
            _ => {}
        }
        let sheet = compute(&ch, &settings, &catalog);
        f(&name, &ch, &sheet);
    }
}

#[test]
fn attributes_match_chummer() {
    let (mut checked, mut wrong) = (0, Vec::new());
    each(|name, ch, sheet| {
        for a in ch.items("attributes", "attribute") {
            let (abbrev, theirs) = (a.text("name"), a.int("totalvalue"));
            let ours = sheet.attribute(abbrev).unwrap();
            checked += 1;
            if ours.total != theirs {
                wrong.push(format!("{name}: {abbrev} is {theirs}, we say {} {:?}", ours.total, ours.parts));
            }
        }
    });
    assert!(wrong.is_empty(), "{} of {checked} differ:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn essence_matches_chummer() {
    let mut wrong = Vec::new();
    each(|name, ch, sheet| {
        let theirs = ch.root.dec("totaless");
        if sheet.essence != theirs {
            wrong.push(format!("{name}: {theirs}, we say {}", sheet.essence));
        }
    });
    assert!(wrong.is_empty(), "{} differ:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn saving_loses_nothing() {
    each(|name, ch, _| {
        assert_eq!(&Character::parse(&ch.to_xml()).unwrap(), ch, "{name}");
    });
}

/// Every number shown with a breakdown must be the sum of that breakdown.
#[test]
fn breakdowns_add_up() {
    each(|name, _, sheet| {
        for a in &sheet.attributes {
            if !a.parts.is_empty() {
                assert_eq!(a.parts.iter().map(|p| p.1).sum::<i32>(), a.total, "{name} {}", a.abbrev);
            }
        }
        for s in &sheet.skills {
            let sum: i32 = s.pool.parts.iter().map(|p| p.1).sum();
            assert_eq!(sum.max(0), s.pool.value, "{name} {}", s.name);
        }
    });
}

#[test]
fn limit_modifiers_say_which_limit() {
    let mut vague = Vec::new();
    each(|name, _, sheet| {
        let bad = sheet.situational.iter().filter(|s| s.split(' ').nth(1).unwrap_or("").starts_with("limit"));
        vague.extend(bad.map(|s| format!("{name}: {s}")));
    });
    assert!(vague.is_empty(), "{}", vague.join("\n"));
}
