//! Whether a new character keeps to the rules, and what would be lost by
//! starting to play now.

use std::collections::BTreeMap;

use rust_decimal::Decimal;

use crate::bonus::Context;
use crate::budget::{is_metagenic, metagenic_limit, quality_counts, Pool};
use crate::character::Character;
use crate::dom::Element;
use crate::engine::{compute, By, Engine};
use crate::items::{inside, Kind, Prices};
use crate::num::round_away;
use crate::shop::Rules;
use crate::vehicles;

/// Something to look at before a character goes into play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flaw {
    /// Against the rules, as opposed to a waste.
    pub serious: bool,
    pub text: String,
}

/// `1 point`, `2 points`.
fn count(n: i32, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

impl Rules<'_> {
    /// Everything wrong with a character in creation, the serious things
    /// first. Empty for characters in play, and for those without rules.
    pub fn flaws(&self, ch: &Character) -> Vec<Flaw> {
        let sheet = compute(ch, self.settings, self.catalog);
        let Some(b) = &sheet.budget else { return Vec::new() };
        let c = &self.settings.creation;
        let e = Engine::new(ch, self.settings, self.catalog);
        let ctx = Context { ch, sheet: &sheet, catalog: self.catalog };
        let mut bad: Vec<String> = Vec::new();
        let mut waste: Vec<String> = Vec::new();

        if ch.root.text("metatype").is_empty() {
            bad.push("There is no metatype yet".into());
        }

        // Points.
        let mut pool = |p: Pool, what: &str| {
            if p.left() < 0 {
                bad.push(format!("{} too many spent", count(-p.left(), what)));
            } else if p.left() > 0 {
                waste.push(format!("{} not spent", count(p.left(), what)));
            }
        };
        pool(b.attributes, "attribute point");
        pool(b.special, "special attribute point");
        pool(b.skills, "skill point");
        pool(b.skill_groups, "skill group point");
        // What is over comes out of skill points or karma.
        for (p, what) in [
            (b.knowledge, "knowledge skill point"),
            (b.contacts, "contact point"),
            (b.spells, "free spell"),
            (b.complex_forms, "free complex form"),
        ] {
            pool(Pool { used: p.used.min(p.max), ..p }, what);
        }
        if b.knowledge.left() < 0 && !crate::budget::by_priority(ch) {
            bad.push(format!("{} too many spent", count(-b.knowledge.left(), "knowledge skill point")));
        }

        // Karma and money.
        let staged: i32 = ch
            .items("qualities", "quality")
            .filter(|q| q.flag("stagedpurchase") && q.text("qualitytype") == "Positive")
            .filter(|q| quality_counts(ch, q).0)
            .map(|q| q.int("bp"))
            .sum();
        if b.karma + staged < 0 {
            bad.push(format!("{} karma too much spent", -(b.karma + staged)));
        }
        let kept = self.settings.karma("karmacarryover");
        if b.karma > kept {
            waste.push(format!("Only {kept} karma can be kept: {} would be lost", b.karma - kept));
        }
        let money = |n: Decimal| format!("{}¥", n.round_dp(2).normalize());
        if b.nuyen < Decimal::ZERO {
            bad.push(format!("{} too much spent", money(-b.nuyen)));
        } else if b.nuyen > c.nuyen_kept {
            let lost = b.nuyen - c.nuyen_kept;
            waste.push(format!("Only {} can be kept: {} would be lost", money(c.nuyen_kept), money(lost)));
        }
        if let Some(s) = b.stolen.filter(|s| *s < Decimal::ZERO) {
            bad.push(format!("{} too much spent on stolen goods", money(-s)));
        }

        // Qualities.
        for (n, what, may) in [
            (b.positive, "Positive", c.exceed_positive || c.exceed_positive_doubled),
            (b.negative, "Negative", c.exceed_negative || c.exceed_negative_no_bonus),
        ] {
            if n > c.quality_limit && !may {
                bad.push(format!("{what} qualities for {n} karma, and {} is the limit", c.quality_limit));
            }
        }
        let limit = metagenic_limit(ch);
        if limit > 0 {
            let of = |kind: &str| -> i32 {
                let all = ch.items("qualities", "quality").filter(|q| is_metagenic(q));
                let all = all.filter(|q| {
                    let origin = q.text("qualitysource");
                    !origin.starts_with("Metatype") && origin != "Heritage"
                });
                all.filter(|q| q.text("qualitytype") == kind).map(|q| q.int("bp")).sum()
            };
            let (positive, negative) = (of("Positive"), -of("Negative"));
            for (n, what) in [(positive, "positive"), (negative, "negative")] {
                if n > limit {
                    bad.push(format!("Metagenic {what} qualities for {n} karma, and {limit} is the limit"));
                }
            }
            if negative != positive && negative != positive - 1 {
                bad.push(format!(
                    "Metagenic qualities have to balance: {positive} karma positive, {negative} negative"
                ));
            }
        }

        // Attributes.
        let standard = ["BOD", "AGI", "REA", "STR", "CHA", "INT", "LOG", "WIL"];
        let top: Vec<&str> = sheet
            .attributes
            .iter()
            .filter(|a| standard.contains(&&*a.abbrev))
            .filter(|a| a.metatype_max > 0 && a.floor + a.karma >= a.metatype_max)
            .map(|a| &*a.abbrev)
            .collect();
        if top.len() as i32 > c.attributes_at_maximum {
            let n = c.attributes_at_maximum;
            bad.push(format!("{} are at their maximum, and only {n} may be", top.join(", ")));
        }

        // Skills.
        for s in sheet.skills.iter().filter(|s| !s.knowledge && s.build.paid_specializations > 1) {
            bad.push(format!("{} has more than one specialization", s.name));
        }
        let native = sheet.skills.iter().filter(|s| s.native_language).count() as i32;
        let may = 1 + e.value("NativeLanguageLimit", "");
        if native > may {
            bad.push(format!("{}, and there may be {may}", count(native, "native language")));
        } else if native < may {
            waste.push(format!("{} not chosen", count(may - native, "native language")));
        }

        // Contacts.
        let friends = e.has("FriendsInHighPlaces", "");
        for x in ch.items("contacts", "contact").filter(|x| x.text("type") != "Enemy" && !x.flag("group")) {
            if e.contact_cost(x) > 7 && !(friends && x.int("connection") >= 8) {
                let name = Some(x.text("name")).filter(|n| !n.is_empty()).unwrap_or("A contact");
                bad.push(format!("{name} is worth {} points, and 7 is the limit", e.contact_cost(x)));
            }
        }
        if b.high_places.left() < 0 {
            bad.push(format!(
                "{} too many for friends in high places",
                count(-b.high_places.left(), "point")
            ));
        }

        // Martial arts.
        let arts = ch.items("martialarts", "martialart").filter(|a| !a.flag("isquality")).count() as i32;
        if arts > c.martial_arts {
            bad.push(format!("{}, and there may be {}", count(arts, "martial art"), c.martial_arts));
        }
        let known = ch.items("martialarts", "martialart").filter_map(|a| a.child("martialarttechniques"));
        let known = known.map(|l| l.children().count()).sum::<usize>() as i32;
        if known > c.techniques {
            bad.push(format!("{}, and there may be {}", count(known, "technique"), c.techniques));
        }

        // Magic.
        let kind = ch.root.child("tradition").map_or("", |t| t.text("traditiontype"));
        let wanted = match (ch.root.flag("resenabled"), ch.root.flag("magenabled")) {
            (true, _) => "RES",
            (_, true) => "MAG",
            _ => "",
        };
        if !wanted.is_empty() && kind != wanted {
            bad.push(if wanted == "RES" { "No stream is chosen" } else { "No tradition is chosen" }.into());
        }
        if let Some((used, total)) = sheet.power_points {
            let left = (total - used).normalize();
            if left < Decimal::ZERO {
                bad.push(format!("{} power points too many spent", -left));
            } else if left > Decimal::ZERO {
                waste.push(format!("{left} power points not spent"));
            }
        }

        // Body and goods.
        let has_essence =
            ch.items("attributes", "attribute").any(|a| a.text("name") == "ESS" && a.int("metatypemax") > 0);
        if has_essence && sheet.essence < Decimal::new(1, self.settings.essence_decimals) {
            bad.push("There is no essence left".into());
        }
        let prices = Prices { ctx, geneware: sheet.geneware_cost };
        let mut allowed: BTreeMap<i32, i32> = BTreeMap::new();
        for i in e.used("RestrictedGear", "", By::Value).1 {
            *allowed.entry(round_away(i.value)).or_default() += i.rating;
        }
        for list in ["gears", "cyberwares", "armors", "weapons", "vehicles"] {
            for item in ch.root.child(list).into_iter().flat_map(Element::children) {
                goods(&prices, item, None, c.availability, &mut allowed, &mut bad);
            }
        }
        for v in ch.items("vehicles", "vehicle") {
            for (what, used, there) in vehicles::slots(ctx, v) {
                if used > there {
                    let name = v.text("name");
                    bad.push(format!("{name}, {}: {used} slots used of {there}", what.to_lowercase()));
                }
            }
        }
        for w in ch.root.child("cyberwares").into_iter().flat_map(Element::children) {
            let grade = w.text("grade");
            let part = |g: &String| grade.contains(g.trim_end_matches("ware")) && !g.is_empty();
            if c.banned_grades.iter().any(part) && w.text("parentid").is_empty() {
                bad.push(format!("{} is {grade}, which new characters cannot have", w.text("name")));
            }
        }
        let transhuman = ch.root.dec("prototypetranshuman");
        if transhuman > Decimal::ZERO {
            let ware = ch.root.child("cyberwares").into_iter().flat_map(Element::children);
            let used: Decimal = ware
                .filter(|w| w.flag("prototypetranshuman"))
                .map(|w| crate::essence::of_ware(ch, self.settings, self.catalog, w))
                .sum();
            if used > transhuman {
                let (used, may) = (used.normalize(), transhuman.normalize());
                bad.push(format!("Prototype transhuman bioware for {used} essence, and {may} is the limit"));
            }
        }

        let flaw = |serious: bool| move |text: String| Flaw { serious, text };
        bad.into_iter().map(flaw(true)).chain(waste.into_iter().map(flaw(false))).collect()
    }
}

/// Checks how hard an item is to get, and whether what is in it fits.
fn goods(
    prices: &Prices,
    e: &Element,
    parent: Option<&Element>,
    limit: i32,
    allowed: &mut BTreeMap<i32, i32>,
    bad: &mut Vec<String>,
) {
    let of = |e: &Element, parent: Option<&Element>| -> i32 {
        let ware = Kind::of(e).filter(|k| k.is_ware()).map(|k| (k, e.text("grade")));
        prices.availability(e.text("avail"), (e.int("rating"), prices.min_rating(e, parent, None)), ware).0
    };
    let adds = |e: &Element| e.text("avail").trim_start().starts_with('+');
    let built_in = e.flag("included") || parent.is_some() && !e.text("parentid").is_empty();
    if !built_in && !adds(e) {
        let more: i32 = inside(e).filter(|c| adds(c) && !c.flag("included")).map(|c| of(c, Some(e))).sum();
        let avail = of(e, parent) + more;
        if avail > limit {
            let n = round_away(e.dec("qty")).max(1);
            // The least that will do.
            let free = allowed.iter_mut().find(|(a, left)| **a >= avail && **left > 0);
            let used = free.map_or(0, |(_, left)| {
                let used = n.min(*left);
                *left -= used;
                used
            });
            if used < n {
                bad.push(format!("{} has availability {avail}, and {limit} is the limit", e.text("name")));
            }
        }
    }
    if let Some((holds, used)) = prices.capacity(e).filter(|(holds, used)| used > holds) {
        bad.push(format!(
            "{} holds {}, and {} is in it",
            e.text("name"),
            holds.normalize(),
            used.normalize()
        ));
    }
    inside(e).for_each(|c| goods(prices, c, Some(e), limit, allowed, bad));
}
