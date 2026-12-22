//! The window to print characters or to export them for other programs.

use std::path::{Path, PathBuf};

use chummer_core::catalog::Catalog;
use chummer_core::character::Character;
use chummer_core::engine::{compute, Sheet};
use chummer_core::paper::{self, Parts, Runner};
use chummer_core::print::{self, Options};
use chummer_core::settings::Settings;
use chummer_net::lock;
use eframe::egui::{self, RichText, Ui};

use crate::app::{file_name, App};
use crate::seat::Seat;
use crate::theme::Palette;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Who {
    /// The character that is open.
    One,
    /// All runners of the campaign the gamemaster has open.
    Party,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    /// A web page in the program's own folder, opened to print it.
    Browser,
    Page,
    Text,
    Json,
    Xml,
}

impl Form {
    /// What the file is, and how its name ends.
    fn kind(self) -> (&'static str, &'static str) {
        match self {
            Form::Browser | Form::Page => ("Web page", "html"),
            Form::Text => ("Text", "txt"),
            Form::Json => ("Chummer export", "json"),
            Form::Xml => ("Chummer print data", "xml"),
        }
    }
}

pub struct State {
    pub who: Option<Who>,
    parts: Parts,
    notes: bool,
    all_skills: bool,
    /// What came of the last button, and whether it went wrong.
    said: Option<(String, bool)>,
}

impl Default for State {
    fn default() -> Self {
        State { who: None, parts: Parts::FULL, notes: true, all_skills: false, said: None }
    }
}

impl State {
    pub fn ask(&mut self, who: Who) {
        self.who = Some(who);
        self.said = None;
        // A gamemaster mostly wants all of them on a page or two.
        if (who == Who::Party) != self.parts.summary {
            self.parts = if who == Who::Party { Parts::SUMMARY } else { Parts::FULL };
        }
    }
}

pub fn show(ctx: &egui::Context, p: &Palette, app: &mut App) {
    let Some(who) = app.print_ui.who else { return };
    if who == Who::One && app.open.is_none() {
        app.print_ui.who = None;
        return;
    }
    let mut form = None;
    let shown = egui::Modal::new("print".into()).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.heading(if who == Who::One { "Print and export" } else { "Print the party" });
        ui.add_space(6.0);
        choices(ui, &mut app.print_ui);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            for (f, text) in [
                (Form::Browser, "Print or make a PDF"),
                (Form::Page, "Save as web page"),
                (Form::Text, "Save as text"),
            ] {
                if ui.button(text).clicked() {
                    form = Some(f);
                }
            }
        });
        let hint =
            "The first one opens the sheet in your browser. Print from there, or choose PDF as the printer.";
        ui.label(RichText::new(hint).color(p.dim));
        ui.add_space(10.0);
        ui.separator();
        ui.label("For other programs, with everything in it:");
        ui.horizontal(|ui| {
            for (f, text) in [(Form::Json, "Export JSON"), (Form::Xml, "Export XML")] {
                if ui.button(text).clicked() {
                    form = Some(f);
                }
            }
        });
        let hint = "Both have the form of Chummer's own export.";
        ui.label(RichText::new(hint).color(p.dim));
        if let Some((text, bad)) = &app.print_ui.said {
            ui.add_space(6.0);
            ui.label(RichText::new(text).color(if *bad { p.danger } else { p.accent }));
        }
        ui.add_space(8.0);
        ui.button("Done").clicked()
    });
    if let Some(f) = form {
        app.print_ui.said = match write(app, who, f) {
            Ok(None) => None,
            Ok(Some(text)) => Some((text, false)),
            Err(e) => Some((e, true)),
        };
    }
    if shown.inner || shown.should_close() {
        app.print_ui.who = None;
    }
}

fn choices(ui: &mut Ui, st: &mut State) {
    ui.horizontal(|ui| {
        for (parts, text, hint) in [
            (Parts::FULL, "Whole sheet", "Everything about the character"),
            (Parts::PLAY, "At the table", "Without portrait, contacts and story"),
            (Parts::SUMMARY, "Summary", "The numbers a gamemaster needs, on one page"),
        ] {
            if ui.selectable_label(st.parts == parts, text).on_hover_text(hint).clicked() {
                st.parts = parts;
            }
        }
    });
    ui.add_space(4.0);
    let parts = &mut st.parts;
    if !parts.summary {
        ui.columns(3, |c| {
            c[0].checkbox(&mut parts.portrait, "Portrait");
            c[0].checkbox(&mut parts.skills, "Skills");
            c[0].checkbox(&mut parts.combat, "Weapons and armor");
            c[0].checkbox(&mut parts.magic, "Magic and Resonance");
            c[1].checkbox(&mut parts.gear, "Gear and ware");
            c[1].checkbox(&mut parts.vehicles, "Vehicles");
            c[1].checkbox(&mut parts.contacts, "Contacts");
            c[1].checkbox(&mut parts.story, "Story");
            c[2].checkbox(&mut parts.ledger, "Karma and nuyen");
            c[2].checkbox(&mut st.notes, "Notes");
            c[2].checkbox(&mut st.all_skills, "Untrained skills");
        });
    }
    ui.checkbox(&mut parts.damage, "Damage and Edge as they are now")
        .on_hover_text("Otherwise the boxes are empty, to fill in with a pencil");
}

/// The characters to print with their rules, each given to `f`.
fn each(
    app: &App,
    who: Who,
    mut f: impl FnMut(&Character, &Settings, &Catalog, &Sheet),
) -> Result<(), String> {
    match (who, &app.seat) {
        (Who::One, _) => {
            let o = app.open.as_ref().ok_or("No character is open.")?;
            f(&o.ch, &o.settings, &app.catalog, &o.sheet);
        }
        (Who::Party, Seat::Gm(g)) => {
            let t = lock(&g.table);
            for r in &t.campaign.runners {
                let text = t.campaign.text(&r.id)?;
                let ch = Character::parse(&text).map_err(|e| format!("{}: {e}", r.name))?;
                g.with_rules(&app.library, &t.campaign.rules, &ch, |s, c| f(&ch, s, c, &compute(&ch, s, c)));
            }
        }
        _ => return Err("No campaign is open.".into()),
    }
    Ok(())
}

/// The name of the file and what goes in it.
fn make(app: &App, who: Who, form: Form) -> Result<(String, String), String> {
    let st = &app.print_ui;
    let export = matches!(form, Form::Json | Form::Xml);
    let how = match export {
        true => Options::default(),
        false => Options { notes: st.notes, expenses: st.parts.ledger, all_skills: st.all_skills },
    };
    let mut all: Vec<Runner> = Vec::new();
    each(app, who, |ch, set, cat, sheet| {
        all.push((print::character(ch, set, cat, sheet, how), sheet.situational.clone()));
    })?;
    if all.is_empty() {
        return Err("There are no runners yet.".into());
    }
    let name = match (who, &app.seat) {
        (Who::Party, Seat::Gm(g)) => lock(&g.table).campaign.name.clone(),
        _ => app.open.as_ref().map_or(String::new(), |o| o.ch.display_name().to_string()),
    };
    let text = match form {
        Form::Browser | Form::Page => paper::html(&name, &all, &st.parts),
        Form::Text => paper::text(&all, &st.parts),
        Form::Json | Form::Xml => {
            let doc = print::document(all.into_iter().map(|r| r.0).collect());
            if form == Form::Json {
                print::to_json(&doc)
            } else {
                doc.to_xml()
            }
        }
    };
    Ok((name, text))
}

fn save(to: &Path, text: &str) -> Result<(), String> {
    std::fs::write(to, text).map_err(|e| format!("{} could not be written: {e}", to.display()))
}

/// Returns what to tell the user, or `None` if they chose no file.
fn write(app: &App, who: Who, form: Form) -> Result<Option<String>, String> {
    let (name, text) = make(app, who, form)?;
    let (kind, ending) = form.kind();
    let file = format!("{}.{ending}", file_name(&name));
    if form == Form::Browser {
        let dir: PathBuf = app.home().ok_or("There is no folder for the page.")?.join("print");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let to = dir.join(file);
        save(&to, &text)?;
        if app.for_real() {
            open::that_detached(&to)
                .map_err(|e| format!("No browser opened ({e}). The sheet is in {}.", to.display()))?;
        }
        return Ok(Some(format!("Your browser opens {}.", to.display())));
    }
    let asked = rfd::FileDialog::new().add_filter(kind, &[ending]).set_file_name(file).save_file();
    let Some(to) = asked else { return Ok(None) };
    save(&to, &text)?;
    Ok(Some(format!("Saved as {}.", to.display())))
}
