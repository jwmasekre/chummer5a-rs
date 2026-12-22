//! The windows for learning something new with karma.

use chummer_core::advance::{Advance, KNOWLEDGE};
use chummer_core::budget::by_priority;
use chummer_core::catalog::Catalog;
use chummer_core::character::Currency;
use chummer_core::dom::Element;
use chummer_core::shop::Rules;
use eframe::egui::{self, RichText, Ui};

use crate::app::Open;
use crate::sheet::{spend, Notice};
use crate::theme::{heading, mono, strong, Palette};
use crate::widgets::nothing;

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    Spell,
    ComplexForm,
    Knowledge,
    /// The guid and name of the skill.
    Specialization(String, String),
}

pub struct Learn {
    what: What,
    search: String,
    category: String,
    selected: String,
    extra: String,
    /// The gamemaster allows what the books do not.
    lenient: bool,
    /// Also show what is in books the rules do not use.
    everything: bool,
}

/// What a name such as "Detect [Object]" leaves open.
fn blank(name: &str) -> Option<&str> {
    name.split_once('[').and_then(|(_, r)| r.split_once(']')).map(|(what, _)| what)
}

impl Learn {
    pub fn new(what: What) -> Learn {
        let category = if what == What::Knowledge { "Street" } else { "" };
        Learn {
            what,
            search: String::new(),
            category: category.into(),
            selected: String::new(),
            extra: String::new(),
            lenient: false,
            everything: false,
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
        let title = match &self.what {
            What::Spell => "LEARN A SPELL".to_string(),
            What::ComplexForm => "LEARN A COMPLEX FORM".to_string(),
            What::Knowledge => "NEW KNOWLEDGE SKILL".to_string(),
            What::Specialization(_, name) => format!("SPECIALIZE: {}", name.to_uppercase()),
        };
        let shown = egui::Modal::new("learn".into()).show(ctx, |ui| {
            ui.set_width((screen.x - 80.0).min(560.0));
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).font(heading(18.0)).color(p.primary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Done").clicked() {
                        open = false;
                    }
                    let left = format!("{} karma", o.left(Currency::Karma).normalize());
                    ui.label(RichText::new(left).font(mono(16.0)).color(p.warm));
                });
            });
            ui.separator();
            let height = (screen.y - 380.0).clamp(150.0, 420.0);
            let advance = match self.what.clone() {
                What::Spell => self.pick(ui, p, o, catalog, ("spells", "spells", "spell"), height),
                What::ComplexForm => {
                    self.pick(ui, p, o, catalog, ("complexforms", "complexforms", "complexform"), height)
                }
                What::Knowledge => Some(self.knowledge(ui, catalog, height)),
                What::Specialization(guid, name) => {
                    Some(self.specialization(ui, catalog, &guid, &name, height))
                }
            };
            ui.add_space(8.0);
            let Some(advance) = advance else {
                if self.selected.is_empty() {
                    nothing(ui, p, "Pick one to see what it costs.");
                }
                return;
            };
            let settings = o.settings.clone();
            let rules = Rules::new(&settings, catalog);
            match rules.karma_cost(&o.sheet, &advance) {
                Ok(cost) => {
                    let enough = o.can_pay(Currency::Karma, cost.into());
                    let creating = !o.ch.created();
                    let free = creating.then(|| self.for_free(o)).flatten();
                    ui.horizontal(|ui| {
                        let color = if enough { p.warm } else { p.danger };
                        let text = free.unwrap_or_else(|| format!("{cost} karma"));
                        ui.label(RichText::new(text).font(mono(20.0)).color(color));
                        let button = egui::Button::new(RichText::new("Learn").font(strong(18.0)));
                        if ui.add_enabled(enough, button).clicked() {
                            *notice = Some(spend(o, catalog, &advance, self.lenient));
                            if notice.as_ref().is_some_and(|n| !n.bad) {
                                // A new magician learns many.
                                open = creating && matches!(self.what, What::Spell | What::ComplexForm);
                                self.selected.clear();
                            }
                        }
                    });
                }
                Err(e) => {
                    ui.label(RichText::new(e).color(p.dim));
                }
            }
        });
        open && !shown.should_close()
    }

    /// During creation: what pays for it, if it is not karma.
    fn for_free(&self, o: &Open) -> Option<String> {
        let b = o.sheet.budget.as_ref()?;
        let of = |left: i32| (left > 0).then(|| format!("one of {left} free ones"));
        match &self.what {
            What::Spell => of(b.spells.left()),
            What::ComplexForm => of(b.complex_forms.left()),
            What::Knowledge => Some("points or karma follow".into()),
            What::Specialization(guid, _) => {
                let s = o.sheet.skills.iter().find(|s| s.guid == *guid)?;
                (by_priority(&o.ch) && !s.specializes_with_karma()).then(|| "1 skill point".to_string())
            }
        }
    }

    fn pick(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        o: &Open,
        catalog: &Catalog,
        (doc, list, own): (&str, &str, &str),
        height: f32,
    ) -> Option<Advance> {
        ui.horizontal(|ui| {
            let l = ui.label("Find");
            ui.add(egui::TextEdit::singleline(&mut self.search).desired_width(260.0)).labelled_by(l.id);
            if o.settings.books.is_some() {
                ui.checkbox(&mut self.everything, "Also from other books");
            }
        });
        let has = |e: &Element| {
            blank(e.text("name")).is_none() && o.ch.items(list, own).any(|x| x.text("name") == e.text("name"))
        };
        let words = self.search.to_lowercase();
        let found: Vec<&Element> = catalog
            .list(doc, list)
            .filter(|e| e.child("hide").is_none() && (self.everything || o.settings.has_book_of(e)))
            .filter(|e| {
                let text = format!("{} {} {}", e.text("name"), e.text("category"), e.text("descriptor"))
                    .to_lowercase();
                words.split_whitespace().all(|w| text.contains(w))
            })
            .collect();
        let row = ui.text_style_height(&egui::TextStyle::Button) + 8.0;
        egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show_rows(
            ui,
            row,
            found.len(),
            |ui, rows| {
                for e in &found[rows] {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(self.selected == e.text("id"), e.text("name")).clicked() {
                            self.selected = e.text("id").to_string();
                            self.extra.clear();
                            self.lenient = false;
                        }
                        let note = if has(e) { "known already" } else { e.text("category") };
                        ui.label(RichText::new(note).small().color(p.dim));
                    });
                }
            },
        );
        let e = catalog.by_id(doc, list, &self.selected)?;
        let name = e.text("name");
        ui.separator();
        ui.label(RichText::new(name).font(strong(19.0)).color(p.accent));
        let facts = [
            ("Type", "type"),
            ("Range", "range"),
            ("Target", "target"),
            ("Damage", "damage"),
            ("Duration", "duration"),
            ("Drain", "dv"),
            ("Fading", "fv"),
        ];
        let facts: Vec<String> = facts
            .iter()
            .filter(|(_, f)| !matches!(e.text(f), "" | "0"))
            .map(|(n, f)| format!("{n} {}", e.text(f)))
            .collect();
        ui.label(facts.join(" · "));
        ui.label(RichText::new(format!("{} {}", e.text("source"), e.text("page"))).small().color(p.dim));
        egui::ScrollArea::vertical()
            .id_salt("book")
            .max_height(170.0)
            .auto_shrink([false, true])
            .show(ui, |ui| crate::books::passage(ui, p, e));
        let settings = o.settings.clone();
        let problems = Rules::new(&settings, catalog).problems(&o.ch, e, None, "");
        if !problems.is_empty() {
            ui.label(RichText::new(format!("{}.", problems.join(". "))).color(p.danger));
            ui.checkbox(&mut self.lenient, "The gamemaster allows it");
        }
        let other = |b: &Element| b.children().any(|c| !c.name.starts_with("select"));
        if e.child("bonus").is_some_and(other) {
            ui.label(RichText::new("It has effects that are not applied yet.").small().color(p.warm));
        }
        if has(e) {
            ui.label(RichText::new("This character has it already.").color(p.warm));
            return None;
        }
        let what =
            blank(name).or(e.child("bonus").filter(|b| b.child("selecttext").is_some()).map(|_| "Choice"));
        if let Some(what) = what {
            ui.horizontal(|ui| {
                let l = ui.label(what);
                match what {
                    "Attribute" => {
                        choose(ui, &mut self.extra, &["BOD", "AGI", "REA", "STR", "CHA", "INT", "LOG", "WIL"])
                    }
                    "Matrix Attribute" => {
                        choose(ui, &mut self.extra, &["Attack", "Sleaze", "Data Processing", "Firewall"])
                    }
                    _ => {
                        ui.add(egui::TextEdit::singleline(&mut self.extra).desired_width(240.0))
                            .labelled_by(l.id);
                    }
                }
            });
            if self.extra.trim().is_empty() {
                return None;
            }
        }
        if !problems.is_empty() && !self.lenient {
            return None;
        }
        let (id, extra) = (self.selected.clone(), self.extra.trim().to_string());
        Some(if doc == "spells" { Advance::Spell(id, extra) } else { Advance::ComplexForm(id, extra) })
    }

    fn knowledge(&mut self, ui: &mut Ui, catalog: &Catalog, height: f32) -> Advance {
        ui.horizontal(|ui| {
            let l = ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut self.extra).desired_width(300.0)).labelled_by(l.id);
        });
        ui.horizontal_wrapped(|ui| {
            for c in KNOWLEDGE {
                ui.selectable_value(&mut self.category, c.to_string(), c);
            }
        });
        let all: Vec<(&str, &str)> = catalog
            .list("skills", "knowledgeskills")
            .filter(|e| e.child("hide").is_none())
            .map(|e| (e.text("name"), e.text("category")))
            .filter(|(_, c)| *c == self.category)
            .collect();
        self.suggest(ui, &all.iter().map(|x| x.0).collect::<Vec<_>>(), height);
        Advance::NewKnowledge(self.extra.trim().to_string(), self.category.clone())
    }

    fn specialization(
        &mut self,
        ui: &mut Ui,
        catalog: &Catalog,
        guid: &str,
        skill: &str,
        height: f32,
    ) -> Advance {
        ui.horizontal(|ui| {
            let l = ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut self.extra).desired_width(300.0)).labelled_by(l.id);
        });
        let data = ["skills", "knowledgeskills"].iter().find_map(|l| catalog.by_name("skills", l, skill));
        let specs = data.and_then(|d| d.child("specs")).into_iter().flat_map(|l| l.named("spec"));
        self.suggest(ui, &specs.map(|s| s.own_text()).collect::<Vec<_>>(), height);
        Advance::Specialize(guid.to_string(), self.extra.trim().to_string())
    }

    /// Names from the books; anything else can be typed.
    fn suggest(&mut self, ui: &mut Ui, names: &[&str], height: f32) {
        let typed = self.extra.trim().to_lowercase();
        // Once one is picked, the others stay in sight.
        let whole = names.iter().any(|n| n.to_lowercase() == typed);
        egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for n in names.iter().filter(|n| whole || n.to_lowercase().contains(&typed)) {
                    if ui.selectable_label(self.extra == *n, *n).clicked() {
                        self.extra = n.to_string();
                    }
                }
            });
        });
    }
}

fn choose(ui: &mut Ui, value: &mut String, options: &[&str]) {
    for x in options {
        ui.selectable_value(value, x.to_string(), *x);
    }
}
