//! The windows for qualities, adept powers, initiation and foci.

use std::collections::HashSet;

use chummer_core::bonus::Choice;
use chummer_core::catalog::Catalog;
use chummer_core::character::{Character, Currency};
use chummer_core::dom::Element;
use chummer_core::engine::compute;
use chummer_core::items;
use chummer_core::shop::{Receipt, Rules};
use chummer_core::traits::{points_each, Lesson, Path};
use eframe::egui::{self, RichText, Ui};
use rust_decimal::Decimal;

use crate::app::Open;
use crate::books;
use crate::market::changes;
use crate::sheet::{money, Notice};
use crate::theme::{heading, mono, strong, Palette};
use crate::widgets::nothing;

/// What can be picked from a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Quality,
    Power,
    Lesson(Lesson),
}

impl Pick {
    fn list(self) -> (&'static str, &'static str) {
        match self {
            Pick::Quality => ("qualities", "qualities"),
            Pick::Power => ("powers", "powers"),
            Pick::Lesson(l) => l.list(),
        }
    }

    fn title(self) -> &'static str {
        match self {
            Pick::Quality => "WHO YOU ARE",
            Pick::Power => "ADEPT POWERS",
            Pick::Lesson(Lesson::Metamagic) => "METAMAGICS",
            Pick::Lesson(Lesson::Echo) => "ECHOES",
            Pick::Lesson(Lesson::Art) => "ARTS",
            Pick::Lesson(Lesson::Enhancement) => "ENHANCEMENTS",
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Pick::Quality => "Quality",
            Pick::Power => "Power",
            Pick::Lesson(Lesson::Echo) => "Echo",
            Pick::Lesson(Lesson::Enhancement) => "Enhancement",
            Pick::Lesson(_) => "Metamagic",
        }
    }
}

/// Shows questions and takes the answers. Later questions can depend on the
/// earlier ones, so they come up one after the other.
pub fn ask(ui: &mut Ui, p: &Palette, questions: &[Choice], answers: &mut Vec<String>) {
    answers.resize(questions.len(), String::new());
    for (i, q) in questions.iter().enumerate() {
        let before = answers[i].clone();
        ui.horizontal(|ui| {
            let l = ui.label(RichText::new(&q.question).color(p.accent));
            if !q.options.is_empty() {
                let shown = if answers[i].is_empty() { "Choose" } else { &answers[i] };
                let r = egui::ComboBox::from_id_salt(("answer", i))
                    .selected_text(shown.to_string())
                    .width(280.0)
                    .height(380.0)
                    .show_ui(ui, |ui| {
                        for x in &q.options {
                            ui.selectable_value(&mut answers[i], x.clone(), x);
                        }
                    });
                let label = q.question.clone();
                r.response
                    .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, &label));
            }
            if q.free {
                ui.add(egui::TextEdit::singleline(&mut answers[i]).desired_width(280.0)).labelled_by(l.id);
            }
        });
        // What comes after may be another question now.
        if answers[i] != before && !q.free {
            answers.truncate(i + 1);
            break;
        }
        if answers[i].trim().is_empty() {
            break;
        }
    }
}

pub fn answered(questions: &[Choice], answers: &[String]) -> bool {
    questions.len() == answers.len() && answers.iter().all(|a| !a.trim().is_empty())
}

pub type Asked = (String, Vec<Choice>);

/// The questions something has, worked out again only when an answer or the
/// character changed.
pub fn questions(kept: &mut Option<Asked>, key: String, find: impl FnOnce() -> Vec<Choice>) -> &[Choice] {
    if kept.as_ref().is_none_or(|(k, _)| *k != key) {
        *kept = Some((key, find()));
    }
    &kept.as_ref().expect("just made").1
}

pub struct Picker {
    pick: Pick,
    search: String,
    category: &'static str,
    selected: String,
    answers: Vec<String>,
    asked: Option<Asked>,
    rating: i32,
    free: bool,
    lenient: bool,
    everything: bool,
    unfit: (String, HashSet<String>),
    quote: Option<(String, Result<Receipt, String>, Vec<String>)>,
    problem: String,
    done: String,
}

impl Picker {
    pub fn new(pick: Pick) -> Picker {
        Picker {
            pick,
            search: String::new(),
            category: "",
            selected: String::new(),
            answers: Vec::new(),
            asked: None,
            rating: 1,
            free: false,
            lenient: false,
            everything: false,
            unfit: Default::default(),
            quote: None,
            problem: String::new(),
            done: String::new(),
        }
    }

    /// Shows the window. Returns whether it stays open.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        o: &mut Open,
        catalog: &Catalog,
        notice: &mut Option<Notice>,
    ) -> bool {
        let mut open = true;
        let screen = ctx.screen_rect().size();
        let shown = egui::Modal::new("picker".into()).show(ctx, |ui| {
            ui.set_width((screen.x - 80.0).min(1060.0));
            ui.set_height((screen.y - 110.0).clamp(300.0, 700.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new(self.pick.title()).font(heading(20.0)).color(p.primary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Done").clicked() {
                        open = false;
                    }
                    let left = match o.sheet.power_points.filter(|_| self.pick == Pick::Power) {
                        Some((used, all)) => format!("{} power points left", (all - used).normalize()),
                        None => format!("{} karma", o.left(Currency::Karma).normalize()),
                    };
                    ui.label(RichText::new(left).font(mono(18.0)).color(p.warm));
                });
            });
            ui.separator();
            let height = ui.available_height();
            ui.horizontal_top(|ui| {
                let width = ui.available_width();
                ui.allocate_ui(egui::vec2(width * 0.42, height), |ui| {
                    ui.vertical(|ui| self.list(ui, p, o, catalog));
                });
                ui.separator();
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical().id_salt("offer").auto_shrink(false).show(ui, |ui| {
                        self.offer(ui, p, o, catalog, notice);
                    });
                });
            });
        });
        open && !shown.should_close()
    }

    fn list(&mut self, ui: &mut Ui, p: &Palette, o: &Open, catalog: &Catalog) {
        let (doc, list) = self.pick.list();
        let key = o.edits.to_string();
        if self.unfit.0 != key {
            let rules = Rules::new(&o.settings, catalog);
            let mut bad = HashSet::new();
            for e in catalog.list(doc, list) {
                if !rules.problems(&o.ch, e, None, "").is_empty() {
                    bad.insert(e.text("id").to_string());
                }
            }
            self.unfit = (key, bad);
        }
        ui.horizontal(|ui| {
            let l = ui.label("Find");
            ui.add(egui::TextEdit::singleline(&mut self.search).desired_width(190.0)).labelled_by(l.id);
            if self.pick == Pick::Quality {
                for (c, name) in [("", "All"), ("Positive", "Positive"), ("Negative", "Negative")] {
                    ui.selectable_value(&mut self.category, c, name);
                }
            }
        });
        ui.checkbox(&mut self.everything, "Also show what is not allowed")
            .on_hover_text("What the books do not let this character have");
        let words = self.search.to_lowercase();
        let found: Vec<&Element> = catalog
            .list(doc, list)
            .filter(|e| e.child("hide").is_none())
            .filter(|e| self.category.is_empty() || e.text("category") == self.category)
            .filter(|e| self.everything || !self.unfit.1.contains(e.text("id")))
            .filter(|e| {
                let text = e.text("name").to_lowercase();
                words.split_whitespace().all(|w| text.contains(w))
            })
            .collect();
        if found.is_empty() {
            nothing(ui, p, "Nothing here fits.");
        }
        let rules = Rules::new(&o.settings, catalog);
        let height = ui.text_style_height(&egui::TextStyle::Button) + 8.0;
        egui::ScrollArea::vertical().id_salt("list").auto_shrink(false).show_rows(
            ui,
            height,
            found.len(),
            |ui, rows| {
                for e in &found[rows] {
                    ui.horizontal(|ui| {
                        let id = e.text("id");
                        let mut name = RichText::new(e.text("name"));
                        if self.unfit.1.contains(id) {
                            name = name.color(p.dim);
                        }
                        if ui.selectable_label(self.selected == id, name).clicked() {
                            *self = Picker {
                                selected: id.to_string(),
                                search: std::mem::take(&mut self.search),
                                category: self.category,
                                everything: self.everything,
                                unfit: std::mem::take(&mut self.unfit),
                                ..Picker::new(self.pick)
                            };
                        }
                        let note = match self.pick {
                            Pick::Quality if e.text("category") == "Negative" => "negative".into(),
                            Pick::Quality => format!("{} karma", rules.quality_cost(&o.ch, e)),
                            Pick::Power => format!("{} points", e.text("points")),
                            Pick::Lesson(_) => e.text("source").to_string(),
                        };
                        ui.label(RichText::new(note).small().color(p.dim));
                    });
                }
            },
        );
    }

    fn take(
        &self,
        rules: &Rules,
        ch: &mut Character,
        data: &Element,
        choice: &str,
        date: &str,
    ) -> Result<Receipt, String> {
        match self.pick {
            Pick::Quality => rules.add_quality(ch, data, choice, self.free, date),
            Pick::Power => rules.add_power(ch, data, choice, self.rating),
            Pick::Lesson(l) => rules.learn(ch, l, data, choice, date),
        }
    }

    fn offer(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        o: &mut Open,
        catalog: &Catalog,
        notice: &mut Option<Notice>,
    ) {
        let (doc, list) = self.pick.list();
        let Some(data) = catalog.by_id(doc, list, &self.selected) else {
            nothing(ui, p, "Pick something to see what it takes.");
            return;
        };
        let name = data.text("name");
        ui.label(RichText::new(name).font(strong(22.0)).color(p.accent));
        let book = catalog.list("books", "books").find(|b| b.text("code") == data.text("source"));
        let book = book.map_or(data.text("source"), |b| b.text("name"));
        let kind =
            if self.pick == Pick::Quality { format!("{}, ", data.text("category")) } else { String::new() };
        ui.label(RichText::new(format!("{kind}{book} {}", data.text("page"))).color(p.dim));
        books::effects(ui, p, catalog, data);
        if self.pick == Pick::Power {
            let each = points_each(data).normalize();
            let per = if data.flag("levels") { " for each level" } else { "" };
            ui.label(format!("{each} power points{per}"));
            if data.flag("levels") {
                ui.horizontal(|ui| {
                    let l = ui.label("Levels");
                    let top = o.sheet.total("MAG").max(1);
                    ui.add(egui::Slider::new(&mut self.rating, 1..=top)).labelled_by(l.id);
                });
            } else {
                self.rating = 1;
            }
        }
        ui.add_space(6.0);
        let settings = o.settings.clone();
        let rules = Rules { lenient: self.lenient, ..Rules::new(&settings, catalog) };
        let kind = self.pick.kind();
        let key = format!("{} {} {:?}", o.edits, self.selected, self.answers);
        let choice = self.answers.join("\n");
        let asked = questions(&mut self.asked, key, || rules.questions(&o.ch, data, kind, &choice)).to_vec();
        ask(ui, p, &asked, &mut self.answers);
        let ready = answered(&asked, &self.answers);
        let choice = self.answers.join("\n");
        if self.pick == Pick::Quality {
            ui.checkbox(&mut self.free, "Free")
                .on_hover_text("Given by the gamemaster: no karma, not logged");
        }

        let key =
            format!("{} {} {choice} {} {} {}", o.edits, self.selected, self.rating, self.free, self.lenient);
        if self.quote.as_ref().is_none_or(|q| q.0 != key) {
            let mut copy = o.ch.clone();
            copy.root.set("karma", 1_000_000);
            let receipt = self.take(&rules, &mut copy, data, &choice, "");
            let changes = changes(&o.sheet, &compute(&copy, &settings, catalog));
            self.quote = Some((key, receipt, changes));
        }
        let (_, receipt, changes) = self.quote.as_ref().expect("just made");
        ui.add_space(8.0);
        let mut can = ready;
        match receipt {
            Ok(r) => {
                // Negative qualities give karma, but not in play.
                let short = r.cost > o.left(Currency::Karma).max(Decimal::ZERO);
                can &= o.can_pay(Currency::Karma, r.cost);
                if self.pick != Pick::Power {
                    let color = if short { p.danger } else { p.warm };
                    let text = format!("{} karma", r.cost.normalize());
                    ui.label(RichText::new(text).font(mono(28.0)).color(color));
                    if short {
                        let there = o.left(Currency::Karma).max(Decimal::ZERO);
                        ui.label(
                            RichText::new(format!("{} short", (r.cost - there).normalize())).color(p.danger),
                        );
                    }
                }
                for c in changes {
                    ui.label(RichText::new(c).color(p.accent));
                }
                for w in &r.warnings {
                    ui.label(RichText::new(w).color(p.warm));
                }
                if ready {
                    for m in &r.missing {
                        ui.label(RichText::new(format!("Not applied yet: {m}")).color(p.warm));
                    }
                }
            }
            Err(e) => {
                can = false;
                ui.label(RichText::new(e).color(p.danger));
            }
        }
        if receipt.is_err() || self.lenient {
            ui.checkbox(&mut self.lenient, "The gamemaster allows it");
        }
        if !ready {
            ui.label(RichText::new("Answer the questions above first.").color(p.dim));
        }
        ui.add_space(4.0);
        let text = RichText::new(match self.pick {
            Pick::Quality => "Gain",
            _ => "Learn",
        });
        let button = egui::Button::new(text.font(strong(19.0))).min_size(egui::vec2(120.0, 36.0));
        if ui.add_enabled(can, button).clicked() {
            let mut result = Err(String::new());
            let date = crate::store::now();
            o.edit(catalog, |ch| result = self.take(&rules, ch, data, &choice, &date));
            match result {
                Ok(r) => {
                    let what = if r.cost.is_zero() {
                        format!("Got {name}.")
                    } else {
                        format!("Got {name} for {} karma.", r.cost.normalize())
                    };
                    self.problem.clear();
                    self.done = what.clone();
                    self.answers.clear();
                    *notice = Some(Notice { text: what, bad: false, more: r.missing });
                }
                Err(e) => self.problem = e,
            }
            self.quote = None;
        }
        if !self.problem.is_empty() {
            ui.label(RichText::new(&self.problem).color(p.danger));
        } else if !self.done.is_empty() {
            ui.label(RichText::new(&self.done).color(p.accent));
        }
        books::passage(ui, p, data);
    }
}

/// A small window that asks before something is done.
pub enum Asking {
    Grade(Path),
    /// Guid and name of a quality.
    Drop(String, String),
    Bond(Bond),
    Career(Career),
}

/// The step from creation into play.
pub struct Career {
    /// Dice for starting money, and what a pip is worth.
    money: (i32, i32),
    home: String,
    pips: i32,
    lenient: bool,
}

pub struct Bond {
    guid: String,
    name: String,
    answers: Vec<String>,
    asked: Option<Asked>,
    lenient: bool,
}

impl Bond {
    pub fn new(guid: &str, name: &str) -> Bond {
        Bond { guid: guid.into(), name: name.into(), answers: Vec::new(), asked: None, lenient: false }
    }
}

impl Asking {
    pub fn career(o: &Open, catalog: &Catalog) -> Asking {
        let (guid, dice, each) =
            Rules::new(&o.settings, catalog).starting_lifestyle(&o.ch).unwrap_or_default();
        let home = o.ch.items("lifestyles", "lifestyle").find(|l| l.text("guid") == guid);
        let home = home.map_or("Street", |l| l.text("baselifestyle")).to_string();
        // The average, until someone rolls.
        Asking::Career(Career { money: (dice, each), home, pips: dice * 7 / 2, lenient: false })
    }

    /// Returns whether it stays open.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        o: &mut Open,
        catalog: &Catalog,
        notice: &mut Option<Notice>,
    ) -> bool {
        let mut open = true;
        let mut done: Option<Result<(String, Vec<String>), String>> = None;
        let settings = o.settings.clone();
        let rules = Rules::new(&settings, catalog);
        let now = crate::store::now();
        let shown = egui::Modal::new("asking".into()).show(ctx, |ui| {
            ui.set_width(520.0);
            let title = |ui: &mut Ui, text: &str| {
                ui.label(RichText::new(text.to_uppercase()).font(heading(18.0)).color(p.primary));
                ui.separator();
            };
            let price = |ui: &mut Ui, cost: i32, o: &Open| -> bool {
                let enough = o.can_pay(Currency::Karma, cost.into());
                let color = if enough { p.warm } else { p.danger };
                ui.label(RichText::new(format!("{cost} karma")).font(mono(28.0)).color(color));
                enough
            };
            match self {
                Asking::Career(c) => {
                    title(ui, "Into the shadows");
                    let bad: Vec<&str> =
                        o.flaws.iter().filter(|f| f.serious).map(|f| f.text.as_str()).collect();
                    for f in &o.flaws {
                        let color = if f.serious { p.danger } else { p.warm };
                        ui.label(RichText::new(&f.text).color(color));
                    }
                    let (dice, each) = c.money;
                    ui.add_space(6.0);
                    ui.label(format!("Starting money, living {}: {dice}d6 × {each}¥.", c.home));
                    ui.horizontal(|ui| {
                        if ui.button(format!("Roll {dice}d6")).clicked() {
                            let mut rng = chummer_core::dice::Rng::from_entropy();
                            let r = chummer_core::dice::roll(&mut rng, dice as usize, None, false);
                            c.pips = r.dice.iter().map(|d| i32::from(*d)).sum();
                        }
                        let l = ui.label("or enter the total");
                        ui.add(egui::DragValue::new(&mut c.pips).range(dice..=dice * 6)).labelled_by(l.id);
                        let text = format!("{}¥", money((c.pips * each).into()));
                        ui.label(RichText::new(text).font(mono(22.0)).color(p.warm));
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Afterwards everything costs karma and nuyen. The character as it is now is \
                             kept in a second file.",
                        )
                        .color(p.dim),
                    );
                    if !bad.is_empty() {
                        ui.checkbox(&mut c.lenient, "The gamemaster allows it");
                    }
                    let can = bad.is_empty() || c.lenient;
                    if ui.add_enabled(can, egui::Button::new("Run the shadows")).clicked() {
                        let old = o.ch.clone();
                        let mut r = Err(String::new());
                        o.edit(catalog, |ch| r = rules.start_career(ch, c.pips, &now));
                        if r.is_ok() {
                            o.before_play = Some(old);
                        }
                        done = Some(r.map(|()| ("Welcome to the shadows.".to_string(), Vec::new())));
                    }
                }
                Asking::Grade(how) => {
                    let grade = if how.submersion { "submersiongrade" } else { "initiategrade" };
                    let next = o.ch.root.int(grade) + 1;
                    let what = if how.submersion { "Submersion" } else { "Initiation" };
                    title(ui, &format!("{what}: grade {next}"));
                    let less = if how.submersion {
                        settings.submersion_discounts
                    } else {
                        settings.initiation_discounts
                    };
                    let group = if how.submersion { "With a network" } else { "With a group" };
                    let ordeal = if how.submersion { "With a task" } else { "With an ordeal" };
                    ui.checkbox(&mut how.group, format!("{group}, {}% off", less[0]));
                    ui.checkbox(&mut how.ordeal, format!("{ordeal}, {}% off", less[1]));
                    let fee = if how.submersion { "" } else { ", for 10,000¥" };
                    ui.checkbox(&mut how.schooling, format!("With schooling, {}% off{fee}", less[2]));
                    ui.add_space(6.0);
                    match rules.grade_cost(&o.ch, &o.sheet, *how) {
                        Ok(cost) => {
                            let enough = price(ui, cost, o);
                            let button = egui::Button::new(RichText::new(if how.submersion {
                                "Submerge"
                            } else {
                                "Initiate"
                            }));
                            if ui.add_enabled(enough, button).clicked() {
                                let mut r = Err(String::new());
                                o.edit(catalog, |ch| r = rules.initiate(ch, *how, &now));
                                done = Some(r.map(|cost| {
                                    (format!("{what} grade {next}, for {cost} karma."), Vec::new())
                                }));
                            }
                        }
                        Err(e) => {
                            ui.label(RichText::new(format!("Not now: {e}.")).color(p.danger));
                        }
                    }
                }
                Asking::Drop(guid, name) => {
                    title(ui, name);
                    match rules.quality_removal(&o.ch, guid) {
                        Err(e) => {
                            ui.label(RichText::new(format!("This stays: {e}.")).color(p.danger));
                        }
                        Ok(cost) => {
                            ui.label(if cost > 0 {
                                "Leaving this behind takes karma, and the gamemaster has to agree."
                            } else {
                                "This goes for nothing, and the karma it cost does not come back."
                            });
                            let mut go = |o: &mut Open, free: bool| {
                                let mut r = Err(String::new());
                                o.edit(catalog, |ch| r = rules.remove_quality(ch, guid, free, &now));
                                done = Some(r.map(|cost| {
                                    let paid =
                                        if cost > 0 { format!(", for {cost} karma") } else { String::new() };
                                    (format!("{name} is gone{paid}."), Vec::new())
                                }));
                            };
                            if cost > 0 {
                                let enough = price(ui, cost, o);
                                ui.horizontal(|ui| {
                                    if ui.add_enabled(enough, egui::Button::new("Buy it off")).clicked() {
                                        go(o, false);
                                    }
                                    if ui.button("Remove it for free").clicked() {
                                        go(o, true);
                                    }
                                });
                            } else if ui.button("Remove it").clicked() {
                                go(o, true);
                            }
                        }
                    }
                }
                Asking::Bond(b) => {
                    title(ui, &format!("Bond {}", b.name));
                    let gear = items::find(&o.ch, &b.guid)
                        .and_then(|path| items::chain(&o.ch, &path).last().map(|g| (*g).clone()));
                    let Some(mut gear) = gear else {
                        open = false;
                        return;
                    };
                    let rules = Rules { lenient: b.lenient, ..rules };
                    let choice = b.answers.join("\n");
                    let key = format!("{} {choice}", o.edits);
                    let asked =
                        questions(&mut b.asked, key, || rules.questions(&o.ch, &gear, "Gear", &choice))
                            .to_vec();
                    if b.answers.is_empty() && asked.len() == 1 && !gear.text("extra").is_empty() {
                        b.answers.push(gear.text("extra").to_string());
                    }
                    ask(ui, p, &asked, &mut b.answers);
                    let ready = answered(&asked, &b.answers);
                    if ready && !b.answers.is_empty() {
                        gear.set("extra", b.answers.join(", "));
                    }
                    ui.label(format!("Force {}", gear.int("rating")));
                    match rules.bond_cost(&o.ch, &o.sheet, &gear) {
                        Ok(cost) => {
                            let enough = price(ui, cost, o);
                            if ui.add_enabled(enough && ready, egui::Button::new("Bond")).clicked() {
                                let mut r = Err(String::new());
                                let choice = b.answers.join("\n");
                                o.edit(catalog, |ch| r = rules.bond(ch, &b.guid, &choice, &now));
                                let text = format!("{} is bonded, for {cost} karma.", b.name);
                                done = Some(r.map(|r| (text, r.missing)));
                            }
                        }
                        Err(e) => {
                            ui.label(RichText::new(format!("Not now: {e}.")).color(p.danger));
                            ui.checkbox(&mut b.lenient, "The gamemaster allows it");
                        }
                    }
                }
            }
            ui.add_space(6.0);
            if ui.button("Cancel").clicked() {
                open = false;
            }
        });
        if let Some(r) = done {
            open = false;
            *notice = Some(match r {
                Ok((text, more)) => Notice { text, bad: false, more },
                Err(e) => Notice { text: format!("That did not work: {e}."), bad: true, more: Vec::new() },
            });
        }
        open && !shown.should_close()
    }
}
