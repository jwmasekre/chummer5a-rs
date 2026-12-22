//! Drives the whole window the way a player would.

use std::path::{Path, PathBuf};

use eframe::egui;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;

use crate::app::{App, Page};
use crate::sheet::Tab;
use crate::store::Prefs;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Chummer.Tests/TestFiles")
}

/// A copy of a test character that may be written to.
fn copy(name: &str, test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("chummer-rs-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join(name);
    std::fs::copy(fixtures().join(name), &to).unwrap();
    to
}

fn window(file: Option<&Path>) -> Harness<'static, Option<App>> {
    window_in(file, None)
}

fn window_in(file: Option<&Path>, folder: Option<&Path>) -> Harness<'static, Option<App>> {
    let folder = folder.map(Path::to_path_buf);
    let file = file.map(Path::to_path_buf);
    let mut h = Harness::builder().with_size([1440.0, 2400.0]).build_state(
        move |ctx, app: &mut Option<App>| match app {
            Some(app) => app.ui(ctx),
            // Fonts work from the next frame on, so nothing is drawn yet.
            None => {
                let prefs = Prefs { motion: false, folder: folder.clone(), ..Prefs::default() };
                let mut new = App::new(ctx, prefs, false);
                if let Some(f) = &file {
                    new.open_file(f);
                }
                *app = Some(new);
            }
        },
        None,
    );
    h.run_steps(3);
    h
}

fn app<'a>(h: &'a mut Harness<'static, Option<App>>) -> &'a mut App {
    h.state_mut().as_mut().unwrap()
}

fn click(h: &mut Harness<'static, Option<App>>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

#[test]
fn every_page_draws_for_every_character() {
    let mut h = window(None);
    let files = chummer_data::list_characters(&fixtures());
    assert!(files.len() > 30);
    for f in files {
        app(&mut h).open_file(&f);
        assert!(app(&mut h).page == Page::Sheet, "{} did not open", f.display());
        for tab in [
            Tab::Creation,
            Tab::Overview,
            Tab::Skills,
            Tab::Combat,
            Tab::Gear,
            Tab::Vehicles,
            Tab::Magic,
            Tab::Contacts,
            Tab::Ledger,
            Tab::Bio,
        ] {
            app(&mut h).sheet_ui.tab = tab;
            h.run_steps(1);
        }
        assert!(!app(&mut h).open.as_ref().unwrap().changed, "looking changed {}", f.display());
    }
}

#[test]
fn spending_edge_can_be_saved() {
    let file = copy("Munin_Career.chum5", "edge");
    let mut h = window(Some(&file));
    let before = app(&mut h).open.as_ref().unwrap().ch.edge_used();
    click(&mut h, "Spend");
    let o = app(&mut h).open.as_ref().unwrap();
    assert_eq!((o.ch.edge_used(), o.changed), (before + 1, true));
    click(&mut h, "Save");
    assert!(!app(&mut h).open.as_ref().unwrap().changed);
    let saved = chummer_data::load_character(&file).unwrap();
    assert_eq!(saved.edge_used(), before + 1);
    let backup = file.with_file_name("Munin_Career.chum5.bak");
    let old = std::fs::read(fixtures().join("Munin_Career.chum5")).unwrap();
    assert_eq!(std::fs::read(backup).unwrap(), old);
}

#[test]
fn closing_with_changes_asks_first() {
    let file = copy("Munin_Career.chum5", "close");
    let mut h = window(Some(&file));
    click(&mut h, "Spend");
    click(&mut h, "Close");
    assert!(app(&mut h).open.is_some());
    click(&mut h, "Cancel");
    assert!(app(&mut h).open.as_ref().unwrap().changed);
    click(&mut h, "Close");
    click(&mut h, "Discard");
    assert!(app(&mut h).open.is_none());
    let old = std::fs::read(fixtures().join("Munin_Career.chum5")).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), old);
}

#[test]
fn the_ledger_records_karma() {
    use chummer_core::character::Currency;
    let file = copy("Munin_Career.chum5", "ledger");
    let mut h = window(Some(&file));
    let before = app(&mut h).open.as_ref().unwrap().ch.balance(Currency::Karma);
    click(&mut h, "Ledger");
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Amount").type_text("5");
    h.run_steps(2);
    click(&mut h, "Earn");
    let after = app(&mut h).open.as_ref().unwrap().ch.balance(Currency::Karma);
    assert_eq!(after - before, 5.into());
}

#[test]
fn skill_names_are_readable() {
    let mut h = window(Some(&fixtures().join("Munin_Career.chum5")));
    app(&mut h).sheet_ui.tab = Tab::Skills;
    h.run_steps(3);
    let name = h.get_by_label("Spellcasting").raw_bounds().unwrap();
    assert!(name.width() > 60.0, "only {} wide", name.width());
}

fn karma(h: &mut Harness<'static, Option<App>>) -> rust_decimal::Decimal {
    app(h).open.as_ref().unwrap().ch.balance(chummer_core::character::Currency::Karma)
}

fn nuyen(h: &mut Harness<'static, Option<App>>) -> rust_decimal::Decimal {
    app(h).open.as_ref().unwrap().ch.balance(chummer_core::character::Currency::Nuyen)
}

fn write(h: &mut Harness<'static, Option<App>>, field: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, field).focus();
    h.run_steps(1);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, field).type_text(text);
    h.run_steps(3);
}

/// Money for testing, the way a player would log it.
fn earn(h: &mut Harness<'static, Option<App>>, currency: chummer_core::character::Currency, amount: i64) {
    let a = app(h);
    a.open.as_mut().unwrap().edit(&a.catalog, |ch| {
        ch.record_manual(currency, amount.into(), "Test", "2080-01-01T00:00:00").unwrap();
    });
    h.run_steps(2);
}

#[test]
fn gear_is_bought_sold_and_undone() {
    use chummer_core::character::Currency;
    let mut h = window(Some(&copy("Munin_Career.chum5", "buy")));
    earn(&mut h, Currency::Nuyen, 100_000);
    let count = |h: &mut Harness<'static, Option<App>>| {
        app(h)
            .open
            .as_ref()
            .unwrap()
            .ch
            .items("weapons", "weapon")
            .filter(|w| w.text("name") == "Ares Predator V")
            .count()
    };
    let (had, before) = (nuyen(&mut h), count(&mut h));
    click(&mut h, "Combat");
    click(&mut h, "Buy a weapon");
    write(&mut h, "Find", "predator v");
    click(&mut h, "Ares Predator V");
    click(&mut h, "Buy");
    assert_eq!(had - nuyen(&mut h), 725.into());
    assert_eq!(count(&mut h), before + 1);
    click(&mut h, "Done");
    click(&mut h, "Ledger");
    h.get_all_by_label("Undo Purchased Weapon Ares Predator V").next().unwrap().click();
    h.run_steps(3);
    assert_eq!((nuyen(&mut h), count(&mut h)), (had, before));
}

#[test]
fn karma_raises_an_attribute() {
    use chummer_core::character::Currency;
    let mut h = window(Some(&copy("Munin_Career.chum5", "raise")));
    earn(&mut h, Currency::Karma, 500);
    let value = |h: &mut Harness<'static, Option<App>>| {
        app(h).open.as_ref().unwrap().sheet.attribute("STR").unwrap().natural
    };
    let (had, before) = (karma(&mut h), value(&mut h));
    click(&mut h, "Raise STR");
    assert_eq!(value(&mut h), before + 1);
    assert_eq!(had - karma(&mut h), ((before + 1) * 5).into());
}

#[test]
fn a_knowledge_skill_is_learned() {
    use chummer_core::character::Currency;
    let mut h = window(Some(&copy("Munin_Career.chum5", "learn")));
    earn(&mut h, Currency::Karma, 500);
    let had = karma(&mut h);
    click(&mut h, "Skills");
    click(&mut h, "New knowledge skill");
    write(&mut h, "Name", "Pirate trid");
    click(&mut h, "Learn");
    assert!(app(&mut h)
        .open
        .as_ref()
        .unwrap()
        .sheet
        .skills
        .iter()
        .any(|s| s.name == "Pirate trid" && s.learned == 1));
    assert_eq!(had - karma(&mut h), 1.into());
}

fn budget(h: &mut Harness<'static, Option<App>>) -> chummer_core::budget::Budget {
    app(h).open.as_ref().unwrap().sheet.budget.clone().expect("not in creation")
}

/// Opens a tab. Its name may be on the page as well.
fn turn(h: &mut Harness<'static, Option<App>>, tab: Tab) {
    app(h).sheet_ui.tab = tab;
    h.run_steps(3);
}

/// A new character with these rules, in a folder of its own.
fn begin(test: &str, rules: &str) -> (Harness<'static, Option<App>>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("chummer-rs-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = window(None);
    app(&mut h).prefs.folder = Some(dir.clone());
    click(&mut h, "New runner");
    write(&mut h, "Street name", "Vex");
    click(&mut h, rules);
    click(&mut h, "Begin");
    assert!(app(&mut h).page == Page::Sheet);
    (h, dir)
}

#[test]
fn a_mage_is_made_and_played() {
    use chummer_core::character::Currency;
    let (mut h, dir) = begin("mage", "Standard");
    click(&mut h, "Heritage B");
    click(&mut h, "Talent A");
    // Whoever had the letter takes the other one.
    click(&mut h, "Attributes C");
    click(&mut h, "Skills D");
    let all = |h: &mut Harness<'static, Option<App>>, l: &str| h.get_all_by_label(l).count();
    assert_eq!(all(&mut h, "Resources E"), 1);
    write(&mut h, "Metatype", "elf");
    click(&mut h, "Elf");
    h.get_by_label_contains("Magician -").click();
    h.run_steps(3);
    click(&mut h, "Spellcasting");
    click(&mut h, "Summoning");
    click(&mut h, "Be this");
    let b = budget(&mut h);
    assert_eq!((b.attributes.max, b.skills.max, b.spells.max, b.karma), (16, 22, 10, 25));

    turn(&mut h, Tab::Magic);
    pick(&mut h, "Tradition", "Hermetic");
    click(&mut h, "Learn a spell");
    write(&mut h, "Find", "manabolt");
    click(&mut h, "Manabolt");
    assert!(h.query_by_label("one of 10 free ones").is_some());
    click(&mut h, "Learn");
    click(&mut h, "Done");
    assert_eq!((has(&mut h, "spells", "spell", "Manabolt"), budget(&mut h).spells.used), (1, 1));
    click(&mut h, "Forget Manabolt");
    assert_eq!(has(&mut h, "spells", "spell", "Manabolt"), 0);

    turn(&mut h, Tab::Overview);
    click(&mut h, "Raise CHA");
    click(&mut h, "Raise CHA");
    click(&mut h, "Raise CHA with karma");
    click(&mut h, "Lower CHA");
    let b = budget(&mut h);
    // One point makes it 4, and from there to 5 it takes 25 karma.
    assert_eq!((b.attributes.used, b.karma), (1, 0));
    click(&mut h, "Lower CHA with karma");

    turn(&mut h, Tab::Skills);
    click(&mut h, "Raise Perception");
    click(&mut h, "Raise Perception");
    click(&mut h, "New knowledge skill");
    click(&mut h, "Language");
    write(&mut h, "Name", "Sperethiel");
    click(&mut h, "Learn");
    click(&mut h, "Sperethiel is native");
    let sheet = &app(&mut h).open.as_ref().unwrap().sheet;
    let of = |n: &str| sheet.skills.iter().find(|s| s.name == n).unwrap();
    assert_eq!((of("Perception").rating, of("Sperethiel").native_language), (2, true));
    assert_eq!(budget(&mut h).skills.used, 2);

    turn(&mut h, Tab::Contacts);
    click(&mut h, "New contact");
    click(&mut h, "Raise loyalty of Someone");
    assert_eq!(budget(&mut h).contacts.used, 3);

    turn(&mut h, Tab::Combat);
    click(&mut h, "Buy a weapon");
    write(&mut h, "Find", "predator v");
    click(&mut h, "Ares Predator V");
    click(&mut h, "Buy");
    click(&mut h, "Done");
    assert_eq!(budget(&mut h).nuyen, (6000 - 725).into());

    click(&mut h, "Save");
    let file = dir.join("Vex.chum5");
    let saved = chummer_data::load_character(&file).unwrap();
    assert!(!saved.created());
    assert_eq!(saved.balance(Currency::Nuyen), 5275.into());

    // Points are left, but that is no reason to stop.
    turn(&mut h, Tab::Creation);
    click(&mut h, "Start playing");
    click(&mut h, "Roll 1d6");
    click(&mut h, "Run the shadows");
    let o = app(&mut h).open.as_ref().unwrap();
    assert!(o.ch.created());
    let money = o.ch.balance(Currency::Nuyen);
    assert!(money > 5000.into() && money <= 5120.into(), "{money}");
    click(&mut h, "Save");
    assert!(chummer_data::load_character(&file).unwrap().created());
    let before = chummer_data::load_character(&dir.join("Vex (Create Mode).chum5")).unwrap();
    assert!(!before.created());
}

#[test]
fn a_life_is_lived_in_modules() {
    let (mut h, _) = begin("life", "Life Modules");
    write(&mut h, "Metatype", "human");
    click(&mut h, "Human");
    click(&mut h, "Be this");
    assert_eq!(budget(&mut h).karma, 750);
    click(&mut h, "Live through something");
    click(&mut h, "Confederation of American States: General CAS");
    let sheet = &app(&mut h).open.as_ref().unwrap().sheet;
    assert_eq!(sheet.total("CHA"), 1);
    click(&mut h, "Live it");
    let sheet = &app(&mut h).open.as_ref().unwrap().sheet;
    assert_eq!(sheet.total("CHA"), 2);
    assert_eq!(budget(&mut h).karma, 735);
    click(&mut h, "Done");
    click(&mut h, "Remove Confederation of American States: General CAS");
    assert_eq!(budget(&mut h).karma, 750);
}

#[test]
fn new_characters_of_every_kind_draw() {
    for rules in ["Sum-to-Ten", "Point Buy", "Life Modules"] {
        let (mut h, _) = begin("draw", rules);
        for tab in [Tab::Creation, Tab::Overview, Tab::Skills, Tab::Combat, Tab::Gear, Tab::Magic, Tab::Bio] {
            app(&mut h).sheet_ui.tab = tab;
            h.run_steps(2);
        }
    }
}

#[test]
fn ware_costs_essence() {
    use chummer_core::character::Currency;
    let mut h = window(Some(&copy("Wesson.chum5", "ware")));
    earn(&mut h, Currency::Nuyen, 1_000_000);
    let essence = |h: &mut Harness<'static, Option<App>>| app(h).open.as_ref().unwrap().sheet.essence;
    let before = essence(&mut h);
    click(&mut h, "Gear & ware");
    click(&mut h, "Buy ware");
    write(&mut h, "Find", "datajack");
    click(&mut h, "Datajack");
    assert!(h.query_by_label("Essence 6.00 to 5.90").is_some());
    click(&mut h, "Buy");
    assert_eq!((before - essence(&mut h)).normalize().to_string(), "0.1");
    click(&mut h, "Done");
    click(&mut h, "Menu for Datajack");
    click(&mut h, "Sell or throw away");
    let had = nuyen(&mut h);
    click(&mut h, "Sell");
    assert_eq!(nuyen(&mut h) - had, 500.into());
    assert!(app(&mut h)
        .open
        .as_ref()
        .unwrap()
        .ch
        .items("cyberwares", "cyberware")
        .all(|c| c.text("name") != "Datajack"));
}

#[test]
fn a_gun_is_loaded_and_fired() {
    use chummer_core::character::Currency;
    use chummer_core::items::{Kind, Make};
    use chummer_core::shop::{Order, Rules};
    let mut h = window(Some(&copy("Wesson.chum5", "load")));
    earn(&mut h, Currency::Nuyen, 100_000);
    let shots = |h: &mut Harness<'static, Option<App>>| {
        let s = &app(h).open.as_ref().unwrap().sheet;
        let w = s.weapons.iter().find(|w| w.name == "Cavalier Deputy").unwrap();
        w.loaded.as_ref().map(|l| l.shots)
    };
    let a = app(&mut h);
    let data = a.catalog.by_name("gear", "gears", "Ammo: APDS").unwrap();
    let make = Make { qty: 20.into(), choice: "Heavy Pistols", ..Make::default() };
    let zero = rust_decimal::Decimal::ZERO;
    let order = Order {
        kind: Kind::Gear,
        data,
        make,
        into: "",
        markup: zero,
        discount: false,
        free: false,
        stack: true,
    };
    let settings = chummer_core::settings::Settings::default();
    a.open.as_mut().unwrap().edit(&a.catalog, |ch| {
        Rules::new(&settings, &a.catalog).buy(ch, &order, "2080-01-01T00:00:00").unwrap();
    });
    click(&mut h, "Combat");
    // There are two of them.
    h.get_all_by_label("Ammunition of Cavalier Deputy").next().unwrap().click();
    h.run_steps(3);
    h.get_all_by_label_contains("Load 7 APDS").next().unwrap().click();
    h.run_steps(3);
    assert_eq!(shots(&mut h), Some(7));
    // There are two of them.
    h.get_all_by_label("Ammunition of Cavalier Deputy").next().unwrap().click();
    h.run_steps(3);
    click(&mut h, "Fire 3");
    assert_eq!(shots(&mut h), Some(4));

    // Agility 6, skill 6, Improved Ability 1, specialization 2; the smartgun is not wireless yet.
    h.get_all_by_label("Attack with Cavalier Deputy, 15 dice").next().unwrap().click();
    h.run_steps(3);
    assert!(h.query_by_label("Roll 15 dice").is_some());
}

#[test]
fn what_does_not_fit_needs_the_gamemaster() {
    use chummer_core::character::Currency;
    let mut h = window(Some(&copy("Wesson.chum5", "unfit")));
    earn(&mut h, Currency::Nuyen, 100_000);
    click(&mut h, "Combat");
    click(&mut h, "Menu for Survival Knife");
    click(&mut h, "Add something to it");
    write(&mut h, "Find", "smartgun system, internal");
    assert!(h.query_by_label("Smartgun System, Internal").is_none());
    click(&mut h, "Also show what does not fit");
    click(&mut h, "Smartgun System, Internal");
    assert!(h.query_by_label("Does not go on Survival Knife").is_some());
    let had = nuyen(&mut h);
    click(&mut h, "Buy");
    assert_eq!(nuyen(&mut h), had);
    click(&mut h, "The gamemaster allows it");
    click(&mut h, "Buy");
    assert!(nuyen(&mut h) < had);
}

fn pick(h: &mut Harness<'static, Option<App>>, question: &str, answer: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, question).click();
    h.run_steps(4);
    let l = h.get_all_by_label(answer).last().unwrap();
    l.click();
    h.run_steps(4);
}

fn has(h: &mut Harness<'static, Option<App>>, list: &str, item: &str, name: &str) -> usize {
    app(h).open.as_ref().unwrap().ch.items(list, item).filter(|q| q.text("name") == name).count()
}

#[test]
fn a_quality_is_gained_and_bought_off() {
    use chummer_core::character::Currency;
    let mut h = window(Some(&copy("Wesson.chum5", "quality")));
    earn(&mut h, Currency::Karma, 200);
    let had = karma(&mut h);
    click(&mut h, "Gain a quality");
    write(&mut h, "Find", "bad luck");
    click(&mut h, "Bad Luck");
    click(&mut h, "Gain");
    click(&mut h, "Done");
    assert_eq!((has(&mut h, "qualities", "quality", "Bad Luck"), karma(&mut h)), (1, had));
    click(&mut h, "Remove Bad Luck");
    click(&mut h, "Buy it off");
    assert_eq!(has(&mut h, "qualities", "quality", "Bad Luck"), 0);
    assert_eq!(had - karma(&mut h), 24.into());
}

#[test]
fn a_question_is_asked_before_a_quality() {
    use chummer_core::character::Currency;
    let mut h = window(Some(&copy("Wesson.chum5", "asked")));
    earn(&mut h, Currency::Karma, 200);
    let had = karma(&mut h);
    click(&mut h, "Gain a quality");
    write(&mut h, "Find", "exceptional attribute");
    click(&mut h, "Exceptional Attribute");
    click(&mut h, "Gain");
    assert_eq!(has(&mut h, "qualities", "quality", "Exceptional Attribute"), 0, "it has to be answered");
    pick(&mut h, "Attribute for Exceptional Attribute", "BOD");
    click(&mut h, "Gain");
    assert_eq!(has(&mut h, "qualities", "quality", "Exceptional Attribute"), 1);
    assert_eq!(had - karma(&mut h), 28.into());
}

#[test]
fn a_mage_initiates_and_learns() {
    use chummer_core::character::Currency;
    let mut h = window(Some(&copy("Munin_Career.chum5", "initiate")));
    earn(&mut h, Currency::Karma, 200);
    let had = karma(&mut h);
    click(&mut h, "Magic & Matrix");
    click(&mut h, "Initiate");
    click(&mut h, "With an ordeal, 10% off");
    // The page behind has the same button.
    h.get_all_by_label("Initiate").last().unwrap().click();
    h.run_steps(4);
    assert_eq!(app(&mut h).open.as_ref().unwrap().ch.root.int("initiategrade"), 2);
    assert_eq!(had - karma(&mut h), 15.into(), "(10 + 2 x 3) less 10%, rounded up");
    let had = karma(&mut h);
    // The metamagic takes the art of the same name first.
    click(&mut h, "Learn an art");
    write(&mut h, "Find", "centering");
    click(&mut h, "Centering");
    click(&mut h, "Learn");
    click(&mut h, "Done");
    assert_eq!(has(&mut h, "arts", "art", "Centering"), 1);
    click(&mut h, "Learn a metamagic");
    write(&mut h, "Find", "centering");
    // The art is on the page behind.
    h.get_all_by_label("Centering").last().unwrap().click();
    h.run_steps(3);
    click(&mut h, "Learn");
    assert_eq!((has(&mut h, "metamagics", "metamagic", "Centering"), karma(&mut h)), (1, had));
}

#[test]
fn an_adept_moves_power_points() {
    let mut h = window(Some(&copy("Wesson.chum5", "powers")));
    click(&mut h, "Magic & Matrix");
    let used =
        |h: &mut Harness<'static, Option<App>>| app(h).open.as_ref().unwrap().sheet.power_points.unwrap().0;
    let before = used(&mut h);
    let label = {
        let o = app(&mut h).open.as_ref().unwrap();
        let mut all = o.ch.items("powers", "power");
        let p = all.find(|p| p.flag("levels") && p.int("rating") > 0).unwrap();
        match p.text("extra") {
            "" => format!("Lower {}", p.text("name")),
            x => format!("Lower {} ({x})", p.text("name")),
        }
    };
    click(&mut h, &label);
    assert!(used(&mut h) < before);
}

#[test]
fn a_drone_is_bought_and_armed() {
    use chummer_core::character::Currency;
    let mut h = window(Some(&copy("Wesson.chum5", "drone")));
    earn(&mut h, Currency::Nuyen, 500_000);
    click(&mut h, "Vehicles");
    click(&mut h, "Buy a vehicle or drone");
    write(&mut h, "Find", "roto-drone");
    click(&mut h, "MCT-Nissan Roto-drone (Medium)");
    click(&mut h, "Buy");
    click(&mut h, "Done");
    assert!(h.query_by_label("Handling 4").is_some());
    click(&mut h, "Menu for MCT-Nissan Roto-drone (Medium)");
    click(&mut h, "Add something to it");
    click(&mut h, "Vehicle Weapon Mount");
    let had = nuyen(&mut h);
    click(&mut h, "Standard");
    click(&mut h, "Buy");
    assert!(nuyen(&mut h) < had);
    click(&mut h, "Done");
    let o = app(&mut h).open.as_ref().unwrap();
    let drone = o.ch.items("vehicles", "vehicle").last().unwrap();
    assert_eq!(drone.child("weaponmounts").unwrap().children().count(), 1);
    h.get_by_label("Physical of MCT-Nissan Roto-drone (Medium) box 2").click();
    h.run_steps(3);
    let o = app(&mut h).open.as_ref().unwrap();
    assert_eq!(o.ch.items("vehicles", "vehicle").last().unwrap().int("physicalcmfilled"), 2);
}

/// A copy of the rules is changed, saved, and used by a new character and by
/// an old one.
#[test]
fn rules_of_ones_own() {
    let dir = std::env::temp_dir().join(format!("chummer-rs-{}-rules", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(fixtures().join("Munin_Career.chum5"), dir.join("Munin.chum5")).unwrap();
    let mut h = window_in(None, Some(&dir));
    click(&mut h, "Rules");
    // Chummer's own cannot be changed.
    click(&mut h, "House rules");
    click(&mut h, "Armor does not encumber");
    assert!(!app(&mut h).rules_ui.unsaved());
    click(&mut h, "Make my own copy");
    assert!(dir.join("settings/Standard (mine).xml").is_file());
    click(&mut h, "Armor does not encumber");
    assert!(app(&mut h).rules_ui.unsaved());
    click(&mut h, "Discard changes");
    assert!(!app(&mut h).rules_ui.unsaved());
    click(&mut h, "Armor does not encumber");
    click(&mut h, "Books");
    click(&mut h, "Run Faster (RF)");
    click(&mut h, "Custom data");
    click(&mut h, "Add Remove Automatics as a Skill");
    click(&mut h, "Save rules");
    assert!(!app(&mut h).rules_ui.unsaved());

    click(&mut h, "Roster");
    click(&mut h, "New runner");
    click(&mut h, "Standard (mine)");
    click(&mut h, "Begin");
    let o = app(&mut h).open.as_ref().unwrap();
    assert!(o.settings.no_armor_encumbrance && o.warnings.is_empty());
    assert!(o.sheet.skills.iter().all(|s| s.name != "Automatics"));
    let books = o.settings.books.clone().unwrap();
    assert_eq!(books.into_iter().collect::<Vec<_>>(), ["RF", "SR5"]);

    app(&mut h).open_file(&dir.join("Munin.chum5"));
    h.run_steps(2);
    let had = app(&mut h).open.as_ref().unwrap().warnings.clone();
    assert!(had.iter().any(|w| w.contains("ShadowNET Rules")), "{had:?}");
    click(&mut h, "Rules");
    click(&mut h, "Use for Munin");
    let o = app(&mut h).open.as_ref().unwrap();
    assert!(o.settings.no_armor_encumbrance && o.changed && o.warnings.is_empty());
    assert_eq!(o.ch.root.text("settings"), "Standard (mine).xml");
    click(&mut h, "Save");

    // The next time everything is still there.
    let mut h = window_in(Some(&dir.join("Munin.chum5")), Some(&dir));
    assert_eq!(app(&mut h).open.as_ref().unwrap().settings.name, "Standard (mine)");
    click(&mut h, "Rules");
    click(&mut h, "Standard (mine)");
    click(&mut h, "Delete…");
    click(&mut h, "Yes, delete");
    let o = app(&mut h).open.as_ref().unwrap();
    assert!(o.warnings.iter().any(|w| w.contains("rules this copy does not have")));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Every page of every set of rules can be drawn, and looking changes nothing.
#[test]
fn all_rules_can_be_looked_at() {
    use crate::rules::Part;
    let mut h = window(None);
    app(&mut h).page = Page::Rules;
    let ids: Vec<String> =
        chummer_core::create::presets(app(&mut h).library.base()).map(|r| r.text("id").to_string()).collect();
    assert!(ids.len() > 30);
    for id in ids {
        app(&mut h).rules_ui.show_rules(&id);
        for part in [Part::Making, Part::House, Part::Karma, Part::Books, Part::Custom] {
            app(&mut h).rules_ui.part = part;
            h.run_steps(1);
        }
        assert!(!app(&mut h).rules_ui.unsaved(), "{id}");
    }
}

type Window = Harness<'static, Option<App>>;

fn fresh(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("chummer-rs-{}-{test}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Draws windows until something is so.
fn until(what: &str, windows: &mut [&mut Window], f: impl Fn(&mut [&mut Window]) -> bool) {
    let start = std::time::Instant::now();
    while !f(windows) {
        assert!(start.elapsed().as_secs() < 30, "waited too long: {what}");
        windows.iter_mut().for_each(|h| h.run_steps(1));
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    windows.iter_mut().for_each(|h| h.run_steps(2));
}

fn shows(h: &Window, label: &str) -> bool {
    h.query_all_by_label_contains(label).next().is_some()
}

/// The campaign of the window's gamemaster.
fn campaign(h: &mut Window) -> chummer_net::campaign::Campaign {
    match &app(h).seat {
        crate::seat::Seat::Gm(g) => chummer_net::lock(&g.table).campaign.clone(),
        _ => panic!("no campaign is open"),
    }
}

/// Adds a copy of a character file to the campaign.
fn enlist(h: &mut Window, file: &str) -> String {
    let ch = chummer_data::load_character(&fixtures().join(file)).unwrap();
    let crate::seat::Seat::Gm(g) = &app(h).seat else { panic!("no campaign is open") };
    let mut t = chummer_net::lock(&g.table);
    let mut ch = ch;
    chummer_net::campaign::fit(&mut ch, t.rules.as_ref().unwrap()).unwrap();
    let id = t.campaign.add(None, &ch, None).unwrap().0;
    drop(t);
    h.run_steps(3);
    id
}

fn found(h: &mut Window, name: &str) {
    click(h, "Campaign");
    write(h, "Campaign name", name);
    click(h, "Create campaign");
}

#[test]
fn a_gamemaster_runs_a_campaign() {
    use chummer_core::character::{Character, Currency, Track};
    let dir = fresh("gm");
    let mut h = window_in(None, Some(&dir));
    found(&mut h, "Seattle Nights");
    let id = enlist(&mut h, "Munin_Career.chum5");
    let runner = |h: &mut Window| Character::parse(&campaign(h).text(&id).unwrap()).unwrap();
    let had = runner(&mut h);

    // Damage and rewards from the party page.
    click(&mut h, "Stun of Munin box 3");
    assert_eq!(runner(&mut h).filled(Track::Stun), 3);
    app(&mut h).campaign_ui.gm.reward(6, 5_000, "Datasteal");
    h.run_steps(2);
    click(&mut h, "Hand out");
    let now = runner(&mut h);
    assert_eq!(now.balance(Currency::Karma) - had.balance(Currency::Karma), 6.into());
    assert_eq!(now.balance(Currency::Nuyen) - had.balance(Currency::Nuyen), 5_000.into());
    assert!(now.items("expenses", "expense").any(|e| e.text("reason") == "Datasteal"));

    // The sheet saves itself, and shows what happens at the table.
    click(&mut h, "Open Munin");
    assert_eq!(app(&mut h).page, Page::Sheet);
    assert!(h.query_by_label("Save").is_none());
    let before = app(&mut h).open.as_ref().unwrap().ch.edge_used();
    click(&mut h, "Spend");
    until("the edge", &mut [&mut h], |h| runner(h[0]).edge_used() == before + 1);
    click(&mut h, "Campaign");
    click(&mut h, "Stun of Munin box 5");
    let o = app(&mut h).open.as_ref().unwrap();
    assert_eq!((o.ch.filled(Track::Stun), o.ch.edge_used(), o.changed), (5, before + 1, false));

    // A fight.
    click(&mut h, "Cast");
    click(&mut h, "New person");
    click(&mut h, "Fight");
    click(&mut h, "Start a fight");
    click(&mut h, "Add Ganger");
    write(&mut h, "Find a critter or spirit", "spirit of air");
    click(&mut h, "Add Spirit of Air");
    click(&mut h, "Roll for everyone");
    click(&mut h, "Begin");
    let f = campaign(&mut h).fight.unwrap();
    assert_eq!((f.turn, f.pass, f.actors.len()), (1, 1, 3));
    assert!(f.up.is_some() && f.waiting().is_empty());
    click(&mut h, "Ganger takes Physical");
    click(&mut h, "Munin takes Physical");
    let hurt = runner(&mut h).filled(Track::Physical);
    assert_eq!(hurt, had.filled(Track::Physical) + 1);
    let f = campaign(&mut h).fight.unwrap();
    assert_eq!(f.actors.iter().map(|a| a.filled[0]).collect::<Vec<_>>(), [hurt, 1, 0]);
    for _ in 0..12 {
        if campaign(&mut h).fight.unwrap().turn == 1 {
            click(&mut h, "Next");
        }
    }
    assert_eq!(campaign(&mut h).fight.unwrap().turn, 2);
    click(&mut h, "End…");
    click(&mut h, "Yes, end it");
    assert!(campaign(&mut h).fight.is_none());

    // Notes, and everything is there the next time.
    click(&mut h, "Journal");
    click(&mut h, "New note");
    write(&mut h, "Text of Note 1", "Johnson lies");
    click(&mut h, "Close campaign");
    assert!(app(&mut h).open.is_none());
    let mut h = window_in(None, Some(&dir));
    click(&mut h, "Campaign");
    click(&mut h, "Seattle Nights");
    let c = campaign(&mut h);
    assert_eq!((c.journal[0].text.as_str(), c.runners.len(), c.cast.len()), ("Johnson lies", 1, 1));
    click(&mut h, "Players and rules");
    click(&mut h, "Remove campaign…");
    click(&mut h, "Yes, remove it");
    assert!(h.query_by_label("Seattle Nights").is_none());
    assert!(dir.join("removed/Seattle Nights/campaign.json").is_file());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_table_with_two_computers() {
    use chummer_core::character::{Character, Track};
    let dir = fresh("table");
    let mut gm = window_in(None, Some(&dir.join("gm")));
    found(&mut gm, "Redmond");
    click(&mut gm, "Players and rules");
    app(&mut gm).campaign_ui.gm.use_ports(0, 0);
    gm.run_steps(1);
    click(&mut gm, "Start hosting");
    let port = match &app(&mut gm).seat {
        crate::seat::Seat::Gm(g) => g.host.as_ref().unwrap().port,
        _ => unreachable!(),
    };

    let own = copy("Munin_Career.chum5", "table-own");
    let mut pl = window_in(Some(&own), Some(&dir.join("player")));
    click(&mut pl, "Campaign");
    write(&mut pl, "Or at this address", &format!("127.0.0.1:{port}"));
    click(&mut pl, "Ask there");
    until("the campaign", &mut [&mut pl, &mut gm], |w| shows(w[0], "Redmond, hosted by"));
    click(&mut pl, "Redmond, hosted by The gamemaster");
    write(&mut pl, "Your name", "Ann");
    let code = campaign(&mut gm).code;
    write(&mut pl, "Join code", &code);
    click(&mut pl, "Join");
    until("a connection", &mut [&mut pl, &mut gm], |w| shows(w[0], "Connected") && shows(w[0], "Copy Munin"));

    // The player brings a runner. The original stays as it was.
    click(&mut pl, "Copy Munin");
    until("the runner", &mut [&mut pl, &mut gm], |w| campaign(w[1]).runners.len() == 1);
    assert_eq!(app(&mut pl).page, Page::Sheet);
    let c = campaign(&mut gm);
    let id = c.runners[0].id.clone();
    assert_eq!(c.player_of(&c.runners[0]), "Ann");
    let old = std::fs::read(fixtures().join("Munin_Career.chum5")).unwrap();
    assert_eq!(std::fs::read(own).unwrap(), old);

    // What the player does shows at the gamemaster's, and the other way.
    let text = |h: &mut Window| Character::parse(&campaign(h).text(&id).unwrap()).unwrap();
    let used = text(&mut gm).edge_used();
    click(&mut pl, "Spend");
    until("the edge", &mut [&mut pl, &mut gm], |w| text(w[1]).edge_used() == used + 1);
    click(&mut gm, "Party");
    click(&mut gm, "Stun of Munin box 4");
    until("the damage", &mut [&mut pl, &mut gm], |w| {
        app(w[0]).open.as_ref().unwrap().ch.filled(Track::Stun) == 4
    });
    assert_eq!(app(&mut pl).open.as_ref().unwrap().ch.edge_used(), used + 1);

    // Initiative, and dice for all to see.
    click(&mut gm, "Fight");
    click(&mut gm, "Start a fight");
    click(&mut pl, "Campaign");
    until("the fight", &mut [&mut pl, &mut gm], |w| shows(w[0], "Roll initiative for Munin"));
    click(&mut pl, "Roll initiative for Munin");
    until("the initiative", &mut [&mut pl, &mut gm], |w| {
        campaign(w[1]).fight.unwrap().actors[0].score.is_some()
    });
    click(&mut pl, "Roll 6 dice");
    until("the roll", &mut [&mut pl, &mut gm], |w| shows(w[1], "Munin (Ann): Dice"));

    // The gamemaster stops, and the player goes on alone.
    click(&mut gm, "Players and rules");
    click(&mut gm, "Stop hosting");
    until("the loss", &mut [&mut pl, &mut gm], |w| !shows(w[0], "Connected"));
    click(&mut pl, "Leave the table");
    click(&mut pl, "Redmond");
    click(&mut pl, "Munin");
    click(&mut pl, "Stun box 6");
    click(&mut pl, "Close");
    assert_eq!(app(&mut pl).page, Page::Campaign);

    // Next time the gamemaster looks at that first.
    click(&mut gm, "Start hosting");
    let port = match &app(&mut gm).seat {
        crate::seat::Seat::Gm(g) => g.host.as_ref().unwrap().port,
        _ => unreachable!(),
    };
    if let crate::seat::Seat::Play(g) = &app(&mut pl).seat {
        chummer_net::lock(&g.game).address = format!("127.0.0.1:{port}");
    }
    click(&mut pl, "Connect");
    until("the offer", &mut [&mut pl, &mut gm], |w| shows(w[1], "Accept changes to Munin"));
    assert_eq!(text(&mut gm).filled(Track::Stun), 4);
    click(&mut gm, "Accept changes to Munin");
    assert_eq!(text(&mut gm).filled(Track::Stun), 6);
    until("the answer", &mut [&mut pl, &mut gm], |w| shows(w[0], "accepted your changes"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_character_is_printed() {
    let dir = fresh("print");
    let mut h = window_in(Some(&fixtures().join("Barrett.chum5")), Some(&dir));
    click(&mut h, "Print");
    click(&mut h, "Story");
    click(&mut h, "Print or make a PDF");
    let page = std::fs::read_to_string(dir.join("print/Barrett.html")).unwrap();
    assert!(page.contains("<h1>Barrett</h1>") && page.contains("Barret Model 122"));
    assert!(!page.contains("<h2>Vitals</h2>"));
    click(&mut h, "Summary");
    click(&mut h, "Print or make a PDF");
    let page = std::fs::read_to_string(dir.join("print/Barrett.html")).unwrap();
    assert!(page.contains("<h2>In short</h2>"));
    click(&mut h, "Done");
    assert!(h.query_by_label("Export JSON").is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_party_is_printed() {
    let dir = fresh("party");
    let mut h = window_in(None, Some(&dir));
    found(&mut h, "Seattle Nights");
    enlist(&mut h, "Munin_Career.chum5");
    enlist(&mut h, "Glessner.chum5");
    click(&mut h, "Print the party");
    click(&mut h, "Print or make a PDF");
    let page = std::fs::read_to_string(dir.join("print/Seattle Nights.html")).unwrap();
    assert_eq!(page.matches("<article class=\"short\">").count(), 2);
    assert!(page.contains("<h1>Munin</h1>") && page.contains("<h1>Glessner</h1>"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rules_say_how_many_books_they_allow() {
    let mut h = window(None);
    click(&mut h, "New runner");
    let right = |h: &Window, text: &str| -> Vec<f64> {
        h.get_all_by_label(text).map(|n| n.bounding_box().unwrap().x1).collect()
    };
    let one = right(&h, "1 sourcebook");
    let full = right(&h, "43 sourcebooks");
    assert_eq!(full.len(), 4);
    assert!(one.iter().chain(&full).all(|x| (x - full[0]).abs() < 1.0));
}

/// The character finds its text in a book of the player.
#[test]
fn a_quality_is_read_about() {
    let dir = fresh("books");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../books/tests/book.pdf"),
        dir.join("core.pdf"),
    )
    .unwrap();
    let mut h = window_in(Some(&fixtures().join("Barrett.chum5")), Some(&dir));
    // Without the book there is a way to add it.
    turn(&mut h, Tab::Overview);
    click(&mut h, "Gain a quality");
    write(&mut h, "Find", "aptitude");
    click(&mut h, "Aptitude");
    click(&mut h, "Choose your books");
    assert!(app(&mut h).page == Page::Books);
    let ctx = h.ctx.clone();
    app(&mut h).look_for_books(&ctx, &dir);
    until("the search", &mut [&mut h], |h| !app(h[0]).prefs.books.is_empty());
    assert_eq!(app(&mut h).prefs.books["SR5"].offset, -5);

    // The test book has it on another page than the real one.
    app(&mut h)
        .catalog
        .doc_mut("qualities")
        .unwrap()
        .child_mut("qualities")
        .unwrap()
        .children_mut()
        .for_each(|q| {
            if q.text("name") == "Aptitude" {
                q.set("page", "9");
            }
        });
    click(&mut h, "Data");
    click(&mut h, "Aptitude");
    until("the text", &mut [&mut h], |h| shows(h[0], "COST: 14 KARMA"));
    click(&mut h, "Open the book at page 9");
    let page = std::fs::read_to_string(dir.join("open book.html")).unwrap();
    assert!(page.contains("core.pdf#page=4"), "{page}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Without the German-only books their things are not offered, and nothing
/// changes for a character.
#[test]
fn german_books_can_be_hidden() {
    let dir = fresh("german");
    let mut h = window_in(Some(&fixtures().join("Barrett.chum5")), Some(&dir));
    let of = |h: &mut Window, doc: &str, list: &str| {
        let all = app(h).catalog.list(doc, list).filter(|e| e.child("hide").is_none());
        all.count()
    };
    let (books, gear) = (of(&mut h, "books", "books"), of(&mut h, "gear", "gears"));
    let armor = |h: &mut Window| app(h).open.as_ref().unwrap().sheet.armor.value;
    let before = armor(&mut h);
    click(&mut h, "Display");
    click(&mut h, "German-only sources");
    assert_eq!(of(&mut h, "books", "books"), books - 18);
    assert!(of(&mut h, "gear", "gears") < gear - 200);
    let c = &app(&mut h).catalog;
    let offered = c.list("gear", "gears").filter(|e| e.child("hide").is_none());
    assert_eq!(offered.filter(|e| c.hides_book(e.text("source"))).count(), 0);
    assert_eq!(armor(&mut h), before);
    click(&mut h, "Library");
    click(&mut h, "Also show the ones that are not");
    assert!(shows(&h, "of 45 are here") && !shows(&h, "German-Only"));
    click(&mut h, "Data");
    click(&mut h, "Metatypes");
    assert!(!shows(&h, "Phocine"));
    // And back. The menu is still open.
    click(&mut h, "German-only sources");
    assert_eq!(of(&mut h, "gear", "gears"), gear);
    assert!(shows(&h, "Phocine"));
    std::fs::remove_dir_all(dir).unwrap();
}
