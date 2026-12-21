//! What losing essence does to Magic, Resonance and Depth, and the essence
//! hole that removed ware leaves behind.
//!
//! A port of `Character.RefreshEssenceLossImprovements()` for characters in
//! play. Losses are kept as improvements from `EssenceLoss`; what was lost
//! during creation (`EssenceLossChargen`) is not touched.

use rust_decimal::{Decimal, RoundingStrategy};

use crate::bonus::essence_loss;
use crate::catalog::Catalog;
use crate::character::Character;
use crate::dom::{parse_dec, Element};
use crate::engine::{By, Engine};
use crate::num::round_away;
use crate::settings::Settings;

pub const HOLE: &str = "b57eadaa-7c3b-4b80-8d79-cbbd922c1196";
pub const ANTI_HOLE: &str = "961eac53-0c43-4b19-8741-2872177a3a4c";

const LOSSES: [&str; 3] = ["EssenceLoss", "EssenceLossChargen", "CyberadeptDaemon"];

fn attributes<'a>(ch: &'a Character, set: &'a Settings, cat: &'a Catalog) -> Engine<'a> {
    let mut e = Engine::new(ch, set, cat);
    e.compute_attributes();
    e
}

/// The essence a piece of ware costs this character.
pub fn of_ware(ch: &Character, set: &Settings, cat: &Catalog, ware: &Element) -> Decimal {
    attributes(ch, set, cat).ware_essence(ware, ware.text("grade"))
}

/// Discounts that only count for ware bought while the character has them;
/// they are written down with the ware. An amount to add to the grade's
/// multiplier, and a factor.
pub fn discount_now(ch: &Character, set: &Settings, cat: &Catalog, bioware: bool) -> (Decimal, Decimal) {
    let e = Engine::new(ch, set, cat);
    let kind = if bioware { "Bioware" } else { "Cyberware" };
    let list = e.used(&format!("{kind}TotalEssMultiplierNonRetroactive"), "", By::Value).1;
    let times = list.iter().fold(Decimal::ONE, |f, i| f * i.value / Decimal::ONE_HUNDRED);
    (e.less(&format!("{kind}EssCostNonRetroactive")) - Decimal::ONE, times)
}

/// Makes the hole `by` hundredths larger, filling up an antihole first; or
/// smaller, but not smaller than nothing.
pub fn change_hole(ch: &mut Character, by: i32, new_hole: impl FnOnce() -> Option<Element>) {
    if by == 0 {
        return;
    }
    let ware = ch.root.child_or_add("cyberwares");
    let rating = |ware: &Element, id: &str| {
        ware.children().find(|w| w.text("sourceid").eq_ignore_ascii_case(id)).map(|w| w.int("rating"))
    };
    let set = |ware: &mut Element, id: &str, to: i32| {
        if let Some(w) = ware.children_mut().find(|w| w.text("sourceid").eq_ignore_ascii_case(id)) {
            w.set("rating", to);
        }
        ware.nodes.retain(|n| {
            !matches!(n, crate::dom::Node::Element(w)
                if w.text("sourceid").eq_ignore_ascii_case(id) && w.int("rating") <= 0)
        });
    };
    if by < 0 {
        if let Some(r) = rating(ware, HOLE) {
            set(ware, HOLE, (r + by).max(0));
        }
        return;
    }
    let anti = rating(ware, ANTI_HOLE).unwrap_or(0);
    let rest = by - by.min(anti);
    if anti > 0 {
        set(ware, ANTI_HOLE, anti - by.min(anti));
    }
    if rest == 0 {
        return;
    }
    if let Some(r) = rating(ware, HOLE) {
        set(ware, HOLE, r + rest);
    } else if let Some(mut hole) = new_hole() {
        hole.set("rating", rest);
        ware.push(hole);
    }
}

struct Loss {
    attribute: &'static str,
    min: i32,
    max: i32,
    augmented: i32,
    /// Karma levels that are gone for good.
    burn: i32,
    /// Power points a mystic adept bought that are gone for good.
    points: i32,
}

/// Brings the losses in line with the character's essence. Call it whenever
/// ware or essence changed.
pub fn refresh(ch: &mut Character, set: &Settings, cat: &Catalog) {
    let start = ch.root.text("essenceatspecialstart");
    // Chummer writes the smallest number there is for "never had any".
    if !ch.created() || start.is_empty() || start.starts_with("-7922816251426433759") {
        return;
    }
    let start = parse_dec(start);
    let before = plan(ch, set, cat, start, None);
    let mut without = ch.clone();
    let gone: &[&str] = if set.essence_loss_is_a_penalty { &LOSSES } else { &LOSSES[..1] };
    if let Some(list) = without.root.child_mut("improvements") {
        list.nodes.retain(
            |n| !matches!(n, crate::dom::Node::Element(i) if gone.contains(&i.text("improvementsource"))),
        );
    }
    let losses = plan(&without, set, cat, start, Some((ch, &before)));
    *ch = without;
    for l in losses {
        if l.burn > 0 {
            let list = ch.root.child_mut("attributes").into_iter().flat_map(Element::children_mut);
            for a in list.filter(|a| a.text("name") == l.attribute) {
                a.set("karma", (a.int("karma") - l.burn).max(0));
            }
        }
        if l.points > 0 {
            ch.root.set("magsplitadept", (ch.root.int("magsplitadept") - l.points).max(0));
        }
        if (l.min, l.max, l.augmented) != (0, 0, 0) {
            let e = essence_loss("EssenceLoss", l.attribute, -l.min, -l.max, -l.augmented);
            ch.root.child_or_add("improvements").push(e);
        }
    }
}

/// Works out the losses. Without `old` it only finds karma levels that are
/// above the maximum already.
fn plan(
    ch: &Character,
    set: &Settings,
    cat: &Catalog,
    start: Decimal,
    old: Option<(&Character, &Vec<Loss>)>,
) -> Vec<Loss> {
    let e = attributes(ch, set, cat);
    let hundred = Decimal::ONE_HUNDRED;
    let burn = e.less("SpecialAttBurn")
        * e.used("SpecialAttTotalBurnMultiplier", "", By::Value)
            .1
            .iter()
            .fold(Decimal::ONE, |f, i| f * i.value / hundred);
    let ess = e.compute_essence();
    let metatype = e.attribute("ESS").map_or(6, |a| a.metatype_max);
    let second_magic = e.mystic_adept() && set.mystic_adept_second_magic;
    let mystic_points = e.mystic_adept() && !set.mystic_adept_second_magic;

    let mut out = Vec::new();
    for name in ["MAG", "MAGAdept", "RES", "DEP"] {
        // Unless there really are two, the adept's Magic is the magician's.
        let own = name != "MAGAdept" || second_magic;
        let Some(a) = e.attribute(if own { name } else { "MAG" }) else {
            continue;
        };
        let penalty = format!("EssencePenalty{}OnlyT100", name.trim_end_matches("Adept"));
        let mut ess = ess + e.used(&penalty, "", By::Value).0 / hundred;
        if !set.dont_round_essence {
            ess = ess.round_dp_with_strategy(set.essence_decimals, RoundingStrategy::MidpointAwayFromZero);
        }
        let most = round_away((Decimal::from(metatype) - ess) * burn);
        let mut loss = Loss { attribute: name, min: 0, max: 0, augmented: 0, burn: 0, points: 0 };
        let Some((now, before)) = old else {
            loss.burn = (a.floor.max(a.min) + a.karma - a.max).max(0);
            out.push(loss);
            continue;
        };
        if set.essence_loss_is_a_penalty {
            loss.augmented = most;
            out.push(loss);
            continue;
        }
        let least = round_away((start - ess) * burn);
        let (full, full_from_start) = without_loss(&e, a.abbrev.as_str(), a.metatype_max, start, metatype);
        let max = most + a.max - full;
        if !(most > 0 || least > 0 || max != 0) {
            continue;
        }
        let mut min = if set.essence_loss_reduces_maximum_only {
            (least + a.total - full_from_start).max(0)
        } else {
            least + a.max - full_from_start
        };
        let had: i32 = now
            .items("improvements", "improvement")
            .filter(|i| {
                i.text("improvementsource") == "EssenceLoss" && i.text("improvementttype") == "Attribute"
            })
            .filter(|i| i.text("improvedname") == name)
            .map(|i| -(i.int("min") + round_away(i.dec("aug"))))
            .sum();
        let more = min - had;
        if more > 0 {
            // Nothing left to lower: karma spent on it is lost.
            if own && min > a.floor {
                let above = before.iter().find(|b| b.attribute == name).map_or(0, |b| b.burn);
                loss.burn = above + more.min(a.karma);
            }
            if name == "MAG" && mystic_points {
                loss.points = more.min(ch.root.int("magsplitadept"));
            }
        } else {
            // Essence that comes back does not bring anything with it.
            min = had;
        }
        loss.min = min;
        loss.max = max;
        out.push(loss);
    }
    out
}

/// The maximum if no essence had been lost, and if none had been lost since
/// the character's magic awakened.
fn without_loss(
    e: &Engine,
    name: &str,
    metatype_max: i32,
    start: Decimal,
    metatype_essence: i32,
) -> (i32, i32) {
    let (mut max, mut lost) = (metatype_max, 0);
    let (mut min, mut min_lost) = (e.saved_attribute(name).map_or(0, |a| a.int("metatypemin")), 0);
    for n in [name.to_string(), format!("{name}Base")] {
        for i in e.used("Attribute", &n, By::Value).1 {
            if LOSSES.contains(&i.source.as_str()) {
                lost += i.max * i.rating;
                min_lost += i.min * i.rating;
            } else {
                max += i.max * i.rating;
                min += i.min * i.rating;
            }
        }
    }
    let at = |most: i32| (max + lost.max(most)).max((min + min_lost.max(most)).max(0));
    (at(0), at(round_away(start) - metatype_essence))
}
