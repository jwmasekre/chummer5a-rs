//! The player's own rulebooks: the page where they are chosen, and what
//! they say about something wherever that is shown.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use chummer_books::{offset_of, page_number, search, Answer, Book, Books, Found, Question, Shelf, Signs};
use chummer_core::catalog::Catalog;
use chummer_core::dom::Element;
use chummer_core::passage::Passage;
use eframe::egui::{self, Id, RichText, Ui};

use crate::app::App;
use crate::seat::Task;
use crate::theme::{heading, strong, Palette};
use crate::widgets::card;

// ---- what a book says ----

/// What a widget wants, picked up by the window at the end of the frame.
#[derive(Clone)]
pub enum Wish {
    /// Show what the book says about this in a window.
    Read(String, Question),
    /// Open the book at a page.
    Open(String, i32),
    /// Show the page with the books.
    Books,
}

fn wish(ui: &Ui, w: Wish) {
    ui.data_mut(|d| d.insert_temp(Id::new("wish"), Some(w)));
}

/// Makes the books known to everything drawn after this.
pub fn hand_out(ctx: &egui::Context, shelf: &Shelf) {
    ctx.data_mut(|d| d.insert_temp(Id::new("shelf"), shelf.clone()));
}

fn shelf(ui: &Ui) -> Option<Shelf> {
    ui.data(|d| d.get_temp(Id::new("shelf")))
}

/// Where something in the game data or in a character is described.
fn question(e: &Element) -> Option<Question> {
    let page = page_number(e.text("page"))?;
    let mut names = vec![e.text("nameonpage").to_string(), e.text("name").to_string()];
    names.retain(|n| !n.is_empty());
    (!names.is_empty()).then(|| Question { source: e.text("source").into(), page, names })
}

/// What the player's own book says about something.
pub fn passage(ui: &mut Ui, p: &Palette, e: &Element) {
    if let Some(q) = question(e) {
        answer(ui, p, &q);
    }
}

fn answer(ui: &mut Ui, p: &Palette, q: &Question) {
    let Some(shelf) = shelf(ui) else { return };
    ui.add_space(6.0);
    let dim = |t: String| RichText::new(t).color(p.dim);
    let open = |ui: &mut Ui| {
        if ui.button(format!("Open the book at page {}", q.page)).clicked() {
            wish(ui, Wish::Open(q.source.clone(), q.page));
        }
    };
    match shelf.look_up(q) {
        Answer::NoBook => {
            ui.horizontal_wrapped(|ui| {
                ui.label(dim("To read about it here, add your copy of the book.".into()));
                if ui.link("Choose your books").clicked() {
                    wish(ui, Wish::Books);
                }
            });
        }
        Answer::Wait => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(dim("Looking it up…".into()));
            });
        }
        Answer::Found(t) => {
            text(ui, p, &t);
            ui.add_space(4.0);
            open(ui);
        }
        Answer::NotFound => {
            ui.label(dim(format!("It was not found by its name on page {}.", q.page)));
            open(ui);
        }
        Answer::Broken(e) => {
            ui.label(dim(format!("Your copy of this book did not open. {e}")));
        }
    }
}

fn text(ui: &mut Ui, p: &Palette, t: &Passage) {
    for x in &t.paragraphs {
        // Lines in capitals are costs and small headings.
        let caps = !x.chars().any(char::is_lowercase);
        let x = RichText::new(x);
        ui.label(if caps { x.font(strong(15.0)).color(p.warm) } else { x });
        ui.add_space(3.0);
    }
    if t.cut {
        ui.label(RichText::new("There may be more in the book.").small().color(p.dim));
    }
}

/// What something does, in plain words.
pub fn effects(ui: &mut Ui, p: &Palette, catalog: &Catalog, data: &Element) {
    let all = chummer_core::effects::effects(catalog, data);
    for l in &all.lines {
        ui.label(l);
    }
    let dim = |ui: &mut Ui, t: &str| ui.label(RichText::new(t).color(p.dim));
    let other = ["naturalweapons", "addweapon", "costdiscount"].iter().any(|n| data.child(n).is_some());
    if all.more || other && all.lines.is_empty() {
        dim(
            ui,
            match all.lines.is_empty() {
                true => "It has effects that are not put into words here.",
                false => "It does more than is listed here.",
            },
        );
    } else if all.lines.is_empty() && data.name == "quality" {
        dim(ui, "It changes no numbers on the sheet. What it does is in the book.");
    }
}

/// Whether something has a page to look at.
pub fn known(e: &Element) -> bool {
    question(e).is_some()
}

/// Shows what the book says about something in a window.
pub fn read(ui: &Ui, e: &Element) {
    if let Some(q) = question(e) {
        wish(ui, Wish::Read(e.text("name").into(), q));
    }
}

/// A name that shows what the book says when clicked.
pub fn name(ui: &mut Ui, text: RichText, e: &Element) -> egui::Response {
    if !known(e) {
        return ui.label(text);
    }
    let r = ui.add(egui::Label::new(text).sense(egui::Sense::click()));
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
    if r.clicked() {
        read(ui, e);
    }
    r
}

// ---- the page and the window ----

/// How far a search is.
#[derive(Default)]
struct Progress {
    done: AtomicUsize,
    all: AtomicUsize,
    stop: AtomicBool,
}

#[derive(Default)]
pub struct State {
    reading: Option<(String, Question)>,
    looking: Option<(Task<Found>, Arc<Progress>)>,
    #[allow(clippy::type_complexity)]
    /// Finding out where page 1 is in a file chosen by hand.
    measuring: Option<(String, PathBuf, Task<Result<i32, String>>)>,
    others: Vec<(PathBuf, String)>,
    said: Option<(String, bool)>,
    /// Also the books that are not here.
    missing: bool,
}

impl App {
    /// Takes other books into use.
    pub fn set_books(&mut self, ctx: &egui::Context, books: Books) {
        let ctx = ctx.clone();
        self.shelf = Shelf::new(books.clone(), move || ctx.request_repaint());
        self.prefs.books = books;
        self.store_prefs();
    }

    /// Looks through a folder for books.
    pub fn look_for_books(&mut self, ctx: &egui::Context, dir: &Path) {
        let (signs, dir) = (Signs::new(&self.catalog), dir.to_path_buf());
        let progress = Arc::new(Progress::default());
        let (theirs, again) = (progress.clone(), ctx.clone());
        self.prefs.books_folder = Some(dir.clone());
        let task = Task::start(ctx, move || {
            search(&signs, &dir, |done, all| {
                theirs.done.store(done, Ordering::Relaxed);
                theirs.all.store(all, Ordering::Relaxed);
                again.request_repaint();
                !theirs.stop.load(Ordering::Relaxed)
            })
        });
        self.books_ui.said = None;
        self.books_ui.looking = Some((task, progress));
    }

    fn finish_looking(&mut self, ctx: &egui::Context) {
        if let Some(found) = self.books_ui.looking.as_ref().and_then(|l| l.0.done().ok()) {
            self.books_ui.looking = None;
            let found = found.unwrap_or_default();
            let n = found.books.len();
            let mut books = self.prefs.books.clone();
            for (code, book) in found.books {
                if !books.get(&code).is_some_and(|b| b.by_hand) {
                    books.insert(code, book);
                }
            }
            self.set_books(ctx, books);
            let what = if n == 1 { "1 book".into() } else { format!("{n} books") };
            self.books_ui.said = Some((format!("Found {what}."), n == 0));
            self.books_ui.others = found.others;
        }
        if let Some(offset) = self.books_ui.measuring.as_ref().and_then(|m| m.2.done().ok()) {
            let (code, path, _) = self.books_ui.measuring.take().expect("just there");
            match offset.unwrap_or_else(|| Err("The file could not be read.".into())) {
                Ok(offset) => {
                    let mut books = self.prefs.books.clone();
                    books.insert(code, Book { path, offset, by_hand: true });
                    self.set_books(ctx, books);
                }
                Err(e) => self.books_ui.said = Some((format!("{} did not open. {e}", path.display()), true)),
            }
        }
    }

    fn open_book(&self, code: &str, page: i32) -> Result<(), String> {
        let book = self.prefs.books.get(code).ok_or("This book is not here.")?;
        if !book.path.is_file() {
            return Err(format!("{} is not there any more.", book.path.display()));
        }
        // Only browsers can be told the page, and only through a web page:
        // the system drops it from an address it opens.
        let dir = self.home().ok_or("There is no folder for this.")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let to = dir.join("open book.html");
        let address = format!("{}#page={}", address(&book.path), (page + book.offset).max(1));
        let html = format!(
            "<!DOCTYPE html><meta charset=\"utf-8\"><title>Opening the book</title>\
             <meta http-equiv=\"refresh\" content=\"0;url={address}\"><a href=\"{address}\">Open the book</a>\n"
        );
        std::fs::write(&to, html).map_err(|e| e.to_string())?;
        if self.for_real() {
            open::that_detached(&to).map_err(|e| format!("No browser opened. {e}"))?;
        }
        Ok(())
    }

    /// What widgets asked for, and the window with a passage.
    pub fn reading(&mut self, ctx: &egui::Context, p: &Palette) {
        self.finish_looking(ctx);
        match ctx.data_mut(|d| d.remove_temp::<Option<Wish>>(Id::new("wish")).flatten()) {
            Some(Wish::Read(name, q)) => self.books_ui.reading = Some((name, q)),
            Some(Wish::Open(code, page)) => {
                if let Err(e) = self.open_book(&code, page) {
                    self.fail(e);
                }
            }
            Some(Wish::Books) => {
                self.books_ui.reading = None;
                self.show_books();
            }
            None => {}
        }
        let Some((name, q)) = &self.books_ui.reading else { return };
        let screen = ctx.screen_rect().size();
        let book = book_name(&self.catalog, &q.source);
        let shown = egui::Modal::new("reading".into()).show(ctx, |ui| {
            ui.set_width((screen.x - 80.0).min(620.0));
            ui.label(RichText::new(name).font(heading(20.0)).color(p.primary));
            ui.label(RichText::new(format!("{book}, page {}", q.page)).color(p.dim));
            ui.separator();
            let height = (screen.y - 260.0).clamp(160.0, 560.0);
            egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                answer(ui, p, q);
            });
            ui.add_space(8.0);
            ui.button("Done").clicked()
        });
        if shown.inner || shown.should_close() {
            self.books_ui.reading = None;
        }
    }
}

fn book_name<'a>(catalog: &'a Catalog, code: &'a str) -> &'a str {
    catalog.list("books", "books").find(|b| b.text("code") == code).map_or(code, |b| b.text("name"))
}

/// The address of a file for a browser.
fn address(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    // Windows writes long paths as \\?\C:\...
    let text = text.strip_prefix("//?/").unwrap_or(&text);
    let mut out = String::from(match text {
        t if t.starts_with("//") => "file:",
        t if t.starts_with('/') => "file://",
        _ => "file:///",
    });
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b':' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(b));
            }
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn show(ui: &mut Ui, p: &Palette, app: &mut App) {
    let ctx = ui.ctx().clone();
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        card(ui, p, "My books", |ui| {
            ui.label(
                "Chummer's data has no descriptions, only page references. With your own rulebooks as PDF files, \
                 their text is shown next to qualities, spells, gear and the rest. It stays on this computer.",
            );
            ui.add_space(6.0);
            if let Some((_, progress)) = &app.books_ui.looking {
                let (done, all) =
                    (progress.done.load(Ordering::Relaxed), progress.all.load(Ordering::Relaxed));
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("Looking through your files: {done} of {all}"));
                    if ui.button("Stop").clicked() {
                        progress.stop.store(true, Ordering::Relaxed);
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    if ui.button("Choose the folder with my books…").clicked() {
                        let mut dialog = rfd::FileDialog::new();
                        if let Some(d) = &app.prefs.books_folder {
                            dialog = dialog.set_directory(d);
                        }
                        if let Some(dir) = dialog.pick_folder() {
                            app.look_for_books(&ctx, &dir);
                        }
                    }
                    if let Some(dir) = app.prefs.books_folder.clone() {
                        if ui.button("Look again").on_hover_text(dir.display().to_string()).clicked() {
                            app.look_for_books(&ctx, &dir);
                        }
                    }
                });
            }
            if let Some((t, bad)) = &app.books_ui.said {
                ui.label(RichText::new(t).color(if *bad { p.warm } else { p.accent }));
            }
        });
        list(ui, p, app);
        if !app.books_ui.others.is_empty() {
            card(ui, p, "Other files in the folder", |ui| {
                ui.label(RichText::new("If one of these is a book, choose it for that book above.").color(p.dim));
                for (path, why) in &app.books_ui.others {
                    let name = path.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(name).on_hover_text(path.display().to_string());
                        ui.label(RichText::new(why).small().color(p.dim));
                    });
                }
            });
        }
    });
}

fn list(ui: &mut Ui, p: &Palette, app: &mut App) {
    let ctx = ui.ctx().clone();
    let mut books = app.prefs.books.clone();
    let mut all: Vec<(String, String)> = app
        .catalog
        .list("books", "books")
        .filter(|b| b.child("hide").is_none() || books.contains_key(b.text("code")))
        .map(|b| (b.text("code").to_string(), b.text("name").to_string()))
        .collect();
    all.sort_by(|a, b| a.1.cmp(&b.1));
    let here = all.iter().filter(|b| books.contains_key(&b.0)).count();
    let mut pick = None;
    card(ui, p, "Books", |ui| {
        ui.horizontal(|ui| {
            ui.label(format!("{here} of {} are here.", all.len()));
            ui.checkbox(&mut app.books_ui.missing, "Also show the ones that are not");
        });
        let shown = all.iter().filter(|b| app.books_ui.missing || books.contains_key(&b.0));
        let shown: Vec<_> = shown.cloned().collect();
        egui::Grid::new("books").num_columns(4).spacing([18.0, 6.0]).striped(true).show(ui, |ui| {
            for (code, name) in shown {
                ui.label(RichText::new(&name).font(strong(16.0)));
                match books.get_mut(&code) {
                    Some(b) => {
                        let file = b.path.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string());
                        let short: String = file.chars().take(48).collect();
                        let dots = if short.len() < file.len() { "…" } else { "" };
                        ui.label(RichText::new(format!("{short}{dots}")).color(p.dim))
                            .on_hover_text(b.path.display().to_string());
                        // Counted the way people see it: where page 1 is.
                        let mut first = b.offset + 1;
                        let r = ui.add(egui::DragValue::new(&mut first).range(-40..=60).prefix("book page 1 is PDF page "));
                        let r = r.on_hover_text(
                            "Which page of the file is page 1 of the book. Change it when the wrong pages are shown",
                        );
                        if r.changed() {
                            (b.offset, b.by_hand) = (first - 1, true);
                        }
                    }
                    None => {
                        ui.label(RichText::new("Not here").color(p.dim));
                        ui.label("");
                    }
                }
                ui.horizontal(|ui| {
                    let text = format!("Choose the file of {name}");
                    if crate::sheet::named(ui, "File…", text, app.books_ui.measuring.is_none()).clicked() {
                        pick = Some(code.clone());
                    }
                    if books.contains_key(&code)
                        && crate::sheet::little(ui, "x", format!("Remove {name}"), true)
                            .on_hover_text("Do not use this file. It is not deleted")
                            .clicked()
                    {
                        books.remove(&code);
                    }
                });
                ui.end_row();
            }
        });
    });
    if books != app.prefs.books {
        app.set_books(&ctx, books);
    }
    if let Some(code) = pick {
        if let Some(path) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file() {
            let (signs, file) = (Signs::new(&app.catalog), path.clone());
            let task = Task::start(&ctx, move || offset_of(&signs, &file));
            app.books_ui.measuring = Some((code, path, task));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(address(Path::new("/a b/Run & Gun#1.pdf")), "file:///a%20b/Run%20%26%20Gun%231.pdf");
        assert_eq!(address(Path::new("C:\\Books\\Sch\u{f6}n.pdf")), "file:///C:/Books/Sch%C3%B6n.pdf");
        assert_eq!(address(Path::new("\\\\nas\\rp\\a.pdf")), "file://nas/rp/a.pdf");
    }
}
