//! The gamemaster's fight, and the people they play.

use chummer_core::dice::Rng;
use chummer_core::dom::Element;
use chummer_data::Library;
use chummer_net::campaign::{Campaign, Table};
use chummer_net::fight::{critter, critters, has_force, Actor, Fight, Npc, Stats};
use eframe::egui::{self, DragValue, RichText, Ui};

use crate::campaign::{field, Do};
use crate::dice_panel::Test;
use crate::seat::damage;
use crate::sheet::{little, named};
use crate::theme::{heading, mono, strong, Palette};
use crate::widgets::{card, nothing};

pub struct State {
    name: String,
    search: String,
    force: i32,
    count: u32,
    hidden: bool,
    boxes: i32,
    ending: bool,
    /// Whose details are shown. None: whoever acts.
    chosen: Option<u64>,
}

impl Default for State {
    fn default() -> Self {
        State {
            name: String::new(),
            search: String::new(),
            force: 4,
            count: 1,
            hidden: false,
            boxes: 1,
            ending: false,
            chosen: None,
        }
    }
}

/// Changes to make once everyone is drawn.
enum Step {
    Hurt(u64, bool, i32),
    Lose(u64, i32),
    Score(u64, i32),
    First(u64, bool),
    Hide(u64, bool),
    Remove(u64),
}

pub fn show(
    ui: &mut Ui,
    p: &Palette,
    st: &mut State,
    rng: &mut Rng,
    t: &mut Table,
    library: &Library,
    acts: &mut Vec<Do>,
) {
    let Some(f) = &mut t.campaign.fight else {
        card(ui, p, "A new fight", |ui| {
            ui.horizontal(|ui| field(ui, "Name", &mut st.name, 260.0));
            nothing(ui, p, "The runners take part from the start. Add their opponents after that.");
            if ui.button(RichText::new("Start a fight").font(heading(16.0))).clicked() {
                let name = if st.name.trim().is_empty() { "Fight" } else { st.name.trim() };
                let mut f = Fight::new(name);
                for c in t.cards.iter().filter(|c| c.created) {
                    let (name, runner) = (c.name.clone(), Some(c.id.clone()));
                    f.add(Actor { name, runner, ..Actor::default() });
                }
                t.campaign.fight = Some(f);
                st.name.clear();
            }
        });
        t.refresh_fight();
        return;
    };
    let (mut steps, mut end) = (Vec::new(), false);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(&f.name).font(strong(20.0)));
        let when = match f.turn {
            0 => "Not started".to_string(),
            n => format!("Combat turn {n}, pass {}", f.pass),
        };
        ui.label(RichText::new(when).font(strong(17.0)).color(p.accent));
        let waiting = f.waiting().len();
        if waiting > 0 {
            if ui.button("Roll for my side").clicked() {
                f.roll_missing(rng, false);
            }
            if ui.button("Roll for everyone").clicked() {
                f.roll_missing(rng, true);
            }
        }
        let all = f.actors.iter().any(|a| a.score.is_some());
        let text = match (f.up, f.turn) {
            (Some(_), _) => "Next",
            (None, 0) => "Begin",
            (None, _) => "Go on",
        };
        if ui.add_enabled(all, egui::Button::new(RichText::new(text).font(heading(16.0)))).clicked() {
            f.next_up();
            st.chosen = None;
        }
        if waiting > 0 {
            ui.label(RichText::new(format!("{waiting} without initiative")).color(p.warm));
        }
        if st.ending {
            ui.label("End the fight?");
            if ui.button(RichText::new("Yes, end it").color(p.danger)).clicked() {
                st.ending = false;
                end = true;
            }
            if ui.button("No").clicked() {
                st.ending = false;
            }
        } else if ui.button("End…").clicked() {
            st.ending = true;
        }
    });
    let order: Vec<Actor> = f.order().into_iter().cloned().collect();
    let up = f.up;
    let chosen = st.chosen.filter(|c| order.iter().any(|a| a.id == *c)).or(up);
    ui.add_space(4.0);
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        card(ui, p, "Turn order", |ui| {
            ui.horizontal(|ui| {
                let l = ui.label("Boxes of damage");
                ui.add(DragValue::new(&mut st.boxes).range(1..=99)).labelled_by(l.id);
            });
            egui::Grid::new("order").num_columns(5).spacing([10.0, 8.0]).show(ui, |ui| {
                for a in &order {
                    row(ui, p, st, a, up == Some(a.id), chosen == Some(a.id), &mut steps);
                    ui.end_row();
                }
            });
            if order.is_empty() {
                nothing(ui, p, "Nobody is here yet.");
            }
        });
        let ui = &mut cols[1];
        if let Some(a) = order.iter().find(|a| Some(a.id) == chosen) {
            let title = if up == Some(a.id) { format!("{} acts now", a.name) } else { a.name.clone() };
            card(ui, p, &title, |ui| actor(ui, p, st, a, &mut steps, acts));
        }
        card(ui, p, "Add to the fight", |ui| opponents(ui, p, st, t, library));
    });
    for s in steps {
        if let Err(e) = step(t, s) {
            acts.push(Do::Fail(e));
        }
    }
    if end {
        t.campaign.fight = None;
    }
}

fn step(t: &mut Table, s: Step) -> Result<(), String> {
    let Some(f) = &mut t.campaign.fight else { return Ok(()) };
    match s {
        Step::Hurt(id, stun, boxes) => {
            let Some(a) = f.actor(id) else { return Ok(()) };
            match a.runner.clone() {
                Some(r) => return damage(t, &r, stun, boxes),
                None => a.hurt(stun, boxes),
            }
        }
        Step::Lose(id, n) => {
            if let Some(a) = f.actor(id) {
                a.score = a.score.map(|s| s - n);
            }
        }
        Step::Score(id, n) => {
            if let Some(a) = f.actor(id) {
                a.score = Some(n);
            }
        }
        Step::First(id, on) => {
            if let Some(a) = f.actor(id) {
                a.first = on;
            }
        }
        Step::Hide(id, on) => {
            if let Some(a) = f.actor(id) {
                a.hidden = on;
            }
        }
        Step::Remove(id) => f.remove(id),
    }
    Ok(())
}

/// One line of the turn order.
fn row(ui: &mut Ui, p: &Palette, st: &mut State, a: &Actor, up: bool, chosen: bool, steps: &mut Vec<Step>) {
    let score = a.score.map_or("--".into(), |s| s.to_string());
    let color = if up { p.accent } else { p.warm };
    ui.label(RichText::new(score).font(mono(20.0)).color(color));
    let color = match (up, a.acted || a.down()) {
        (true, _) => p.accent,
        (_, true) => p.dim,
        _ => p.text,
    };
    let name = RichText::new(&a.name).font(strong(18.0)).color(color);
    let hover = match (a.acted, a.hidden) {
        (_, true) => "The players do not see them",
        (true, _) => "Has acted in this pass",
        _ => "Show details",
    };
    if ui.selectable_label(chosen, name).on_hover_text(hover).clicked() {
        st.chosen = Some(a.id);
    }
    let boxes = |ui: &mut Ui, what: &str, f: i32, max: i32| {
        let color = if f > 0 { p.danger } else { p.dim };
        ui.label(RichText::new(format!("{what} {f}/{max}")).font(mono(15.0)).color(color));
    };
    boxes(ui, "P", a.filled[0], a.stats.physical);
    match a.stats.stun {
        0 => ui.label(""),
        max => ui.scope(|ui| boxes(ui, "S", a.filled[1], max)).response,
    };
    ui.horizontal(|ui| {
        let n = st.boxes;
        if little(ui, &format!("+{n} P"), format!("{} takes Physical", a.name), true).clicked() {
            steps.push(Step::Hurt(a.id, false, n));
        }
        if a.stats.stun > 0
            && little(ui, &format!("+{n} S"), format!("{} takes Stun", a.name), true).clicked()
        {
            steps.push(Step::Hurt(a.id, true, n));
        }
        if a.down() {
            ui.label(RichText::new("down").color(p.danger));
        }
    });
}

/// Everything that can be done with someone.
fn actor(ui: &mut Ui, p: &Palette, st: &State, a: &Actor, steps: &mut Vec<Step>, acts: &mut Vec<Do>) {
    let id = a.id;
    ui.horizontal_wrapped(|ui| {
        let l = ui.label(RichText::new("Initiative").color(p.dim));
        let mut score = a.score.unwrap_or(0);
        let drag = DragValue::new(&mut score).range(-50..=99);
        let drag = if a.score.is_none() { drag.custom_formatter(|_, _| "--".into()) } else { drag };
        if ui.add(drag).labelled_by(l.id).changed() {
            steps.push(Step::Score(id, score));
        }
        ui.label(RichText::new(format!("{}+{}d6", a.initiative(), a.stats.dice)).color(p.dim));
        let mut first = a.first;
        if ui.checkbox(&mut first, "Seized").on_hover_text("Goes first in every pass of this turn").changed()
        {
            steps.push(Step::First(id, first));
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Interrupt").color(p.dim));
        for n in [5, 7, 10] {
            let r =
                named(ui, &format!("-{n}"), format!("{} loses {n} initiative", a.name), a.score.is_some());
            if r.clicked() {
                steps.push(Step::Lose(id, n));
            }
        }
        for (text, stun) in [("Heal", false), ("Heal stun", true)] {
            if a.filled[usize::from(stun)] > 0
                && named(ui, text, format!("{text} for {}", a.name), true).clicked()
            {
                steps.push(Step::Hurt(id, stun, -st.boxes));
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        // The sheet has the wounds of runners in it already.
        let wound = if a.runner.is_none() { a.wound() } else { 0 };
        for (what, pool) in [("Dodge", a.stats.dodge + wound), ("Soak", a.stats.soak)] {
            if named(ui, &format!("{what} {pool}"), format!("{what} for {}", a.name), true).clicked() {
                acts.push(Do::Roll(Test { name: format!("{}: {what}", a.name), pool, limit: None }));
            }
        }
        if wound != 0 {
            ui.label(RichText::new(format!("Wounds {wound}")).color(p.danger));
        }
        if let Some(r) = &a.runner {
            if named(ui, "Sheet", format!("Sheet of {}", a.name), true).clicked() {
                acts.push(Do::Open(r.clone()));
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        let mut hidden = a.hidden;
        if ui.checkbox(&mut hidden, "Hidden from the players").changed() {
            steps.push(Step::Hide(id, hidden));
        }
        if named(ui, "Take out", format!("Remove {} from the fight", a.name), true).clicked() {
            steps.push(Step::Remove(id));
        }
    });
    if a.runner.is_none() && !a.stats.notes.is_empty() {
        ui.label(&a.stats.notes);
    }
}

/// The critters whose name has the search in it.
fn matching<'a>(library: &'a Library, search: &str) -> Vec<&'a Element> {
    let s = search.trim().to_lowercase();
    if s.is_empty() {
        return Vec::new();
    }
    critters(library.base()).filter(|c| c.text("name").to_lowercase().contains(&s)).take(20).collect()
}

fn find(ui: &mut Ui, p: &Palette, st: &mut State, library: &Library, verb: &str) -> Option<Npc> {
    ui.horizontal_wrapped(|ui| {
        field(ui, "Find a critter or spirit", &mut st.search, 180.0);
        let l = ui.label("Force");
        ui.add(DragValue::new(&mut st.force).range(1..=20)).labelled_by(l.id);
    });
    let mut out = None;
    for c in matching(library, &st.search) {
        ui.horizontal(|ui| {
            let name = c.text("name");
            if little(ui, verb, format!("{verb} {name}"), true).clicked() {
                out = Some(critter(c, st.force));
            }
            ui.label(name);
            let force = if has_force(c) { ", by Force" } else { "" };
            let text = format!("{}, {} {}{force}", c.text("category"), c.text("source"), c.text("page"));
            ui.label(RichText::new(text).small().color(p.dim));
        });
    }
    out
}

fn opponents(ui: &mut Ui, p: &Palette, st: &mut State, t: &mut Table, library: &Library) {
    let mut new = None;
    ui.horizontal(|ui| {
        let l = ui.label("How many");
        ui.add(DragValue::new(&mut st.count).range(1..=30)).labelled_by(l.id);
        ui.checkbox(&mut st.hidden, "Hidden at first");
    });
    for n in &t.campaign.cast {
        ui.horizontal(|ui| {
            if little(ui, "Add", format!("Add {}", n.name), true).clicked() {
                new = Some(n.clone());
            }
            ui.label(&n.name);
        });
    }
    if t.campaign.cast.is_empty() {
        nothing(ui, p, "People on the Cast page can be added here.");
    }
    if let Some(n) = find(ui, p, st, library, "Add") {
        new = Some(n);
    }
    let Some(f) = &mut t.campaign.fight else { return };
    if let Some(n) = new {
        f.add_npcs(&n, st.count, st.hidden);
        st.count = 1;
    }
    for c in t.cards.iter().filter(|c| c.created) {
        if !f.actors.iter().any(|a| a.runner.as_ref() == Some(&c.id))
            && ui.button(format!("Add {}", c.name)).clicked()
        {
            f.add(Actor { name: c.name.clone(), runner: Some(c.id.clone()), ..Actor::default() });
        }
    }
}

/// The page with the people the gamemaster plays.
pub fn cast(ui: &mut Ui, p: &Palette, st: &mut State, c: &mut Campaign, library: &Library) {
    card(ui, p, "Someone new", |ui| {
        if ui.button("New person").clicked() {
            c.add_npc(Npc { name: "Ganger".into(), ..Npc::default() });
        }
        if let Some(n) = find(ui, p, st, library, "Copy") {
            c.add_npc(n);
        }
    });
    let mut gone = None;
    ui.columns(2, |cols| {
        for (i, n) in c.cast.iter_mut().rev().enumerate() {
            let ui = &mut cols[i % 2];
            ui.push_id(n.id, |ui| {
                card(ui, p, "", |ui| {
                    ui.horizontal(|ui| {
                        field(ui, "Name", &mut n.name, 260.0);
                        if little(ui, "Delete", format!("Delete {}", n.name), true).clicked() {
                            gone = Some(n.id);
                        }
                    });
                    stats(ui, &mut n.stats);
                    if n.stats.stun == 0 {
                        nothing(ui, p, "Without stun boxes all damage goes on one monitor, as for grunts.");
                    }
                    for (hint, text) in
                        [("Attacks, skills, powers", &mut n.stats.notes), ("Who they are", &mut n.about)]
                    {
                        let edit = egui::TextEdit::multiline(text).hint_text(hint);
                        ui.add(edit.desired_rows(2).desired_width(f32::INFINITY));
                    }
                });
            });
        }
    });
    if let Some(id) = gone {
        c.cast.retain(|n| n.id != id);
    }
}

fn stats(ui: &mut Ui, s: &mut Stats) {
    let number = |ui: &mut Ui, name: &str, n: &mut i32, max: i32| {
        let l = ui.label(name);
        ui.add(DragValue::new(n).range(0..=max)).labelled_by(l.id);
    };
    ui.horizontal_wrapped(|ui| {
        number(ui, "Initiative", &mut s.initiative, 60);
        number(ui, "Dice", &mut s.dice, 5);
        number(ui, "Edge", &mut s.ties[0], 20);
        number(ui, "Reaction", &mut s.ties[1], 30);
        number(ui, "Intuition", &mut s.ties[2], 30);
    });
    ui.horizontal_wrapped(|ui| {
        number(ui, "Dodge", &mut s.dodge, 60);
        number(ui, "Soak", &mut s.soak, 99);
        number(ui, "Physical boxes", &mut s.physical, 60);
        number(ui, "Stun boxes", &mut s.stun, 60);
    });
}
