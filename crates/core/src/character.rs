//! A character: the contents of a `.chum5` file.

use std::collections::HashMap;

use rust_decimal::Decimal;

use crate::dom::{Element, ParseError};
use crate::num::round_away;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Currency {
    Karma,
    Nuyen,
}

impl Currency {
    pub fn label(self) -> &'static str {
        match self {
            Currency::Karma => "Karma",
            Currency::Nuyen => "Nuyen",
        }
    }
}

/// What an entry in the log paid for, so that it can be taken back.
#[derive(Debug, Clone, PartialEq)]
pub struct Undo {
    /// Chummer's name for it, such as `AddGear` or `ImproveSkill`.
    pub kind: &'static str,
    /// The guid of what was bought (or the short name of an attribute).
    pub object: String,
    pub qty: Decimal,
    pub extra: String,
}

impl Undo {
    pub fn new(kind: &'static str, object: &str) -> Undo {
        Undo { kind, object: object.to_string(), qty: Decimal::ZERO, extra: String::new() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Track {
    Physical,
    Stun,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Character {
    pub root: Element,
}

impl Character {
    pub fn parse(source: &str) -> Result<Character, ParseError> {
        let root = Element::parse(source)?;
        if root.name != "character" {
            return Err(ParseError(format!("this is a <{}> file, not a character", root.name)));
        }
        Ok(Character { root })
    }

    pub fn to_xml(&self) -> String {
        self.root.to_xml()
    }

    /// The street name, or the real name, or "Unnamed".
    pub fn display_name(&self) -> &str {
        [self.root.text("alias"), self.root.text("name")]
            .into_iter()
            .find(|s| !s.trim().is_empty())
            .unwrap_or("Unnamed")
    }

    /// In play, as opposed to still being created.
    pub fn created(&self) -> bool {
        self.root.flag("created")
    }

    /// The items of a section, such as `("weapons", "weapon")`.
    pub fn items<'a>(&'a self, section: &str, item: &'a str) -> impl Iterator<Item = &'a Element> {
        self.root.child(section).into_iter().flat_map(move |s| s.named(item))
    }

    /// The name of everything in the file that has a guid.
    pub fn names_by_guid(&self) -> HashMap<String, String> {
        fn walk(e: &Element, out: &mut HashMap<String, String>) {
            let (guid, name) = (e.text("guid"), e.text("name"));
            if !guid.is_empty() && !name.is_empty() {
                out.insert(guid.to_string(), name.to_string());
            }
            e.children().for_each(|c| walk(c, out));
        }
        let mut out = HashMap::new();
        walk(&self.root, &mut out);
        out
    }

    pub fn balance(&self, c: Currency) -> Decimal {
        self.root.dec(match c {
            Currency::Karma => "karma",
            Currency::Nuyen => "nuyen",
        })
    }

    /// All the karma or nuyen ever earned.
    pub fn earned(&self, c: Currency) -> Decimal {
        self.items("expenses", "expense")
            .filter(|e| e.text("type") == c.label() && !e.flag("refund"))
            .filter(|e| e.dec("amount") > Decimal::ZERO || e.flag("forcecareervisible"))
            .map(|e| e.dec("amount"))
            .sum()
    }

    /// Adds an entry to the karma or nuyen log and changes the balance.
    /// `date` looks like `2080-05-01T20:00:00`. Fails if there is not enough.
    pub fn record(
        &mut self,
        c: Currency,
        amount: Decimal,
        reason: &str,
        date: &str,
        undo: Undo,
    ) -> Result<(), &'static str> {
        // Chummer notes negative qualities that way.
        if amount.is_zero() && undo.kind != "AddQuality" {
            return Err("the amount is 0");
        }
        if c == Currency::Karma && amount.fract() != Decimal::ZERO {
            return Err("karma comes in whole points");
        }
        let after = self.balance(c).checked_add(amount).ok_or("the amount is too large")?;
        if amount < Decimal::ZERO && after < Decimal::ZERO {
            return Err("not enough left");
        }
        let mut e = Element::new("expense");
        e.set("guid", uuid::Uuid::new_v4());
        e.set("date", date);
        e.set("amount", amount);
        e.set("reason", reason);
        e.set("type", c.label());
        e.set("refund", "False");
        e.set("forcecareervisible", "False");
        // Chummer always writes both kinds, with these standing for "not me".
        let (karma, nuyen) = match c {
            Currency::Karma => (undo.kind, "AddCyberware"),
            Currency::Nuyen => ("ImproveAttribute", undo.kind),
        };
        let u = e.child_or_add("undo");
        u.set("karmatype", karma);
        u.set("nuyentype", nuyen);
        u.set("objectid", undo.object);
        u.set("qty", undo.qty.normalize());
        u.set("extra", undo.extra);
        self.root.child_or_add("expenses").push(e);
        self.set_balance(c, after);
        Ok(())
    }

    /// Pays for something. While a character is being created nothing is
    /// charged: see [`crate::budget`].
    pub(crate) fn charge(
        &mut self,
        c: Currency,
        amount: Decimal,
        reason: &str,
        date: &str,
        undo: Undo,
    ) -> Result<(), &'static str> {
        if self.created() {
            self.record(c, amount, reason, date, undo)
        } else {
            Ok(())
        }
    }

    /// An entry made by hand: a reward, or something bought at the table.
    pub fn record_manual(
        &mut self,
        c: Currency,
        amount: Decimal,
        reason: &str,
        date: &str,
    ) -> Result<(), &'static str> {
        let kind = if amount < Decimal::ZERO { "ManualSubtract" } else { "ManualAdd" };
        self.record(c, amount, reason, date, Undo::new(kind, ""))
    }

    pub(crate) fn set_balance(&mut self, c: Currency, after: Decimal) {
        match c {
            Currency::Karma => self.root.set("karma", round_away(after)),
            Currency::Nuyen => self.root.set("nuyen", after.normalize()),
        }
    }

    pub fn filled(&self, t: Track) -> i32 {
        self.root.int(track_name(t))
    }

    /// `max` is the last box of the monitor (with overflow, if it has any).
    pub fn set_filled(&mut self, t: Track, boxes: i32, max: i32) {
        self.root.set(track_name(t), boxes.clamp(0, max.max(0)));
    }

    pub fn edge_used(&self) -> i32 {
        self.root.int("edgeused")
    }

    pub fn set_edge_used(&mut self, used: i32, edge: i32) {
        self.root.set("edgeused", used.clamp(0, edge.max(0)));
    }
}

fn track_name(t: Track) -> &'static str {
    match t {
        Track::Physical => "physicalcmfilled",
        Track::Stun => "stuncmfilled",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Character {
        Character::parse("<character><karma>5</karma><nuyen>100.5</nuyen></character>").unwrap()
    }

    #[test]
    fn the_ledger_changes_the_balance_and_keeps_a_log() {
        let mut c = fresh();
        c.record_manual(Currency::Karma, 6.into(), "run", "2080-01-01T00:00:00").unwrap();
        c.record_manual(Currency::Karma, (-10).into(), "skill", "2080-01-02T00:00:00").unwrap();
        assert_eq!(c.balance(Currency::Karma), 1.into());
        assert_eq!(c.earned(Currency::Karma), 6.into());
        assert_eq!(c.items("expenses", "expense").count(), 2);
    }

    #[test]
    fn bad_entries_change_nothing() {
        let mut c = fresh();
        let before = c.clone();
        assert!(c.record_manual(Currency::Nuyen, (-101).into(), "", "").is_err());
        assert!(c.record_manual(Currency::Karma, Decimal::new(15, 1), "", "").is_err());
        assert!(c.record_manual(Currency::Karma, 0.into(), "", "").is_err());
        assert!(c.record_manual(Currency::Nuyen, Decimal::MAX, "", "").is_err());
        assert_eq!(c, before);
    }

    #[test]
    fn damage_stays_on_the_monitor() {
        let mut c = fresh();
        c.set_filled(Track::Stun, 99, 10);
        assert_eq!(c.filled(Track::Stun), 10);
        c.set_filled(Track::Stun, -4, 10);
        assert_eq!(c.filled(Track::Stun), 0);
    }

    #[test]
    fn other_xml_is_refused() {
        assert!(Character::parse("<chummer/>").is_err());
    }
}
