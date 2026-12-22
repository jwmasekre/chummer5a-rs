//! The window: which page is shown, and the character that is open.

use std::path::{Path, PathBuf};

use chummer_books::Shelf;
use chummer_core::catalog::Catalog;
use chummer_core::character::{Character, Currency};
use chummer_core::create::follow;
use chummer_core::engine::{compute, Sheet};
use chummer_core::settings::Settings;
use chummer_core::shop::Rules;
use chummer_core::validity::Flaw;
use chummer_data::{Library, Loaded};
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers, RichText};

use rust_decimal::Decimal;

use crate::dice_panel::DicePanel;
use crate::making::Newcomer;
use crate::roster::Roster;
use crate::seat::{Place, Seat};
use crate::store::{self, Prefs};
use crate::theme::{self, heading, strong, Palette, ThemeId};
use crate::{books, browser, campaign, print, rules, sheet, widgets};
use chummer_net::lock;
use chummer_net::protocol::Rolled;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Roster,
    Sheet,
    Campaign,
    Rules,
    Data,
    Books,
}

/// An open character.
pub struct Open {
    /// Empty for a new character that was never saved.
    pub path: PathBuf,
    pub ch: Character,
    pub settings: Settings,
    pub sheet: Sheet,
    pub changed: bool,
    /// How often it has been changed.
    pub edits: u64,
    /// Things the numbers do not take into account.
    pub warnings: Vec<String>,
    /// What is wrong with a character in creation.
    pub flaws: Vec<Flaw>,
    /// The character as it was before play started, until that is saved.
    pub before_play: Option<Character>,
    backed_up: bool,
    /// Where it is, if it belongs to a campaign.
    pub place: Option<Place>,
}

/// A name nothing has in a folder yet: `Name.chum5`, `Name 2.chum5`, ...
/// A name without what file systems do not like.
pub fn file_name(name: &str) -> String {
    let plain: String =
        name.chars().map(|c| if c.is_alphanumeric() || " -_'()".contains(c) { c } else { '_' }).collect();
    match plain.trim() {
        "" => "Unnamed".into(),
        n => n.into(),
    }
}

fn free_name(dir: &Path, name: &str) -> PathBuf {
    let plain = file_name(name);
    let mut all = (1..).map(|i| match i {
        1 => dir.join(format!("{plain}.chum5")),
        n => dir.join(format!("{plain} {n}.chum5")),
    });
    all.find(|p| !p.exists()).expect("numbers do not run out")
}

impl Open {
    /// Also returns the game data the character needs.
    pub fn load(path: &Path, library: &Library) -> Result<(Open, Catalog), chummer_data::Error> {
        let ch = chummer_data::load_character(path)?;
        let (mut o, catalog) = Open::new(ch, library);
        o.path = path.to_path_buf();
        o.changed = false;
        Ok((o, catalog))
    }

    /// A character without a file.
    fn new(ch: Character, library: &Library) -> (Open, Catalog) {
        let Loaded { settings, catalog, warnings } = library.load(&ch);
        let sheet = compute(&ch, &settings, &catalog);
        let flaws = Rules::new(&settings, &catalog).flaws(&ch);
        let o = Open {
            path: PathBuf::new(),
            ch,
            settings,
            sheet,
            changed: true,
            edits: 0,
            warnings,
            flaws,
            before_play: None,
            backed_up: false,
            place: None,
        };
        (o, catalog)
    }

    /// Works everything out again after the rules changed. Returns the game
    /// data for them.
    fn refit(&mut self, library: &Library) -> Catalog {
        let Loaded { settings, catalog, warnings } = library.load(&self.ch);
        self.sheet = compute(&self.ch, &settings, &catalog);
        self.flaws = Rules::new(&settings, &catalog).flaws(&self.ch);
        self.settings = settings;
        self.warnings = warnings;
        self.edits += 1;
        catalog
    }

    /// Takes over a newer version of the character.
    fn replace(&mut self, ch: Character, catalog: &Catalog) {
        self.ch = ch;
        self.edits += 1;
        self.sheet = compute(&self.ch, &self.settings, catalog);
        self.flaws = Rules::new(&self.settings, catalog).flaws(&self.ch);
    }

    /// What there is to spend.
    pub fn left(&self, c: Currency) -> Decimal {
        match (&self.sheet.budget, c) {
            (Some(b), Currency::Karma) => b.karma.into(),
            (Some(b), Currency::Nuyen) => b.nuyen,
            (None, c) => self.ch.balance(c),
        }
    }

    /// During creation more may be spent than there is, as long as it adds
    /// up in the end.
    pub fn can_pay(&self, c: Currency, cost: Decimal) -> bool {
        !self.ch.created() || cost <= self.ch.balance(c)
    }

    /// Changes the character and works the numbers out again.
    pub fn edit(&mut self, catalog: &Catalog, change: impl FnOnce(&mut Character)) {
        let before = self.ch.clone();
        change(&mut self.ch);
        if self.ch != before {
            self.changed = true;
            self.edits += 1;
            self.sheet = compute(&self.ch, &self.settings, catalog);
            self.flaws = Rules::new(&self.settings, catalog).flaws(&self.ch);
        }
    }

    /// Makes the character ready to be written.
    fn settle(&mut self, catalog: &Catalog) -> Result<(), chummer_data::Error> {
        let rules = Rules::new(&self.settings, catalog);
        // The file says what is left, for the roster and for Chummer.
        rules.note_budget(&mut self.ch);
        if let Some(mut old) = self.before_play.clone() {
            rules.note_budget(&mut old);
            let stem = self.path.file_stem().unwrap_or_default().to_string_lossy();
            let dir = self.path.parent().unwrap_or(Path::new(""));
            chummer_data::save_character(&free_name(dir, &format!("{stem} (Create Mode)")), &old, false)?;
            self.before_play = None;
        }
        Ok(())
    }

    pub fn save(&mut self, catalog: &Catalog) -> Result<(), chummer_data::Error> {
        self.settle(catalog)?;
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
    /// The street name and the rules.
    New([String; 2]),
    /// The id of a runner in the campaign.
    Seated(String),
    Close,
    Quit,
}

pub struct App {
    pub prefs: Prefs,
    /// Whether changed preferences are written to disk (not in tests).
    keep_prefs: bool,
    /// Where the player's own rules and packs are.
    home: Option<PathBuf>,
    pub library: Library,
    /// The game data with the custom data of the open character.
    pub catalog: Catalog,
    pub page: Page,
    pub open: Option<Open>,
    pub roster: Roster,
    pub sheet_ui: sheet::State,
    pub dice: DicePanel,
    data: browser::State,
    pub rules_ui: rules::State,
    error: Option<String>,
    asking: Option<Next>,
    newcomer: Option<Newcomer>,
    quitting: bool,
    pub campaign_ui: campaign::State,
    pub seat: Seat,
    pub print_ui: print::State,
    pub shelf: Shelf,
    pub books_ui: books::State,
}

fn read_library(home: Option<&Path>, prefs: &Prefs) -> Result<Library, String> {
    let data = chummer_data::find_data_dir()
        .ok_or("The game data is missing: put Chummer's data folder next to the program.")?;
    let library = Library::open(&data, home, &prefs.custom);
    let mut library = library.map_err(|e| format!("The game data did not load. {e}"))?;
    if !prefs.german {
        library.hide_german();
    }
    Ok(library)
}

impl App {
    pub fn new(ctx: &egui::Context, prefs: Prefs, keep_prefs: bool) -> App {
        theme::install_fonts(ctx);
        theme::apply(ctx, &prefs.theme.palette());
        let mut error = None;
        // Tests have theirs in the folder with the characters.
        let home = if keep_prefs { store::home() } else { prefs.folder.clone() };
        let library = read_library(home.as_deref(), &prefs).unwrap_or_else(|e| {
            error = Some(e);
            Library::default()
        });
        let again = ctx.clone();
        let shelf = Shelf::new(prefs.books.clone(), move || again.request_repaint());
        let mut roster = Roster::default();
        if let Some(dir) = &prefs.folder {
            roster.scan(dir, ctx);
        }
        App {
            prefs,
            keep_prefs,
            catalog: library.base().clone(),
            library,
            home,
            page: Page::Roster,
            open: None,
            roster,
            sheet_ui: Default::default(),
            dice: Default::default(),
            data: Default::default(),
            rules_ui: Default::default(),
            error,
            asking: None,
            newcomer: None,
            quitting: false,
            campaign_ui: Default::default(),
            seat: Seat::None,
            print_ui: print::State::default(),
            shelf,
            books_ui: books::State::default(),
        }
    }

    pub fn open_file(&mut self, path: &Path) {
        match Open::load(path, &self.library) {
            Ok(o) => self.show(o),
            Err(e) => self.error = Some(format!("That character did not open. {e}")),
        }
    }

    fn show(&mut self, (o, catalog): (Open, Catalog)) {
        self.catalog = catalog;
        self.sheet_ui = sheet::State::new(&o);
        // There is nothing to roll yet, and the room is needed.
        self.dice.shown = o.ch.created();
        self.open = Some(o);
        self.page = Page::Sheet;
    }

    fn create(&mut self, [name, preset]: [String; 2]) {
        match self.library.begin(&preset) {
            Ok(mut ch) => {
                ch.root.set("alias", name);
                self.show(Open::new(ch, &self.library));
            }
            Err(e) => self.error = Some(format!("No new character: {e}.")),
        }
    }

    /// The rules or the custom data may be different now.
    fn refit(&mut self) {
        let library = match (&self.open, &self.seat) {
            (Some(Open { place: Some(_), .. }), Seat::Play(p)) => &p.library,
            _ => &self.library,
        };
        self.catalog = match &mut self.open {
            Some(o) => o.refit(library),
            None => self.library.base().clone(),
        };
    }

    fn read_again(&mut self) {
        match read_library(self.home.as_deref(), &self.prefs) {
            Ok(l) => {
                self.library = l;
                if let Seat::Play(p) = &mut self.seat {
                    p.read_again(&self.library);
                }
                self.campaign_rules();
                self.refit();
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn rules_action(&mut self, a: rules::Action) {
        match a {
            rules::Action::Changed => {
                self.campaign_rules();
                self.refit();
            }
            rules::Action::Reload => {
                self.read_again();
                self.rules_ui.say("Everything was read again.".into(), false);
            }
            rules::Action::Use(id) => {
                let (Some(o), Some(r)) = (&mut self.open, self.library.rules(&id)) else { return };
                follow(&mut o.ch, r);
                o.changed = true;
                self.refit();
            }
            rules::Action::AddFolder => {
                let Some(dir) = rfd::FileDialog::new().pick_folder() else { return };
                let before = self.library.packs().len();
                if !self.prefs.custom.contains(&dir) {
                    self.prefs.custom.push(dir);
                    self.store_prefs();
                }
                self.read_again();
                let new = self.library.packs().len().saturating_sub(before);
                self.rules_ui.say(format!("The folder has {new} new packs of custom data."), false);
            }
        }
    }

    /// The gamemaster's rules may have changed.
    pub fn campaign_rules(&mut self) {
        if let Seat::Gm(g) = &mut self.seat {
            g.read_rules(&self.library);
        }
    }

    /// Opens a runner of the campaign, once unsaved changes to another
    /// character are dealt with.
    pub fn go_seated(&mut self, id: &str) {
        self.keep(true);
        match self.open.as_ref().is_some_and(|o| o.changed) {
            true => self.asking = Some(Next::Seated(id.into())),
            false => self.open_seated(id),
        }
    }

    fn open_seated(&mut self, id: &str) {
        self.keep(true);
        let (ch, path, place) = match self.seat.read(id) {
            Ok(r) => r,
            Err(e) => {
                self.error = Some(format!("That character did not open. {e}"));
                return;
            }
        };
        let library = match &self.seat {
            Seat::Play(p) => &p.library,
            _ => &self.library,
        };
        let (mut o, catalog) = Open::new(ch, library);
        (o.path, o.place, o.changed) = (path, Some(place), false);
        self.show((o, catalog));
    }

    fn seated(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.place.is_some())
    }

    /// Writes what changed in the campaign.
    pub fn keep(&mut self, now: bool) {
        let due = |at: &Place| now || at.due();
        if let Some(o) = self.open.as_mut().filter(|o| o.changed && o.place.as_ref().is_some_and(due)) {
            let result = o.settle(&self.catalog).map_err(|e| e.to_string()).and_then(|()| {
                let at = o.place.as_mut().expect("it has a place");
                self.seat.write(at, &o.ch)
            });
            o.changed = false;
            match result {
                Ok(None) => {}
                Ok(Some(n)) => {
                    o.replace(n.ch, &self.catalog);
                    if n.lost {
                        let text = "The gamemaster changed the same thing at that moment, so your last \
                                    change does not count.";
                        self.error = Some(text.into());
                    }
                }
                Err(e) => self.error = Some(format!("The change was not kept. {e}")),
            }
        }
        if let Seat::Gm(g) = &mut self.seat {
            if let Err(e) = g.keep(now) {
                self.error = Some(format!("The campaign was not saved. {e}"));
            }
        }
    }

    /// Takes over what happened in the campaign since the last frame.
    fn catch_up(&mut self) {
        let refit = match &mut self.seat {
            Seat::None => return,
            Seat::Gm(g) => {
                g.refresh(&self.library);
                false
            }
            Seat::Play(p) => p.refresh(&self.library),
        };
        let place = self.open.as_ref().and_then(|o| o.place.as_ref());
        match place.map(|at| (self.seat.moved(at), at.id.clone())) {
            None => {}
            Some((None, _)) => {
                self.shut();
                self.error = Some("The character that was open is no longer in the campaign.".into());
            }
            // Changes made here are put together with theirs when written.
            Some((Some(true), _)) if self.open.as_ref().is_some_and(|o| o.changed) => self.keep(true),
            Some((Some(true), id)) => {
                if let (Ok((ch, path, place)), Some(o)) = (self.seat.read(&id), &mut self.open) {
                    let other = ch.root.text("settings") != o.ch.root.text("settings");
                    o.replace(ch, &self.catalog);
                    (o.path, o.place) = (path, Some(place));
                    if other {
                        self.refit();
                    }
                }
            }
            Some((Some(false), _)) => {}
        }
        if refit && self.seated() {
            self.refit();
        }
    }

    /// Closes the character.
    fn shut(&mut self) {
        self.open = None;
        self.catalog = self.library.base().clone();
        if self.page == Page::Sheet {
            self.page = if matches!(self.seat, Seat::None) { Page::Roster } else { Page::Campaign };
        }
    }

    /// Leaves the campaign, if one is open.
    pub fn leave(&mut self) {
        self.keep(true);
        if self.seated() {
            self.shut();
        }
        self.seat = Seat::None;
        self.dice.open = true;
        self.campaign_ui = campaign::State::default();
    }

    pub fn fail(&mut self, e: String) {
        self.error = Some(e);
    }

    pub fn home(&self) -> Option<PathBuf> {
        self.home.clone()
    }

    /// Shows the rolls made here to the others.
    fn share_rolls(&mut self) {
        let news = std::mem::take(&mut self.dice.news);
        let name = self.open.as_ref().map(|o| o.ch.display_name().to_string());
        for (what, r) in news {
            match &self.seat {
                Seat::None => {}
                Seat::Gm(g) => {
                    let who = name.as_deref().unwrap_or("Gamemaster");
                    lock(&g.table).roll(Rolled::new(who, &what, &r));
                }
                Seat::Play(p) => {
                    let player = lock(&p.game).player.clone();
                    if let Some(s) = &p.session {
                        s.rolled(Rolled::new(name.as_deref().unwrap_or(&player), &what, &r));
                    }
                }
            }
        }
    }

    /// Returns whether it was saved.
    fn save(&mut self) -> bool {
        if self.seated() {
            self.keep(true);
            return true;
        }
        let Some(o) = &mut self.open else { return true };
        if o.path.as_os_str().is_empty() {
            let name = o.ch.display_name();
            let path = match &self.prefs.folder {
                Some(dir) => Some(free_name(dir, name)),
                None => rfd::FileDialog::new()
                    .add_filter("Chummer character", &["chum5"])
                    .set_file_name(format!("{name}.chum5"))
                    .save_file(),
            };
            let Some(path) = path else { return false };
            o.path = path;
        }
        match o.save(&self.catalog) {
            Ok(()) => true,
            Err(e) => {
                self.error = Some(format!("The character was not saved. {e}"));
                false
            }
        }
    }

    fn go(&mut self, next: Next, ctx: &egui::Context) {
        self.keep(true);
        if self.open.as_ref().is_some_and(|o| o.changed) {
            self.asking = Some(next);
            return;
        }
        match next {
            Next::Open(path) => self.open_file(&path),
            Next::New(how) => self.create(how),
            Next::Seated(id) => self.open_seated(&id),
            Next::Close => {
                self.page = Page::Sheet;
                self.shut();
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
                tab(ui, Page::Campaign, "Campaign");
                tab(ui, Page::Rules, "Rules");
                tab(ui, Page::Data, "Data");
                tab(ui, Page::Books, "Library");

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let before = self.prefs.clone();
                    ui.menu_button("Display", |ui| {
                        for t in ThemeId::ALL {
                            ui.radio_value(&mut self.prefs.theme, t, t.label());
                        }
                        ui.separator();
                        ui.checkbox(&mut self.prefs.scanlines, "Scanlines");
                        ui.checkbox(&mut self.prefs.motion, "Moving backgrounds");
                        ui.separator();
                        ui.checkbox(&mut self.prefs.german, "German-only sources").on_hover_text(
                            "Offer what is from books that only came out in German. What a character already has stays either way",
                        );
                    });
                    if self.prefs.german != before.german {
                        self.read_again();
                    }
                    if self.prefs != before {
                        theme::apply(ctx, &self.prefs.theme.palette());
                        self.store_prefs();
                    }
                    ui.toggle_value(&mut self.dice.shown, "Dice");
                    if let Some(o) = &self.open {
                        let (changed, seated) = (o.changed, o.place.is_some());
                        if ui.button("Close").clicked() {
                            self.go(Next::Close, ctx);
                        }
                        if ui.button("Print").on_hover_text("Print or export this character").clicked() {
                            self.print_ui.ask(print::Who::One);
                        }
                        let text = if changed { "Save" } else { "Saved" };
                        if seated {
                            ui.label(RichText::new("Saves itself").color(p.dim));
                        } else if ui.add_enabled(changed, egui::Button::new(text)).clicked() {
                            self.save();
                        }
                    }
                });
            });
        });
    }

    /// Whether this is the real program and not a test.
    pub fn for_real(&self) -> bool {
        self.keep_prefs
    }

    pub fn show_books(&mut self) {
        self.sheet_ui.close_windows();
        self.page = Page::Books;
    }

    pub fn store_prefs(&mut self) {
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
        if let Some(n) = &mut self.newcomer {
            let (stays, how) = n.show(ctx, &self.prefs.theme.palette(), self.library.base());
            if !stays {
                self.newcomer = None;
            }
            if let Some(how) = how {
                self.go(Next::New(how), ctx);
            }
            return;
        }
        let Some(next) = self.asking.clone() else {
            print::show(ctx, &self.prefs.theme.palette(), self);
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
        self.catch_up();
        if ctx.input(|i| i.viewport().close_requested()) {
            self.keep(true);
        }
        let changed = self.open.as_ref().is_some_and(|o| o.changed);
        if changed && !self.quitting && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.asking = Some(Next::Quit);
        } else if self.rules_ui.unsaved() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.quitting = false;
            self.page = Page::Rules;
            self.error = Some("Save or discard the changes to these rules first.".into());
        }
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::S))) {
            self.save();
        }
        books::hand_out(ctx, &self.shelf);
        self.top_bar(ctx, &p);
        if self.dice.shown {
            let rolls = match &self.seat {
                Seat::None => None,
                Seat::Gm(g) => Some(lock(&g.table).rolls.clone()),
                Seat::Play(g) => {
                    let g = lock(&g.game);
                    Some(g.view.as_ref().map_or(Vec::new(), |v| v.rolls.clone()))
                }
            };
            self.dice.show(ctx, &p, self.open.as_mut(), &self.catalog, rolls.as_deref());
        }
        self.share_rolls();
        let frame = egui::Frame::new().fill(p.bg).inner_margin(egui::Margin::symmetric(16, 12));
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| match self.page {
            Page::Roster => {
                let folder = self.prefs.folder.clone();
                match self.roster.show(ui, &p, folder.as_deref(), self.prefs.motion) {
                    Some(crate::roster::Action::Open(path)) => self.go(Next::Open(path), ctx),
                    Some(crate::roster::Action::New) => self.newcomer = Some(Newcomer::default()),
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
            Page::Campaign => campaign::show(ui, &p, self),
            Page::Rules => {
                // In a campaign the gamemaster chooses the rules for all.
                let open = self.open.as_ref().filter(|o| o.place.is_none());
                let a = self.rules_ui.show(ui, &p, &mut self.library, open);
                if let Some(a) = a {
                    self.rules_action(a);
                }
            }
            Page::Data => browser::show(ui, &p, &mut self.data, &self.catalog),
            Page::Books => books::show(ui, &p, self),
        });
        self.reading(ctx, &p);
        self.dialogs(ctx);
        self.keep(false);
        if !matches!(self.seat, Seat::None) {
            // Also when nobody touches this computer.
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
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
