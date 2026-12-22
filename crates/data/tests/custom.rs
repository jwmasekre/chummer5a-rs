//! Custom data packs and the player's own rules.

use std::path::PathBuf;

use chummer_core::catalog::Catalog;
use chummer_core::create::{new_character, presets};
use chummer_core::dom::Element;
use chummer_core::settings::{packs, set_packs, Settings};
use chummer_core::shop::Rules;
use chummer_data::{load_character, Library};

mod common;
use common::root;

fn library() -> Library {
    Library::open(&root().join("Chummer/data"), None, &[]).unwrap()
}

fn dir(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("chummer-custom-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn value<'a>(c: &'a Catalog, doc: &str, list: &str, name: &str, field: &str) -> &'a str {
    c.by_name(doc, list, name).unwrap_or_else(|| panic!("no {name}")).text(field)
}

/// Every pack that comes with Chummer can be read and changes something.
#[test]
fn every_pack_of_chummer_works() {
    let l = library();
    assert_eq!(l.problems, Vec::<String>::new());
    assert_eq!(l.packs().len(), 57);
    let mut same = Vec::new();
    for p in l.packs() {
        let (c, problems) = l.with_packs([l.key_of(p).as_str()]);
        assert_eq!(problems, Vec::<String>::new(), "{}", p.name);
        if p.changes().iter().all(|d| c.doc(d) == l.base().doc(d)) {
            same.push(p.name.as_str());
        }
        // No leftovers of how the pack is written.
        for d in p.changes() {
            let xml = c.doc(d).unwrap().to_xml();
            for word in ["amendoperation", "xpathfilter", "isidnode", "addifnotfound"] {
                assert!(!xml.contains(word), "{word} in {d} with {}", p.name);
            }
        }
    }
    // This one lists a weapon among the accessories, so Chummer finds
    // nothing to change either.
    assert_eq!(same, ["Fixed Nitama Sporter Stats"]);
}

#[test]
fn the_rules_of_chummer_find_their_packs() {
    let l = library();
    for r in presets(l.base()) {
        let all = packs(r);
        let on: Vec<&str> = all.iter().filter(|p| p.1).map(|p| p.0.as_str()).collect();
        let (_, problems) = l.with_packs(on.iter().copied());
        assert_eq!(problems, Vec::<String>::new(), "{}", r.text("name"));
        assert_eq!(l.complaints(&on), Vec::<String>::new(), "{}", r.text("name"));
    }
}

#[test]
fn packs_do_what_they_say() {
    let l = library();
    let with = |name: &str| {
        let (c, problems) = l.with_packs([name]);
        assert!(problems.is_empty(), "{problems:?}");
        c
    };
    let c = with("Remove Automatics as a Skill");
    assert!(l.base().by_name("skills", "skills", "Automatics").is_some());
    assert!(c.by_name("skills", "skills", "Automatics").is_none());
    let specs = c.by_name("skills", "skills", "Pistols").unwrap().child("specs").unwrap();
    assert!(specs.children().any(|s| s.own_text() == "Machine Pistols"));

    let c = with("Shadowrun Missions Animal Prices");
    assert!(c.list("gear", "gears").count() > l.base().list("gear", "gears").count());

    // The old name still finds it, a wrong one is reported.
    assert!(l.pack("SR Missions Animal Prices").is_some());
    assert_eq!(l.with_packs(["Nope"]).1, ["Uses custom data that is not here: Nope"]);
}

#[test]
fn packs_that_need_others_say_so() {
    let l = library();
    let (rules, tokyo) = ("Shadowrun Missions Rules", "Shadowrun Missions Neotokyo Rules");
    assert_eq!(l.complaints(&[tokyo]), [format!("{tokyo} needs {rules}")]);
    assert_eq!(l.complaints(&[tokyo, rules]), [format!("{rules} has to come before {tokyo}")]);
    assert!(l.complaints(&[rules, tokyo]).is_empty());
}

#[test]
fn old_characters_get_their_packs() {
    let l = library();
    let load = |name: &str| {
        let ch = load_character(&root().join("Chummer.Tests/TestFiles").join(name)).unwrap();
        l.load(&ch)
    };
    let t = load("Tenshi.chum5");
    assert_eq!(t.warnings, Vec::<String>::new());
    assert!(t.catalog.doc("bioware") != l.base().doc("bioware"));
    let m = load("Munin.chum5");
    assert_eq!(m.warnings, ["Uses custom data that is not here: ShadowNET Rules"]);
    assert!(m.settings.books.is_none(), "old files do not say which books are used");
}

/// A whole round: rules of one's own with a pack of one's own.
#[test]
fn own_rules_and_packs() {
    let home = dir("own");
    let pack = home.join("customdata/Heavy Guns/deeper");
    std::fs::create_dir_all(&pack).unwrap();
    let text = "<chummer><weapons><weapon><name>Ares Predator V</name><damage>9P</damage></weapon></weapons></chummer>";
    std::fs::write(pack.join("amend_weapons.xml"), text).unwrap();
    std::fs::write(pack.join("amend_gear.xml"), "<chummer><gears>").unwrap();
    let data = root().join("Chummer/data");
    let mut l = Library::open(&data, Some(&home), &[]).unwrap();
    assert!(l.pack("Heavy Guns").is_some());

    let mut rules = presets(l.base()).next().unwrap().clone();
    rules.set("id", "");
    rules.set("name", "House: ours");
    rules.set("availability", "15");
    let mut on = packs(&rules);
    on.push(("Heavy Guns".into(), true));
    set_packs(&mut rules, &on);
    let id = l.save_rules(&rules).unwrap();
    assert_eq!(id, "House_ ours.xml");

    // Again from the files.
    let l = Library::open(&data, Some(&home), &[]).unwrap();
    assert!(l.is_own(&id));
    let mut ch = new_character(l.base(), &id).unwrap();
    assert_eq!(ch.root.text("settings"), id);
    let loaded = l.load(&ch);
    assert_eq!((loaded.settings.creation.availability, &*loaded.settings.name), (15, "House: ours"));
    assert_eq!(value(&loaded.catalog, "weapons", "weapons", "Ares Predator V", "damage"), "9P");
    assert_eq!(value(l.base(), "weapons", "weapons", "Ares Predator V", "damage"), "8P");
    assert_eq!(loaded.warnings.len(), 1, "{:?}", loaded.warnings);
    assert!(loaded.warnings[0].contains("amend_gear.xml in Heavy Guns"));

    // Saved again they stay in their file; without them the player is told.
    let mut l = l;
    let mut again = l.rules(&id).unwrap().clone();
    again.set("name", "Renamed");
    assert_eq!(l.save_rules(&again).unwrap(), id);
    assert_eq!(l.rules(&id).unwrap().text("name"), "Renamed");
    let elsewhere = dir("elsewhere");
    let mut other = Library::open(&data, Some(&elsewhere), &[]).unwrap();
    assert!(other.load(&ch).warnings[0].contains(&id));
    let sent = l.file_of(&id).unwrap().to_path_buf();
    assert_eq!(other.import_rules(&sent).unwrap(), id);
    assert_eq!(other.load(&ch).settings.name, "Renamed");
    assert!(other.import_rules(&data.join("gear.xml")).is_err());

    l.delete_rules(&id).unwrap();
    assert!(!l.is_own(&id) && l.rules(&id).is_none() && !sent.exists());
    // A Chummer folder brings its packs and rules.
    ch.root.set("settings", &id);
    let l = Library::open(&data, None, &[elsewhere.clone(), home.join("customdata")]).unwrap();
    assert!(l.is_own(&id) && l.pack("Heavy Guns").is_some());
    std::fs::remove_dir_all(home).unwrap();
    std::fs::remove_dir_all(elsewhere).unwrap();
}

/// Only what is in the books of the rules is offered.
#[test]
fn books_limit_what_is_offered() {
    let l = library();
    let find = |name: &str| presets(l.base()).find(|r| r.text("name") == name).unwrap();
    let small = Settings::from_element(find("Standard"));
    let all = Settings::from_element(find("Full House"));
    let old = Settings::default();
    let ch = new_character(l.base(), find("Standard").text("id")).unwrap();
    let from = |code: &str| -> &Element {
        l.base()
            .list("gear", "gears")
            .find(|g| g.text("source") == code && g.child("required").is_none())
            .unwrap()
    };
    let problems = |s: &Settings, e: &Element| Rules::new(s, l.base()).problems(&ch, e, None, "");
    assert!(problems(&small, from("SR5")).is_empty());
    assert_eq!(problems(&small, from("RG")), ["It is from Run and Gun, which these rules do not use"]);
    assert!(problems(&all, from("RG")).is_empty());
    assert!(problems(&old, from("RG")).is_empty());
    let kinds = |s: &Settings| Rules::new(s, l.base()).ancestries(None).len();
    assert_eq!(kinds(&small), 5);
    assert!(kinds(&all) > 40);
}
