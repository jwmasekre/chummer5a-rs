//! The window: which page is shown, and the character that is open.

use std::path::{Path, PathBuf};

use chummer_core::catalog::Catalog;
use chummer_core::character::Character;
use chummer_core::engine::{compute, Sheet};
use chummer_core::settings::Settings;
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers, RichText};

use crate::dice_panel::DicePanel;
use crate::roster::Roster;
use crate::store::Prefs;
use crate::theme::{self, heading, strong, Palette, ThemeId};
use crate::{browser, sheet, widgets};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Roster,
    Sheet,
    Data,
}

/// An open character.
pub struct Open {
    pub path: PathBuf,
    pub ch: Character,
    pub settings: Settings,
    pub sheet: Sheet,
    pub changed: bool,
    /// How often it has been changed.
    pub edits: u64,
    /// Things the numbers do not take into account.
    pub warnings: Vec<String>,
    backed_up: bool,
}

impl Open {
    pub fn load(path: &Path, catalog: &Catalog) -> Result<Open, chummer_data::Error> {
        let ch = chummer_data::load_character(path)?;
        let (settings, found) = chummer_data::settings_for(catalog, &ch);
        let mut warnings = Vec::new();
        if !found {
            warnings.push("Made with settings this copy does not have. Using the standard rules.".into());
        }
        let custom: Vec<&str> =
            ch.items("customdatadirectorynames", "directoryname").map(|d| d.own_text()).collect();
        if !custom.is_empty() {
            warnings.push(format!("Uses custom data that is not loaded yet: {}", custom.join(", ")));
        }
        let sheet = compute(&ch, &settings, catalog);
        let path = path.to_path_buf();
        Ok(Open { path, ch, settings, sheet, changed: false, edits: 0, warnings, backed_up: false })
    }

    /// Changes the character and works the numbers out again.
    pub fn edit(&mut self, catalog: &Catalog, change: impl FnOnce(&mut Character)) {
        let before = self.ch.clone();
        change(&mut self.ch);
        if self.ch != before {
            self.changed = true;
            self.edits += 1;
            self.sheet = compute(&self.ch, &self.settings, catalog);
        }
    }

    pub fn save(&mut self) -> Result<(), chummer_data::Error> {
        chummer_data::save_character(&self.path, &self.ch, !self.backed_up)?;
        self.backed_up = true;
        self.changed = false;
        Ok(())
    }
}

/// What to do once unsaved changes are dealt with.
#[derive(Debug, Clone, PartialEq)]
enum Next {
    Open(PathBuf),
    Close,
    Quit,
}

pub struct App {
    pub prefs: Prefs,
    /// Whether changed preferences are written to disk (not in tests).
    keep_prefs: bool,
    pub catalog: Catalog,
    pub page: Page,
    pub open: Option<Open>,
    pub roster: Roster,
    pub sheet_ui: sheet::State,
    pub dice: DicePanel,
    data: browser::State,
    error: Option<String>,
    asking: Option<Next>,
    quitting: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, prefs: Prefs, keep_prefs: bool) -> App {
        theme::install_fonts(ctx);
        theme::apply(ctx, &prefs.theme.palette());
        let mut error = None;
        let catalog = match chummer_data::find_data_dir() {
            Some(dir) => chummer_data::load_catalog(&dir).unwrap_or_else(|e| {
                error = Some(format!("The game data did not load. {e}"));
                Catalog::default()
            }),
            None => {
                error =
                    Some("The game data is missing: put Chummer's data folder next to the program.".into());
                Catalog::default()
            }
        };
        let mut roster = Roster::default();
        if let Some(dir) = &prefs.folder {
            roster.scan(dir, ctx);
        }
        App {
            prefs,
            keep_prefs,
            catalog,
            page: Page::Roster,
            open: None,
            roster,
            sheet_ui: Default::default(),
            dice: Default::default(),
            data: Default::default(),
            error,
            asking: None,
            quitting: false,
        }
    }

    pub fn open_file(&mut self, path: &Path) {
        match Open::load(path, &self.catalog) {
            Ok(o) => {
                self.open = Some(o);
                self.sheet_ui = Default::default();
                self.page = Page::Sheet;
            }
            Err(e) => self.error = Some(format!("That character did not open. {e}")),
        }
    }

    /// Returns whether it was saved.
    fn save(&mut self) -> bool {
        let Some(o) = &mut self.open else { return true };
        match o.save() {
            Ok(()) => true,
            Err(e) => {
                self.error = Some(format!("The character was not saved. {e}"));
                false
            }
        }
    }

    fn go(&mut self, next: Next, ctx: &egui::Context) {
        if self.open.as_ref().is_some_and(|o| o.changed) {
            self.asking = Some(next);
            return;
        }
        match next {
            Next::Open(path) => self.open_file(&path),
            Next::Close => {
                self.open = None;
                self.page = Page::Roster;
                if let Some(dir) = &self.prefs.folder {
                    self.roster.scan(dir, ctx);
                }
            }
            Next::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn top_bar(&mut self, ctx: &egui::Context, p: &Palette) {
        egui::TopBottomPanel::top("top").exact_height(50.0).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(178.0, 30.0), egui::Sense::hover());
                widgets::neon_title(ui, p, r.left_center() + egui::vec2(4.0, 0.0), "CHUMMER", 23.0);
                ui.painter().text(
                    r.left_center() + egui::vec2(150.0, 4.0),
                    egui::Align2::LEFT_CENTER,
                    "RS",
                    heading(12.0),
                    p.warm,
                );
                let name = self.open.as_ref().map(|o| o.ch.display_name().to_string());
                let mut tab = |ui: &mut egui::Ui, page: Page, text: &str| {
                    let text = RichText::new(text).font(strong(18.0));
                    if ui.selectable_label(self.page == page, text).clicked() {
                        self.page = page;
                    }
                };
                tab(ui, Page::Roster, "Roster");
                if let Some(name) = &name {
                    tab(ui, Page::Sheet, name);
                }
                tab(ui, Page::Data, "Data");

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let before = self.prefs.clone();
                    ui.menu_button("Display", |ui| {
                        for t in ThemeId::ALL {
                            ui.radio_value(&mut self.prefs.theme, t, t.label());
                        }
                        ui.separator();
                        ui.checkbox(&mut self.prefs.scanlines, "Scanlines");
                        ui.checkbox(&mut self.prefs.motion, "Moving backgrounds");
                    });
                    if self.prefs != before {
                        theme::apply(ctx, &self.prefs.theme.palette());
                        self.store_prefs();
                    }
                    ui.toggle_value(&mut self.dice.shown, "Dice");
                    if let Some(o) = &self.open {
                        let changed = o.changed;
                        if ui.button("Close").clicked() {
                            self.go(Next::Close, ctx);
                        }
                        let text = if changed { "Save" } else { "Saved" };
                        if ui.add_enabled(changed, egui::Button::new(text)).clicked() {
                            self.save();
                        }
                    }
                });
            });
        });
    }

    fn store_prefs(&mut self) {
        if self.keep_prefs {
            if let Err(e) = self.prefs.save() {
                self.error = Some(format!("Your preferences were not saved: {e}"));
            }
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(message) = self.error.clone() {
            let shown = egui::Modal::new("error".into()).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(message);
                ui.add_space(8.0);
                ui.button("OK").clicked()
            });
            if shown.inner || shown.should_close() {
                self.error = None;
            }
            return;
        }
        let Some(next) = self.asking.clone() else {
            return;
        };
        let name = self.open.as_ref().map_or("", |o| o.ch.display_name()).to_string();
        let mut answer = None;
        let shown = egui::Modal::new("unsaved".into()).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(format!("Save the changes to {name}?"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for (text, a) in [("Save", Some(true)), ("Discard", Some(false)), ("Cancel", None)] {
                    if ui.button(text).clicked() {
                        answer = Some(a);
                    }
                }
            });
        });
        if shown.should_close() {
            answer = Some(None);
        }
        let Some(answer) = answer else { return };
        self.asking = None;
        let proceed = match answer {
            Some(true) => self.save(),
            Some(false) => {
                if let Some(o) = &mut self.open {
                    o.changed = false;
                }
                true
            }
            None => false,
        };
        if proceed {
            self.go(next, ctx);
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context) {
        let p = self.prefs.theme.palette();
        let changed = self.open.as_ref().is_some_and(|o| o.changed);
        if changed && !self.quitting && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.asking = Some(Next::Quit);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::S))) {
            self.save();
        }
        self.top_bar(ctx, &p);
        if self.dice.shown {
            self.dice.show(ctx, &p, self.open.as_mut(), &self.catalog);
        }
        let frame = egui::Frame::new().fill(p.bg).inner_margin(egui::Margin::symmetric(16, 12));
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| match self.page {
            Page::Roster => {
                let folder = self.prefs.folder.clone();
                match self.roster.show(ui, &p, folder.as_deref(), self.prefs.motion) {
                    Some(crate::roster::Action::Open(path)) => self.go(Next::Open(path), ctx),
                    Some(crate::roster::Action::Folder(dir)) => {
                        self.roster.scan(&dir, ctx);
                        self.prefs.folder = Some(dir);
                        self.store_prefs();
                    }
                    None => {}
                }
            }
            Page::Sheet => match &mut self.open {
                Some(o) => {
                    if let Some(roll) = sheet::show(ui, &p, &mut self.sheet_ui, o, &self.catalog) {
                        self.dice.load(roll);
                    }
                }
                None => self.page = Page::Roster,
            },
            Page::Data => browser::show(ui, &p, &mut self.data, &self.catalog),
        });
        self.dialogs(ctx);
        if self.prefs.scanlines {
            widgets::scanlines(ctx);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ui(ctx);
    }
}
