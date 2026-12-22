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
    let file = file.map(Path::to_path_buf);
    let mut h = Harness::builder().with_size([1440.0, 2400.0]).build_state(
        move |ctx, app: &mut Option<App>| match app {
            Some(app) => app.ui(ctx),
            // Fonts work from the next frame on, so nothing is drawn yet.
            None => {
                let prefs = Prefs { motion: false, folder: None, ..Prefs::default() };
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

#[test]
fn unfinished_characters_cannot_shop() {
    let files = chummer_data::list_characters(&fixtures());
    let f = files.iter().find(|f| !chummer_data::load_character(f).unwrap().created()).unwrap();
    let mut h = window(Some(f));
    click(&mut h, "Combat");
    assert!(h.query_by_label("Buy a weapon").is_none());
    assert!(h.query_by_label_contains("Still in creation").is_some());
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
