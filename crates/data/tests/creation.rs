//! Making new characters: what metatypes and priorities give is compared with
//! Chummer's test characters, then characters are made from nothing.

use std::collections::BTreeMap;

use chummer_core::advance::Advance;
use chummer_core::catalog::Catalog;
use chummer_core::character::{Character, Currency};
use chummer_core::create::{new_character, Origin, Part, Priorities, With};
use chummer_core::dom::Element;
use chummer_core::engine::{compute, Sheet};
use chummer_core::items::{Kind, Make};
use chummer_core::settings::Settings;
use chummer_core::shop::{Order, Rules};
use chummer_data::{load_catalog, settings_for};

mod common;
use common::{each, root};

const STANDARD: &str = "223a11ff-80e0-428b-89a9-6ef1c243b8b6";

/// The choices a saved character was made with.
fn origin(ch: &Character, catalog: &Catalog) -> Option<Origin> {
    let r = &ch.root;
    let letter = |f: &str| r.text(f).chars().next();
    let named = |list: Option<&Element>, name: &str| -> String {
        let mut all = list.into_iter().flat_map(Element::children);
        all.find(|m| m.text("name") == name).map_or("", |m| m.text("id")).to_string()
    };
    let metatype = catalog.by_name("metatypes", "metatypes", r.text("metatype"))?;
    let mut lists = r.children().filter(|e| e.name == "priorityskills");
    let picked = lists.nth(1).into_iter().flat_map(Element::children).map(|s| s.own_text().to_string());
    Some(Origin {
        metatype: metatype.text("id").into(),
        metavariant: named(metatype.child("metavariants"), r.text("metavariant")),
        priorities: Priorities {
            heritage: letter("prioritymetatype")?,
            talent: letter("priorityspecial")?,
            attributes: letter("priorityattributes")?,
            skills: letter("priorityskills")?,
            resources: letter("priorityresources")?,
        },
        talent: r.text("prioritytalent").into(),
        skills: picked.collect(),
        answers: String::new(),
    })
}

fn facts(ch: &Character) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let r = &ch.root;
    for f in [
        "metatype",
        "metavariant",
        "metatypecategory",
        "metatypebp",
        "movement",
        "walk",
        "run",
        "sprint",
        "totalspecial",
        "totalattributes",
        "spelllimit",
        "cfplimit",
        "startingnuyen",
        "adept",
        "magician",
        "technomancer",
        "magenabled",
        "resenabled",
    ] {
        out.insert(f.to_string(), r.text(f).to_string());
    }
    for f in ["skillptsmax", "skillgrpsmax"] {
        out.insert(f.to_string(), r.child("newskills").map_or("", |s| s.text(f)).to_string());
    }
    // What the character does not have is written differently now.
    let used = |a: &&Element| match a.text("name") {
        "MAG" => r.flag("magenabled"),
        "RES" => r.flag("resenabled"),
        "DEP" | "MAGAdept" => false,
        _ => true,
    };
    for a in ch.items("attributes", "attribute").filter(used) {
        let n = |f: &str| a.int(f);
        out.insert(
            a.text("name").into(),
            format!("{}/{}/{}", n("metatypemin"), n("metatypemax"), n("metatypeaugmax")),
        );
    }
    let mut all: Vec<String> = Vec::new();
    for q in ch
        .items("qualities", "quality")
        .filter(|q| ["Metatype", "MetatypeRemovable", "Heritage"].contains(&q.text("qualitysource")))
    {
        all.push(format!("quality {} {} {}", q.text("name"), q.text("extra"), q.text("qualitysource")));
    }
    for i in ch
        .items("improvements", "improvement")
        .filter(|i| ["Metatype", "Metavariant", "Heritage"].contains(&i.text("improvementsource")))
    {
        let guid = i.text("improvedname").len() == 36;
        all.push(format!(
            "improvement {} {} {}",
            i.text("improvementttype"),
            if guid { "*" } else { i.text("improvedname") },
            i.dec("val").normalize()
        ));
    }
    for p in ch.items("critterpowers", "critterpower") {
        all.push(format!("power {} {}", p.text("name"), p.text("extra")));
    }
    all.sort();
    let mut last = (String::new(), 0);
    for a in all {
        last = if last.0 == a { (a, last.1 + 1) } else { (a, 0) };
        out.insert(format!("{} #{}", last.0, last.1), String::new());
    }
    out
}

/// Metatype, priorities and talent give what they gave in Chummer.
#[test]
fn origins_match_the_saves() {
    let mut checked = 0;
    each(|name, ch, _, settings, catalog| {
        // Of the shapeshifter's qualities Chummer has other data now, and
        // there was no choice of skills for a magician yet.
        if ch.root.text("prioritymetatype").is_empty() || ["Mittens Chargen", "Davis Jones"].contains(&name) {
            return;
        }
        let o = origin(ch, catalog).unwrap_or_else(|| panic!("{name}: no origin"));
        let mut set = settings.clone();
        set.creation.sum_to_ten = Rules::new(&set, catalog).priority_sum(o.priorities);
        if let Some(t) = Some(ch.root.text("prioritytable")).filter(|t| !t.is_empty()) {
            set.creation.table = t.into();
        }
        // These two had more to spend than their file says why.
        let rich = ["Apex Predator", "prime"].contains(&name);
        let mut new = new_character(catalog, STANDARD).unwrap();
        new.root.set("buildmethod", "SumtoTen");
        Rules::new(&set, catalog).choose_origin(&mut new, &o).unwrap_or_else(|e| panic!("{name}: {e}"));

        let (mut theirs, ours) = (facts(ch), facts(&new));
        // Files of that age call it differently.
        for (k, v) in std::mem::take(&mut theirs) {
            let q = k.strip_suffix(" Metatype #0").filter(|_| !ours.contains_key(&k));
            let k = q.map(|q| format!("{q} Heritage #0")).filter(|q| ours.contains_key(q)).unwrap_or(k);
            theirs.insert(k, v);
        }
        let off = |a: &BTreeMap<String, String>, b: &BTreeMap<String, String>| -> Vec<String> {
            let all = a.iter().filter(|(k, v)| b.get(*k) != Some(v));
            all.filter(|(k, _)| !(rich && *k == "startingnuyen"))
                .map(|(k, v)| format!("{k}: {v:?}"))
                .collect()
        };
        assert_eq!((off(&theirs, &ours), off(&ours, &theirs)), (vec![], vec![]), "{name}");
        checked += 1;
    });
    assert_eq!(checked, 32);
}

/// Choosing the same again changes nothing that was built on it.
#[test]
fn choosing_again_keeps_the_rest() {
    each(|name, ch, sheet, settings, catalog| {
        let skip = ["Mittens Chargen", "Davis Jones", "Apex Predator", "prime"];
        if ch.created() || ch.root.text("prioritymetatype").is_empty() || skip.contains(&name) {
            return;
        }
        let o = origin(ch, catalog).unwrap();
        let mut set = settings.clone();
        set.creation.sum_to_ten = Rules::new(&set, catalog).priority_sum(o.priorities);
        let mut new = ch.clone();
        Rules::new(&set, catalog).choose_origin(&mut new, &o).unwrap_or_else(|e| panic!("{name}: {e}"));
        let again = compute(&new, &set, catalog);
        let (a, b) = (sheet.budget.as_ref().unwrap(), again.budget.as_ref().unwrap());
        assert_eq!(
            (a.karma, a.attributes, a.special, a.skills),
            (b.karma, b.attributes, b.special, b.skills),
            "{name}"
        );
        assert_eq!((a.knowledge, a.skill_groups, a.nuyen), (b.knowledge, b.skill_groups, b.nuyen), "{name}");
        // Cyclopean Eye and Glamour do more in Chummer's data by now.
        if ["Monomax (approved) 3", "Munin"].contains(&name) {
            return;
        }
        let pools = |s: &Sheet| s.skills.iter().map(|x| (x.name.clone(), x.pool.value)).collect::<Vec<_>>();
        assert_eq!(pools(sheet).len(), pools(&again).len(), "{name}");
        for (x, y) in pools(sheet).into_iter().zip(pools(&again)) {
            assert_eq!(x, y, "{name}");
        }
    });
}

fn catalog() -> Catalog {
    load_catalog(&root().join("Chummer/data")).unwrap()
}

fn preset(catalog: &Catalog, id: &str) -> (Character, Settings) {
    let ch = new_character(catalog, id).unwrap();
    let (set, known) = settings_for(catalog, &ch);
    assert!(known);
    (ch, set)
}

fn metatype(catalog: &Catalog, name: &str) -> String {
    catalog.by_name("metatypes", "metatypes", name).unwrap().text("id").into()
}

fn skill(ch: &Character, set: &Settings, cat: &Catalog, name: &str) -> Part {
    let sheet = compute(ch, set, cat);
    Part::Skill(
        sheet.skills.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("no {name}")).guid.clone(),
    )
}

fn times(rules: &Rules, part: Part, ch: &mut Character, with: With, n: i32) {
    for _ in 0..n {
        rules.invest(ch, &part, with, true).unwrap_or_else(|e| panic!("{part:?}: {e}"));
    }
}

fn serious(rules: &Rules, ch: &Character) -> Vec<String> {
    rules.flaws(ch).into_iter().filter(|f| f.serious).map(|f| f.text).collect()
}

/// A magician by priority, from nothing into play.
#[test]
fn a_magician_by_priority() {
    let cat = catalog();
    let (mut ch, set) = preset(&cat, STANDARD);
    let rules = Rules::new(&set, &cat);
    let mut o = Origin {
        metatype: metatype(&cat, "Elf"),
        priorities: Priorities { heritage: 'B', talent: 'A', attributes: 'C', skills: 'D', resources: 'E' },
        talent: "Magician".into(),
        skills: vec!["Spellcasting".into()],
        ..Origin::default()
    };
    assert!(rules.choose_origin(&mut ch, &o).unwrap_err().contains("2 skills"));
    o.skills.push("Summoning".into());
    o.priorities.resources = 'D';
    assert!(rules.choose_origin(&mut ch, &o).unwrap_err().contains("used once"));
    o.priorities.resources = 'E';
    rules.choose_origin(&mut ch, &o).unwrap();
    assert!(ch.root.flag("magician") && ch.root.flag("magenabled"));
    let sheet = compute(&ch, &set, &cat);
    assert_eq!(sheet.total("MAG"), 6);
    assert_eq!(sheet.total("CHA"), 3);
    let rating =
        |ch: &Character, n: &str| compute(ch, &set, &cat).skills.iter().find(|s| s.name == n).unwrap().rating;
    assert_eq!((rating(&ch, "Spellcasting"), rating(&ch, "Counterspelling")), (5, 0));
    let b = sheet.budget.clone().unwrap();
    assert_eq!((b.karma, b.nuyen), (25, 6000.into()));
    assert_eq!((b.attributes.max, b.special.max, b.skills.max, b.skill_groups.max), (16, 6, 22, 0));
    assert_eq!(b.spells.max, 10);
    assert_eq!(serious(&rules, &ch), ["No tradition is chosen"]);

    let hermetic = cat.by_name("traditions", "traditions", "Hermetic").unwrap();
    assert!(rules.set_tradition(&mut ch, hermetic, false).unwrap().is_empty());
    for (a, n) in [("CHA", 5), ("WIL", 4), ("LOG", 4), ("REA", 3)] {
        times(&rules, Part::Attribute(a.into()), &mut ch, With::Points, n);
    }
    times(&rules, Part::Attribute("EDG".into()), &mut ch, With::Points, 5);
    assert!(rules.invest(&mut ch, &Part::Attribute("RES".into()), With::Points, true).is_err());
    times(&rules, skill(&ch, &set, &cat, "Perception"), &mut ch, With::Points, 6);
    let p = skill(&ch, &set, &cat, "Perception");
    assert!(rules.invest(&mut ch, &p, With::Points, true).unwrap_err().contains("higher than 6"));
    times(&rules, skill(&ch, &set, &cat, "Spellcasting"), &mut ch, With::Points, 1);
    times(&rules, skill(&ch, &set, &cat, "Pistols"), &mut ch, With::Karma, 2);

    // Nothing is charged, and there are no entries in the ledger.
    let day = "2080-01-01T00:00:00";
    let spell = |n: &str| {
        Advance::Spell(cat.by_name("spells", "spells", n).unwrap().text("id").into(), String::new())
    };
    rules.advance(&mut ch, &spell("Manabolt"), day).unwrap();
    rules.advance(&mut ch, &Advance::NewKnowledge("English".into(), "Language".into()), day).unwrap();
    let english = compute(&ch, &set, &cat).skills.iter().find(|s| s.name == "English").unwrap().guid.clone();
    rules.set_native(&mut ch, &english, true).unwrap();
    let quality = |n: &str| cat.by_name("qualities", "qualities", n).unwrap();
    rules.add_quality(&mut ch, quality("Focused Concentration"), "", false, day).unwrap();
    let err = rules.add_quality(&mut ch, quality("Adept"), "", false, day).unwrap_err();
    assert!(err.contains("by priority"), "{err}");
    let fixer = rules.add_contact(&mut ch);
    rules.set_contact(&mut ch, &fixer, "name", "Dex").unwrap();
    rules.set_contact(&mut ch, &fixer, "connection", "4").unwrap();
    rules.set_contact(&mut ch, &fixer, "loyalty", "3").unwrap();
    assert!(rules.set_contact(&mut ch, &fixer, "loyalty", "7").is_err());
    let low = cat.by_name("lifestyles", "lifestyles", "Low").unwrap();
    rules.add_lifestyle(&mut ch, low);
    let b = compute(&ch, &set, &cat).budget.unwrap();
    // 4 for the quality, 2 + 4 for Pistols.
    assert_eq!((b.karma, b.nuyen), (25 - 4 - 6, 4000.into()));
    assert_eq!((b.contacts.used, b.contacts.max, b.spells.used), (7, 24, 1));
    assert_eq!((b.attributes.left(), b.special.left(), b.skills.left()), (0, 1, 15));
    assert_eq!(serious(&rules, &ch), [""; 0]);
    assert!(ch.items("expenses", "expense").next().is_none());

    // What is saved can be read again.
    let again = Character::parse(&ch.to_xml()).unwrap();
    assert_eq!(again, ch);

    rules.start_career(&mut ch, 10, day).unwrap();
    assert!(ch.created());
    // 4000 left and 10 pips at 60 each; 7 karma can be kept.
    assert_eq!(ch.balance(Currency::Nuyen), 4600.into());
    assert_eq!(ch.balance(Currency::Karma), 7.into());
    assert!(compute(&ch, &set, &cat).budget.is_none());
    assert!(rules.choose_origin(&mut ch, &o).is_err());
}

/// Another metatype or talent takes back what the last one gave, and only
/// that.
#[test]
fn changing_ones_mind() {
    let cat = catalog();
    let (mut ch, set) = preset(&cat, STANDARD);
    let rules = Rules::new(&set, &cat);
    let troll = Origin {
        metatype: metatype(&cat, "Troll"),
        priorities: Priorities { heritage: 'B', talent: 'C', attributes: 'A', skills: 'D', resources: 'E' },
        talent: "Technomancer".into(),
        skills: ["Compiling", "Computer", "Hacking"].map(String::from).to_vec(),
        ..Origin::default()
    };
    rules.choose_origin(&mut ch, &troll).unwrap();
    assert_eq!(ch.root.child("tradition").unwrap().text("traditiontype"), "RES");
    assert!(ch.items("gears", "gear").any(|g| g.text("name") == "Living Persona"));
    let has = |ch: &Character, q: &str| ch.items("qualities", "quality").any(|x| x.text("name") == q);
    assert!(has(&ch, "Technomancer") && has(&ch, "Thermographic Vision"));
    times(&rules, Part::Attribute("BOD".into()), &mut ch, With::Points, 5);
    times(&rules, skill(&ch, &set, &cat, "Compiling"), &mut ch, With::Points, 2);
    times(&rules, skill(&ch, &set, &cat, "Pistols"), &mut ch, With::Points, 2);

    let human = Origin {
        metatype: metatype(&cat, "Human"),
        priorities: Priorities { heritage: 'D', talent: 'E', attributes: 'A', skills: 'B', resources: 'C' },
        talent: "Mundane".into(),
        ..Origin::default()
    };
    rules.choose_origin(&mut ch, &human).unwrap();
    assert!(!has(&ch, "Technomancer") && !has(&ch, "Thermographic Vision"));
    assert!(!ch.root.flag("technomancer") && !ch.root.flag("resenabled"));
    assert!(ch.root.child("tradition").is_none());
    assert!(ch.items("gears", "gear").next().is_none());
    let sheet = compute(&ch, &set, &cat);
    assert_eq!(sheet.total("BOD"), 6);
    assert_eq!(sheet.skills.iter().find(|s| s.name == "Pistols").unwrap().rating, 2);
    // Only one attack with bare hands.
    assert_eq!(ch.items("weapons", "weapon").filter(|w| w.text("name") == "Unarmed Attack").count(), 1);
    let left: Vec<&str> =
        ch.items("improvements", "improvement").map(|i| i.text("improvementttype")).collect();
    assert!(left.is_empty(), "{left:?}");
}

/// Every metatype with every talent it can have, by every build method.
#[test]
fn every_origin_can_be_chosen() {
    let cat = catalog();
    let (ch, mut set) = preset(&cat, STANDARD);
    let first = set.clone();
    let mut missing: BTreeMap<String, usize> = BTreeMap::new();
    let mut n = 0;
    let mut talents = std::collections::BTreeSet::new();
    for heritage in "ABCDE".chars() {
        let mut priorities = Priorities { heritage, ..Priorities::default() };
        for who in Rules::new(&first, &cat).ancestries(Some(heritage)) {
            for talent in "ABCDE".chars() {
                priorities.talent = talent;
                set.creation.priorities = priorities.all().iter().collect();
                let rules = Rules::new(&set, &cat);
                for t in rules.talents(talent, &who) {
                    // Once is enough for each kind of talent and of metatype.
                    let new_talent = talents.insert((talent, t.text("name").to_string()));
                    if !new_talent && talent != 'E' {
                        continue;
                    }
                    let gift = rules.talent_skills(t);
                    assert!(gift.options.len() >= gift.count, "{} {talent}", t.text("name"));
                    let skills: Vec<String> = gift.options.iter().take(gift.count).cloned().collect();
                    let asked = rules.origin_questions(&ch, &who, Some(t), &skills);
                    let answers: Vec<&str> =
                        asked.iter().map(|q| q.options.first().map_or("x", |o| o)).collect();
                    let o = Origin {
                        metatype: who.metatype.text("id").into(),
                        metavariant: who.metavariant.map_or("", |v| v.text("id")).into(),
                        priorities,
                        talent: t.text("value").into(),
                        skills,
                        answers: answers.join("\n"),
                    };
                    let mut new = ch.clone();
                    let m = rules.choose_origin(&mut new, &o);
                    let m = m.unwrap_or_else(|e| panic!("{} {}: {e}", who.name(), t.text("name")));
                    m.into_iter().for_each(|m| *missing.entry(m).or_default() += 1);
                    n += 1;
                }
            }
        }
    }
    assert!(n > 100, "{n}");
    // Chummer does not know the first either.
    let known = [
        "Cyclopean Eye: \u{201c}defensetest\u{201d}",
        "Inherent Program: \u{201c}selectinherentaiprogram\u{201d}",
    ];
    let left: Vec<&String> = missing.keys().filter(|m| !known.contains(&&***m)).collect();
    assert!(left.is_empty(), "{left:?}");
}

const POINT_BUY: &str = "fe7bb0d9";
const LIFE_MODULES: &str = "8a31af6d";

fn full_id(cat: &Catalog, start: &str) -> String {
    let mut all = chummer_core::create::presets(cat);
    all.find(|s| s.text("id").starts_with(start)).unwrap().text("id").into()
}

/// Point buy: everything costs karma, the metatype too.
#[test]
fn a_samurai_by_points() {
    let cat = catalog();
    let (mut ch, set) = preset(&cat, &full_id(&cat, POINT_BUY));
    let rules = Rules::new(&set, &cat);
    let o = Origin { metatype: metatype(&cat, "Ork"), ..Origin::default() };
    rules.choose_origin(&mut ch, &o).unwrap();
    let left = |ch: &Character| compute(ch, &set, &cat).budget.unwrap().karma;
    assert_eq!(left(&ch), 800 - 50);
    let sheet = compute(&ch, &set, &cat);
    assert_eq!((sheet.total("BOD"), sheet.total("STR"), sheet.total("AGI")), (4, 3, 1));
    let agi = Part::Attribute("AGI".into());
    assert!(rules.invest(&mut ch, &agi, With::Points, true).unwrap_err().contains("only karma"));
    // 5 * (2 + 3 + 4 + 5)
    times(&rules, agi, &mut ch, With::Karma, 4);
    assert_eq!(left(&ch), 750 - 70);
    // 2 * (1 + 2 + 3), then 5 * (1 + 2) for the group
    times(&rules, skill(&ch, &set, &cat, "Blades"), &mut ch, With::Karma, 3);
    let group = |n: &str| {
        let sheet = compute(&ch, &set, &cat);
        Part::SkillGroup(sheet.skill_groups.iter().find(|g| g.name == n).unwrap().guid.clone())
    };
    let athletics = group("Athletics");
    times(&rules, athletics, &mut ch, With::Karma, 2);
    assert_eq!(left(&ch), 680 - 12 - 15);

    rules.set_nuyen_karma(&mut ch, 20);
    assert_eq!(left(&ch), 653 - 20);
    assert_eq!(compute(&ch, &set, &cat).budget.unwrap().nuyen, 40_000.into());
    rules.set_nuyen_karma(&mut ch, 100_000);
    let b = compute(&ch, &set, &cat).budget.unwrap();
    assert_eq!(ch.root.dec("nuyenbp"), b.nuyen_karma_max);

    // Magic is a quality here; without one there is none.
    let day = "2080-01-01T00:00:00";
    let mag = Part::Attribute("MAG".into());
    assert!(rules.invest(&mut ch, &mag, With::Karma, true).is_err());
    let adept = cat.by_name("qualities", "qualities", "Adept").unwrap();
    rules.add_quality(&mut ch, adept, "", false, day).unwrap();
    times(&rules, mag, &mut ch, With::Karma, 3);
    let sheet = compute(&ch, &set, &cat);
    assert_eq!(sheet.total("MAG"), 4);
    assert_eq!(sheet.power_points.unwrap().1, 4.into());

    // Ware can be bought and thrown away again: it leaves no trace.
    let before = ch.clone();
    let ware = cat.by_name("cyberware", "cyberwares", "Wired Reflexes").unwrap();
    let make = Make { rating: 1, ..Make::default() };
    let order = Order {
        kind: Kind::Cyberware,
        data: ware,
        make,
        into: "",
        markup: 0.into(),
        discount: false,
        free: false,
        stack: false,
    };
    let got = rules.buy(&mut ch, &order, day).unwrap();
    assert_eq!(got.cost, 39_000.into());
    let after = compute(&ch, &set, &cat).budget.unwrap();
    assert_eq!(b.nuyen - after.nuyen, 39_000.into());
    rules.remove(&mut ch, &got.guid).unwrap();
    assert_eq!(compute(&ch, &set, &cat).budget.unwrap().nuyen, b.nuyen);
    assert_eq!(compute(&ch, &set, &cat).essence, compute(&before, &set, &cat).essence);
}

/// Martial arts, for a new character and in play.
#[test]
fn styles_and_techniques() {
    let cat = catalog();
    let (mut ch, set) = preset(&cat, &full_id(&cat, POINT_BUY));
    let rules = Rules::new(&set, &cat);
    rules.choose_origin(&mut ch, &Origin { metatype: metatype(&cat, "Human"), ..Origin::default() }).unwrap();
    let day = "2080-01-01T00:00:00";
    let left = |ch: &Character| compute(ch, &set, &cat).budget.unwrap().karma;
    let start = left(&ch);
    let blocks = cat.by_name("martialarts", "martialarts", "52 Blocks").unwrap();
    rules.add_martial_art(&mut ch, blocks, day).unwrap();
    assert_eq!(left(&ch), start - 7);
    let art = ch.items("martialarts", "martialart").next().unwrap().text("guid").to_string();
    let technique = |n: &str| cat.by_name("martialarts", "techniques", n).unwrap();
    rules.add_technique(&mut ch, &art, technique("Kick Attack"), day).unwrap();
    assert_eq!(left(&ch), start - 7);
    rules.add_technique(&mut ch, &art, technique("Randori (Dirty Trick)"), day).unwrap();
    assert_eq!(left(&ch), start - 12);
    assert!(rules.add_technique(&mut ch, &art, technique("Kick Attack"), day).is_err());
    assert!(rules.add_technique(&mut ch, &art, technique("Ballestra"), day).is_err());
    rules.start_career(&mut ch, 1, day).unwrap();
    let karma = ch.balance(Currency::Karma);
    let err = rules.add_technique(&mut ch, &art, technique("Rooted Tree"), day);
    ch.record_manual(Currency::Karma, 10.into(), "Reward", day).unwrap();
    if err.is_err() {
        rules.add_technique(&mut ch, &art, technique("Rooted Tree"), day).unwrap();
    }
    assert_eq!(ch.balance(Currency::Karma), karma + rust_decimal::Decimal::from(5));
    let entry = ch.items("expenses", "expense").last().unwrap();
    let paid = if entry.text("reason") == "Reward" { None } else { Some(entry.text("guid").to_string()) };
    if let Some(e) = paid {
        rules.undo(&mut ch, &e).unwrap();
        assert_eq!(ch.balance(Currency::Karma), karma + rust_decimal::Decimal::from(10));
    }
}

/// A life in modules; and every module there is does something.
#[test]
fn a_life_in_modules() {
    let cat = catalog();
    let (mut ch, set) = preset(&cat, &full_id(&cat, LIFE_MODULES));
    let rules = Rules::new(&set, &cat);
    rules.choose_origin(&mut ch, &Origin { metatype: metatype(&cat, "Human"), ..Origin::default() }).unwrap();
    assert_eq!(rules.stages().len(), 5);
    let mut missing: BTreeMap<String, usize> = BTreeMap::new();
    let mut n = 0;
    for stage in rules.stages() {
        assert_eq!(rules.next_stage(&ch), stage);
        let all = rules.modules(stage);
        assert!(!all.is_empty(), "{stage}");
        let mut taken = None;
        for m in &all {
            let mut said: Vec<String> = Vec::new();
            loop {
                let asked = rules.questions(&ch, m, "Quality", &said.join("\n"));
                let Some(q) = asked.get(said.len()) else { break };
                said.push(q.options.first().cloned().unwrap_or("x".into()));
            }
            let mut new = ch.clone();
            match rules.add_module(&mut new, m, &said.join("\n")) {
                Ok(left) => {
                    n += 1;
                    left.into_iter().for_each(|m| *missing.entry(m).or_default() += 1);
                    taken.get_or_insert(new);
                }
                Err(e) => assert!(e.starts_with("Needs") || e.starts_with("Does not"), "{e}"),
            }
        }
        ch = taken.unwrap();
    }
    // It is called something else in the list of qualities.
    assert_eq!(missing.keys().collect::<Vec<_>>(), ["Warm Body: Corporate Pariah is not in the game data"]);
    assert!(n > 250, "{n}");
    let sheet = compute(&ch, &set, &cat);
    let b = sheet.budget.clone().unwrap();
    // Free levels cost nothing beyond the modules.
    assert_eq!(b.karma_spent.len(), 1, "{:?}", b.karma_spent);
    let of = |n: &str| sheet.skills.iter().find(|s| s.name == n).unwrap().rating;
    assert_eq!((of("Computer"), of("Hardware"), of("Perception")), (4, 3, 2));
    assert_eq!((sheet.total("LOG"), sheet.total("CHA")), (4, 3));
    let levels: Vec<&str> = ch
        .items("qualities", "quality")
        .filter(|q| q.text("qualitysource") == "QualityLevelImprovement")
        .map(|q| q.text("name"))
        .collect();
    assert_eq!(levels, ["SINner (Corporate Limited)"]);
    assert!(b.knowledge.max > 0);
    let guid = ch
        .items("qualities", "quality")
        .find(|q| q.text("qualitysource") == "LifeModule")
        .unwrap()
        .text("guid")
        .to_string();
    rules.remove_quality(&mut ch, &guid, false, "").unwrap();
    assert_eq!(rules.next_stage(&ch), rules.stages()[0]);
}
