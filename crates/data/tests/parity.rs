//! Holds the engine to the numbers Chummer itself wrote into its test
//! characters: every attribute's total and the character's essence.

use chummer_core::character::Character;

mod common;
use common::each;

#[test]
fn attributes_match_chummer() {
    let (mut checked, mut wrong) = (0, Vec::new());
    each(|name, ch, sheet, _, _| {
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
    each(|name, ch, sheet, _, _| {
        let theirs = ch.root.dec("totaless");
        if sheet.essence != theirs {
            wrong.push(format!("{name}: {theirs}, we say {}", sheet.essence));
        }
    });
    assert!(wrong.is_empty(), "{} differ:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn saving_loses_nothing() {
    each(|name, ch, _, _, _| {
        assert_eq!(&Character::parse(&ch.to_xml()).unwrap(), ch, "{name}");
    });
}

/// Every number shown with a breakdown must be the sum of that breakdown.
#[test]
fn breakdowns_add_up() {
    each(|name, _, sheet, _, _| {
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
    each(|name, _, sheet, _, _| {
        let bad = sheet.situational.iter().filter(|s| s.split(' ').nth(1).unwrap_or("").starts_with("limit"));
        vague.extend(bad.map(|s| format!("{name}: {s}")));
    });
    assert!(vague.is_empty(), "{}", vague.join("\n"));
}
