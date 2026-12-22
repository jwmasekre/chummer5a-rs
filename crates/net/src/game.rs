//! A player's copy of a campaign they play in: `game.json`, their runners in
//! `runners`, each as host and player last agreed on in `agreed`, and the
//! gamemaster's rules and custom data. It can be opened and played with when
//! the gamemaster is not there.

use std::fs;
use std::path::{Path, PathBuf};

use chummer_core::character::Character;
use chummer_data::write_whole;
use serde::{Deserialize, Serialize};

use crate::protocol::{Announce, View};
use crate::sync::merge;
use crate::{free_name, id_ok, new_id};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Held {
    pub id: String,
    pub file: String,
    pub name: String,
    /// The version the gamemaster has of what is in `agreed`. 0 for a runner
    /// the gamemaster does not have yet.
    pub rev: u64,
    /// What was offered to the gamemaster and not decided yet.
    pub offered: Option<u64>,
    /// Goes up with every change, by the player or from the host.
    #[serde(skip)]
    pub stamp: u64,
    /// Why the host does not take it.
    #[serde(skip)]
    pub refused: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    id: String,
    campaign: String,
    host: String,
    address: String,
    code: String,
    key: String,
    player: String,
    rules: String,
    stamp: u64,
    runners: Vec<Held>,
}

#[derive(Debug, Clone, Default)]
pub struct Game {
    pub id: String,
    pub campaign: String,
    pub host: String,
    /// Where the host was last time.
    pub address: String,
    pub code: String,
    pub(crate) key: String,
    /// What the player is called.
    pub player: String,
    /// The rules of the campaign.
    pub rules: String,
    /// Which rules and custom data are here.
    pub(crate) rules_stamp: u64,
    pub runners: Vec<Held>,
    pub dir: PathBuf,
    /// What the host last showed.
    pub view: Option<View>,
    pub messages: Vec<String>,
    /// Goes up when new rules arrive.
    pub rules_seen: u64,
    pub connected: bool,
    /// Why there is no connection.
    pub error: Option<String>,
}

impl Game {
    /// The game with a campaign. Its folder is made the first time.
    pub fn with(home: &Path, a: &Announce) -> Result<Game, String> {
        if !id_ok(&a.id) {
            return Err("That host sends nonsense.".into());
        }
        let dir = home.join("games").join(a.id.to_lowercase());
        let mut g = match dir.join("game.json").is_file() {
            true => Game::open(&dir)?,
            false => Game { id: a.id.clone(), key: new_id(), dir, ..Game::default() },
        };
        g.campaign.clone_from(&a.campaign);
        g.host.clone_from(&a.host);
        Ok(g)
    }

    pub fn open(dir: &Path) -> Result<Game, String> {
        let path = dir.join("game.json");
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let s: Saved = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Game {
            id: s.id,
            campaign: s.campaign,
            host: s.host,
            address: s.address,
            code: s.code,
            key: s.key,
            player: s.player,
            rules: s.rules,
            rules_stamp: s.stamp,
            runners: s.runners,
            dir: dir.to_path_buf(),
            ..Game::default()
        })
    }

    pub fn all(home: &Path) -> (Vec<Game>, Vec<String>) {
        let (mut good, mut bad) = (Vec::new(), Vec::new());
        for e in fs::read_dir(home.join("games")).into_iter().flatten().flatten() {
            if e.path().join("game.json").is_file() {
                match Game::open(&e.path()) {
                    Ok(g) => good.push(g),
                    Err(e) => bad.push(e),
                }
            }
        }
        good.sort_by_key(|g| g.campaign.to_lowercase());
        (good, bad)
    }

    pub fn save(&self) -> Result<(), String> {
        let s = Saved {
            id: self.id.clone(),
            campaign: self.campaign.clone(),
            host: self.host.clone(),
            address: self.address.clone(),
            code: self.code.clone(),
            key: self.key.clone(),
            player: self.player.clone(),
            rules: self.rules.clone(),
            stamp: self.rules_stamp,
            runners: self.runners.clone(),
        };
        fs::create_dir_all(&self.dir).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let text = serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?;
        write_whole(&self.dir.join("game.json"), &text, false).map_err(|e| e.to_string())
    }

    pub(crate) fn note(&mut self, text: impl Into<String>) {
        self.messages.push(text.into());
        let much = self.messages.len().saturating_sub(30);
        self.messages.drain(..much);
    }

    pub fn held(&self, id: &str) -> Option<&Held> {
        self.runners.iter().find(|r| r.id == id)
    }

    pub(crate) fn held_mut(&mut self, id: &str) -> Option<&mut Held> {
        self.runners.iter_mut().find(|r| r.id == id)
    }

    pub fn path_of(&self, id: &str) -> Option<PathBuf> {
        Some(self.dir.join("runners").join(&self.held(id)?.file))
    }

    pub fn text(&self, id: &str) -> Result<String, String> {
        let path = self.path_of(id).ok_or("That runner is not in this game.")?;
        fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn agreed_path(&self, id: &str) -> PathBuf {
        self.dir.join("agreed").join(format!("{id}.chum5"))
    }

    /// What host and player last agreed on.
    pub(crate) fn agreed(&self, id: &str) -> Option<String> {
        fs::read_to_string(self.agreed_path(id)).ok()
    }

    pub(crate) fn set_agreed(&mut self, id: &str, text: &str, rev: u64) -> Result<(), String> {
        let path = self.agreed_path(id);
        fs::create_dir_all(path.parent().expect("it is in a folder")).map_err(|e| e.to_string())?;
        write_whole(&path, text, false).map_err(|e| e.to_string())?;
        if let Some(h) = self.held_mut(id) {
            h.rev = rev;
        }
        self.save()
    }

    /// Replaces a runner. Returns the new stamp.
    pub fn put(&mut self, id: &str, text: &str) -> Result<u64, String> {
        let ch = Character::parse(text).map_err(|e| e.to_string())?;
        let path = self.path_of(id).ok_or("That runner is not in this game.")?;
        write_whole(&path, text, true).map_err(|e| e.to_string())?;
        let name = ch.display_name().to_string();
        let h = self.held_mut(id).expect("it has a path");
        h.stamp += 1;
        let (stamp, renamed) = (h.stamp, h.name != name);
        h.name = name;
        if renamed {
            self.save()?;
        }
        Ok(stamp)
    }

    /// Adds a runner: one from the host, or a new one that waits for it.
    pub(crate) fn hold(&mut self, id: &str, text: &str) -> Result<(), String> {
        let ch = Character::parse(text).map_err(|e| e.to_string())?;
        if !id_ok(id) {
            return Err("The host sends nonsense.".into());
        }
        let dir = self.dir.join("runners");
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let name = ch.display_name().to_string();
        let file = free_name(&dir, &name, |n| self.runners.iter().any(|r| r.file.eq_ignore_ascii_case(n)));
        write_whole(&dir.join(&file), text, false).map_err(|e| e.to_string())?;
        self.runners.push(Held { id: id.into(), file, name, ..Held::default() });
        self.save()
    }

    /// Brings a runner to the game. The host gets it when there is a
    /// connection. Returns its id.
    pub fn bring(&mut self, ch: &Character) -> Result<String, String> {
        let id = new_id();
        self.hold(&id, &ch.to_xml())?;
        Ok(id)
    }

    /// Takes a runner out of the list. The file stays where it is, with
    /// `.bak` behind its name.
    pub(crate) fn let_go(&mut self, id: &str) -> Result<(), String> {
        if let Some(path) = self.path_of(id).filter(|p| p.is_file()) {
            let mut to = path.clone().into_os_string();
            to.push(".bak");
            fs::rename(&path, to).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        self.runners.retain(|r| r.id != id);
        self.save()
    }

    /// Keeps a version that does not count, in a folder of its own. Returns
    /// where it is.
    pub(crate) fn set_aside(&self, id: &str, text: &str) -> Result<PathBuf, String> {
        let dir = self.dir.join("set aside");
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = dir.join(free_name(&dir, self.held(id).map_or("", |h| &h.name), |_| false));
        write_whole(&path, text, false).map_err(|e| e.to_string())?;
        Ok(path)
    }

    /// Takes over how the host has a runner, together with what the player
    /// changed since `base` if that is possible. Returns whether it was.
    pub(crate) fn take(&mut self, id: &str, base: &str, theirs: &str, rev: u64) -> Result<bool, String> {
        let mine = self.text(id)?;
        let merged = merge(base, &mine, theirs);
        let new = merged.as_deref().unwrap_or(theirs);
        if new != mine {
            self.put(id, new)?;
        }
        self.set_agreed(id, theirs, rev)?;
        Ok(merged.is_some())
    }
}
