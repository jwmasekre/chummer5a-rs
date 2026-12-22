//! Turns a character into final numbers.
//!
//! [`compute`] reads the whole character once and returns a [`Sheet`]. The
//! sheet is recomputed after every change instead of being kept up to date
//! piece by piece.

use std::collections::HashMap;

use rust_decimal::Decimal;

use crate::catalog::Catalog;
use crate::character::{Character, Currency, Track};
use crate::dom::Element;
use crate::essence::{ANTI_HOLE, HOLE};
use crate::expr;
use crate::improvement::{stack, Improvement};
use crate::num::{div_away, round_away};
use crate::settings::Settings;
pub use crate::weapons::Weapon;

/// A final number and what it was added up from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stat {
    pub value: i32,
    pub parts: Vec<(String, i32)>,
}

impl Stat {
    pub(crate) fn sum(parts: Vec<(String, i32)>) -> Stat {
        Stat { value: parts.iter().map(|p| p.1).sum(), parts }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Attribute {
    pub abbrev: String,
    /// Without augmentations.
    pub natural: i32,
    pub total: i32,
    pub min: i32,
    pub max: i32,
    pub augmented_max: i32,
    pub parts: Vec<(String, i32)>,
    /// Karma for the next point, if there is one to be had.
    pub raise: Option<i32>,
    /// The natural value before karma, and the karma levels on top.
    pub(crate) floor: i32,
    pub(crate) karma: i32,
    /// What the metatype allows, whatever improvements say.
    pub(crate) metatype_max: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    pub guid: String,
    pub name: String,
    pub category: String,
    pub group: String,
    pub attribute: String,
    pub knowledge: bool,
    pub native_language: bool,
    /// Can be used at all (magic skills need Magic, and so on).
    pub enabled: bool,
    pub can_default: bool,
    pub rating: i32,
    pub pool: Stat,
    /// Name and bonus dice.
    pub specializations: Vec<(String, i32)>,
    /// The rating that was learned, without what machines add.
    pub learned: i32,
    pub max: i32,
    /// Karma for the next point, and for a specialization.
    pub raise: Option<i32>,
    pub specialize: Option<i32>,
    pub(crate) build: Build,
}

impl Skill {
    /// Whether creation takes karma for its specializations, not points.
    pub fn specializes_with_karma(&self) -> bool {
        self.build.specializations_from_karma
    }

    /// Specializations that are not gifts.
    pub fn paid_specializations(&self) -> i32 {
        self.build.paid_specializations
    }
}

/// What creation has put into a skill.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Build {
    pub points: i32,
    pub karma: i32,
    /// The rating before karma.
    pub lower: i32,
    /// Points and karma levels of its group.
    pub group: (i32, i32),
    pub paid_specializations: i32,
    pub specializations_from_karma: bool,
    /// Levels it has for nothing, as points and as karma.
    pub free: (i32, i32),
}

#[derive(Debug, Clone, Default)]
pub struct SkillGroup {
    pub guid: String,
    pub name: String,
    /// The rating all its skills have.
    pub rating: i32,
    /// Its skills are no longer all the same.
    pub broken: bool,
    pub raise: Option<i32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Initiative {
    pub value: i32,
    pub dice: i32,
}

#[derive(Debug, Clone, Default)]
pub struct Sheet {
    pub is_ai: bool,
    pub attributes: Vec<Attribute>,
    pub skills: Vec<Skill>,
    pub skill_groups: Vec<SkillGroup>,
    /// What learning a spell, ritual, preparation or complex form costs.
    pub spell_cost: i32,
    pub ritual_cost: i32,
    pub preparation_cost: i32,
    pub complex_form_cost: i32,
    /// What there is to spend, while the character is being created.
    pub budget: Option<crate::budget::Budget>,
    /// What geneware costs, as a factor.
    pub geneware_cost: Decimal,
    pub weapons: Vec<Weapon>,
    /// How many special weapon modifications there may be.
    pub special_modifications: i32,
    pub vehicle_rules: crate::vehicles::VehicleRules,
    pub essence: Decimal,
    pub physical_cm: Stat,
    pub stun_cm: Stat,
    pub cm_overflow: i32,
    pub cm_threshold: i32,
    pub wound_modifier: i32,
    pub sustaining_penalty: i32,
    pub limit_physical: Stat,
    pub limit_mental: Stat,
    pub limit_social: Stat,
    pub limit_astral: i32,
    pub armor: Stat,
    pub armor_encumbrance: i32,
    pub damage_resistance: Stat,
    pub dodge: Stat,
    pub surprise: Stat,
    pub composure: Stat,
    pub judge_intentions: Stat,
    pub lift_carry: Stat,
    pub memory: Stat,
    pub initiative: Initiative,
    pub astral_initiative: Option<Initiative>,
    pub physical_recovery: i32,
    pub stun_recovery: i32,
    /// Meters per turn walking and running, meters per hit sprinting.
    pub movement: Option<(Decimal, Decimal, Decimal)>,
    pub street_cred: i32,
    pub notoriety: i32,
    pub public_awareness: i32,
    pub power_points: Option<(Decimal, Decimal)>,
    /// Modifiers that depend on the situation: what they change and when.
    pub situational: Vec<String>,
}

impl Sheet {
    pub fn attribute(&self, abbrev: &str) -> Option<&Attribute> {
        self.attributes.iter().find(|a| a.abbrev == abbrev)
    }

    /// The augmented total of an attribute, 0 if the character lacks it.
    pub fn total(&self, abbrev: &str) -> i32 {
        self.attribute(abbrev).map_or(0, |a| a.total)
    }
}

pub fn compute(ch: &Character, settings: &Settings, catalog: &Catalog) -> Sheet {
    let sheet = Engine::new(ch, settings, catalog).sheet();
    match ch.created() {
        true => sheet,
        false => Sheet { budget: Some(crate::budget::budget(ch, settings, catalog, &sheet)), ..sheet },
    }
}

pub(crate) struct Engine<'a> {
    pub(crate) ch: &'a Character,
    pub(crate) set: &'a Settings,
    pub(crate) cat: &'a Catalog,
    pub(crate) imps: Vec<Improvement>,
    names: HashMap<String, String>,
    created: bool,
    pub(crate) attrs: Vec<Attribute>,
    essence: Decimal,
    wounds: i32,
    sustaining: i32,
}

/// Which number of an improvement to add up.
#[derive(Clone, Copy)]
pub(crate) enum By {
    Value,
    Augmented,
}

impl<'a> Engine<'a> {
    pub(crate) fn new(ch: &'a Character, set: &'a Settings, cat: &'a Catalog) -> Self {
        let imps = ch
            .items("improvements", "improvement")
            .map(Improvement::from_element)
            // worked out again from the armor worn
            .filter(|i| i.enabled && i.source != "ArmorEncumbrance")
            .collect();
        Engine {
            ch,
            set,
            cat,
            imps,
            names: ch.names_by_guid(),
            created: ch.created(),
            attrs: Vec::new(),
            essence: Decimal::ZERO,
            wounds: 0,
            sustaining: 0,
        }
    }

    // ---- improvements ----

    /// Improvements of a kind that count unconditionally; `name` limits them
    /// to one attribute, skill, ... unless it is "".
    pub(crate) fn used(&self, kind: &str, name: &str, by: By) -> (Decimal, Vec<&Improvement>) {
        let list: Vec<&Improvement> = self
            .imps
            .iter()
            .filter(|i| i.kind == kind && !i.add_to_rating && i.unconditional(self.created))
            .filter(|i| name.is_empty() || i.improved == name)
            .collect();
        stack(&list, |i| value_by(i, by))
    }

    pub(crate) fn value(&self, kind: &str, name: &str) -> i32 {
        round_away(self.used(kind, name, By::Value).0)
    }

    pub(crate) fn has(&self, kind: &str, name: &str) -> bool {
        !self.used(kind, name, By::Value).1.is_empty()
    }

    /// The parts of a stat that come from improvements. They add up to the
    /// rounded total even when single improvements are fractions.
    pub(crate) fn parts(&self, kind: &str, name: &str, by: By) -> Vec<(String, i32)> {
        let (total, used) = self.used(kind, name, by);
        self.label(round_away(total), used.iter().map(|i| (*i, value_by(i, by))))
    }

    fn label<'i>(
        &self,
        total: i32,
        used: impl Iterator<Item = (&'i Improvement, Decimal)>,
    ) -> Vec<(String, i32)> {
        let mut parts: Vec<(String, i32)> =
            used.filter(|(_, v)| !v.is_zero()).map(|(i, v)| (self.source(i), round_away(v))).collect();
        let rest = total - parts.iter().map(|p| p.1).sum::<i32>();
        if rest != 0 {
            parts.push(("Rounding and caps".into(), rest));
        }
        parts
    }

    pub(crate) fn source(&self, i: &Improvement) -> String {
        if let Some(n) = self.names.get(&i.source_name) {
            return n.clone();
        }
        // names are often stored where a guid would be
        // and ware that comes in pairs has its guid with "Pair" after it
        let name = i.source_name.strip_suffix("Pair").unwrap_or(&i.source_name);
        if let Some(n) = self.names.get(name) {
            return n.clone();
        }
        let guid = name.len() == 36 && name.matches('-').count() == 4;
        if i.source_name.is_empty() || guid {
            i.source.clone()
        } else {
            i.source_name.clone()
        }
    }

    // ---- attributes ----

    pub(crate) fn attribute(&self, abbrev: &str) -> Option<&Attribute> {
        self.attrs.iter().find(|a| a.abbrev == abbrev)
    }

    pub(crate) fn total(&self, abbrev: &str) -> i32 {
        self.attrs.iter().find(|a| a.abbrev == abbrev).map_or(0, |a| a.total)
    }

    pub(crate) fn saved_attribute(&self, abbrev: &str) -> Option<&'a Element> {
        self.ch.items("attributes", "attribute").find(|e| e.text("name") == abbrev)
    }

    fn is_ai(&self) -> bool {
        self.ch.root.flag("depenabled")
            && self.saved_attribute("BOD").is_some_and(|b| b.int("metatypemax") == 0)
    }

    pub(crate) fn compute_attributes(&mut self) {
        // Edge depends on Depth, armor encumbrance on Strength, and Agility
        // and Reaction on armor encumbrance.
        let mut order: Vec<String> =
            self.ch.items("attributes", "attribute").map(|e| e.text("name").to_string()).collect();
        let saved = order.clone();
        order.dedup();
        order.sort_by_key(|n| match n.as_str() {
            "DEP" => 0,
            "STR" => 1,
            _ => 2,
        });
        let mut encumbrance = None;
        for name in order {
            if self.attrs.iter().any(|a| a.abbrev == name) {
                continue;
            }
            if name != "DEP" && name != "STR" && encumbrance.is_none() {
                encumbrance = Some(());
                self.add_encumbrance();
            }
            let a = self.compute_attribute(&name);
            self.attrs.push(a);
        }
        self.attrs.sort_by_key(|a| saved.iter().position(|n| *n == a.abbrev));
    }

    fn add_encumbrance(&mut self) {
        let e = self.armor_encumbrance();
        if e == 0 {
            return;
        }
        for name in ["AGI", "REA"] {
            self.imps.push(Improvement {
                kind: "Attribute".into(),
                source: "ArmorEncumbrance".into(),
                source_name: "Armor encumbrance".into(),
                improved: name.into(),
                unique: "precedence-1".into(),
                augmented: e.into(),
                rating: 1,
                ..Improvement::from_element(&Element::new("improvement"))
            });
        }
    }

    pub(crate) fn compute_attribute(&self, name: &str) -> Attribute {
        let empty = Element::new("attribute");
        let e = self.saved_attribute(name).unwrap_or(&empty);
        let category = self.ch.root.text("metatypecategory");
        let done = |v: i32| Attribute {
            abbrev: name.into(),
            natural: v,
            total: v,
            min: v,
            max: v,
            augmented_max: v,
            parts: Vec::new(),
            raise: None,
            floor: v,
            karma: 0,
            metatype_max: v,
        };
        let magic = name == "MAG" || name == "MAGAdept";
        if category == "Cyberzombie" && magic {
            return done(1);
        }

        // Limits set by the metatype, or by something that replaces them.
        let replaced = |get: fn(&Improvement) -> i32| {
            let mut l = self.imps.iter().filter(|i| i.kind == "ReplaceAttribute" && i.improved == name);
            l.rfind(|i| get(i) != 0).map(get)
        };
        let meta_min = replaced(|i| i.min).unwrap_or(e.int("metatypemin"));
        let mut meta_max = replaced(|i| i.max).unwrap_or(e.int("metatypemax"));
        let mut meta_aug = replaced(|i| i.augmented_max).unwrap_or(e.int("metatypeaugmax"));
        if name == "ESS" {
            meta_max += self.value("EssenceMax", "");
        }
        if name == "EDG" && self.is_ai() {
            meta_max = self.total("DEP");
            meta_aug = meta_max;
        }

        let base_name = format!("{name}Base");
        let direct = self.used("Attribute", name, By::Value).1;
        let base = self.used("Attribute", &base_name, By::Value).1;
        let both = || direct.iter().chain(&base);
        let min_mod: i32 = both().map(|i| i.min * i.rating).sum();
        let max_mod: i32 = both().map(|i| i.max * i.rating).sum();
        let aug_max_mod: i32 = direct.iter().map(|i| i.augmented_max * i.rating).sum();

        let max = (meta_max + max_mod).max(0);
        let mut raw_min = meta_min + min_mod;
        if !self.set.unclamp_attribute_minimum {
            raw_min = raw_min.max(0);
        }
        let may_be_zero = matches!(name, "EDG" | "MAG" | "MAGAdept" | "RES" | "DEP");
        let min = match raw_min {
            m if m >= 1 => m,
            _ if self.ch.root.flag("iscritter") || max == 0 || may_be_zero => 0,
            _ => 1,
        };
        let clamped = self.has("AttributeMaxClamp", name);
        let augmented_max = if clamped { max } else { (meta_aug + max_mod + aug_max_mod).max(0) };

        // The value before augmentations. Points are only spent on
        // attributes in the build methods that have them.
        let has_points = matches!(self.ch.root.text("buildmethod"), "Priority" | "SumtoTen");
        let mut points = if has_points || self.created { e.int("base").max(0) } else { 0 };
        let mut karma = e.int("karma").max(0);
        if e.child("value").is_some() {
            // Old files (5.183, say) count the metatype minimum as
            // points spent, and give the whole value.
            points = if has_points { (points - e.int("metatypemin")).max(0) } else { points };
            let above = e.int("value") - e.int("metatypemin") - if has_points { points } else { 0 };
            if above > 0 {
                karma = above;
            }
        }
        let free = self.value("Attributelevel", name).min(meta_max - meta_min);
        let base_mod = round_away(self.used("Attribute", &base_name, By::Augmented).0);
        let floor = points + free + raw_min + base_mod;
        let natural = (floor.max(min) + karma).min(max);

        let (aug_value, aug_used) = self.used("Attribute", name, By::Augmented);
        let mut cap = meta_aug - meta_max + aug_max_mod;
        if clamped {
            cap = cap.min(max - natural);
        }
        let modifier = round_away(aug_value).min(cap);
        let meat = natural + modifier;

        let mut parts = vec![("Natural".to_string(), natural)];
        parts.extend(self.label(modifier, aug_used.iter().map(|i| (*i, value_by(i, By::Augmented)))));

        let mut total = meat;
        let mut limbs = (0, 0);
        if matches!(name, "AGI" | "STR") && !self.set.ignore_cyberlimbs {
            limbs = self.limbs(
                self.ch.items("cyberwares", "cyberware").collect(),
                name,
                max,
                augmented_max,
                None,
            );
            if limbs.0 > 0 {
                let all = (self.set.limb_count + self.value("AddLimb", "")).max(1);
                let missing = (all - limbs.0).max(0);
                total = (limbs.1 + meat.max(0) * missing + all - 1) / all;
                parts.push(("Average with cyberlimbs".into(), total - meat));
            }
        }
        if total > augmented_max {
            parts.push(("Augmented maximum".into(), augmented_max - total));
            total = augmented_max;
        }
        if total < 1 {
            let zero = self.ch.root.flag("critter")
                || meta_max == 0
                || matches!(name, "EDG" | "RES" | "MAG" | "MAGAdept")
                || (name == "DEP" && category != "A.I.")
                || (limbs.0 > 0 && limbs.1 == 0)
                || aug_used.iter().filter(|i| i.custom).map(|i| value_by(i, By::Augmented)).sum::<Decimal>()
                    < Decimal::ZERO
                || aug_used.iter().any(|i| i.source == "ArmorEncumbrance");
            let floor = if zero { 0 } else { 1 };
            if total != floor {
                parts.push(("Minimum".into(), floor - total));
            }
            total = floor;
        }
        let raise = self.attribute_cost(name, natural, max, meta_min);
        Attribute {
            abbrev: name.into(),
            natural,
            total,
            min,
            max,
            augmented_max,
            parts,
            raise,
            floor,
            karma,
            metatype_max: meta_max,
        }
    }

    // ---- cyberlimbs ----

    /// How many limbs these pieces replace, and the attribute summed over them.
    fn limbs(
        &self,
        wares: Vec<&Element>,
        name: &str,
        max: i32,
        aug_max: i32,
        parent: Option<bool>,
    ) -> (i32, i32) {
        let mut out = (0, 0);
        for w in wares {
            // Modular ware only counts while it is attached to a mount.
            if !parent.unwrap_or(w.text("plugsintomodularmount").is_empty()) {
                continue;
            }
            let (count, sum) = if is_limb(w) {
                if self.set.exclude_limb_slots.iter().any(|s| s == w.text("limbslot")) {
                    continue;
                }
                let n = self.limb_slots(w);
                (n, n * self.limb_attribute(w, name, max, aug_max))
            } else {
                let kids = w.child("children").into_iter().flat_map(|c| c.named("cyberware"));
                self.limbs(kids.collect(), name, max, aug_max, parent.or(mount_state(w)))
            };
            out.0 += count;
            out.1 += sum;
        }
        out
    }

    fn limb_slots(&self, w: &Element) -> i32 {
        if !w.text("limbslotcount").eq_ignore_ascii_case("all") {
            return if w.text("limbslotcount").is_empty() { 1 } else { w.int("limbslotcount") };
        }
        let slot = w.text("limbslot");
        let pair = matches!(slot, "arm" | "leg") as i32;
        1 + pair + self.value("AddLimb", slot)
    }

    pub(crate) fn limb_attribute(&self, w: &Element, name: &str, max: i32, aug_max: i32) -> i32 {
        let kids: Vec<&Element> =
            w.child("children").into_iter().flat_map(|c| c.named("cyberware")).collect();
        if w.flag("inheritattributes") {
            let v: Vec<i32> =
                kids.iter().map(|k| self.limb_attribute(k, name, max, aug_max)).filter(|v| *v > 0).collect();
            return v.iter().sum::<i32>() / (v.len().max(1) as i32);
        }
        if w.text("category") != "Cyberlimb" && !is_limb(w) {
            return 0;
        }
        let long = if name == "AGI" { "Agility" } else { "Strength" };
        let best = |what: &str| {
            let (a, b) = (format!("{what} {long}"), long);
            let old = match what {
                "Customized" => format!("Cyberlimb Customization, {b} (2050)"),
                _ => format!("Cyberlimb Augmentation, {b} (2050)"),
            };
            kids.iter()
                .filter(|k| k.text("name") == a || k.text("name") == old)
                .map(|k| k.int("rating"))
                .max()
        };
        let min_name = if name == "AGI" { "minagility" } else { "minstrength" };
        let start = if w.text(min_name).is_empty() { 3 } else { w.int(min_name) };
        let bonus = best("Enhanced").unwrap_or(0)
            + self.redliner_bonus()
            + self.value("CyberlimbAttributeBonus", name);
        let v = best("Customized").unwrap_or(start).min(max) + bonus.min(self.set.cyberlimb_bonus_cap);
        v.min(aug_max)
    }

    fn redliner_bonus(&self) -> i32 {
        let seeker = self.used("Seeker", "", By::Value).1;
        if !seeker.iter().any(|i| i.improved == "STR" || i.improved == "AGI") {
            return 0;
        }
        let n: i32 = self.ch.items("cyberwares", "cyberware").map(|w| self.count_limbs(w)).sum();
        (n / 2).min(2)
    }

    fn count_limbs(&self, w: &Element) -> i32 {
        let slot = w.text("limbslot");
        if !slot.is_empty() && !self.set.redliner_exclusion.iter().any(|s| s == slot) {
            return self.limb_slots(w);
        }
        w.child("children").into_iter().flat_map(|c| c.named("cyberware")).map(|k| self.count_limbs(k)).sum()
    }

    // ---- essence ----

    pub(crate) fn compute_essence(&self) -> Decimal {
        if self.has("CyborgEssence", "") {
            return Decimal::new(1, 1);
        }
        let max = self
            .saved_attribute("ESS")
            .map(|_| self.compute_attribute("ESS").max)
            .unwrap_or(6 + self.value("EssenceMax", ""));
        let mut ess = Decimal::from(max);
        ess += self.used("EssencePenalty", "", By::Value).0;
        ess += self.used("EssencePenaltyT100", "", By::Value).0 / Decimal::ONE_HUNDRED;
        for w in self.ch.items("cyberwares", "cyberware") {
            if !(self.prototype() && w.flag("prototypetranshuman")) {
                ess -= self.ware_essence(w, w.text("grade"));
            }
        }
        ess
    }

    fn prototype(&self) -> bool {
        self.ch.root.dec("prototypetranshuman") > Decimal::ZERO
    }

    pub(crate) fn ware_essence(&self, w: &Element, grade: &str) -> Decimal {
        let rating = w.int("rating");
        match w.text("sourceid") {
            HOLE => return Decimal::new(rating.into(), 2),
            ANTI_HOLE => return Decimal::new((-rating).into(), 2),
            _ => {}
        }
        let cost = expr::eval(expr::fixed_value(w.text("ess"), rating), &|n| match n {
            "Rating" => Some(rating as f64),
            "MinRating" => Some(w.int("minrating") as f64),
            _ => self
                .attrs
                .iter()
                .find(|a| a.abbrev == n || format!("{}Unaug", a.abbrev) == n)
                .map(|a| if n.ends_with("Unaug") { a.natural } else { a.total } as f64),
        })
        .unwrap_or_default();

        let bioware = w.text("improvementsource") == "Bioware";
        let hundred = Decimal::ONE_HUNDRED;
        let mut add = self.cat.grade_essence(bioware, grade) + w.dec("extraessadditivemultiplier");
        let mut times = match w.text("extraessmultiplicativemultiplier") {
            "" => Decimal::ONE,
            s => crate::dom::parse_dec(s),
        };
        if w.flag("suite") {
            add -= Decimal::new(1, 1);
        }
        times *= Decimal::ONE - w.dec("essdiscount") / hundred;

        let geneware = !w.text("isgeneware").is_empty() && w.text("isgeneware") != "False";
        if w.text("forcegrade") != "None" || geneware {
            let mut less = |kind: &str| {
                for i in self.used(kind, "", By::Value).1 {
                    add -= Decimal::ONE - i.value / hundred;
                }
            };
            let kind = if bioware { "Bioware" } else { "Cyberware" };
            if geneware {
                less("GenetechEssMultiplier");
            } else {
                less(&format!("{kind}EssCost"));
                if !self.created {
                    less(&format!("{kind}EssCostNonRetroactive"));
                }
                if bioware && w.text("category") == "Basic" {
                    less("BasicBiowareEssCost");
                }
                for (suffix, on) in [("", true), ("NonRetroactive", !self.created)] {
                    let list = self.used(&format!("{kind}TotalEssMultiplier{suffix}"), "", By::Value).1;
                    for i in list.into_iter().filter(|_| on) {
                        times *= i.value / hundred;
                    }
                }
            }
        }
        let mut ess = cost * (add * times).max(Decimal::ZERO);
        if !self.set.dont_round_essence {
            let away = rust_decimal::RoundingStrategy::MidpointAwayFromZero;
            ess = ess.round_dp_with_strategy(self.set.essence_decimals, away);
        }
        let kids = w.child("children").into_iter().flat_map(|c| c.named("cyberware"));
        for k in kids.filter(|k| k.flag("addtoparentess")) {
            if !(self.prototype() && k.flag("prototypetranshuman")) {
                ess += self.ware_essence(k, grade);
            }
        }
        ess
    }

    // ---- armor ----

    fn worn(&self) -> Vec<&'a Element> {
        self.ch.items("armors", "armor").filter(|a| a.flag("equipped")).collect()
    }

    pub(crate) fn armor_total(&self, a: &Element, field: &str, encumbrance: bool) -> i32 {
        if encumbrance && !is_accessory(a.text(field)) {
            return 0;
        }
        let own = expr::eval_rating(a.text(field), a.int("rating")).map(round_away).unwrap_or(0);
        let mods: i32 = armor_mods(a)
            .filter(|m| m.flag("equipped") && (!encumbrance || encumbers(m)))
            .map(|m| m.int("armor"))
            .sum();
        let damage = if self.set.armor_degradation { a.int("damage") } else { 0 };
        (own + mods - damage).max(0)
    }

    /// What the accessories worn add to `body`: armor and encumbrance.
    fn accessories(&self, worn: &[&Element], body: &Element) -> (i32, i32) {
        let mut out = (0, 0);
        for a in worn.iter().filter(|a| !std::ptr::eq(**a, body)) {
            let fit = armor_mods(a)
                .find(|m| m.text("name") == "Custom Fit (Stack)" && m.flag("equipped"))
                .map_or("", |m| m.text("extra"));
            let field = if fit.is_empty() || fit != body.text("name") { "armor" } else { "armoroverride" };
            if is_accessory(a.text(field)) {
                out.0 += self.armor_total(a, field, false);
                if encumbers(a) {
                    out.1 += self.armor_total(a, field, true);
                }
            }
        }
        out
    }

    fn compute_armor(&self) -> Stat {
        let worn = self.worn();
        let (all, used) = self.used("Armor", "", By::Value);
        let wearing = |i: &Improvement| {
            if !matches!(i.source.as_str(), "Armor" | "ArmorMod") {
                return None;
            }
            worn.iter().copied().find(|a| {
                a.text("guid") == i.source_name || armor_mods(a).any(|m| m.text("guid") == i.source_name)
            })
        };
        // Bonuses that come with a piece of armor only count with that piece.
        let bonus = |body: Option<&Element>| {
            let not: Decimal = used
                .iter()
                .filter(|i| match (wearing(i), body) {
                    (Some(from), Some(body)) => !std::ptr::eq(from, body),
                    (Some(_), None) => true,
                    (None, _) => false,
                })
                .map(|i| i.value)
                .sum();
            round_away(all - not)
        };
        let cap = if self.set.uncapped_armor_accessories { i32::MAX } else { self.total("STR") };
        let mut best: Option<Stat> = None;
        for a in worn.iter().filter(|a| !is_accessory(a.text("armor"))) {
            let s = Stat::sum(vec![
                (a.text("name").to_string(), self.armor_total(a, "armor", false)),
                ("Accessories".into(), self.accessories(&worn, a).0.min(cap)),
                ("Other bonuses".into(), bonus(Some(a))),
            ]);
            if s.value > best.as_ref().map_or(0, |b| b.value) {
                best = Some(s);
            }
        }
        let mut s = best.unwrap_or_else(|| {
            let extra: i32 = worn
                .iter()
                .filter(|a| is_accessory(a.text("armor")))
                .map(|a| self.armor_total(a, "armor", false))
                .sum();
            Stat::sum(vec![("Accessories".into(), extra.min(cap)), ("Other bonuses".into(), bonus(None))])
        });
        s.parts.retain(|p| p.1 != 0);
        s
    }

    /// 0 or negative: the penalty to Agility and Reaction.
    fn armor_encumbrance(&self) -> i32 {
        let worn = self.worn();
        if self.set.no_armor_encumbrance || !worn.iter().any(|a| encumbers(a)) {
            return 0;
        }
        let strength = self.total("STR");
        let cap = if self.set.uncapped_armor_accessories { i32::MAX } else { strength };
        let mut best: Option<(i32, i32)> = None;
        for a in worn.iter().filter(|a| !is_accessory(a.text("armor"))) {
            let (stacked, load) = self.accessories(&worn, a);
            let total = self.armor_total(a, "armor", false) + stacked.min(cap);
            if best.is_none_or(|(t, l)| total > t || (total == t && load < l)) {
                best = Some((total, load));
            }
        }
        let load = best.map(|b| b.1).unwrap_or_else(|| {
            let bare = worn.iter().filter(|a| encumbers(a));
            bare.map(|a| self.armor_total(a, "armor", true)).sum()
        });
        if load > strength + 1 {
            (strength - load) / 2
        } else {
            0
        }
    }

    // ---- condition monitors ----

    fn wound_modifier(&self, physical_cm: i32, stun_cm: i32, threshold: i32) -> i32 {
        let ai = self.is_ai();
        let no_physical = self.has("IgnoreCMPenaltyPhysical", "");
        let no_stun = self.has("IgnoreCMPenaltyStun", "") || ai;
        let threshold = threshold.max(1);
        let own = self.used("CMThresholdOffset", "", By::Value).0;
        let shared = self.used("CMSharedThresholdOffset", "", By::Value).0;
        let (physical, stun) = (self.ch.filled(Track::Physical), self.ch.filled(Track::Stun));
        // The shared offset is used up by wounds on the other track.
        let offset = |other: i32, other_ignored: bool| {
            if other_ignored {
                return round_away(own + shared);
            }
            let used_up = (Decimal::from(other - threshold) - own).max(Decimal::ZERO);
            round_away(own.max(own + shared - used_up))
        };
        let penalty = |filled: i32, cm: i32, offset: i32| (offset - filled.min(cm)).min(0) / threshold;
        let mut out = 0;
        if !no_physical {
            out += penalty(physical, physical_cm, offset(stun, no_stun));
        }
        if !no_stun {
            out += penalty(stun, stun_cm, offset(physical, no_physical));
        }
        out
    }

    fn sustaining_penalty(&self) -> i32 {
        let mut forces: Vec<i32> = self
            .ch
            .items("sustainedobjects", "sustainedobject")
            .filter(|s| !s.flag("self") && s.text("linkedobjecttype") != "CritterPower")
            .map(|s| s.int("force"))
            .collect();
        forces.sort_by(|a, b| b.cmp(a));
        let mut free: Vec<(Decimal, i32)> =
            self.used("PenaltyFreeSustain", "", By::Value).1.iter().map(|i| (i.value, i.rating)).collect();
        free.sort();
        for (force, count) in free {
            for _ in 0..count {
                if let Some(at) = forces.iter().position(|f| *f <= round_away(force)) {
                    forces.remove(at);
                }
            }
        }
        let each = if self.ch.root.flag("psyche") { 1 } else { self.set.sustaining_penalty };
        -(forces.len() as i32 * each)
    }

    // ---- skills ----

    fn compute_skills(&self) -> Vec<Skill> {
        let saved = self.ch.root.child("newskills");
        let list = |section: &str| {
            saved
                .and_then(|s| s.child(section))
                .into_iter()
                .flat_map(|s| s.named("skill"))
                .collect::<Vec<_>>()
        };
        let mut raw: Vec<RawSkill> = Vec::new();
        for (section, knowledge) in [("skills", false), ("knoskills", true)] {
            raw.extend(list(section).into_iter().filter_map(|e| self.raw_skill(e, knowledge)));
        }
        let groups: HashMap<&str, (i32, i32)> = saved
            .and_then(|s| s.child("groups"))
            .into_iter()
            .flat_map(|g| g.named("group"))
            .map(|g| (g.text("name"), self.group_levels(g, &raw)))
            .collect();
        let mut skills: Vec<Skill> = raw
            .iter()
            .map(|r| self.compute_skill(r, groups.get(r.group.as_str()).copied().unwrap_or((0, 0))))
            .collect();
        for i in 0..skills.len() {
            let raise = self.skill_cost(&skills[i], &skills);
            let specialize = self.specialization_cost(&skills[i], raw[i].e);
            skills[i].raise = raise;
            skills[i].specialize = specialize;
        }
        skills
    }

    fn raw_skill(&self, e: &'a Element, knowledge: bool) -> Option<RawSkill<'a>> {
        let list = if knowledge { "knowledgeskills" } else { "skills" };
        let data = self.cat.by_id("skills", list, e.text("suid"));
        let name = match e.text("name") {
            // Active skills are saved by id only.
            "" => data?.text("name"),
            n => n,
        };
        // Exotic skills are told apart by the weapon: "Exotic Melee Weapon (Whip)".
        let specific = e.text("specific");
        let key = if specific.is_empty() { name.to_string() } else { format!("{name} ({specific})") };
        let category = [e.text("type"), e.text("skillcategory"), data.map_or("", |d| d.text("category"))]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or("");
        let by_category = match category {
            "Academic" | "Professional" => "LOG",
            _ => "INT",
        };
        let mut attribute = data.map_or("", |d| d.text("attribute")).to_string();
        if attribute.is_empty() {
            attribute = by_category.into();
        }
        if let Some(swap) = self.imps.iter().rfind(|i| i.kind == "SwapSkillAttribute" && i.target == key) {
            attribute = swap.improved.clone();
        }
        Some(RawSkill {
            e,
            data,
            free_base: self.value("SkillBase", &key),
            free_karma: self.value("SkillLevel", &key),
            key,
            category: category.to_string(),
            group: data.map_or("", |d| d.text("skillgroup")).to_string(),
            attribute,
            knowledge,
        })
    }

    /// Levels bought for a whole skill group: with points, with karma.
    fn group_levels(&self, g: &Element, skills: &[RawSkill]) -> (i32, i32) {
        let name = g.text("name");
        let members: Vec<&RawSkill> = skills.iter().filter(|s| s.group == name).collect();
        let disabled = self.has("SkillGroupDisable", name)
            || members.iter().any(|m| self.has("SkillGroupCategoryDisable", &m.category));
        if disabled {
            return (0, 0);
        }
        let max = if self.created { self.set.max_skill } else { self.set.max_skill_create };
        let base = (g.int("base") + self.value("SkillGroupBase", name)).min(max);
        let points = |m: &RawSkill| m.e.int("base") + m.free_base;
        let karma = |m: &RawSkill| m.e.int("karma") + m.free_karma;
        let unbroken = if members.is_empty() {
            false
        } else if self.set.strict_skill_groups_in_create && !self.created {
            members.iter().all(|m| points(m) <= 0 && karma(m) <= 0)
        } else {
            let high = members.iter().map(|m| points(m)).max().unwrap_or(0);
            members.iter().all(|m| points(m) + karma(m) >= high)
        };
        let free = self.value("SkillGroupLevel", name);
        let bought = if unbroken { g.int("karma") + free } else { free };
        (base, bought.min(max))
    }

    /// Improvements that change this skill.
    fn skill_improvements(&self, s: &RawSkill, conditional: bool) -> Vec<&Improvement> {
        let excluded = |i: &Improvement| i.exclude.contains(&s.key);
        let physical = matches!(s.attribute.as_str(), "BOD" | "AGI" | "REA" | "STR");
        self.imps
            .iter()
            .filter(|i| i.condition.trim().is_empty() != conditional)
            .filter(|i| match i.kind.as_str() {
                "Skill" => i.improved == s.key,
                "SkillGroup" => {
                    !s.group.is_empty()
                        && i.improved == s.group
                        && !excluded(i)
                        && !i.exclude.contains(&s.category)
                }
                "SkillCategory" => i.improved == s.category && !excluded(i),
                "SkillAttribute" | "SkillLinkedAttribute" => i.improved == s.attribute && !excluded(i),
                "EnhancedArticulation" => s.category == "Physical Active" && physical,
                _ => false,
            })
            .collect()
    }

    fn compute_skill(&self, s: &RawSkill, group: (i32, i32)) -> Skill {
        let imps = self.skill_improvements(s, false);
        let (now, create) = if s.knowledge {
            (self.set.max_knowledge, self.set.max_knowledge_create)
        } else {
            (self.set.max_skill, self.set.max_skill_create)
        };
        let extra: i32 = imps.iter().filter(|i| i.kind == "Skill").map(|i| i.max).sum();
        let max = extra + if self.created { now } else { create };
        let strict = self.set.strict_skill_groups_in_create && !self.created;

        let points = s.e.int("base");
        let base = if group.0 > 0 {
            let own = if strict || !self.set.points_on_broken_groups { 0 } else { points };
            group.0 + own + s.free_base
        } else {
            points + s.free_base
        }
        .min(max);
        let karma = if strict && group.1 > 0 {
            group.1
        } else {
            (s.e.int("karma") + s.free_karma + group.1).min(max)
        };
        let sum = |rating: bool| {
            round_away(imps.iter().filter(|i| i.add_to_rating == rating).map(|i| i.value).sum())
        };
        let learned = base + karma + sum(true);
        let rating = learned.max(self.wired_rating(s));

        let native = s.knowledge && self.is_native(s);
        let enabled = self.skill_enabled(s);
        let blocked = self.has("BlockSkillDefault", &s.key)
            || self.used("BlockSkillDefault", "", By::Value).1.iter().any(|i| i.improved.is_empty())
            || self.has("BlockSkillCategoryDefault", &s.category)
            || (!s.group.is_empty() && self.has("BlockSkillGroupDefault", &s.group));
        let allowed = self
            .used("AllowSkillDefault", "", By::Value)
            .1
            .iter()
            .any(|i| i.improved.is_empty() || i.improved == s.key);
        let by_book = s.data.is_none_or(|d| d.flag("default")) && !self.ch.root.flag("iscritter");
        let can_default = !blocked && (allowed || by_book);

        let attribute = self.total(&s.attribute);
        let mut pool = Stat::default();
        if !native && enabled && attribute > 0 && (rating > 0 || can_default) {
            let mut parts = vec![(s.attribute.clone(), attribute)];
            if rating > 0 {
                parts.push(("Rating".into(), rating));
            } else if !self.no_default_penalty(s) {
                parts.push(("Defaulting".into(), -1));
            }
            let dice = imps.iter().filter(|i| !i.add_to_rating);
            parts.extend(self.label(sum(false), dice.map(|i| (*i, i.value))));
            parts.push(("Wounds".into(), self.wounds));
            parts.push(("Sustaining".into(), self.sustaining));
            parts.retain(|p| p.1 != 0);
            pool = Stat::sum(parts);
            pool.value = pool.value.max(0);
        }

        let paid = s.e.child("specs").into_iter().flat_map(|l| l.named("spec"));
        let paid = paid.filter(|x| !x.flag("free")).count() as i32;
        // Points cannot pay for a specialization of what karma bought.
        let forced = !self.ch.root.flag("ignorerules")
            && ((s.e.int("karma") > 0
                && points + s.free_base == 0
                && !self.set.creation.point_specializations)
                || (self.set.specializations_break_groups && (group.0 > 0 || group.1 > 0)));
        let with_karma =
            (s.e.flag("buywithkarma") || forced) && learned != 0 && !(strict && group.1 > 0) && paid > 0;

        let no_specs = self.has("DisableSpecializationEffects", &s.key) || !s.e.text("specific").is_empty();
        let specializations =
            s.e.child("specs")
                .into_iter()
                .flat_map(|l| l.named("spec"))
                .map(|x| {
                    let bonus = match (no_specs || learned <= 0, x.flag("expertise")) {
                        (true, _) => 0,
                        (false, true) => 3,
                        (false, false) => 2,
                    };
                    (x.text("name").to_string(), bonus)
                })
                .collect();
        Skill {
            guid: s.e.text("guid").to_string(),
            name: s.key.clone(),
            category: s.category.clone(),
            group: s.group.clone(),
            attribute: s.attribute.clone(),
            knowledge: s.knowledge,
            native_language: native,
            enabled,
            can_default,
            rating,
            pool,
            specializations,
            learned,
            max,
            // Filled in once all skills are known: groups matter.
            raise: None,
            specialize: None,
            build: Build {
                points,
                karma: s.e.int("karma"),
                lower: base + s.free_karma + sum(true),
                group,
                paid_specializations: paid,
                specializations_from_karma: with_karma,
                free: (s.free_base, s.free_karma),
            },
        }
    }

    /// Files from before 5.213 do not say: there it is a language nothing
    /// was spent on.
    fn is_native(&self, s: &RawSkill) -> bool {
        let unsaid =
            |e: &Element| e.child("isnativelanguage").is_none() && e.int("base") + e.int("karma") == 0;
        if !unsaid(s.e) || s.category != "Language" {
            return s.e.flag("isnativelanguage");
        }
        let list = self.ch.root.child("newskills").and_then(|n| n.child("knoskills"));
        let language = |e: &&Element| [e.text("type"), e.text("skillcategory")].contains(&"Language");
        let all = list.into_iter().flat_map(|l| l.named("skill")).filter(language).filter(|e| unsaid(e));
        let limit = 1 + self.value("NativeLanguageLimit", "").max(0) as usize;
        all.into_iter().take(limit).any(|e| std::ptr::eq(e, s.e))
    }

    /// The rating from hardwires, skillwires or skillsofts.
    fn wired_rating(&self, s: &RawSkill) -> i32 {
        let best = |kind: &str, name: &str| {
            self.used(kind, name, By::Value).1.iter().map(|i| round_away(i.value)).max()
        };
        if let Some(v) = best("Hardwire", &s.key) {
            return v.max(0);
        }
        let access = self.value("SkillsoftAccess", "");
        if s.knowledge {
            return best("Skillsoft", s.e.text("guid")).unwrap_or(0).min(access).max(0);
        }
        let access = access.min(self.value("Skillwire", ""));
        best("Activesoft", &s.key).unwrap_or(0).min(access).max(0)
    }

    fn no_default_penalty(&self, s: &RawSkill) -> bool {
        self.used("RemoveSkillCategoryDefaultPenalty", "", By::Value).1.iter().any(|i| {
            i.improved.is_empty()
                || i.improved == s.category
                || (!s.group.is_empty() && i.improved == s.group)
        }) || self
            .used("RemoveSkillDefaultPenalty", "", By::Value)
            .1
            .iter()
            .any(|i| i.improved.is_empty() || i.improved == s.key)
    }

    fn skill_enabled(&self, s: &RawSkill) -> bool {
        if self.has("SkillDisable", &s.key) {
            return false;
        }
        let root = &self.ch.root;
        if s.data.is_some_and(|d| d.flag("requiresflymovement")) && !self.has("SkillEnableMovement", &s.key) {
            let fly = root.text("walk").split('/').nth(2).unwrap_or("0");
            if crate::dom::parse_dec(fly).is_zero() && !self.has("WalkSpeed", "Fly") {
                return false;
            }
        }
        if s.data.is_some_and(|d| d.flag("requiresgroundmovement")) && root.text("movement") == "Special" {
            return false;
        }
        match s.attribute.as_str() {
            "MAG" | "MAGAdept" => root.flag("magenabled"),
            "RES" => root.flag("resenabled"),
            "DEP" => root.flag("depenabled"),
            _ => true,
        }
    }

    // ---- everything else ----

    fn movement(&self) -> Option<(Decimal, Decimal, Decimal)> {
        let root = &self.ch.root;
        if root.text("movement") == "Special" {
            return None;
        }
        let hundred = Decimal::ONE_HUNDRED;
        let rate = |field: &str, speed: &str, div: Decimal| {
            let set = self.used(speed, "Ground", By::Value).1;
            match set.iter().map(|i| i.value / div).max() {
                Some(v) => v,
                None => crate::dom::parse_dec(root.text(field).split('/').next().unwrap_or("")),
            }
        };
        let imp = |kind: &str| self.used(kind, "Ground", By::Value).0;
        let one = Decimal::ONE;
        let walk = (rate("walk", "WalkSpeed", one) + imp("WalkMultiplier"))
            * (one + imp("WalkMultiplierPercent") / hundred);
        let run = (rate("run", "RunSpeed", one) + imp("RunMultiplier"))
            * (one + imp("RunMultiplierPercent") / hundred);
        let sprint = (rate("sprint", "SprintSpeed", hundred) + imp("SprintBonus") / hundred)
            * (one + imp("SprintBonusPercent") / hundred);
        // Cyberlimbs do not count for movement (unless a house rule says so).
        let agi = self.attrs.iter().find(|a| a.abbrev == "AGI")?;
        let limbs: i32 = agi.parts.iter().filter(|p| p.0 == "Average with cyberlimbs").map(|p| p.1).sum();
        let agi = Decimal::from(agi.total - limbs);
        Some((walk * agi, run * agi, sprint))
    }

    fn sheet(mut self) -> Sheet {
        self.compute_attributes();
        self.essence = self.compute_essence();
        let ai = self.is_ai();
        let root = &self.ch.root;
        let t = |n: &str| self.total(n);
        let imp = |kind: &str| self.parts(kind, "", By::Value);
        let stat = |own: Vec<(&str, i32)>, kinds: &[&str]| {
            let mut parts: Vec<(String, i32)> = own.into_iter().map(|(n, v)| (n.to_string(), v)).collect();
            parts.extend(kinds.iter().flat_map(|k| imp(k)));
            parts.retain(|p| p.1 != 0);
            Stat::sum(parts)
        };

        let physical_cm = match ai {
            true => stat(vec![("Base", 8), ("Half DEP", div_away(t("DEP"), 2))], &["PhysicalCM"]),
            false => stat(vec![("Base", 8), ("Half BOD", div_away(t("BOD"), 2))], &["PhysicalCM"]),
        };
        let stun_cm = match ai {
            true => Stat::default(),
            false => stat(vec![("Base", 8), ("Half WIL", div_away(t("WIL"), 2))], &["StunCM"]),
        };
        let cm_threshold = 3 + self.value("CMThreshold", "");
        let cm_overflow = if ai { 0 } else { t("BOD") + self.value("CMOverflow", "") + 1 };

        let wound = self.wound_modifier(physical_cm.value, stun_cm.value, cm_threshold);
        let sustaining = self.sustaining_penalty();
        let hurt = [("Wounds", wound), ("Sustaining", sustaining)];
        let test = |own: [(&'static str, i32); 2], kinds: &[&str]| {
            stat(own.into_iter().chain(hurt).collect(), kinds)
        };

        let limit_physical = match ai {
            true => Stat::default(),
            false => stat(
                vec![("(2 STR + BOD + REA) / 3", div_away(t("STR") * 2 + t("BOD") + t("REA"), 3))],
                &["PhysicalLimit"],
            ),
        };
        let limit_mental = stat(
            vec![("(2 LOG + INT + WIL) / 3", div_away(t("LOG") * 2 + t("INT") + t("WIL"), 3))],
            &["MentalLimit"],
        );
        let social = t("CHA") * 2 + t("WIL") + round_away(self.essence);
        let limit_social = stat(vec![("(2 CHA + WIL + ESS) / 3", div_away(social, 3))], &["SocialLimit"]);

        let armor = self.compute_armor();
        let mut resist =
            vec![("BOD".to_string(), if ai { 0 } else { t("BOD") }), ("Armor".into(), armor.value)];
        resist.extend(imp("DamageResistance"));

        let dice = |start: i32| {
            (start + self.value("InitiativeDice", "") + self.value("InitiativeDiceAdd", ""))
                .min(self.set.max_initiative_dice)
        };
        let start_dice = match root.text("initiativedice") {
            "" => self.set.min_initiative_dice,
            _ => root.int("initiativedice"),
        };

        let earned = round_away(self.ch.earned(Currency::Karma));
        let burnt = root.int("burntstreetcred");
        let per_point = (10 + self.value("StreetCredMultiplier", "")).max(1);
        let street_cred =
            (earned / per_point - burnt + root.int("streetcred") + self.value("StreetCred", "")).max(0);
        let notoriety = self.value("Notoriety", "") - burnt / 2 + root.int("notoriety");
        let mut public_awareness = root.int("publicawareness") + self.value("PublicAwareness", "");
        if self.set.calculated_public_awareness {
            public_awareness += (street_cred + notoriety) / 3;
        }
        if self.has("Erased", "") {
            public_awareness = public_awareness.min(1);
        }

        let ess_part = |kind: &str| {
            if self.has(kind, "") {
                self.essence.trunc().try_into().unwrap_or(0)
            } else {
                0
            }
        };
        let adept = root.flag("adept") && root.flag("magenabled");
        let power_points = adept.then(|| {
            let mystic = root.flag("magician");
            let own = if mystic { root.dec("magsplitadept") } else { t("MAG").into() };
            let total = (own + self.used("AdeptPowerPoints", "", By::Value).0).max(Decimal::ZERO);
            (self.power_points_used(), total)
        });

        let mut sheet = Sheet {
            is_ai: ai,
            essence: self.essence,
            cm_overflow,
            cm_threshold,
            wound_modifier: wound,
            sustaining_penalty: sustaining,
            limit_astral: limit_mental.value.max(limit_social.value),
            armor_encumbrance: self.armor_encumbrance(),
            damage_resistance: Stat::sum(resist),
            dodge: test([("REA", t("REA")), ("INT", t("INT"))], &["Dodge"]),
            surprise: test([("REA", t("REA")), ("INT", t("INT"))], &["Surprise"]),
            composure: test([("CHA", t("CHA")), ("WIL", t("WIL"))], &["Composure"]),
            judge_intentions: test(
                [("CHA", t("CHA")), ("INT", t("INT"))],
                &["JudgeIntentions", "JudgeIntentionsOffense"],
            ),
            lift_carry: test([("STR", t("STR")), ("BOD", t("BOD"))], &["LiftAndCarry"]),
            memory: test([("LOG", t("LOG")), ("WIL", t("WIL"))], &["Memory"]),
            initiative: Initiative {
                value: (t("INT") + t("REA") + wound + self.value("Initiative", "")).max(0),
                dice: dice(start_dice),
            },
            astral_initiative: root.flag("magenabled").then(|| Initiative {
                value: t("INT") * 2 + wound,
                dice: self.set.min_astral_dice.min(self.set.max_astral_dice),
            }),
            physical_recovery: 2 * t("BOD")
                + self.value("PhysicalCMRecovery", "")
                + ess_part("AddESStoPhysicalCMRecovery"),
            stun_recovery: t("BOD")
                + t("WIL")
                + self.value("StunCMRecovery", "")
                + ess_part("AddESStoStunCMRecovery"),
            movement: self.movement(),
            street_cred,
            notoriety,
            public_awareness,
            power_points,
            situational: self.situational(),
            physical_cm,
            stun_cm,
            limit_physical,
            limit_mental,
            limit_social,
            armor,
            ..Sheet::default()
        };
        self.wounds = wound;
        self.sustaining = sustaining;
        sheet.skills = self.compute_skills();
        sheet.skill_groups = self.skill_groups(&sheet.skills);
        sheet.spell_cost = self.spell_cost("Spells");
        sheet.ritual_cost = self.spell_cost("Rituals");
        sheet.preparation_cost = self.spell_cost("Preparations");
        sheet.complex_form_cost = self.complex_form_cost();
        sheet.geneware_cost = self.less("GenetechCostMultiplier");
        sheet.vehicle_rules = crate::vehicles::VehicleRules {
            no_limits: self.ch.root.flag("ignorerules"),
            ..self.set.vehicles
        };
        sheet.special_modifications = self.value("SpecialModificationLimit", "");
        sheet.weapons = self.weapons(&sheet.skills, sheet.limit_physical.value);
        sheet.attributes = self.attrs;
        sheet
    }

    fn power_points_used(&self) -> Decimal {
        self.ch.items("powers", "power").map(|p| self.power_cost(p)).sum()
    }

    /// The power points spent on a power.
    pub(crate) fn power_cost(&self, p: &Element) -> Decimal {
        let quarter = Decimal::new(25, 2);
        let (rating, each) = (p.int("rating"), p.dec("pointsperlevel"));
        // Levels and points that come with something else, such as a
        // quickened focus. They name the power and its choice.
        let free = |kind: &str| -> i32 {
            let list = self.used(kind, p.text("name"), By::Value).1;
            list.iter().filter(|i| i.unique == p.text("extra")).map(|i| i.rating).sum()
        };
        let points = quarter * Decimal::from(free("AdeptPowerFreePoints"));
        let mut levels = free("AdeptPowerFreeLevels");
        if each > Decimal::ZERO {
            levels += (points / each).floor().try_into().unwrap_or(0);
        }
        if rating == 0 || (!p.flag("levels") && levels > 0) {
            return Decimal::ZERO;
        }
        let mut out = p.dec("extrapointcost") + Decimal::from(rating) * each;
        if Decimal::from(levels) * each < points {
            out += Decimal::from(levels) * each - points;
        }
        if p.flag("discounted") {
            out -= p.dec("adeptway");
        }
        out.max(Decimal::ZERO)
    }

    /// Which limit a limit modifier is about. Some files name it, most point
    /// to an entry of the character. Where that entry is gone, the ones for
    /// the same situation count, if they agree on the limit.
    pub(crate) fn limit_of(&self, i: &'a Improvement) -> Option<&'a str> {
        if matches!(i.improved.as_str(), "Physical" | "Mental" | "Social" | "Astral") {
            return Some(&i.improved);
        }
        let entries = || self.ch.items("limitmodifiers", "limitmodifier");
        if let Some(l) = entries().find(|l| l.text("guid") == i.improved) {
            return Some(l.text("limit"));
        }
        let when = i.condition.trim_end_matches('.');
        let mut same =
            entries().filter(|l| l.text("condition").trim_end_matches('.') == when).map(|l| l.text("limit"));
        let first = same.next()?;
        same.all(|l| l == first).then_some(first)
    }

    fn situational(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .imps
            .iter()
            .filter(|i| !i.condition.is_empty() && !matches!(i.condition.as_str(), "career" | "create"))
            .filter(|i| !i.condition.starts_with("/character/created") && !i.value.is_zero())
            .map(|i| {
                let what = match i.kind.as_str() {
                    "LimitModifier" => self.limit_of(i).map_or("limit".into(), |l| format!("{l} limit")),
                    kind if i.improved.is_empty() => kind.to_string(),
                    _ => i.improved.clone(),
                };
                let sign = if i.value > Decimal::ZERO { "+" } else { "" };
                let when = self.cat.phrase(&i.condition);
                format!("{sign}{} {what}: {when} ({})", i.value.normalize(), self.source(i))
            })
            .collect();
        out.sort();
        out.dedup();
        out
    }
}

/// A saved skill with what the data file knows about it.
struct RawSkill<'a> {
    e: &'a Element,
    data: Option<&'a Element>,
    key: String,
    category: String,
    group: String,
    attribute: String,
    knowledge: bool,
    free_base: i32,
    free_karma: i32,
}

fn value_by(i: &Improvement, by: By) -> Decimal {
    match by {
        By::Value => i.value,
        By::Augmented => i.augmented * Decimal::from(i.rating),
    }
}

fn is_limb(w: &Element) -> bool {
    !w.text("limbslot").trim().is_empty()
        || matches!(
            w.text("plugsintomodularmount").to_ascii_lowercase().as_str(),
            "wrist" | "elbow" | "shoulder" | "ankle" | "knee" | "hip"
        )
        || (w.flag("inheritattributes")
            && w.child("children").into_iter().flat_map(|c| c.named("cyberware")).any(is_limb))
}

/// What a piece says about the ware inside it: attached (it has a mount), not
/// attached (it is a loose plug-in itself), or nothing. The outermost piece
/// that says something decides.
fn mount_state(w: &Element) -> Option<bool> {
    if !w.text("plugsintomodularmount").is_empty() {
        Some(false)
    } else {
        (!w.text("hasmodularmount").is_empty()).then_some(true)
    }
}

fn is_accessory(armor: &str) -> bool {
    armor.starts_with(['+', '-'])
}

fn encumbers(e: &Element) -> bool {
    e.text("encumbrance").is_empty() || e.flag("encumbrance")
}

fn armor_mods(a: &Element) -> impl Iterator<Item = &Element> {
    a.child("armormods").into_iter().flat_map(|m| m.named("armormod"))
}
