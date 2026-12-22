//! What the window keeps of an open campaign: as the gamemaster, or as a
//! player in someone else's. Also the way characters in one are kept: every
//! change goes to the campaign right away, and changes from the other side
//! show up in the open character.

use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chummer_core::catalog::Catalog;
use chummer_core::character::{Character, Track};
use chummer_core::engine::{compute, Sheet};
use chummer_core::settings::Settings;
use chummer_data::{Library, Loaded};
use chummer_net::campaign::{Campaign, Table};
use chummer_net::fight::hurt;
use chummer_net::game::Game;
use chummer_net::host::Host;
use chummer_net::protocol::Card;
use chummer_net::session::Session;
use chummer_net::share::Share;
use chummer_net::sync::merge;
use chummer_net::{lock, shared, Shared, Wake};
use eframe::egui;

use crate::roster::{calling, species};

/// How often changes are written at most.
const REST: Duration = Duration::from_millis(500);

/// Something that takes a while, done on another thread.
pub struct Task<T>(Receiver<T>);

impl<T: Send + 'static> Task<T> {
    pub fn start(ctx: &egui::Context, f: impl FnOnce() -> T + Send + 'static) -> Task<T> {
        let (send, receive) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(f());
            ctx.request_repaint();
        });
        Task(receive)
    }

    /// The result, once. `Err` while there is none yet.
    pub fn done(&self) -> Result<Option<T>, ()> {
        match self.0.try_recv() {
            Ok(t) => Ok(Some(t)),
            Err(TryRecvError::Empty) => Err(()),
            Err(TryRecvError::Disconnected) => Ok(None),
        }
    }
}

pub fn wake(ctx: &egui::Context) -> Wake {
    let ctx = ctx.clone();
    Arc::new(move || ctx.request_repaint())
}

/// What the table sees of a runner.
pub fn card_of(id: &str, rev: u64, player: &str, ch: &Character, s: &Sheet) -> Card {
    let edge = s.total("EDG");
    Card {
        id: id.into(),
        rev,
        name: ch.display_name().into(),
        line: format!("{} · {}", species(ch), calling(ch)),
        player: player.into(),
        created: ch.created(),
        physical: [ch.filled(Track::Physical), s.physical_cm.value, s.cm_overflow],
        stun: [ch.filled(Track::Stun), s.stun_cm.value],
        threshold: s.cm_threshold,
        edge: [(edge - ch.edge_used()).max(0), edge],
        initiative: [s.initiative.value, s.initiative.dice],
        wound: s.wound_modifier,
        soak: s.damage_resistance.value,
        dodge: s.dodge.value,
        armor: s.armor.value,
        ties: [edge, s.total("REA"), s.total("INT")],
    }
}

/// The gamemaster's.
pub struct Gm {
    pub table: Shared<Table>,
    pub host: Option<Host>,
    /// The rules of the campaign and the data that goes with them.
    pub rules: Option<(Settings, Catalog)>,
    pub problems: Vec<String>,
    saved: Campaign,
    written: Instant,
}

impl Gm {
    pub fn open(campaign: Campaign, library: &Library) -> Gm {
        let mut g = Gm {
            saved: campaign.clone(),
            table: shared(Table::new(campaign)),
            host: None,
            rules: None,
            problems: Vec::new(),
            written: Instant::now(),
        };
        g.read_rules(library);
        g.refresh(library);
        g
    }

    /// The rules or their custom data may be different now.
    pub fn read_rules(&mut self, library: &Library) {
        let mut t = lock(&self.table);
        let id = t.campaign.rules.clone();
        let (share, problems) = Share::gather(library, &id);
        self.problems = problems;
        self.rules = library.rules(&id).map(|r| {
            let mut one = Character { root: chummer_core::dom::Element::new("character") };
            one.root.set("settings", r.text("id"));
            let Loaded { settings, catalog, warnings } = library.load(&one);
            self.problems.extend(warnings.into_iter().filter(|w| !w.contains("not here")));
            (settings, catalog)
        });
        t.set_share(share, library.rules(&id).cloned());
        t.cards.clear();
    }

    /// Gives `f` the rules and data for a runner. Those of the campaign, with
    /// the id `rules`, are ready.
    pub fn with_rules<T>(
        &self,
        library: &Library,
        rules: &str,
        ch: &Character,
        f: impl FnOnce(&Settings, &Catalog) -> T,
    ) -> T {
        match &self.rules {
            Some((s, c)) if ch.root.text("settings").eq_ignore_ascii_case(rules) => f(s, c),
            _ => {
                let l = library.load(ch);
                f(&l.settings, &l.catalog)
            }
        }
    }

    /// Works out the numbers of runners that changed.
    pub fn refresh(&mut self, library: &Library) {
        let t = &mut *lock(&self.table);
        let known = |t: &Table, id: &str, rev: u64| t.card(id).is_some_and(|c| c.rev == rev);
        let old: Vec<_> = t.campaign.runners.iter().filter(|r| !known(t, &r.id, r.rev)).cloned().collect();
        for r in old {
            let ch = t.campaign.text(&r.id).and_then(|x| Character::parse(&x).map_err(|e| e.to_string()));
            let card = match ch {
                Ok(ch) => self.with_rules(library, &t.campaign.rules, &ch, |s, c| {
                    card_of(&r.id, r.rev, "", &ch, &compute(&ch, s, c))
                }),
                Err(e) => {
                    Card { id: r.id.clone(), rev: r.rev, name: r.name.clone(), line: e, ..Card::default() }
                }
            };
            t.cards.retain(|c| c.id != r.id);
            t.cards.push(card);
        }
        // In the order of the campaign, with who plays them.
        let c = &t.campaign;
        t.cards.retain(|k| c.runner(&k.id).is_some());
        t.cards.sort_by_key(|k| c.runners.iter().position(|r| r.id == k.id));
        for k in &mut t.cards {
            k.player = c.runner(&k.id).map_or(String::new(), |r| c.player_of(r).to_string());
        }
        t.refresh_fight();
    }

    /// Writes the campaign if it changed.
    pub fn keep(&mut self, now: bool) -> Result<(), String> {
        if !now && self.written.elapsed() < REST {
            return Ok(());
        }
        let t = lock(&self.table);
        if t.campaign != self.saved {
            self.saved = t.campaign.clone();
            self.written = Instant::now();
            t.campaign.save()?;
        }
        Ok(())
    }
}

impl Drop for Gm {
    fn drop(&mut self) {
        // Closing waits for the threads, which may want the table.
        self.host = None;
        let _ = self.keep(true);
    }
}

/// Changes a runner of the campaign.
pub fn change(
    t: &mut Table,
    id: &str,
    f: impl FnOnce(&mut Character) -> Result<(), String>,
) -> Result<(), String> {
    let mut ch = Character::parse(&t.campaign.text(id)?).map_err(|e| e.to_string())?;
    let before = ch.clone();
    f(&mut ch)?;
    if ch != before {
        t.campaign.put(id, &ch.to_xml())?;
    }
    Ok(())
}

/// Damage (or with a negative number, healing) for a runner.
pub fn damage(t: &mut Table, id: &str, stun: bool, boxes: i32) -> Result<(), String> {
    let c = t.card(id).cloned().ok_or("That runner is not in the campaign.")?;
    let ([_, p, over], [_, s]) = (c.physical, c.stun);
    change(t, id, |ch| {
        let now = [ch.filled(Track::Physical), ch.filled(Track::Stun)];
        let new = hurt(now, [p, s], over, stun, boxes);
        ch.set_filled(Track::Physical, new[0], p + over);
        ch.set_filled(Track::Stun, new[1], s);
        Ok(())
    })
}

/// A player's.
pub struct Play {
    pub game: Shared<Game>,
    pub session: Option<Session>,
    /// Chummer's data with the rules of the campaign.
    pub library: Library,
    seen: u64,
}

impl Play {
    pub fn open(game: Game, library: &Library) -> Play {
        let library = library.for_game(&game.dir);
        Play { seen: game.rules_seen, game: shared(game), session: None, library }
    }

    /// Reads the rules again if new ones came. Returns whether they did.
    pub fn refresh(&mut self, base: &Library) -> bool {
        let g = lock(&self.game);
        if g.rules_seen == self.seen {
            return false;
        }
        self.seen = g.rules_seen;
        self.library = base.for_game(&g.dir);
        true
    }

    pub fn read_again(&mut self, base: &Library) {
        self.library = base.for_game(&lock(&self.game).dir);
    }
}

/// Which character of a campaign is open, and the version of it.
pub struct Place {
    pub id: String,
    stamp: u64,
    /// The character as it was when it was last read or written.
    text: String,
    written: Instant,
}

impl Place {
    /// Whether it is time to write again.
    pub fn due(&self) -> bool {
        self.written.elapsed() >= REST
    }
}

#[derive(Default)]
pub enum Seat {
    #[default]
    None,
    Gm(Box<Gm>),
    Play(Box<Play>),
}

/// A newer version from the other side, and whether changes here were lost.
pub struct News {
    pub ch: Character,
    pub lost: bool,
}

impl Seat {
    fn stamp(&self, id: &str) -> Option<u64> {
        match self {
            Seat::None => None,
            Seat::Gm(g) => lock(&g.table).campaign.runner(id).map(|r| r.rev),
            Seat::Play(p) => lock(&p.game).held(id).map(|h| h.stamp),
        }
    }

    /// Reads a character. The version and the text belong together.
    pub fn read(&self, id: &str) -> Result<(Character, std::path::PathBuf, Place), String> {
        let gone = "That runner is not here any more.";
        let (stamp, text, path) = match self {
            Seat::None => return Err(gone.into()),
            Seat::Gm(g) => {
                let t = lock(&g.table);
                let c = &t.campaign;
                (c.runner(id).ok_or(gone)?.rev, c.text(id)?, c.path_of(id).ok_or(gone)?)
            }
            Seat::Play(p) => {
                let g = lock(&p.game);
                (g.held(id).ok_or(gone)?.stamp, g.text(id)?, g.path_of(id).ok_or(gone)?)
            }
        };
        let ch = Character::parse(&text).map_err(|e| e.to_string())?;
        Ok((ch, path, Place { id: id.into(), stamp, text, written: Instant::now() - REST }))
    }

    /// Whether the open character is still there, and whether it changed.
    pub fn moved(&self, at: &Place) -> Option<bool> {
        Some(self.stamp(&at.id)? != at.stamp)
    }

    /// Writes changes of the open character. Whoever else
    /// changed it meanwhile is not overwritten, unless it is the gamemaster
    /// who writes and it cannot be helped.
    pub fn write(&self, at: &mut Place, ch: &Character) -> Result<Option<News>, String> {
        let mine = ch.to_xml();
        let combine = |theirs: String, boss: bool| -> (String, bool, bool) {
            match merge(&at.text, &mine, &theirs) {
                Some(m) => (m, true, false),
                None if boss => (mine.clone(), false, false),
                None => (theirs, true, true),
            }
        };
        let (text, new, lost, stamp) = match self {
            Seat::None => return Err("The campaign is closed.".into()),
            Seat::Gm(g) => {
                let c = &mut lock(&g.table).campaign;
                let same = c.runner(&at.id).is_some_and(|r| r.rev == at.stamp);
                let (text, new, lost) =
                    if same { (mine.clone(), false, false) } else { combine(c.text(&at.id)?, true) };
                let stamp = c.put(&at.id, &text)?;
                (text, new, lost, stamp)
            }
            Seat::Play(p) => {
                let g = &mut lock(&p.game);
                let same = g.held(&at.id).is_some_and(|h| h.stamp == at.stamp);
                let (text, new, lost) =
                    if same { (mine.clone(), false, false) } else { combine(g.text(&at.id)?, false) };
                let stamp = g.put(&at.id, &text)?;
                (text, new, lost, stamp)
            }
        };
        let news = match new {
            true => Some(News { ch: Character::parse(&text).map_err(|e| e.to_string())?, lost }),
            false => None,
        };
        (at.stamp, at.text, at.written) = (stamp, text, Instant::now());
        Ok(news)
    }
}
