//! Fights: who acts when, and how hurt everyone is.
//!
//! In a combat turn everyone rolls initiative and acts in that order. Then
//! all scores drop by 10 and those above 0 act again, until nobody is left
//! and the next combat turn starts with new rolls.

use chummer_core::catalog::Catalog;
use chummer_core::dice::Rng;
use chummer_core::dom::Element;
use serde::{Deserialize, Serialize};

/// The numbers a fight needs of someone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    /// Without what wounds take away, for those who are not runners.
    pub initiative: i32,
    pub dice: i32,
    /// Edge, Reaction and Intuition, which decide who goes first in a tie.
    pub ties: [i32; 3],
    /// Dice to resist damage, armor included.
    pub soak: i32,
    pub dodge: i32,
    pub physical: i32,
    /// 0 for those with a single monitor for both, such as grunts.
    pub stun: i32,
    /// Attacks, skills, powers.
    pub notes: String,
}

impl Default for Stats {
    fn default() -> Self {
        Stats {
            initiative: 6,
            dice: 1,
            ties: [0, 3, 3],
            soak: 9,
            dodge: 6,
            physical: 10,
            stun: 0,
            notes: String::new(),
        }
    }
}

/// Someone the gamemaster plays.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Npc {
    pub id: u64,
    pub name: String,
    /// Who they are. Only the gamemaster sees it.
    pub about: String,
    pub stats: Stats,
}

/// Someone in a fight.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Actor {
    pub id: u64,
    pub name: String,
    /// The runner this is. Their damage is on the character itself, and
    /// `filled` only repeats it.
    pub runner: Option<String>,
    pub stats: Stats,
    /// Boxes of physical and stun damage.
    pub filled: [i32; 2],
    pub score: Option<i32>,
    pub acted: bool,
    /// Seized the initiative with Edge: goes before the others.
    pub first: bool,
    /// The players do not see them.
    pub hidden: bool,
}

impl Actor {
    pub fn down(&self) -> bool {
        self.filled[0] >= self.stats.physical || (self.stats.stun > 0 && self.filled[1] >= self.stats.stun)
    }

    /// What wounds take away, for those the gamemaster plays.
    pub fn wound(&self) -> i32 {
        -(self.filled[0] / 3 + self.filled[1] / 3)
    }

    /// What is added to the initiative dice.
    pub fn initiative(&self) -> i32 {
        match self.runner {
            // The sheet counts wounds itself.
            Some(_) => self.stats.initiative,
            None => self.stats.initiative + self.wound(),
        }
    }

    pub fn roll(&self, rng: &mut Rng) -> i32 {
        self.initiative() + (0..self.stats.dice.clamp(0, 5)).map(|_| i32::from(rng.d6())).sum::<i32>()
    }

    /// Changes something initiative depends on. The score moves along.
    pub fn change(&mut self, f: impl FnOnce(&mut Actor)) {
        let before = self.initiative();
        f(self);
        let moved = self.initiative() - before;
        if let Some(s) = &mut self.score {
            *s += moved;
        }
    }

    /// Damage for those the gamemaster plays.
    pub fn hurt(&mut self, stun: bool, boxes: i32) {
        self.change(|a| a.filled = hurt(a.filled, [a.stats.physical, a.stats.stun], 0, stun, boxes));
    }

    /// How they look, for those who do not see the numbers.
    pub fn looks(&self) -> &'static str {
        let worst = |f: i32, max: i32| if max > 0 { f * 100 / max } else { 0 };
        let (p, s) = (worst(self.filled[0], self.stats.physical), worst(self.filled[1], self.stats.stun));
        match p.max(s) {
            100.. => "down",
            60.. => "badly hurt",
            1.. => "hurt",
            _ => "unhurt",
        }
    }
}

/// Adds damage. Stun that does not fit becomes half as much physical damage,
/// and all of it is physical without a stun monitor. `overflow` is how far
/// the physical monitor goes on.
pub fn hurt(filled: [i32; 2], max: [i32; 2], overflow: i32, stun: bool, boxes: i32) -> [i32; 2] {
    let [mut p, mut s] = filled;
    let boxes = boxes.clamp(-1_000, 1_000);
    if stun && max[1] > 0 {
        let all = s + boxes;
        s = all.clamp(0, max[1]);
        p += (all - max[1]).max(0) / 2;
    } else {
        p += boxes;
    }
    [p.clamp(0, (max[0] + overflow).max(0)), s]
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fight {
    pub name: String,
    /// The combat turn, from 1. 0 before the fight starts.
    pub turn: u32,
    pub pass: u32,
    /// Whose turn it is. Nobody's while initiative is rolled.
    pub up: Option<u64>,
    pub actors: Vec<Actor>,
    next: u64,
}

impl Fight {
    pub fn new(name: &str) -> Fight {
        Fight { name: name.into(), ..Fight::default() }
    }

    pub fn add(&mut self, mut a: Actor) -> u64 {
        self.next += 1;
        a.id = self.next;
        self.actors.push(a);
        self.next
    }

    /// Adds some of a kind, with numbers behind their names if there are
    /// more of them.
    pub fn add_npcs(&mut self, npc: &Npc, count: u32, hidden: bool) {
        let numbered = |f: &Fight, n: u32| f.actors.iter().any(|a| a.name == format!("{} {n}", npc.name));
        let alone = count == 1 && !self.actors.iter().any(|a| a.name.starts_with(&npc.name));
        for _ in 0..count {
            let name = match alone {
                true => npc.name.clone(),
                false => {
                    let n = (1..).find(|n| !numbered(self, *n)).expect("numbers do not run out");
                    format!("{} {n}", npc.name)
                }
            };
            self.add(Actor { name, stats: npc.stats.clone(), hidden, ..Actor::default() });
        }
    }

    pub fn actor(&mut self, id: u64) -> Option<&mut Actor> {
        self.actors.iter_mut().find(|a| a.id == id)
    }

    pub fn remove(&mut self, id: u64) {
        if self.up == Some(id) {
            // Out of the running before the next one is looked for.
            if let Some(a) = self.actor(id) {
                a.score = None;
            }
            self.next_up();
        }
        self.actors.retain(|a| a.id != id);
    }

    /// Everyone, in the order they act.
    pub fn order(&self) -> Vec<&Actor> {
        let mut all: Vec<&Actor> = self.actors.iter().collect();
        all.sort_by_key(|a| {
            let [e, r, i] = a.stats.ties;
            std::cmp::Reverse((a.score.is_some(), a.first, a.score, e, r, i, std::cmp::Reverse(a.id)))
        });
        all
    }

    /// Notes what someone rolled. Who joins later has missed passes.
    pub fn set_score(&mut self, id: u64, rolled: i32) {
        let missed = self.pass.saturating_sub(1) as i32 * 10;
        if let Some(a) = self.actor(id) {
            a.score = Some(rolled - missed);
        }
    }

    /// Rolls for everyone (or only for those the gamemaster plays) who has
    /// no score yet.
    pub fn roll_missing(&mut self, rng: &mut Rng, runners: bool) {
        let who: Vec<(u64, i32)> = self
            .actors
            .iter()
            .filter(|a| a.score.is_none() && !a.down() && (runners || a.runner.is_none()))
            .map(|a| (a.id, a.roll(rng)))
            .collect();
        for (id, rolled) in who {
            self.set_score(id, rolled);
        }
    }

    /// Who still has to roll.
    pub fn waiting(&self) -> Vec<&Actor> {
        self.actors.iter().filter(|a| a.score.is_none() && !a.down()).collect()
    }

    fn following(&self) -> Option<u64> {
        let can = |a: &&Actor| !a.acted && !a.down() && a.score.is_some_and(|s| s > 0);
        self.order().into_iter().find(can).map(|a| a.id)
    }

    /// The next one's turn: in this pass, in the next pass, or not before
    /// everyone has rolled for a new combat turn.
    pub fn next_up(&mut self) {
        if let Some(id) = self.up.take() {
            if let Some(a) = self.actor(id) {
                a.acted = true;
            }
        }
        if self.turn == 0 {
            (self.turn, self.pass) = (1, 1);
        }
        self.up = self.following();
        // Nobody can have more than a few passes, whatever scores say.
        while self.up.is_none() && self.pass < 20 {
            let more = |a: &Actor| !a.down() && a.score.is_some_and(|s| s > 10);
            if !self.actors.iter().any(more) {
                break;
            }
            self.pass += 1;
            for a in &mut self.actors {
                a.acted = false;
                a.score = a.score.map(|s| s - 10);
            }
            self.up = self.following();
        }
        let rolled = self.actors.iter().any(|a| a.score.is_some());
        if self.up.is_none() && rolled {
            self.turn += 1;
            self.pass = 1;
            for a in &mut self.actors {
                (a.acted, a.first, a.score) = (false, false, None);
            }
        }
    }
}

/// A number in the critter list: `4`, `F`, `F+2`, `F/2`.
fn by_force(text: &str, force: i32) -> i32 {
    let t: String = text.chars().filter(|c| !c.is_whitespace() && !"(){}".contains(*c)).collect();
    let Some(rest) = t.strip_prefix('F') else { return t.parse().unwrap_or(0) };
    let mut chars = rest.chars();
    let (sign, n) = (chars.next(), chars.as_str().parse::<i32>().unwrap_or(0));
    match sign {
        Some('+') => force + n,
        Some('-') => force - n,
        Some('*') => force * n,
        // Halves are rounded up.
        Some('/') if n > 0 => (force + n - 1) / n,
        _ => force,
    }
}

/// Whether a critter needs a Force (or level) to have numbers.
pub fn has_force(critter: &Element) -> bool {
    critter.text("bodmin").contains('F') || critter.text("reamin").contains('F')
}

/// A critter or spirit from the game data, to put in a fight.
pub fn critter(e: &Element, force: i32) -> Npc {
    let at = |a: &str| by_force(e.text(&format!("{a}min")), force).max(0);
    let (body, reaction, intuition, willpower) = (at("bod"), at("rea"), at("int"), at("wil"));
    let more = e.child("bonus").map_or(0, |b| b.int("initiativepass"));
    let list = |name: &str| -> Vec<String> {
        let all = e.child(name).into_iter().flat_map(Element::children);
        all.map(|x| match x.attr("rating").map(|r| by_force(r, force)) {
            Some(r) if r > 0 => format!("{} {r}", x.own_text()),
            _ => x.own_text().to_string(),
        })
        .collect()
    };
    let attributes = ["bod", "agi", "rea", "str", "cha", "int", "log", "wil", "mag"];
    let mut notes: Vec<String> =
        vec![attributes.map(|a| format!("{} {}", a.to_uppercase(), at(a))).join(", ")];
    notes.extend(["skills", "powers"].map(list).into_iter().filter(|l| !l.is_empty()).map(|l| l.join(", ")));
    let name = match has_force(e) {
        true => format!("{} (Force {force})", e.text("name")),
        false => e.text("name").to_string(),
    };
    Npc {
        id: 0,
        name,
        about: format!("{}, {} {}", e.text("category"), e.text("source"), e.text("page")),
        stats: Stats {
            initiative: reaction + intuition,
            dice: 1 + more,
            ties: [at("edg"), reaction, intuition],
            soak: body,
            dodge: reaction + intuition,
            physical: 8 + (body + 1) / 2,
            stun: 8 + (willpower + 1) / 2,
            notes: notes.join("\n"),
        },
    }
}

/// Every critter in the game data.
pub fn critters(catalog: &Catalog) -> impl Iterator<Item = &Element> {
    catalog.list("critters", "metatypes")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn someone(name: &str, score: i32, edge: i32) -> Actor {
        let stats = Stats { ties: [edge, 3, 3], ..Stats::default() };
        Actor { name: name.into(), score: Some(score), stats, ..Actor::default() }
    }

    fn up(f: &Fight) -> &str {
        f.actors.iter().find(|a| Some(a.id) == f.up).map_or("", |a| &a.name)
    }

    #[test]
    fn passes_and_turns() {
        let mut f = Fight::new("Ambush");
        f.add(someone("slow", 8, 1));
        f.add(someone("fast", 24, 1));
        f.add(someone("lucky", 14, 5));
        f.add(someone("other", 14, 2));
        let mut seen = Vec::new();
        for _ in 0..7 {
            f.next_up();
            seen.push(format!("{}{}", up(&f), f.pass));
        }
        assert_eq!(seen, ["fast1", "lucky1", "other1", "slow1", "fast2", "lucky2", "other2"]);
        f.next_up();
        assert_eq!((up(&f), f.pass), ("fast", 3));
        f.next_up();
        assert_eq!((f.turn, f.pass, f.up, f.waiting().len()), (2, 1, None, 4));
        // Nothing happens until somebody has rolled.
        f.next_up();
        assert_eq!((f.turn, f.up), (2, None));
    }

    #[test]
    fn those_who_are_down_or_late() {
        let mut f = Fight::new("");
        let a = f.add(someone("a", 21, 1));
        let b = f.add(someone("b", 15, 1));
        f.next_up();
        f.actor(b).unwrap().hurt(false, 10);
        f.next_up();
        assert_eq!((up(&f), f.pass), ("a", 2));
        let c = f.add(someone("c", 0, 1));
        f.set_score(c, 25);
        assert_eq!(f.actor(c).unwrap().score, Some(15));
        f.next_up();
        assert_eq!(up(&f), "c");
        f.remove(c);
        assert_eq!((up(&f), f.pass), ("a", 3));
        assert_eq!(f.actor(a).unwrap().score, Some(1));
    }

    #[test]
    fn seizing_the_initiative() {
        let mut f = Fight::new("");
        f.add(someone("a", 21, 1));
        let b = f.add(someone("b", 5, 1));
        f.actor(b).unwrap().first = true;
        f.next_up();
        assert_eq!(up(&f), "b");
    }

    #[test]
    fn wounds_slow_down() {
        let mut a = someone("a", 12, 1);
        a.stats.stun = 9;
        a.hurt(true, 7);
        assert_eq!((a.filled, a.score, a.looks()), ([0, 7], Some(10), "badly hurt"));
        a.hurt(true, 7);
        assert_eq!((a.filled, a.down()), ([2, 9], true));
        a.hurt(true, -9);
        assert_eq!((a.filled, a.score), ([2, 0], Some(12)));
    }

    #[test]
    fn grunts_are_numbered() {
        let mut f = Fight::new("");
        let ganger = Npc { name: "Ganger".into(), ..Npc::default() };
        f.add_npcs(&ganger, 2, false);
        f.add_npcs(&ganger, 1, true);
        let names: Vec<&str> = f.actors.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Ganger 1", "Ganger 2", "Ganger 3"]);
        f.roll_missing(&mut Rng::seeded(3), true);
        assert!(f.actors.iter().all(|a| (7..=12).contains(&a.score.unwrap())));
    }

    #[test]
    fn force() {
        assert_eq!(["4", "F", "F+2", "F-1", "F/2"].map(|t| by_force(t, 5)), [4, 5, 7, 4, 3]);
    }
}
