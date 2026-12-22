//! The campaign page: which campaign to open or join, and then the
//! gamemaster's table or the player's.

use std::net::SocketAddr;
use std::time::Duration;

use chummer_core::create::presets;
use chummer_data::Library;
use chummer_net::campaign::Campaign;
use chummer_net::game::Game;
use chummer_net::protocol::Announce;
use chummer_net::session::{ask_address, discover, find_again, Session};
use chummer_net::{lock, UDP_PORT};
use eframe::egui::{self, RichText, Ui};

use crate::app::App;
use crate::dice_panel::Test;
use crate::making::{books_at_right, STANDARD};
use crate::seat::{wake, Gm, Play, Seat, Task};
use crate::theme::{heading, strong, Palette};
use crate::widgets::{card, nothing};
use crate::{at_table, play};

/// What a page wants done once it is drawn.
pub enum Do {
    /// Opens the sheet of a runner.
    Open(String),
    /// Makes a new runner with this name.
    New(String),
    /// Copies the character that is open into the campaign.
    BringOpen,
    BringFile,
    /// Prints all runners.
    Print,
    Roll(Test),
    Leave,
    /// Puts the campaign away and leaves it.
    Remove,
    /// The campaign uses other rules now.
    Rules(String),
    Connect,
    Fail(String),
}

type Found = Vec<(SocketAddr, Announce)>;

#[derive(Default)]
pub struct State {
    /// Campaigns and games on this computer.
    lists: Option<(Vec<Campaign>, Vec<Game>, Vec<String>)>,
    name: String,
    rules: String,
    looking: Option<Task<Found>>,
    found: Found,
    looked: bool,
    address: String,
    asking: Option<Task<Result<(SocketAddr, Announce), String>>>,
    problem: String,
    /// The game about to be joined.
    joining: Option<(SocketAddr, Game)>,
    pub gm: at_table::State,
    pub play: play::State,
    connecting: Option<Task<Result<(SocketAddr, Announce), String>>>,
}

pub fn rules_name<'a>(library: &'a Library, id: &str) -> &'a str {
    library.rules(id).map_or("Rules that are not here", |r| r.text("name").trim())
}

/// A menu with all rules, which takes the rest of the line. Returns the one that was chosen.
pub fn choose_rules(ui: &mut Ui, p: &Palette, library: &Library, now: &str) -> Option<String> {
    let mut out = None;
    let r = egui::ComboBox::from_id_salt("rules")
        .selected_text(rules_name(library, now))
        .width(280.0)
        .show_ui(ui, |ui| {
            ui.set_width(440.0);
            // One's own first.
            let mut all: Vec<_> = presets(library.base()).collect();
            all.sort_by_key(|r| !library.is_own(r.text("id")));
            for r in all {
                ui.horizontal(|ui| {
                    let id = r.text("id");
                    if ui.selectable_label(id == now, r.text("name").trim()).clicked() {
                        out = Some(id.to_string());
                    }
                    books_at_right(ui, p, r, library.base());
                });
            }
        });
    let l = ui.label("Rules");
    r.response.labelled_by(l.id);
    if let Some(r) = library.rules(now) {
        books_at_right(ui, p, r, library.base());
    }
    out
}

pub fn field(ui: &mut Ui, name: &str, text: &mut String, width: f32) -> egui::Response {
    let l = ui.label(name);
    ui.add(egui::TextEdit::singleline(text).desired_width(width)).labelled_by(l.id)
}

pub fn show(ui: &mut Ui, p: &Palette, app: &mut App) {
    let mut seat = std::mem::take(&mut app.seat);
    let open = app.open.as_ref().filter(|o| o.place.is_none()).map(|o| o.ch.display_name().to_string());
    let mut acts = Vec::new();
    let mut next = None;
    match &mut seat {
        Seat::None => next = lobby(ui, p, app),
        Seat::Gm(g) => at_table::show(ui, p, &mut app.campaign_ui.gm, g, &app.library, open, &mut acts),
        Seat::Play(g) => play::show(ui, p, &mut app.campaign_ui.play, g, open, &mut acts),
    }
    app.seat = next.unwrap_or(seat);
    if let Some(t) = &app.campaign_ui.connecting {
        if let Ok(r) = t.done() {
            app.campaign_ui.connecting = None;
            if let Seat::Play(g) = &mut app.seat {
                match r {
                    Some(Ok((addr, _))) => connect(g, addr, ui.ctx()),
                    Some(Err(e)) => lock(&g.game).error = Some(e),
                    None => {}
                }
            }
        }
    }
    app.campaign_ui.play.connecting = app.campaign_ui.connecting.is_some();
    for a in acts {
        act(app, ui.ctx(), a);
    }
}

fn connect(g: &mut Play, addr: SocketAddr, ctx: &egui::Context) {
    lock(&g.game).error = None;
    g.session = Some(Session::start(g.game.clone(), addr, wake(ctx)));
}

/// Puts a character in the campaign that is open and shows it.
fn bring(app: &mut App, mut ch: chummer_core::character::Character) -> Result<(), String> {
    let id = match &mut app.seat {
        Seat::None => return Ok(()),
        Seat::Gm(g) => {
            let t = &mut *lock(&g.table);
            if let Some(r) = &t.rules {
                chummer_net::campaign::fit(&mut ch, r)?;
            }
            t.campaign.add(None, &ch, None)?.0
        }
        Seat::Play(g) => {
            let mut game = lock(&g.game);
            if let Some(r) = g.library.rules(&game.rules) {
                chummer_net::campaign::fit(&mut ch, r)?;
            }
            let id = game.bring(&ch)?;
            drop(game);
            if let Some(s) = &g.session {
                s.hurry();
            }
            id
        }
    };
    app.go_seated(&id);
    Ok(())
}

fn act(app: &mut App, ctx: &egui::Context, a: Do) {
    let result = match a {
        Do::Open(id) => {
            app.go_seated(&id);
            Ok(())
        }
        Do::New(name) => {
            let made = match &app.seat {
                Seat::None => return,
                Seat::Gm(g) => app.library.begin(&lock(&g.table).campaign.rules),
                Seat::Play(g) => g.library.begin(&lock(&g.game).rules),
            };
            made.and_then(|mut ch| {
                ch.root.set("alias", name);
                bring(app, ch)
            })
        }
        Do::BringOpen => match app.open.as_ref().map(|o| o.ch.clone()) {
            Some(ch) => bring(app, ch),
            None => Ok(()),
        },
        Do::BringFile => {
            let file = rfd::FileDialog::new().add_filter("Chummer character", &["chum5"]).pick_file();
            match file.map(|f| chummer_data::load_character(&f)) {
                Some(ch) => ch.map_err(|e| e.to_string()).and_then(|ch| bring(app, ch)),
                None => Ok(()),
            }
        }
        Do::Print => {
            app.print_ui.ask(crate::print::Who::Party);
            Ok(())
        }
        Do::Roll(t) => {
            app.dice.load(t);
            Ok(())
        }
        Do::Leave => {
            app.leave();
            Ok(())
        }
        Do::Remove => {
            let what = match &app.seat {
                Seat::None => return,
                Seat::Gm(g) => {
                    let t = lock(&g.table);
                    (t.campaign.dir.clone(), t.campaign.name.clone())
                }
                Seat::Play(g) => {
                    let g = lock(&g.game);
                    (g.dir.clone(), g.campaign.clone())
                }
            };
            app.leave();
            match app.home() {
                Some(h) => chummer_net::put_away(&h, &what.0, &what.1).map(|to| {
                    app.campaign_ui.problem = format!("The campaign is in {} now.", to.display());
                }),
                None => Ok(()),
            }
        }
        Do::Rules(id) => {
            let mut result = Ok(());
            if let (Seat::Gm(g), Some(r)) = (&mut app.seat, app.library.rules(&id)) {
                result = lock(&g.table).campaign.set_rules(r).and_then(|not| match not.is_empty() {
                    true => Ok(()),
                    false => Err(not.join("\n")),
                });
            }
            app.campaign_rules();
            result
        }
        Do::Connect => {
            if let Seat::Play(g) = &app.seat {
                let g = lock(&g.game);
                let (id, address) = (g.id.clone(), g.address.clone());
                app.campaign_ui.connecting = Some(Task::start(ctx, move || find_again(&id, &address)));
            }
            Ok(())
        }
        Do::Fail(e) => Err(e),
    };
    if let Err(e) = result {
        app.fail(e);
    }
}

fn lobby(ui: &mut Ui, p: &Palette, app: &mut App) -> Option<Seat> {
    let Some(home) = app.home() else {
        nothing(
            ui,
            p,
            "There is no folder for settings on this computer, so there is no place for campaigns.",
        );
        return None;
    };
    let st = &mut app.campaign_ui;
    let (campaigns, games, bad) = st.lists.get_or_insert_with(|| {
        let ((c, mut bad), (g, more)) = (Campaign::all(&home), Game::all(&home));
        bad.extend(more);
        (c, g, bad)
    });
    for b in bad {
        ui.label(RichText::new(format!("A campaign did not open. {b}")).color(p.danger));
    }
    if !st.problem.is_empty() {
        ui.label(RichText::new(&st.problem).color(p.warm));
    }
    let mut out = None;
    let library = &app.library;
    let ctx = ui.ctx().clone();
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        card(ui, p, "I am the gamemaster", |ui| {
            for c in campaigns.iter() {
                ui.horizontal(|ui| {
                    if ui.button(RichText::new(&c.name).font(strong(19.0))).clicked() {
                        out = Some(Seat::Gm(Box::new(Gm::open(c.clone(), library))));
                    }
                    let n = c.runners.len();
                    let runners = if n == 1 { "runner" } else { "runners" };
                    let text = format!("{n} {runners}, {}", rules_name(library, &c.rules));
                    ui.label(RichText::new(text).color(p.dim));
                });
            }
            if campaigns.is_empty() {
                nothing(ui, p, "A campaign holds the party, fights and notes, and can be opened to players on other computers.");
            }
            ui.separator();
            ui.label(RichText::new("A new campaign").font(strong(17.0)));
            ui.horizontal(|ui| field(ui, "Campaign name", &mut st.name, 260.0));
            if st.rules.is_empty() {
                st.rules = STANDARD.into();
            }
            ui.horizontal(|ui| {
                if let Some(id) = choose_rules(ui, p, library, &st.rules) {
                    st.rules = id;
                }
            });
            if ui.button("Create campaign").clicked() {
                match Campaign::create(&home, &st.name, &st.rules) {
                    Ok(c) => out = Some(Seat::Gm(Box::new(Gm::open(c, library)))),
                    Err(e) => st.problem = e,
                }
            }
        });
        let ui = &mut cols[1];
        card(ui, p, "I am a player", |ui| {
            for g in games.iter() {
                ui.horizontal(|ui| {
                    if ui.button(RichText::new(&g.campaign).font(strong(19.0))).clicked() {
                        out = Some(Seat::Play(Box::new(Play::open(g.clone(), library))));
                    }
                    ui.label(RichText::new(format!("{} with {}", g.player, g.host)).color(p.dim));
                });
            }
            ui.separator();
            ui.label(RichText::new("Join a campaign").font(strong(17.0)));
            if let Some(found) = st.looking.as_ref().and_then(|t| t.done().ok()) {
                (st.looking, st.found, st.looked) = (None, found.unwrap_or_default(), true);
            }
            if let Some(answer) = st.asking.as_ref().and_then(|t| t.done().ok()) {
                st.asking = None;
                match answer {
                    Some(Ok(f)) => {
                        st.found.retain(|g| g.1.id != f.1.id);
                        st.found.push(f);
                        st.problem.clear();
                    }
                    Some(Err(e)) => st.problem = e,
                    None => {}
                }
            }
            let busy = st.looking.is_some() || st.asking.is_some();
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy, egui::Button::new("Look for games nearby")).clicked() {
                    st.looking = Some(Task::start(&ctx, || discover(Duration::from_millis(1_500), UDP_PORT)));
                }
                if busy {
                    ui.spinner();
                }
            });
            ui.horizontal(|ui| {
                field(ui, "Or at this address", &mut st.address, 190.0);
                let ready = !busy && !st.address.trim().is_empty();
                if ui.add_enabled(ready, egui::Button::new("Ask there")).clicked() {
                    let a = st.address.clone();
                    st.asking = Some(Task::start(&ctx, move || ask_address(&a)));
                }
            });
            if st.looked && st.found.is_empty() && !busy {
                nothing(ui, p, "Nobody nearby is hosting. Not every network lets computers find each other: try the address.");
            }
            for (addr, a) in &st.found {
                let text = format!("{}, hosted by {}", a.campaign, a.host);
                let on = st.joining.as_ref().is_some_and(|j| j.1.id == a.id);
                if ui.selectable_label(on, text).clicked() {
                    match Game::with(&home, a) {
                        Ok(g) => st.joining = Some((*addr, g)),
                        Err(e) => st.problem = e,
                    }
                }
            }
            if let Some((addr, g)) = &mut st.joining {
                ui.horizontal(|ui| field(ui, "Your name", &mut g.player, 220.0));
                ui.horizontal(|ui| field(ui, "Join code", &mut g.code, 110.0));
                let ready = !g.player.trim().is_empty() && !g.code.trim().is_empty();
                let join = egui::Button::new(RichText::new("Join").font(heading(16.0)));
                if ui.add_enabled(ready, join).clicked() {
                    let mut play = Play::open(g.clone(), library);
                    connect(&mut play, *addr, &ctx);
                    out = Some(Seat::Play(Box::new(play)));
                }
            }
        });
    });
    if let Some(s) = &out {
        // What the gamemaster rolls is a secret unless they say otherwise.
        app.dice.open = matches!(s, Seat::Play(_));
        app.campaign_ui = State::default();
    }
    out
}
