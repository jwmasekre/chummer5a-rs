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
