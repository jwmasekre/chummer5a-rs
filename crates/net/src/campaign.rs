//! A gamemaster's campaign, in a folder of its own: `campaign.json`, the
//! runners in `runners`, and what players offered in `offers`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chummer_core::character::Character;
use chummer_core::create::follow;
use chummer_core::dom::Element;
use chummer_data::write_whole;
use serde::{Deserialize, Serialize};

use crate::fight::{Fight, Npc};
use crate::protocol::{ActorView, Card, FightView, Rolled, View};
use crate::share::Share;
use crate::sync::summary;
use crate::{free_name, id_ok, new_id};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Player {
    /// A secret between this player and the gamemaster.
    pub key: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Runner {
    pub id: String,
    pub file: String,
    pub name: String,
    /// The key of the player.
    pub player: Option<String>,
    /// Goes up with every change.
    pub rev: u64,
}

/// A page of the campaign's journal.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub title: String,
    pub text: String,
    /// Whether the players can read it.
    pub shared: bool,
}

/// What a player changed between sessions. The character is in a file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Offer {
    pub runner: String,
    /// The version the gamemaster had then.
    pub rev: u64,
    /// It would undo changes of the gamemaster.
    pub over: bool,
    pub summary: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Campaign {
    pub id: String,
    pub name: String,
    /// How characters refer to the rules everyone uses.
    pub rules: String,
    /// What players need to join.
    pub code: String,
    pub players: Vec<Player>,
    pub runners: Vec<Runner>,
    pub cast: Vec<Npc>,
    pub fight: Option<Fight>,
    pub journal: Vec<Note>,
    pub offers: Vec<Offer>,
    /// The runners whose last offer was accepted.
    pub accepted: Vec<String>,
    next_npc: u64,
    #[serde(skip)]
    pub dir: PathBuf,
}

/// Six letters and digits that are not mistaken for each other.
pub fn new_code() -> String {
    const LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let random = uuid::Uuid::new_v4();
    // The seventh and ninth byte are not all random.
    random.as_bytes().iter().take(6).map(|b| LETTERS[usize::from(*b) % 32] as char).collect()
}

/// Makes a character follow the rules of the campaign.
pub fn fit(ch: &mut Character, rules: &Element) -> Result<(), String> {
    if ch.root.text("settings").eq_ignore_ascii_case(rules.text("id")) {
        return Ok(());
    }
    if !ch.created() && ch.root.text("buildmethod") != rules.text("buildmethod") {
        return Err(format!(
            "{} is still being created, in another way than the rules of this campaign say.",
            ch.display_name()
        ));
    }
    follow(ch, rules);
    Ok(())
}

impl Campaign {
    /// A new campaign in a new folder inside `home`.
    pub fn create(home: &Path, name: &str, rules: &str) -> Result<Campaign, String> {
        let id = new_id();
        let dir = home.join("campaigns").join(&id);
        fs::create_dir_all(dir.join("runners")).map_err(|e| format!("{}: {e}", dir.display()))?;
        let name = if name.trim().is_empty() { "Campaign" } else { name.trim() };
        let c = Campaign {
            id,
            name: name.into(),
            rules: rules.into(),
            code: new_code(),
            dir,
            ..Campaign::default()
        };
        c.save()?;
        Ok(c)
    }

    pub fn open(dir: &Path) -> Result<Campaign, String> {
        let path = dir.join("campaign.json");
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut c: Campaign = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        c.dir = dir.to_path_buf();
        Ok(c)
    }

    /// Every campaign in `home`, and what is wrong with the others.
    pub fn all(home: &Path) -> (Vec<Campaign>, Vec<String>) {
        let (mut good, mut bad) = (Vec::new(), Vec::new());
        for e in fs::read_dir(home.join("campaigns")).into_iter().flatten().flatten() {
            if e.path().join("campaign.json").is_file() {
                match Campaign::open(&e.path()) {
                    Ok(c) => good.push(c),
                    Err(e) => bad.push(e),
                }
            }
        }
        good.sort_by_key(|c| c.name.to_lowercase());
        (good, bad)
    }

    pub fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_whole(&self.dir.join("campaign.json"), &text, false).map_err(|e| e.to_string())
    }

    pub fn runner(&self, id: &str) -> Option<&Runner> {
        self.runners.iter().find(|r| r.id == id)
    }

    fn runner_mut(&mut self, id: &str) -> Option<&mut Runner> {
        self.runners.iter_mut().find(|r| r.id == id)
    }

    pub fn player(&self, key: &str) -> Option<&Player> {
        self.players.iter().find(|p| p.key == key)
    }

    pub fn player_of(&self, r: &Runner) -> &str {
        r.player.as_deref().and_then(|k| self.player(k)).map_or("", |p| &p.name)
    }

    pub fn path_of(&self, id: &str) -> Option<PathBuf> {
        Some(self.dir.join("runners").join(&self.runner(id)?.file))
    }

    pub fn text(&self, id: &str) -> Result<String, String> {
        let path = self.path_of(id).ok_or("That runner is not in the campaign.")?;
        fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Replaces a runner. Returns the new version.
    pub fn put(&mut self, id: &str, text: &str) -> Result<u64, String> {
        let ch = Character::parse(text).map_err(|e| e.to_string())?;
        let path = self.path_of(id).ok_or("That runner is not in the campaign.")?;
        write_whole(&path, text, true).map_err(|e| e.to_string())?;
        let r = self.runner_mut(id).expect("it has a path");
        r.name = ch.display_name().to_string();
        r.rev += 1;
        let rev = r.rev;
        self.save()?;
        Ok(rev)
    }

    /// Takes in a runner. Its id is the player's, or new.
    pub fn add(
        &mut self,
        id: Option<&str>,
        ch: &Character,
        player: Option<&str>,
    ) -> Result<(String, String), String> {
        let id = id.map_or_else(new_id, str::to_string);
        if !id_ok(&id) || self.runner(&id).is_some() {
            return Err("There is a runner with this id already.".into());
        }
        let name = ch.display_name().to_string();
        let dir = self.dir.join("runners");
        let taken = |n: &str| self.runners.iter().any(|r| r.file.eq_ignore_ascii_case(n));
        let file = free_name(&dir, &name, taken);
        let text = ch.to_xml();
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        write_whole(&dir.join(&file), &text, false).map_err(|e| e.to_string())?;
        self.runners.push(Runner { id: id.clone(), file, name, player: player.map(Into::into), rev: 1 });
        self.save()?;
        Ok((id, text))
    }

    /// Takes a runner out. The file stays, as `.bak`.
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        let path = self.path_of(id).ok_or("That runner is not in the campaign.")?;
        if path.is_file() {
            let mut to = path.clone().into_os_string();
            to.push(".bak");
            fs::rename(&path, to).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        self.runners.retain(|r| r.id != id);
        self.offers.retain(|o| o.runner != id);
        if let Some(f) = &mut self.fight {
            f.actors.retain(|a| a.runner.as_deref() != Some(id));
        }
        self.save()
    }

    /// Everyone follows these rules from now on. Returns who cannot.
    pub fn set_rules(&mut self, rules: &Element) -> Result<Vec<String>, String> {
        self.rules = rules.text("id").to_string();
        let mut not = Vec::new();
        for id in self.runners.iter().map(|r| r.id.clone()).collect::<Vec<_>>() {
            let mut ch = Character::parse(&self.text(&id)?).map_err(|e| e.to_string())?;
            let before = ch.clone();
            match fit(&mut ch, rules) {
                Ok(()) if ch != before => {
                    self.put(&id, &ch.to_xml())?;
                }
                Ok(()) => {}
                Err(e) => not.push(e),
            }
        }
        self.save()?;
        Ok(not)
    }

    pub fn add_npc(&mut self, npc: Npc) -> u64 {
        let id = self.cast.iter().map(|n| n.id).max().unwrap_or(0).max(self.next_npc) + 1;
        self.next_npc = id;
        self.cast.push(Npc { id, ..npc });
        id
    }

    fn offer_path(&self, id: &str) -> PathBuf {
        self.dir.join("offers").join(format!("{id}.chum5"))
    }

    /// Keeps what a player changed until the gamemaster decides.
    pub(crate) fn offer(&mut self, id: &str, rev: u64, text: &str, over: bool) -> Result<(), String> {
        Character::parse(text).map_err(|e| e.to_string())?;
        let summary = summary(&self.text(id)?, text);
        let path = self.offer_path(id);
        fs::create_dir_all(path.parent().expect("it is in a folder")).map_err(|e| e.to_string())?;
        write_whole(&path, text, false).map_err(|e| e.to_string())?;
        self.offers.retain(|o| o.runner != id);
        self.accepted.retain(|a| a != id);
        self.offers.push(Offer { runner: id.into(), rev, over, summary });
        self.save()
    }

    /// Whether accepting an offer would undo something.
    pub fn undoes(&self, o: &Offer) -> bool {
        o.over || self.runner(&o.runner).is_some_and(|r| r.rev != o.rev)
    }

    /// The gamemaster's decision. The player then gets what counts now.
    pub fn decide(&mut self, id: &str, accept: bool) -> Result<(), String> {
        let path = self.offer_path(id);
        if accept {
            let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            self.put(id, &text)?;
            self.accepted.push(id.into());
        }
        self.offers.retain(|o| o.runner != id);
        self.save()?;
        // It is not needed any more, and is in the way of nothing if it stays.
        let _ = fs::remove_file(path);
        Ok(())
    }
}

/// Someone at the table right now.
#[derive(Debug, Clone)]
pub struct Seat {
    pub(crate) token: String,
    pub key: String,
    pub from: std::net::IpAddr,
    pub seen: Instant,
}

/// How long someone may be silent before they count as gone.
pub const AWAY: Duration = Duration::from_secs(20);

/// An open campaign, with what is only there while it is.
#[derive(Default)]
pub struct Table {
    pub campaign: Campaign,
    pub share: Share,
    /// What the players see of the runners.
    pub cards: Vec<Card>,
    pub seats: Vec<Seat>,
    pub rolls: Vec<Rolled>,
    pub log: Vec<String>,
    /// The rules, for characters players bring.
    pub rules: Option<Element>,
    pub(crate) stamp: u64,
    /// Sessions the gamemaster ended.
    pub(crate) ended: Vec<String>,
    rolled: u64,
}

impl Table {
    pub fn new(campaign: Campaign) -> Table {
        Table { campaign, ..Table::default() }
    }

    /// Sets what players get.
    pub fn set_share(&mut self, share: Share, rules: Option<Element>) {
        self.stamp = share.stamp();
        self.share = share;
        self.rules = rules;
    }

    pub fn note(&mut self, text: impl Into<String>) {
        self.log.push(text.into());
        let much = self.log.len().saturating_sub(100);
        self.log.drain(..much);
    }

    pub fn roll(&mut self, mut r: Rolled) {
        self.rolled += 1;
        r.n = self.rolled;
        self.rolls.push(r);
        let much = self.rolls.len().saturating_sub(30);
        self.rolls.drain(..much);
    }

    /// Ends the session of a player.
    pub fn dismiss(&mut self, key: &str) {
        let gone = self.seats.iter().filter(|s| s.key == key).map(|s| s.token.clone());
        self.ended.extend(gone);
        self.seats.retain(|s| s.key != key);
    }

    pub fn here(&self, key: &str) -> bool {
        self.seats.iter().any(|s| s.key == key && s.seen.elapsed() < AWAY)
    }

    pub fn card(&self, id: &str) -> Option<&Card> {
        self.cards.iter().find(|c| c.id == id)
    }

    /// Puts the numbers of the runners in the fight.
    pub fn refresh_fight(&mut self) {
        let Some(f) = &mut self.campaign.fight else { return };
        for a in &mut f.actors {
            let Some(c) = a.runner.as_ref().and_then(|id| self.cards.iter().find(|c| c.id == *id)) else {
                continue;
            };
            a.change(|a| {
                a.name.clone_from(&c.name);
                a.filled = [c.physical[0], c.stun[0]];
                a.stats.initiative = c.initiative[0];
                a.stats.dice = c.initiative[1];
                a.stats.ties = c.ties;
                a.stats.soak = c.soak;
                a.stats.dodge = c.dodge;
                a.stats.physical = c.physical[1];
                a.stats.stun = c.stun[1];
            });
        }
    }

    /// What one player sees.
    pub fn view(&self, key: &str) -> View {
        let c = &self.campaign;
        let mine = || c.runners.iter().filter(|r| r.player.as_deref() == Some(key));
        let fight = c.fight.as_ref().map(|f| FightView {
            name: f.name.clone(),
            turn: f.turn,
            pass: f.pass,
            actors: f
                .order()
                .into_iter()
                .filter(|a| !a.hidden)
                .map(|a| ActorView {
                    name: a.name.clone(),
                    runner: a.runner.clone(),
                    score: a.score,
                    acted: a.acted,
                    up: f.up == Some(a.id),
                    looks: a.looks().into(),
                })
                .collect(),
        });
        View {
            campaign: c.name.clone(),
            rules: self.stamp,
            mine: mine().map(|r| (r.id.clone(), r.rev)).collect(),
            offered: mine()
                .filter(|r| c.offers.iter().any(|o| o.runner == r.id))
                .map(|r| r.id.clone())
                .collect(),
            accepted: mine().filter(|r| c.accepted.contains(&r.id)).map(|r| r.id.clone()).collect(),
            party: self.cards.clone(),
            fight,
            notes: c.journal.iter().filter(|n| n.shared).cloned().collect(),
            rolls: self.rolls.clone(),
        }
    }
}
