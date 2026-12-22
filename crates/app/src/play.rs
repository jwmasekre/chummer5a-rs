//! A campaign as its players see it.

use chummer_core::dice::Rng;
use chummer_net::lock;
use chummer_net::protocol::{Card, FightView};
use eframe::egui::{self, DragValue, RichText, Ui};

use crate::campaign::{field, Do};
use crate::seat::Play;
use crate::theme::{heading, mono, strong, Palette};
use crate::widgets::{card, monitor, nothing};

#[derive(Default)]
pub struct State {
    name: String,
    removing: bool,
    /// Initiative rolled with real dice.
    rolled: i32,
    pub connecting: bool,
}

pub fn show(
    ui: &mut Ui,
    p: &Palette,
    st: &mut State,
    play: &mut Play,
    open: Option<String>,
    acts: &mut Vec<Do>,
) {
    let g = lock(&play.game).clone();
    let alive = play.session.as_ref().is_some_and(|s| s.alive());
    let mut stop = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(g.campaign.to_uppercase()).font(heading(24.0)).color(p.text));
        ui.add_space(10.0);
        ui.label(RichText::new(format!("{} with {}", g.player, g.host)).color(p.dim));
        ui.add_space(10.0);
        match (g.connected, alive || st.connecting) {
            (true, _) => {
                ui.label(RichText::new("Connected").color(p.accent));
                stop = ui.button("Disconnect").clicked();
            }
            (false, true) => {
                ui.spinner();
                ui.label("Looking for the gamemaster");
                stop = ui.button("Stop").clicked();
            }
            (false, false) => {
                ui.label(RichText::new("Not connected").color(p.warm));
                if ui.button("Connect").clicked() {
                    acts.push(Do::Connect);
                }
            }
        }
        if ui.button("Leave the table").clicked() {
            acts.push(Do::Leave);
        }
        if !alive {
            if st.removing {
                if ui.button(RichText::new("Yes, remove it from the list").color(p.danger)).clicked() {
                    acts.push(Do::Remove);
                }
                if ui.button("No").clicked() {
                    st.removing = false;
                }
            } else if ui.button("Remove…").clicked() {
                st.removing = true;
            }
        }
    });
    if stop {
        play.session = None;
        lock(&play.game).connected = false;
    }
    if let Some(e) = &g.error {
        ui.label(RichText::new(e).color(p.danger));
    }
    if !alive {
        ui.horizontal(|ui| {
            let mut game = lock(&play.game);
            field(ui, "Join code", &mut game.code, 110.0);
            field(ui, "Address", &mut game.address, 200.0);
        });
    }
    ui.add_space(6.0);
    let view = g.view.clone().unwrap_or_default();
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_width(ui.available_width() - 8.0);
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            card(ui, p, "My runners", |ui| {
                for h in &g.runners {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(RichText::new(&h.name).font(strong(18.0))).clicked() {
                            acts.push(Do::Open(h.id.clone()));
                        }
                        let (text, color) = match (&h.refused, h.offered.is_some(), h.rev) {
                            (Some(why), _, _) => (why.as_str(), p.danger),
                            (_, true, _) => {
                                ("The gamemaster has to look at what you changed since last time.", p.warm)
                            }
                            (_, _, 0) => ("Goes to the gamemaster once you are connected.", p.warm),
                            _ => ("", p.dim),
                        };
                        ui.label(RichText::new(text).color(color));
                    });
                }
                if g.runners.is_empty() {
                    nothing(ui, p, "You have no runner in this campaign yet.");
                }
                // Before that the rules are not known.
                if g.rules.is_empty() {
                    return;
                }
                ui.separator();
                newcomers(ui, &mut st.name, open.as_deref(), acts);
            });
            if !view.party.is_empty() {
                card(ui, p, "The party", |ui| {
                    for c in &view.party {
                        party_card(ui, p, c);
                    }
                });
            }
            let ui = &mut cols[1];
            if let Some(f) = &view.fight {
                card(ui, p, "Fight", |ui| fight(ui, p, st, play, f, &view.party));
            }
            for n in &view.notes {
                card(ui, p, &n.title, |ui| ui.label(&n.text));
            }
            if !g.messages.is_empty() {
                card(ui, p, "What happened", |ui| {
                    for m in g.messages.iter().rev().take(8) {
                        ui.label(m);
                    }
                });
            }
        });
    });
}

/// The ways to bring a runner to a campaign.
pub fn newcomers(ui: &mut Ui, name: &mut String, open: Option<&str>, acts: &mut Vec<Do>) {
    ui.horizontal_wrapped(|ui| {
        field(ui, "Street name", name, 160.0);
        if ui.button("Create a runner").clicked() {
            acts.push(Do::New(std::mem::take(name).trim().to_string()));
        }
    });
    ui.horizontal_wrapped(|ui| {
        if ui.button("Copy one from a file…").clicked() {
            acts.push(Do::BringFile);
        }
        if let Some(open) = open {
            if ui.button(format!("Copy {open}")).clicked() {
                acts.push(Do::BringOpen);
            }
        }
    });
}

/// A name, a value and a gap.
pub fn figure(ui: &mut Ui, p: &Palette, name: &str, value: String) {
    ui.label(RichText::new(name).color(p.dim));
    ui.label(RichText::new(value).font(mono(16.0)).color(p.warm));
    ui.add_space(6.0);
}

pub fn figures(ui: &mut Ui, p: &Palette, c: &Card) {
    ui.horizontal_wrapped(|ui| {
        figure(ui, p, "Initiative", format!("{}+{}d6", c.initiative[0], c.initiative[1]));
        figure(ui, p, "Dodge", c.dodge.to_string());
        figure(ui, p, "Soak", c.soak.to_string());
        figure(ui, p, "Armor", c.armor.to_string());
        figure(ui, p, "Edge", format!("{}/{}", c.edge[0], c.edge[1]));
        if c.wound != 0 {
            ui.label(RichText::new(format!("Wounds {}", c.wound)).color(p.danger));
        }
    });
}

fn party_card(ui: &mut Ui, p: &Palette, c: &Card) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(&c.name).font(strong(19.0)));
        let who = if c.player.is_empty() { String::new() } else { format!(" · {}", c.player) };
        ui.label(RichText::new(format!("{}{who}", c.line)).color(p.accent));
    });
    if !c.created {
        ui.label(RichText::new("In creation").color(p.dim));
    } else {
        figures(ui, p, c);
        monitors(ui, p, c);
    }
    ui.separator();
}

/// Both condition monitors. Returns the boxes that should be filled.
pub fn monitors(ui: &mut Ui, p: &Palette, c: &Card) -> Option<[i32; 2]> {
    let mut out = None;
    let row = c.threshold.max(1);
    ui.horizontal_top(|ui| {
        let [filled, size, over] = c.physical;
        if let Some(n) = monitor(ui, p, &format!("Physical of {}", c.name), filled, (size, over), row) {
            out = Some([n, c.stun[0]]);
        }
        ui.add_space(14.0);
        if c.stun[1] > 0 {
            if let Some(n) = monitor(ui, p, &format!("Stun of {}", c.name), c.stun[0], (c.stun[1], 0), row) {
                out = Some([filled, n]);
            }
        }
    });
    out
}

fn fight(ui: &mut Ui, p: &Palette, st: &mut State, play: &Play, f: &FightView, party: &[Card]) {
    let when = match f.turn {
        0 => "Not started".to_string(),
        t => format!("Combat turn {t}, pass {}", f.pass),
    };
    ui.label(RichText::new(format!("{}. {when}", f.name)).font(strong(17.0)));
    let mine: Vec<String> = lock(&play.game).runners.iter().map(|r| r.id.clone()).collect();
    for a in &f.actors {
        ui.horizontal(|ui| {
            let score = a.score.map_or("--".into(), |s| format!("{s:2}"));
            let color = if a.up { p.accent } else { p.dim };
            ui.label(RichText::new(score).font(mono(18.0)).color(color));
            let name = RichText::new(&a.name).font(strong(18.0));
            ui.label(match (a.up, a.acted) {
                (true, _) => name.color(p.accent),
                (_, true) => name.color(p.dim),
                _ => name,
            });
            if a.up {
                ui.label(RichText::new("acts now").color(p.accent));
            }
            if a.looks != "unhurt" {
                ui.label(RichText::new(&a.looks).color(p.danger));
            }
        });
        let Some(id) = a.runner.as_ref().filter(|r| a.score.is_none() && mine.contains(r)) else { continue };
        let (Some(c), Some(s)) = (party.iter().find(|c| c.id == *id), &play.session) else { continue };
        ui.horizontal_wrapped(|ui| {
            let [base, dice] = c.initiative;
            if ui.button(format!("Roll initiative for {}", a.name)).clicked() {
                let mut rng = Rng::from_entropy();
                let rolled: i32 = (0..dice.clamp(0, 5)).map(|_| i32::from(rng.d6())).sum();
                s.initiative(id, base + rolled);
            }
            ui.label(format!("or {base} and"));
            ui.add(DragValue::new(&mut st.rolled).range(0..=30));
            ui.label("on real dice");
            if ui.add_enabled(st.rolled > 0, egui::Button::new("Tell")).clicked() {
                s.initiative(id, base + st.rolled);
                st.rolled = 0;
            }
        });
    }
}
