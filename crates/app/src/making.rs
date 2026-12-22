//! Making a new character: the rules to use, the page with origin, budget
//! and checks, and the little buttons that spend points and karma.

use chummer_core::bonus::Choice;
use chummer_core::budget::{by_priority, Pool};
use chummer_core::catalog::Catalog;
use chummer_core::create::{invested, method_name, presets, Origin, Part, Priorities, With};
use chummer_core::dom::Element;
use chummer_core::engine::compute;
use chummer_core::shop::Rules;
use eframe::egui::{self, RichText, Ui};
use rust_decimal::prelude::ToPrimitive;

use crate::app::Open;
use crate::market::changes;
use crate::sheet::{little, money, Act, Notice};
use crate::theme::{heading, mono, strong, Palette};
use crate::traits::{answered, ask, questions, Asked, Asking};
use crate::widgets::{card, nothing, tile, tile_size};

/// The rules most tables use.
pub const STANDARD: &str = "223a11ff-80e0-428b-89a9-6ef1c243b8b6";

/// How many books some rules allow.
fn sourcebooks(rules: &Element, catalog: &Catalog) -> String {
    let books = rules.child("books").into_iter().flat_map(|b| b.named("book"));
    let mut all: Vec<&str> =
        books.map(|b| b.own_text().trim()).filter(|b| !b.is_empty() && !catalog.hides_book(b)).collect();
    all.sort_unstable();
    all.dedup();
    match all.len() {
        1 => "1 sourcebook".into(),
        n => format!("{n} sourcebooks"),
    }
}

/// The same, at the right end of a line.
pub fn books_at_right(ui: &mut Ui, p: &Palette, rules: &Element, catalog: &Catalog) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.add_space(8.0);
        ui.label(RichText::new(sourcebooks(rules, catalog)).small().color(p.dim));
    });
}

/// The window that asks how a new character is to be made.
pub struct Newcomer {
    name: String,
    preset: String,
}

impl Default for Newcomer {
    fn default() -> Self {
        Newcomer { name: String::new(), preset: STANDARD.into() }
    }
}

impl Newcomer {
    /// Returns whether it stays open, and the name and rules once chosen.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        catalog: &Catalog,
    ) -> (bool, Option<[String; 2]>) {
        let (mut open, mut out) = (true, None);
        let screen = ctx.screen_rect().size();
        let shown = egui::Modal::new("newcomer".into()).show(ctx, |ui| {
            ui.set_width((screen.x - 80.0).min(620.0));
            ui.label(RichText::new("A NEW RUNNER").font(heading(20.0)).color(p.primary));
            ui.separator();
            ui.horizontal(|ui| {
                let l = ui.label("Street name");
                ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(300.0)).labelled_by(l.id);
            });
            ui.add_space(6.0);
            ui.label("Rules. Ask your gamemaster which ones the table uses.");
            let height = (screen.y - 300.0).clamp(140.0, 420.0);
            egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                for s in presets(catalog) {
                    let id = s.text("id");
                    ui.horizontal(|ui| {
                        if ui.selectable_label(self.preset == id, s.text("name").trim()).clicked() {
                            self.preset = id.into();
                        }
                        let what = format!(
                            "{}, {} karma",
                            method_name(s.text("buildmethod")),
                            s.text("buildpoints")
                        );
                        ui.label(RichText::new(what).small().color(p.dim));
                        books_at_right(ui, p, s, catalog);
                    });
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Begin").font(strong(19.0))).clicked() {
                    out = Some([self.name.trim().to_string(), self.preset.clone()]);
                }
                if ui.button("Cancel").clicked() {
                    open = false;
                }
            });
        });
        (open && out.is_none() && !shown.should_close(), out)
    }
}

/// What the page remembers between frames.
#[derive(Default)]
pub struct Making {
    /// The origin as it is on the page, before it is taken.
    draft: Option<Origin>,
    search: String,
    answers: Vec<String>,
    asked: Option<Asked>,
    problem: String,
    pub modules: Option<Modules>,
}

/// Hands the letters out, best first: attributes, skills, metatype, money.
fn first_priorities(letters: &str) -> Priorities {
    let mut all = letters.chars().chain(std::iter::repeat('E'));
    let mut next = || all.next().unwrap_or('E');
    let (attributes, skills, heritage, resources, talent) = (next(), next(), next(), next(), next());
    Priorities { heritage, talent, attributes, skills, resources }
}

fn letters(p: &mut Priorities) -> [&mut char; 5] {
    [&mut p.heritage, &mut p.talent, &mut p.attributes, &mut p.skills, &mut p.resources]
}

pub fn page(ui: &mut Ui, p: &Palette, m: &mut Making, o: &Open, catalog: &Catalog, acts: &mut Vec<Act>) {
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        origin(ui, p, m, o, catalog, acts);
        let ui = &mut cols[1];
        budget(ui, p, o, acts);
        if o.ch.root.text("buildmethod") == "LifeModule" {
            life(ui, p, m, o, catalog, acts);
        }
        checks(ui, p, o, catalog, acts);
    });
}

fn origin(ui: &mut Ui, p: &Palette, m: &mut Making, o: &Open, catalog: &Catalog, acts: &mut Vec<Act>) {
    let rules = Rules::new(&o.settings, catalog);
    let method = o.ch.root.text("buildmethod");
    let priority = by_priority(&o.ch);
    let now = rules.origin(&o.ch);
    let creation = &o.settings.creation;
    let draft = m.draft.get_or_insert_with(|| {
        now.clone().unwrap_or_else(|| Origin {
            priorities: first_priorities(&creation.priorities),
            ..Origin::default()
        })
    });
    let before = draft.clone();
    card(ui, p, &format!("Origin by {}", method_name(method)), |ui| {
        if priority {
            egui::Grid::new("priorities").num_columns(3).spacing([12.0, 6.0]).show(ui, |ui| {
                let names = ["Heritage", "Talent", "Attributes", "Skills", "Resources"];
                for (i, name) in names.into_iter().enumerate() {
                    ui.label(RichText::new(name).font(strong(16.0)));
                    let own = draft.priorities.all()[i];
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        for l in 'A'..='E' {
                            if method == "Priority" && !creation.priorities.contains(l) {
                                continue;
                            }
                            let r =
                                ui.selectable_label(own == l, RichText::new(l.to_string()).font(mono(16.0)));
                            let label = format!("{name} {l}");
                            r.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::WidgetType::RadioButton,
                                    true,
                                    own == l,
                                    &label,
                                )
                            });
                            let r = r.on_hover_text(rules.priority_name(name, l));
                            if r.clicked() && own != l {
                                let mut all = letters(&mut draft.priorities);
                                // Whoever has this letter takes the old one.
                                if method == "Priority" {
                                    if let Some(x) = all.iter_mut().find(|x| ***x == l) {
                                        **x = own;
                                    }
                                }
                                *all[i] = l;
                            }
                        }
                    });
                    ui.label(
                        RichText::new(rules.priority_name(name, draft.priorities.all()[i])).color(p.dim),
                    );
                    ui.end_row();
                }
            });
            if method == "SumtoTen" {
                let (sum, of) = (rules.priority_sum(draft.priorities), creation.sum_to_ten);
                let color = if sum == of { p.accent } else { p.danger };
                ui.label(RichText::new(format!("Adds up to {sum} of {of}")).font(mono(15.0)).color(color));
            }
            ui.separator();
        }

        let all = rules.ancestries(priority.then_some(draft.priorities.heritage));
        ui.horizontal(|ui| {
            let l = ui.label(RichText::new("Metatype").font(strong(16.0)));
            ui.add(egui::TextEdit::singleline(&mut m.search).hint_text("Find").desired_width(180.0))
                .labelled_by(l.id);
        });
        let id = |e: Option<&Element>| e.map_or("", |e| e.text("id")).to_string();
        let words = m.search.to_lowercase();
        egui::ScrollArea::vertical().id_salt("metatypes").max_height(210.0).auto_shrink([false, true]).show(
            ui,
            |ui| {
                for a in all.iter().filter(|a| a.name().to_lowercase().contains(&words)) {
                    let on = id(Some(a.metatype)) == draft.metatype && id(a.metavariant) == draft.metavariant;
                    if !on && catalog.hides_book(a.metatype.text("source")) {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        if ui.selectable_label(on, a.name()).clicked() {
                            draft.metatype = id(Some(a.metatype));
                            draft.metavariant = id(a.metavariant);
                        }
                        let mut note = Vec::new();
                        if let Some(s) = a.special {
                            note.push(format!("{s} special"));
                        }
                        if a.karma != 0 {
                            note.push(format!("{} karma", a.karma));
                        }
                        note.push(a.traits().text("source").to_string());
                        ui.label(RichText::new(note.join(", ")).small().color(p.dim));
                    });
                }
            },
        );
        let who = all
            .iter()
            .find(|a| id(Some(a.metatype)) == draft.metatype && id(a.metavariant) == draft.metavariant);
        let Some(who) = who else {
            nothing(ui, p, "Choose one of these.");
            return;
        };
        ui.horizontal_wrapped(|ui| {
            for a in ["BOD", "AGI", "REA", "STR", "CHA", "INT", "LOG", "WIL", "EDG"] {
                let of = |what: &str| who.body().int(&format!("{}{what}", a.to_lowercase()));
                ui.label(RichText::new(a).small().color(p.dim));
                ui.label(
                    RichText::new(format!("{}-{}", of("min"), of("max"))).font(mono(14.0)).color(p.accent),
                );
            }
        });
        let gifts = who.traits().child("qualities").into_iter().flat_map(Element::children);
        let gifts: Vec<&str> = gifts.flat_map(Element::children).map(|q| q.own_text()).collect();
        if !gifts.is_empty() {
            ui.label(RichText::new(gifts.join(", ")).color(p.warm));
        }

        let mut talent = None;
        if priority {
            ui.separator();
            ui.label(RichText::new("Talent").font(strong(16.0)));
            let talents = rules.talents(draft.priorities.talent, who);
            for t in &talents {
                if ui.selectable_label(draft.talent == t.text("value"), t.text("name")).clicked() {
                    draft.talent = t.text("value").into();
                }
            }
            talent = talents.into_iter().find(|t| t.text("value") == draft.talent);
            let gift = talent.map(|t| rules.talent_skills(t)).unwrap_or_default();
            draft.skills.retain(|s| gift.options.contains(s));
            draft.skills.truncate(gift.count);
            if gift.count > 0 {
                let what = if gift.groups { "skill group" } else { "skill" };
                let s = if gift.count == 1 { "" } else { "s" };
                ui.label(format!("{} {what}{s} at rating {}:", gift.count, gift.rating));
                ui.horizontal_wrapped(|ui| {
                    for x in &gift.options {
                        let on = draft.skills.contains(x);
                        let room = on || draft.skills.len() < gift.count;
                        if ui.add_enabled(room, egui::SelectableLabel::new(on, x)).clicked() {
                            if on {
                                draft.skills.retain(|s| s != x);
                            } else {
                                draft.skills.push(x.clone());
                            }
                        }
                    }
                });
            }
        }
        let key = format!(
            "{} {}/{} {} {:?} {:?}",
            o.edits, draft.metatype, draft.metavariant, draft.talent, draft.skills, m.answers
        );
        draft.answers = m.answers.join("\n");
        let find = || rules.origin_questions(&o.ch, who, talent, &draft.skills);
        let asked: Vec<Choice> = questions(&mut m.asked, key, find).to_vec();
        let changed = now.as_ref().is_none_or(|n| Origin { answers: String::new(), ..draft.clone() } != *n);
        if changed {
            ask(ui, p, &asked, &mut m.answers);
        }
        let ready = answered(&asked, &m.answers);
        draft.answers = m.answers.join("\n");
        ui.add_space(6.0);
        if let Some(problem) = rules.priority_problem(method, draft.priorities).filter(|_| priority) {
            ui.label(RichText::new(problem).color(p.danger));
        }
        ui.horizontal(|ui| {
            let text = if now.is_none() { "Be this" } else { "Change to this" };
            let button = egui::Button::new(RichText::new(text).font(strong(19.0)));
            if ui.add_enabled(changed && ready, button).clicked() {
                let mut copy = o.ch.clone();
                match rules.choose_origin(&mut copy, draft) {
                    Ok(_) => {
                        let o = draft.clone();
                        acts.push(Act::run(move |rules, ch| rules.choose_origin(ch, &o)));
                    }
                    Err(e) => m.problem = e,
                }
            }
            if !changed {
                ui.label(RichText::new("This is what the character is.").color(p.dim));
            } else if !ready {
                ui.label(RichText::new("Answer the questions above first.").color(p.dim));
            }
        });
        if !m.problem.is_empty() {
            ui.label(RichText::new(format!("Not yet: {}.", m.problem)).color(p.danger));
        }
    });
    let draft = m.draft.as_ref().expect("made above");
    if (&draft.metatype, &draft.metavariant, &draft.talent)
        != (&before.metatype, &before.metavariant, &before.talent)
    {
        m.answers.clear();
    }
    if *draft != before {
        m.problem.clear();
    }
}

/// The pools of a character, with short names. Those without use are left out.
fn pools(o: &Open) -> Vec<(&'static str, Pool)> {
    let Some(b) = &o.sheet.budget else { return Vec::new() };
    [
        ("Attributes", b.attributes),
        ("Special", b.special),
        ("Skills", b.skills),
        ("Groups", b.skill_groups),
        ("Knowledge", b.knowledge),
        ("Contacts", b.contacts),
        ("High places", b.high_places),
        ("Spells", b.spells),
        ("Forms", b.complex_forms),
    ]
    .into_iter()
    .filter(|(_, x)| x.max > 0 || x.used > 0)
    .collect()
}

/// One line with everything there is left to spend, for the top of every page.
pub fn bar(ui: &mut Ui, p: &Palette, o: &Open) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Left to spend").font(strong(15.0)).color(p.primary));
        for (name, x) in pools(o) {
            let color = match x.left() {
                0 => p.dim,
                n if n < 0 => p.danger,
                _ => p.accent,
            };
            ui.label(RichText::new(name).color(p.dim));
            ui.label(RichText::new(x.left().to_string()).font(mono(16.0)).color(color));
            ui.add_space(6.0);
        }
        let bad = o.flaws.iter().filter(|f| f.serious).count();
        if bad > 0 {
            let s = if bad == 1 { "" } else { "s" };
            ui.label(RichText::new(format!("{bad} problem{s}")).font(strong(15.0)).color(p.danger))
                .on_hover_ui(|ui| {
                    for f in o.flaws.iter().filter(|f| f.serious) {
                        ui.label(&f.text);
                    }
                });
        }
    });
}

fn budget(ui: &mut Ui, p: &Palette, o: &Open, acts: &mut Vec<Act>) {
    let Some(b) = &o.sheet.budget else { return };
    card(ui, p, "Budget", |ui| {
        let size = tile_size(ui, 96.0, 74.0);
        ui.horizontal_wrapped(|ui| {
            tile(ui, p, size, "Karma", &b.karma.to_string(), &format!("of {}", b.karma_max), false);
            for (name, x) in pools(o) {
                tile(ui, p, size, name, &x.left().to_string(), &format!("of {}", x.max), false);
            }
        });
        if !b.karma_spent.is_empty() {
            let spent: Vec<String> = b.karma_spent.iter().map(|(n, k)| format!("{n} {k}")).collect();
            ui.label(RichText::new(format!("Karma went on: {}", spent.join(", "))).color(p.dim));
        }
        let limit = o.settings.creation.quality_limit;
        ui.label(
            RichText::new(format!(
                "Qualities: {} of {limit} positive, {} of {limit} negative",
                b.positive,
                b.negative.abs()
            ))
            .color(p.dim),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{}¥", money(b.nuyen)))
                    .font(mono(24.0))
                    .color(if b.nuyen.is_sign_negative() { p.danger } else { p.accent }),
            );
            ui.label(RichText::new(format!("of {}¥", money(b.nuyen_max))).color(p.dim));
        });
        ui.horizontal(|ui| {
            let l = ui.label("Karma turned into nuyen");
            let there = o.ch.root.dec("nuyenbp").to_i32().unwrap_or(0);
            let mut karma = there;
            let max = b.nuyen_karma_max.to_i32().unwrap_or(i32::MAX);
            let max = if o.settings.creation.unlimited_nuyen { i32::MAX } else { max };
            // Old files can have more than is allowed now.
            let field = egui::DragValue::new(&mut karma).range(0..=max).clamp_existing_to_range(false);
            if ui.add(field).labelled_by(l.id).changed() && karma != there {
                acts.push(Act::run(move |rules, ch| {
                    rules.set_nuyen_karma(ch, karma);
                    Ok(Vec::new())
                }));
            }
        });
        if let Some(s) = b.stolen {
            ui.label(format!("{}¥ left for stolen goods", money(s)));
        }
    });
}

fn checks(ui: &mut Ui, p: &Palette, o: &Open, catalog: &Catalog, acts: &mut Vec<Act>) {
    card(ui, p, "Ready to run?", |ui| {
        if o.flaws.is_empty() {
            ui.label(RichText::new("Everything adds up.").color(p.accent));
        }
        for f in &o.flaws {
            ui.label(RichText::new(&f.text).color(if f.serious { p.danger } else { p.warm }));
        }
        ui.add_space(6.0);
        let text = RichText::new("Start playing").font(strong(19.0));
        let there = !o.ch.root.text("metatype").is_empty();
        if ui.add_enabled(there, egui::Button::new(text)).clicked() {
            acts.push(Act::Ask(Asking::career(o, catalog)));
        }
    });
}

fn life(ui: &mut Ui, p: &Palette, m: &mut Making, o: &Open, catalog: &Catalog, acts: &mut Vec<Act>) {
    card(ui, p, "A life in modules", |ui| {
        let mut any = false;
        for q in o.ch.items("qualities", "quality").filter(|q| q.text("qualitysource") == "LifeModule") {
            any = true;
            ui.horizontal(|ui| {
                let name = q.text("name");
                if little(ui, "x", format!("Remove {name}"), true).clicked() {
                    let guid = q.text("guid").to_string();
                    acts.push(Act::run(move |rules, ch| {
                        rules.remove_quality(ch, &guid, true, "").map(|_| Vec::new())
                    }));
                }
                ui.label(RichText::new(name).font(strong(17.0)));
                ui.label(
                    RichText::new(format!("{}, {} karma", q.text("stage"), q.text("bp")))
                        .small()
                        .color(p.dim),
                );
            });
        }
        if !any {
            nothing(ui, p, "Nothing lived through yet.");
        }
        ui.horizontal(|ui| {
            if ui.button("Live through something").clicked() {
                let rules = Rules::new(&o.settings, catalog);
                m.modules = Some(Modules::new(&rules, rules.next_stage(&o.ch)));
            }
        });
    });
}

/// What a module would do: what it is for, how it went, and the changes.
type Quote = (String, Result<Vec<String>, String>, Vec<String>);

/// The window with life modules.
pub struct Modules {
    stage: String,
    all: Vec<Element>,
    search: String,
    selected: String,
    answers: Vec<String>,
    asked: Option<Asked>,
    quote: Option<Quote>,
}

impl Modules {
    fn new(rules: &Rules, stage: &str) -> Modules {
        Modules {
            stage: stage.into(),
            all: rules.modules(stage),
            search: String::new(),
            selected: String::new(),
            answers: Vec::new(),
            asked: None,
            quote: None,
        }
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
        let settings = o.settings.clone();
        let rules = Rules::new(&settings, catalog);
        let mut open = true;
        let screen = ctx.screen_rect().size();
        let shown = egui::Modal::new("modules".into()).show(ctx, |ui| {
            ui.set_width((screen.x - 80.0).min(1060.0));
            ui.set_height((screen.y - 110.0).clamp(300.0, 700.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new("WHAT HAPPENED TO YOU").font(heading(20.0)).color(p.primary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Done").clicked() {
                        open = false;
                    }
                    let left = o.sheet.budget.as_ref().map_or(0, |b| b.karma);
                    ui.label(RichText::new(format!("{left} karma")).font(mono(18.0)).color(p.warm));
                });
            });
            ui.horizontal_wrapped(|ui| {
                for s in rules.stages() {
                    if ui.selectable_label(self.stage == s, s).clicked() && self.stage != s {
                        *self = Modules::new(&rules, s);
                    }
                }
            });
            ui.separator();
            let height = ui.available_height();
            ui.horizontal_top(|ui| {
                let width = ui.available_width();
                ui.allocate_ui(egui::vec2(width * 0.42, height), |ui| {
                    ui.vertical(|ui| self.list(ui, p));
                });
                ui.separator();
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical().id_salt("module").auto_shrink(false).show(ui, |ui| {
                        self.offer(ui, p, o, catalog, notice);
                    });
                });
            });
        });
        open && !shown.should_close()
    }

    fn list(&mut self, ui: &mut Ui, p: &Palette) {
        ui.horizontal(|ui| {
            let l = ui.label("Find");
            ui.add(egui::TextEdit::singleline(&mut self.search).desired_width(220.0)).labelled_by(l.id);
        });
        let words = self.search.to_lowercase();
        egui::ScrollArea::vertical().id_salt("modules").auto_shrink(false).show(ui, |ui| {
            for m in self.all.iter().filter(|m| m.text("name").to_lowercase().contains(&words)) {
                ui.horizontal(|ui| {
                    let id = m.text("id");
                    if ui.selectable_label(self.selected == id, m.text("name")).clicked() {
                        self.selected = id.into();
                        self.answers.clear();
                    }
                    ui.label(RichText::new(format!("{} karma", m.text("karma"))).small().color(p.dim));
                });
            }
        });
    }

    fn offer(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        o: &mut Open,
        catalog: &Catalog,
        notice: &mut Option<Notice>,
    ) {
        let Some(m) = self.all.iter().find(|m| m.text("id") == self.selected && !self.selected.is_empty())
        else {
            nothing(ui, p, "Pick something to see what it does.");
            return;
        };
        let m = m.clone();
        let settings = o.settings.clone();
        let rules = Rules::new(&settings, catalog);
        ui.label(RichText::new(m.text("name")).font(strong(22.0)).color(p.accent));
        ui.label(RichText::new(format!("{} {}", m.text("source"), m.text("page"))).color(p.dim));
        ui.label(RichText::new(format!("{} karma", m.text("karma"))).font(mono(26.0)).color(p.warm));
        let key = format!("{} {} {:?}", o.edits, self.selected, self.answers);
        let choice = self.answers.join("\n");
        let asked =
            questions(&mut self.asked, key, || rules.questions(&o.ch, &m, "Quality", &choice)).to_vec();
        ask(ui, p, &asked, &mut self.answers);
        let ready = answered(&asked, &self.answers);
        let choice = self.answers.join("\n");
        let key = format!("{} {} {choice} {ready}", o.edits, self.selected);
        if ready && self.quote.as_ref().is_none_or(|q| q.0 != key) {
            let mut copy = o.ch.clone();
            let result = rules.add_module(&mut copy, &m, &choice);
            let new = compute(&copy, &settings, catalog);
            let mut more = changes(&o.sheet, &new);
            for s in new.skills.iter().filter(|s| !s.knowledge) {
                let had = o.sheet.skills.iter().find(|x| x.guid == s.guid).map_or(0, |x| x.rating);
                if s.rating != had {
                    more.push(format!("{} {had} to {}", s.name, s.rating));
                }
            }
            if let (Some(a), Some(b)) = (&o.sheet.budget, &new.budget) {
                let points = b.knowledge.max - a.knowledge.max;
                if points != 0 {
                    more.push(format!("{points:+} knowledge points"));
                }
            }
            self.quote = Some((key, result, more));
        }
        let mut can = ready;
        if !ready {
            ui.label(RichText::new("Answer the questions above first.").color(p.dim));
        } else if let Some((_, result, more)) = &self.quote {
            match result {
                Ok(missing) => {
                    more.iter().for_each(|c| {
                        ui.label(RichText::new(c).color(p.accent));
                    });
                    for x in missing {
                        ui.label(RichText::new(format!("Not applied yet: {x}")).color(p.warm));
                    }
                }
                Err(e) => {
                    can = false;
                    ui.label(RichText::new(e).color(p.danger));
                }
            }
        }
        ui.add_space(6.0);
        let button = egui::Button::new(RichText::new("Live it").font(strong(19.0)));
        if ui.add_enabled(can, button).clicked() {
            let mut result = Err(String::new());
            o.edit(catalog, |ch| result = rules.add_module(ch, &m, &choice));
            *notice = Some(match result {
                Ok(more) => {
                    let next = rules.next_stage(&o.ch).to_string();
                    *self = Modules::new(&rules, &next);
                    Notice { text: format!("Lived through {}.", m.text("name")), bad: false, more }
                }
                Err(e) => Notice { text: format!("That did not work: {e}."), bad: true, more: Vec::new() },
            });
        }
    }
}

/// Says which buttons are which.
pub fn legend(ui: &mut Ui, p: &Palette, points: bool) {
    ui.horizontal(|ui| {
        if points {
            ui.label(RichText::new("- 1 +").font(mono(13.0)).color(p.accent));
            ui.label(RichText::new("points").small().color(p.dim));
        }
        ui.label(RichText::new("- 1 +").font(mono(13.0)).color(p.warm));
        ui.label(RichText::new("karma").small().color(p.dim));
    });
}

/// `- 3 +` for points and for karma. Methods without points have only karma.
pub fn stepper(
    ui: &mut Ui,
    p: &Palette,
    o: &Open,
    part: &Part,
    what: &str,
    points: bool,
    acts: &mut Vec<Act>,
) {
    let Some((base, karma)) = invested(&o.ch, part) else { return };
    let mut row = |ui: &mut Ui, with: With, n: i32| {
        let (how, unit, color) = match with {
            With::Points => ("", "points", p.accent),
            With::Karma => (" with karma", "karma", p.warm),
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let mut step = |more: bool| {
                let part = part.clone();
                acts.push(Act::run(move |rules, ch| {
                    rules.invest(ch, &part, with, more).map(|()| Vec::new())
                }));
            };
            ui.visuals_mut().override_text_color = Some(color);
            if little(ui, "-", format!("Lower {what}{how}"), n > 0).clicked() {
                step(false);
            }
            let color = if n > 0 { color } else { p.dim };
            ui.label(RichText::new(n.to_string()).font(mono(14.0)).color(color))
                .on_hover_text(format!("Levels of {what} from {unit}"));
            let r = little(ui, "+", format!("Raise {what}{how}"), true);
            if r.on_hover_text(format!("One more from {unit}")).clicked() {
                step(true);
            }
        });
    };
    if points {
        row(ui, With::Points, base);
    }
    row(ui, With::Karma, karma);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_are_handed_out_once() {
        let mut all = first_priorities("ABCDE").all();
        all.sort_unstable();
        assert_eq!(all, ['A', 'B', 'C', 'D', 'E']);
        let mut all = first_priorities("CCDDE").all();
        all.sort_unstable();
        assert_eq!(all, ['C', 'C', 'D', 'D', 'E']);
    }
}
