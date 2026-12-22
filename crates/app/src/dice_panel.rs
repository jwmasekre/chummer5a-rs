//! The dice roller at the side.

use chummer_core::catalog::Catalog;
use chummer_net::protocol::Rolled;

use chummer_core::dice::{reroll_failures, roll, Glitch, Rng, Roll};
use eframe::egui::{self, DragValue, RichText};

use crate::app::Open;
use crate::theme::{heading, mono, strong, Palette};
use crate::widgets::{card, die};

/// A test someone clicked on a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Test {
    pub name: String,
    pub pool: i32,
    /// The limit, for tests that have one of their own, such as attacks.
    pub limit: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Limit {
    None,
    Physical,
    Mental,
    Social,
    Other,
}

pub struct DicePanel {
    pub shown: bool,
    test: Test,
    modifier: i32,
    limit: Limit,
    other_limit: i32,
    rng: Rng,
    /// Newest first.
    log: Vec<(String, Roll)>,
    /// Whether the newest roll can still get a Second Chance.
    second_chance: bool,
    /// Whether the others at the table see the rolls.
    pub open: bool,
    /// Rolls the others have not seen yet.
    pub news: Vec<(String, Roll)>,
}

impl Default for DicePanel {
    fn default() -> Self {
        DicePanel {
            shown: true,
            test: Test { name: "Dice".into(), pool: 6, limit: None },
            modifier: 0,
            limit: Limit::None,
            other_limit: 5,
            rng: Rng::from_entropy(),
            log: Vec::new(),
            second_chance: false,
            open: true,
            news: Vec::new(),
        }
    }
}

impl DicePanel {
    /// Sets the pool, ready to roll.
    pub fn load(&mut self, test: Test) {
        if let Some(l) = test.limit {
            self.limit = Limit::Other;
            self.other_limit = l;
        } else if self.test.limit.is_some() {
            // That one was for the last weapon.
            self.limit = Limit::None;
        }
        self.test = test;
        self.modifier = 0;
        self.shown = true;
    }

    fn add(&mut self, name: String, roll: Roll) {
        if self.open {
            self.news.push((name.clone(), roll.clone()));
        }
        self.log.insert(0, (name, roll));
        self.log.truncate(30);
    }

    /// `table` has the rolls of everyone in a campaign, newest last.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        mut open: Option<&mut Open>,
        catalog: &Catalog,
        table: Option<&[Rolled]>,
    ) {
        let frame = egui::Frame::new().fill(p.bg).inner_margin(egui::Margin::symmetric(12, 12));
        egui::SidePanel::right("dice").exact_width(310.0).resizable(false).frame(frame).show(ctx, |ui| {
            let edge = open.as_ref().map(|o| {
                let total = o.sheet.total("EDG");
                (total, (total - o.ch.edge_used()).max(0))
            });
            let mut spend_edge = false;
            card(ui, p, "Roll", |ui| {
                ui.label(RichText::new(&self.test.name).font(strong(19.0)));
                ui.horizontal(|ui| {
                    ui.label("Pool");
                    ui.add(DragValue::new(&mut self.test.pool).range(0..=99));
                    ui.label("Modifier");
                    ui.add(DragValue::new(&mut self.modifier).range(-50..=50));
                });
                let limits = open.as_ref().map(|o| {
                    let s = &o.sheet;
                    [
                        (Limit::Physical, "Physical", s.limit_physical.value),
                        (Limit::Mental, "Mental", s.limit_mental.value),
                        (Limit::Social, "Social", s.limit_social.value),
                    ]
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Limit");
                    ui.selectable_value(&mut self.limit, Limit::None, "None");
                    for (l, name, v) in limits.into_iter().flatten() {
                        ui.selectable_value(&mut self.limit, l, format!("{name} {v}"));
                    }
                    ui.selectable_value(&mut self.limit, Limit::Other, "Other");
                    if self.limit == Limit::Other {
                        ui.add(DragValue::new(&mut self.other_limit).range(0..=50));
                    }
                });
                let limit = match self.limit {
                    Limit::None => None,
                    Limit::Other => Some(self.other_limit),
                    l => limits.into_iter().flatten().find(|x| x.0 == l).map(|x| x.2),
                };
                let pool = (self.test.pool + self.modifier).max(0);
                ui.add_space(4.0);
                let text = RichText::new(format!("Roll {pool} dice")).font(heading(16.0));
                let button = egui::Button::new(text).min_size(egui::vec2(ui.available_width(), 38.0));
                if ui.add(button).clicked() {
                    let r = roll(&mut self.rng, pool as usize, limit, false);
                    self.second_chance = true;
                    self.add(self.test.name.clone(), r);
                }
                if let Some((total, left)) = edge {
                    ui.label(RichText::new(format!("Edge {left} of {total} left")).color(p.warm));
                    ui.horizontal(|ui| {
                        let push =
                            ui.add_enabled(left > 0, egui::Button::new("Push the limit")).on_hover_text(
                                "Spend 1 Edge: add your Edge in dice, sixes roll again, no limit.",
                            );
                        if push.clicked() {
                            let r = roll(&mut self.rng, (pool + total) as usize, None, true);
                            self.second_chance = false;
                            self.add(format!("{} (pushed)", self.test.name), r);
                            spend_edge = true;
                        }
                        let again = left > 0 && self.second_chance && !self.log.is_empty();
                        let again = ui.add_enabled(again, egui::Button::new("Second chance")).on_hover_text(
                            "Spend 1 Edge: roll the dice of the last test that did not hit again.",
                        );
                        if again.clicked() {
                            let (name, first) = self.log[0].clone();
                            let r = reroll_failures(&mut self.rng, &first);
                            self.second_chance = false;
                            self.add(format!("{name} (second chance)"), r);
                            spend_edge = true;
                        }
                    });
                }
            });
            if let (true, Some(o)) = (spend_edge, open.as_mut()) {
                let total = o.sheet.total("EDG");
                o.edit(catalog, |ch| ch.set_edge_used(ch.edge_used() + 1, total));
            }
            if let Some(rolls) = table {
                card(ui, p, "At the table", |ui| {
                    ui.checkbox(&mut self.open, "The table sees my rolls");
                    for r in rolls.iter().rev().take(8) {
                        ui.horizontal_wrapped(|ui| {
                            let color = [p.accent, p.warm, p.danger][usize::from(r.glitch.min(2))];
                            ui.label(RichText::new(r.hits.to_string()).font(mono(17.0)).color(color));
                            let glitch = ["", ", glitch", ", critical glitch"][usize::from(r.glitch.min(2))];
                            ui.label(format!("{}: {}{glitch}", r.who, r.what)).on_hover_ui(|ui| {
                                ui.horizontal_wrapped(|ui| r.dice.iter().for_each(|d| die(ui, p, *d)));
                            });
                        });
                    }
                });
            }
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for (i, (name, r)) in self.log.iter().enumerate() {
                    ui.push_id(i, |ui| result(ui, p, name, r, i == 0));
                }
            });
        });
    }
}

fn result(ui: &mut egui::Ui, p: &Palette, name: &str, r: &Roll, newest: bool) {
    let hits = r.hits();
    let word = if hits == 1 { "hit" } else { "hits" };
    let over = if r.raw_hits > hits { format!(" (limit, rolled {})", r.raw_hits) } else { String::new() };
    let (glitch, color) = match r.glitch {
        Glitch::None => ("", p.accent),
        Glitch::Glitch => ("Glitch", p.warm),
        Glitch::Critical => ("Critical glitch", p.danger),
    };
    if !newest {
        ui.horizontal(|ui| {
            ui.label(RichText::new(hits.to_string()).font(mono(17.0)).color(color));
            ui.label(RichText::new(format!("{name} {glitch}")).color(p.dim));
        });
        return;
    }
    card(ui, p, name, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("{hits} {word}")).font(heading(24.0)).color(p.accent));
            ui.label(RichText::new(over).color(p.dim));
        });
        if !glitch.is_empty() {
            ui.label(RichText::new(glitch).font(heading(16.0)).color(color));
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            r.dice.iter().for_each(|d| die(ui, p, *d));
        });
    });
}
