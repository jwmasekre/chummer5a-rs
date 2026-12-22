//! The gamemaster's page of a campaign: the party, fights, the people they
//! play, notes, and the players.

use std::collections::BTreeSet;

use chummer_core::character::{Currency, Track};
use chummer_core::dice::Rng;
use chummer_data::Library;
use chummer_net::campaign::{new_code, Campaign, Note, Table};
use chummer_net::host::{local_address, Host};
use chummer_net::protocol::Card;
use chummer_net::{lock, TCP_PORT, UDP_PORT};
use eframe::egui::{self, DragValue, RichText, Ui};

use crate::campaign::{choose_rules, field, Do};
use crate::fight;
use crate::play::{figures, monitors, newcomers};
use crate::seat::{change, wake, Gm};
use crate::sheet::named;
use crate::theme::{heading, mono, strong, Palette};
use crate::widgets::{card, nothing};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Party,
    Fight,
    Cast,
    Journal,
    Players,
}

impl Tab {
    pub const ALL: [(Tab, &'static str); 5] = [
        (Tab::Party, "Party"),
        (Tab::Fight, "Fight"),
        (Tab::Cast, "Cast"),
        (Tab::Journal, "Journal"),
        (Tab::Players, "Players and rules"),
    ];
}

pub struct State {
    pub tab: Tab,
    /// The runners a reward is for. None: everyone.
    left_out: BTreeSet<String>,
    karma: i32,
    nuyen: i32,
    reason: String,
    said: String,
    name: String,
    removing: Option<String>,
    host_name: String,
    port: u16,
    udp_port: u16,
    pub rng: Rng,
    pub fight: fight::State,
}

impl Default for State {
    fn default() -> Self {
        State {
            tab: Tab::Party,
            left_out: BTreeSet::new(),
            karma: 0,
            nuyen: 0,
            reason: String::new(),
            said: String::new(),
            name: String::new(),
            removing: None,
            host_name: String::new(),
            port: TCP_PORT,
            udp_port: UDP_PORT,
            rng: Rng::from_entropy(),
            fight: fight::State::default(),
        }
    }
}

#[cfg(test)]
impl State {
    pub fn reward(&mut self, karma: i32, nuyen: i32, reason: &str) {
        (self.karma, self.nuyen, self.reason) = (karma, nuyen, reason.into());
    }

    pub fn use_ports(&mut self, tcp: u16, udp: u16) {
        (self.port, self.udp_port) = (tcp, udp);
    }
}

/// What has to wait until the table is no longer in use here.
#[derive(Default)]
pub struct Later {
    start: bool,
    stop: bool,
}

pub fn show(
    ui: &mut Ui,
    p: &Palette,
    st: &mut State,
    gm: &mut Gm,
    library: &Library,
    open: Option<String>,
    acts: &mut Vec<Do>,
) {
    let mut later = Later::default();
    let hosting = gm.host.as_ref().map(|h| (h.port, h.udp_port.is_some()));
    {
        let t = &mut *lock(&gm.table);
        header(ui, p, st, t, hosting, acts);
        for w in &gm.problems {
            ui.label(RichText::new(w).color(p.warm));
        }
        let offers = t.campaign.offers.len();
        ui.horizontal_wrapped(|ui| {
            for (tab, name) in Tab::ALL {
                let text = match (tab, offers) {
                    (Tab::Players, 1..) => RichText::new(format!("{name} ({offers})")).color(p.warm),
                    _ => RichText::new(name),
                };
                ui.selectable_value(&mut st.tab, tab, text);
            }
        });
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt(format!("{:?}", st.tab)).auto_shrink(false).show(ui, |ui| {
            ui.set_width(ui.available_width() - 8.0);
            match st.tab {
                Tab::Party => party(ui, p, st, t, open.as_deref(), acts),
                Tab::Fight => fight::show(ui, p, &mut st.fight, &mut st.rng, t, library, acts),
                Tab::Cast => fight::cast(ui, p, &mut st.fight, &mut t.campaign, library),
                Tab::Journal => journal(ui, p, &mut t.campaign),
                Tab::Players => players(ui, p, st, t, library, hosting, &mut later, acts),
            }
        });
    }
    if later.stop {
        gm.host = None;
        let mut t = lock(&gm.table);
        t.seats.clear();
        t.note("Hosting stopped");
    }
    if later.start {
        let name = if st.host_name.trim().is_empty() { "The gamemaster" } else { st.host_name.trim() };
        match Host::start(gm.table.clone(), name, st.port, st.udp_port, wake(ui.ctx())) {
            Ok(h) => gm.host = Some(h),
            Err(e) => acts.push(Do::Fail(e)),
        }
    }
}

fn header(
    ui: &mut Ui,
    p: &Palette,
    st: &mut State,
    t: &Table,
    hosting: Option<(u16, bool)>,
    acts: &mut Vec<Do>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(t.campaign.name.to_uppercase()).font(heading(24.0)).color(p.text));
        ui.add_space(10.0);
        let here = t.campaign.players.iter().filter(|x| t.here(&x.key)).count();
        match hosting {
            Some(_) => {
                let word = if here == 1 { "player" } else { "players" };
                let text = format!("Hosting, code {}, {here} {word} here", t.campaign.code);
                ui.label(RichText::new(text).color(p.accent));
            }
            None => {
                ui.label(RichText::new("Not open to players").color(p.dim));
                if st.tab != Tab::Players && ui.button("Host…").clicked() {
                    st.tab = Tab::Players;
                }
            }
        }
        if ui.button("Close campaign").clicked() {
            acts.push(Do::Leave);
        }
    });
}

fn party(ui: &mut Ui, p: &Palette, st: &mut State, t: &mut Table, open: Option<&str>, acts: &mut Vec<Do>) {
    let cards = t.cards.clone();
    if cards.is_empty() {
        nothing(
            ui,
            p,
            "There are no runners yet. Players bring theirs when they join, or you add them here.",
        );
    }
    ui.columns(2, |cols| {
        for (i, c) in cards.iter().enumerate() {
            card(&mut cols[i % 2], p, &c.name, |ui| runner(ui, p, st, t, c, acts));
        }
    });
    ui.columns(2, |cols| {
        if cards.iter().any(|c| c.created) {
            card(&mut cols[0], p, "Rewards", |ui| rewards(ui, p, st, t, &cards, acts));
        }
        if !cards.is_empty() {
            card(&mut cols[0], p, "On paper", |ui| {
                ui.label(RichText::new("All runners in one document, short or in full.").color(p.dim));
                if ui.button("Print the party").clicked() {
                    acts.push(Do::Print);
                }
            });
        }
        card(&mut cols[1], p, "Add a runner", |ui| newcomers(ui, &mut st.name, open, acts));
    });
}

fn runner(ui: &mut Ui, p: &Palette, st: &mut State, t: &mut Table, c: &Card, acts: &mut Vec<Do>) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(&c.line).font(strong(16.0)).color(p.accent));
        if !c.created {
            ui.label(RichText::new("In creation").color(p.warm));
        }
    });
    if c.created {
        figures(ui, p, c);
        if let Some([physical, stun]) = monitors(ui, p, c) {
            let done = change(t, &c.id, |ch| {
                ch.set_filled(Track::Physical, physical, c.physical[1] + c.physical[2]);
                ch.set_filled(Track::Stun, stun, c.stun[1]);
                Ok(())
            });
            acts.extend(done.err().map(Do::Fail));
        }
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if named(ui, "Open sheet", format!("Open {}", c.name), true).clicked() {
            acts.push(Do::Open(c.id.clone()));
        }
        let shown = if c.player.is_empty() { "Nobody" } else { &c.player };
        let mut to = None;
        let l = ui.label(RichText::new("Played by").color(p.dim));
        let r = egui::ComboBox::from_id_salt(("player", &c.id)).selected_text(shown).show_ui(ui, |ui| {
            if ui.selectable_label(c.player.is_empty(), "Nobody").clicked() {
                to = Some(None);
            }
            for x in &t.campaign.players {
                if ui.selectable_label(x.name == c.player, &x.name).clicked() {
                    to = Some(Some(x.key.clone()));
                }
            }
        });
        r.response.labelled_by(l.id);
        if let Some(to) = to {
            if let Some(r) = t.campaign.runners.iter_mut().find(|r| r.id == c.id) {
                r.player = to;
            }
        }
        if st.removing.as_ref() == Some(&c.id) {
            ui.label("Take out of the campaign?");
            if ui.button(RichText::new("Yes").color(p.danger)).clicked() {
                acts.extend(t.campaign.remove(&c.id).err().map(Do::Fail));
                st.removing = None;
            }
            if ui.button("No").clicked() {
                st.removing = None;
            }
        } else if named(ui, "Remove…", format!("Remove {}", c.name), true).clicked() {
            st.removing = Some(c.id.clone());
        }
    });
}

fn rewards(ui: &mut Ui, p: &Palette, st: &mut State, t: &mut Table, cards: &[Card], acts: &mut Vec<Do>) {
    ui.horizontal_wrapped(|ui| {
        for c in cards.iter().filter(|c| c.created) {
            let mut on = !st.left_out.contains(&c.id);
            if ui.checkbox(&mut on, &c.name).changed() {
                if on {
                    st.left_out.remove(&c.id);
                } else {
                    st.left_out.insert(c.id.clone());
                }
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        let l = ui.label("Karma each");
        ui.add(DragValue::new(&mut st.karma).range(-999..=999)).labelled_by(l.id);
        let l = ui.label("Nuyen each");
        ui.add(DragValue::new(&mut st.nuyen).speed(100).range(-9_999_999..=9_999_999)).labelled_by(l.id);
    });
    ui.horizontal(|ui| field(ui, "What for", &mut st.reason, 260.0));
    let to: Vec<&Card> = cards.iter().filter(|c| c.created && !st.left_out.contains(&c.id)).collect();
    let ready = !to.is_empty() && (st.karma != 0 || st.nuyen != 0);
    if ui.add_enabled(ready, egui::Button::new("Hand out")).clicked() {
        let reason = if st.reason.trim().is_empty() { "Reward" } else { st.reason.trim() };
        let (mut got, mut not) = (Vec::new(), Vec::new());
        for c in &to {
            let done = change(t, &c.id, |ch| {
                for (kind, amount) in [(Currency::Karma, st.karma), (Currency::Nuyen, st.nuyen)] {
                    if amount != 0 {
                        ch.record_manual(kind, amount.into(), reason, &crate::store::now())?;
                    }
                }
                Ok(())
            });
            match done {
                Ok(()) => got.push(c.name.as_str()),
                Err(e) => not.push(format!("{} gets nothing: {e}.", c.name)),
            }
        }
        if !got.is_empty() {
            st.said = format!("{} karma and {}¥ for {}.", st.karma, st.nuyen, got.join(", "));
            t.note(format!("{reason}: {}", st.said));
            (st.karma, st.nuyen) = (0, 0);
            st.reason.clear();
        }
        acts.extend((!not.is_empty()).then(|| Do::Fail(not.join("\n"))));
    }
    if !st.said.is_empty() {
        ui.label(RichText::new(&st.said).color(p.accent));
    }
}

fn journal(ui: &mut Ui, p: &Palette, c: &mut Campaign) {
    if ui.button("New note").clicked() {
        c.journal.insert(0, Note { title: format!("Note {}", c.journal.len() + 1), ..Note::default() });
    }
    if c.journal.is_empty() {
        nothing(ui, p, "Notes about sessions, plans and secrets. The players only see those you share.");
    }
    let mut gone = None;
    for (i, n) in c.journal.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            card(ui, p, "", |ui| {
                ui.horizontal(|ui| {
                    field(ui, "Title", &mut n.title, 320.0);
                    ui.checkbox(&mut n.shared, "The players can read it");
                    // Nothing to lose, so no question.
                    if n.text.is_empty() && ui.button("Delete").clicked() {
                        gone = Some(i);
                    }
                });
                let l = egui::TextEdit::multiline(&mut n.text).desired_width(f32::INFINITY).desired_rows(4);
                let r = ui.add(l);
                let title = n.title.clone();
                r.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, format!("Text of {title}"))
                });
            });
        });
    }
    if let Some(i) = gone {
        c.journal.remove(i);
    }
}

#[allow(clippy::too_many_arguments)]
fn players(
    ui: &mut Ui,
    p: &Palette,
    st: &mut State,
    t: &mut Table,
    library: &Library,
    hosting: Option<(u16, bool)>,
    later: &mut Later,
    acts: &mut Vec<Do>,
) {
    if !t.campaign.offers.is_empty() {
        card(ui, p, "Changed between sessions", |ui| offers(ui, p, t, acts));
    }
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        card(ui, p, "Hosting", |ui| match hosting {
            None => {
                ui.horizontal(|ui| field(ui, "What players see you as", &mut st.host_name, 200.0));
                ui.horizontal(|ui| {
                    let l = ui.label("Port");
                    ui.add(DragValue::new(&mut st.port).range(0..=65_535)).labelled_by(l.id);
                    ui.label(RichText::new("only matters if you play over the internet").color(p.dim));
                });
                let text = RichText::new("Start hosting").font(heading(16.0));
                later.start = ui.button(text).clicked();
                nothing(ui, p, "Nothing is encrypted. Use a home network, or a VPN such as Tailscale over the internet.");
            }
            Some((port, seen)) => {
                ui.horizontal(|ui| {
                    ui.label("Join code");
                    ui.label(RichText::new(&t.campaign.code).font(mono(26.0)).color(p.accent));
                    if ui.button("New code").clicked() {
                        t.campaign.code = new_code();
                    }
                });
                let address = local_address().map_or("this computer's address".into(), |a| a.to_string());
                let address = if port == TCP_PORT { address } else { format!("{address}:{port}") };
                ui.label(format!("Players on the same network find the campaign by themselves, or at {address}"));
                if !seen {
                    ui.label(RichText::new("Another program is in the way of finding it: players need the address.").color(p.warm));
                }
                later.stop = ui.button("Stop hosting").clicked();
            }
        });
        card(ui, p, "Players", |ui| {
            if t.campaign.players.is_empty() {
                nothing(ui, p, "Nobody has joined yet.");
            }
            let (mut gone, mut out) = (None, None);
            for x in &t.campaign.players {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&x.name).font(strong(18.0)));
                    let theirs = |r: &&chummer_net::campaign::Runner| r.player.as_ref() == Some(&x.key);
                    let all: Vec<&str> = t.campaign.runners.iter().filter(theirs).map(|r| r.name.as_str()).collect();
                    ui.label(RichText::new(all.join(", ")).color(p.dim));
                    if t.here(&x.key) {
                        ui.label(RichText::new("here").color(p.accent));
                        if named(ui, "End session", format!("End the session of {}", x.name), true).clicked() {
                            out = Some(x.key.clone());
                        }
                    } else if all.is_empty()
                        && named(ui, "Forget", format!("Forget {}", x.name), true).clicked()
                    {
                        gone = Some(x.key.clone());
                    }
                });
            }
            if let Some(k) = out {
                t.dismiss(&k);
            }
            if let Some(k) = gone {
                t.campaign.players.retain(|x| x.key != k);
            }
        });
        let ui = &mut cols[1];
        card(ui, p, "The campaign", |ui| {
            ui.horizontal(|ui| field(ui, "Name", &mut t.campaign.name, 260.0));
            ui.horizontal(|ui| {
                if let Some(id) = choose_rules(ui, p, library, &t.campaign.rules) {
                    acts.push(Do::Rules(id));
                }
            });
            nothing(ui, p, "All runners follow these rules. The players get them from you, with the custom data they use.");
            if st.removing.as_deref() == Some("") {
                ui.label("Everything stays in a folder named \"removed\", but the campaign is no longer listed here.");
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("Yes, remove it").color(p.danger)).clicked() {
                        acts.push(Do::Remove);
                    }
                    if ui.button("No").clicked() {
                        st.removing = None;
                    }
                });
            } else if ui.button("Remove campaign…").clicked() {
                st.removing = Some(String::new());
            }
        });
        if !t.log.is_empty() {
            card(ui, p, "What happened", |ui| {
                for l in t.log.iter().rev().take(15) {
                    ui.label(l);
                }
            });
        }
    });
}

fn offers(ui: &mut Ui, p: &Palette, t: &mut Table, acts: &mut Vec<Do>) {
    let mut decided = None;
    for o in &t.campaign.offers {
        let Some(r) = t.campaign.runner(&o.runner) else { continue };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&r.name).font(strong(18.0)));
            ui.label(RichText::new(t.campaign.player_of(r)).color(p.dim));
            if named(ui, "Accept", format!("Accept changes to {}", r.name), true).clicked() {
                decided = Some((r.id.clone(), true));
            }
            if named(ui, "Refuse", format!("Refuse changes to {}", r.name), true).clicked() {
                decided = Some((r.id.clone(), false));
            }
        });
        o.summary.iter().for_each(|s| {
            ui.label(s);
        });
        if t.campaign.undoes(o) {
            let text = "You changed this runner too since then. Accepting undoes what you did.";
            ui.label(RichText::new(text).color(p.warm));
        }
    }
    if let Some((id, yes)) = decided {
        let name = t.campaign.runner(&id).map_or(String::new(), |r| r.name.clone());
        acts.extend(t.campaign.decide(&id, yes).err().map(Do::Fail));
        t.note(format!("{} the changes to {name}", if yes { "Accepted" } else { "Refused" }));
    }
}
