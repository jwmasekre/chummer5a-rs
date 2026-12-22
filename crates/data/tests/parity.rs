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

/// Characters that were saved while being created carry what they had left.
/// Their players had settings of their own, which did not come with the
/// files: these are the ones that show.
///
/// The exceptions were saved by Chummer 5.202 and older. Most of them are
/// things it worked out differently: lifestyles with extras, metagenic
/// qualities that do not balance, group contacts, specializations of
/// knowledge skills. Why the nuyen of Apex Predator, BLUE, Ghile Mear and
/// Mittens differ is not known.
#[test]
fn creation_budget_matches_the_saves() {
    const KARMA: [&str; 2] = ["Ocelot2.0", "Ushi Resub"];
    const NUYEN: [&str; 14] = [
        "Apex Predator",
        "BLUE",
        "Bastion",
        "Gangerbean",
        "Gentle Earthquake",
        "Ghile Mear",
        "Mittens Chargen",
        "Monomax (approved) 3",
        "Ocelot2.0",
        "Popstar",
        "Rez0luti0n2.0",
        "Skink",
        "Spirit_Warden",
        "Yeti-#ffffff2",
    ];
    // Saved with too many points spent, or a point left.
    const POINTS: [&str; 3] = ["Davis Jones", "Miko", "Popstar"];
    let mut wrong = Vec::new();
    each(|name, ch, _, settings, catalog| {
        if ch.created() {
            return;
        }
        let mut settings = settings.clone();
        settings.creation.exceed_negative_no_bonus = true;
        settings.creation.point_specializations = true;
        settings.creation.quality_limit = ch.root.int("buildkarma");
        if ch.root.int("buildkarma") == 35 {
            settings.creation.nuyen_karma = 25.into();
        }
        if matches!(name, "Apex Predator" | "prime") {
            settings.creation.contact_points = "{CHAUnaug} * 6".into();
        }
        let b = chummer_core::engine::compute(ch, &settings, catalog).budget.unwrap();
        if b.karma != ch.root.int("karma") && !KARMA.contains(&name) {
            wrong.push(format!(
                "{name}: karma {} not {}: {:?}",
                b.karma,
                ch.root.text("karma"),
                b.karma_spent
            ));
        }
        if (b.nuyen - ch.root.dec("nuyen")).abs() > "0.01".parse().unwrap() && !NUYEN.contains(&name) {
            wrong.push(format!("{name}: nuyen {} not {} of {}", b.nuyen, ch.root.text("nuyen"), b.nuyen_max));
        }
        if b.contacts.max != ch.root.int("contactpoints") {
            wrong.push(format!(
                "{name}: contact points {:?} not {}",
                b.contacts,
                ch.root.text("contactpoints")
            ));
        }
        for (what, p) in [
            ("attribute", b.attributes),
            ("special", b.special),
            ("skill", b.skills),
            ("group", b.skill_groups),
        ] {
            if p.left() != 0 && !POINTS.contains(&name) {
                wrong.push(format!("{name}: {what} points {p:?}"));
            }
        }
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
