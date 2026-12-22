//! What a weapon does in this character's hands: its own values, its
//! accessories, what it is loaded with, and the character's bonuses. Also
//! loading and firing it.

use rust_decimal::Decimal;

use crate::catalog::Catalog;
use crate::character::Character;
use crate::dom::Element;
use crate::engine::{By, Engine, Skill, Stat};
use crate::expr;
use crate::items::{self, inside, Kind};
use crate::num::round_away;
use crate::shop::Rules;
use crate::vehicles::{self, Numbers, VehicleRules};

/// Something about a weapon as the table shows it, and how it came about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shown {
    pub text: String,
    pub why: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Range {
    pub name: String,
    /// Short, medium, long and extreme, in meters; "" if it does not reach.
    pub bands: [String; 4],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    /// The ammunition; both empty for charges.
    pub guid: String,
    pub name: String,
    pub shots: i32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Weapon {
    pub guid: String,
    pub name: String,
    pub category: String,
    pub skill: String,
    /// The weapon it is mounted under, if it is.
    pub part_of: String,
    /// The vehicle it is on, by the name its owner gave it, or "".
    pub vehicle: String,
    /// What the vehicle itself rolls to fire it.
    pub pilot_pool: Option<Stat>,
    pub equipped: bool,
    pub melee: bool,
    /// `None` if the character cannot use it at all.
    pub pool: Option<Stat>,
    pub accuracy: Shown,
    pub damage: Shown,
    pub ap: Shown,
    pub mode: Shown,
    pub rc: Shown,
    pub ammo: Shown,
    pub reach: Shown,
    pub conceal: Shown,
    pub ranges: Vec<Range>,
    /// The penalty at each range.
    pub range_dice: [i32; 4],
    /// How many shots it can be loaded with; more than one if it takes
    /// different clips.
    pub holds: Vec<i32>,
    pub needs_ammo: bool,
    pub loaded: Option<Loaded>,
    /// Whether its wireless functions are on, if it has any.
    pub wireless: Option<bool>,
}

/// Something that changes a weapon. Accessories, ammunition and wireless
/// bonuses use the same names for what they do.
struct Change<'a> {
    label: String,
    rating: i32,
    e: &'a Element,
}

impl Change<'_> {
    fn text(&self, field: &str) -> Option<&str> {
        Some(self.e.text(field)).filter(|t| !matches!(*t, "" | "0" | "+0" | "-0"))
    }
}

/// The weapon being worked out.
struct Case<'a> {
    e: &'a Element,
    rating: i32,
    skill: Option<&'a Skill>,
    key: String,
    throwing: bool,
    limit: i32,
    /// Agility and Strength of the cyberlimb it is built into.
    limb: Option<(i32, i32)>,
    /// The vehicle it is on.
    vehicle: Option<(&'a Element, Numbers)>,
    accessories: Vec<&'a Element>,
    changes: Vec<Change<'a>>,
    smart: bool,
}

const NO_ID: &str = "00000000-0000-0000-0000-000000000000";

fn signed(n: i32) -> String {
    format!("{n:+}")
}

fn full(e: &Element) -> bool {
    e.children().next().is_some()
}

/// Has functions that need wireless.
fn has_wireless(e: &Element) -> bool {
    e.text("name").starts_with("Smartgun")
        || ["wirelessbonus", "wirelessweaponbonus"].iter().any(|b| e.child(b).is_some_and(full))
}

fn accessories(weapon: &Element) -> impl Iterator<Item = &Element> {
    let all = weapon.child("accessories").into_iter().flat_map(|l| l.named("accessory"));
    all.filter(|a| a.text("equipped") != "False")
}

/// Splits `18P(f) (-1/m)` into number, type, element and blast.
fn split_damage(s: &str) -> (String, String, String, String) {
    let (mut s, mut blast) = (s.trim().to_string(), String::new());
    if let Some(at) = s.find(" (").filter(|at| s[*at..].contains("/m)") || s[*at..].contains("Radius)")) {
        blast = s.split_off(at);
    }
    let mut extra = String::new();
    for tag in ["(e)", "(f)", "(fire)", "(Fire)"] {
        if extra.is_empty() && s.contains(tag) {
            extra = tag.into();
            s = s.replacen(tag, "", 1).trim().to_string();
        }
    }
    let kind = ["P or S", "(M)", "P", "S"].into_iter().find(|k| s.ends_with(k)).unwrap_or("");
    s.truncate(s.len() - kind.len());
    (s, kind.into(), extra, blast)
}

/// Works out the formulas in brackets: `({STR}+3)S/12P` -> `8S/12P`.
fn fill_in(s: &str, value: &dyn Fn(&str) -> Option<Decimal>) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('(') {
        let mut depth = 0;
        let end = rest[a..].char_indices().find_map(|(i, c)| {
            depth += (c == '(') as i32 - (c == ')') as i32;
            (depth == 0).then_some(a + i + 1)
        });
        let Some(b) = end else { break };
        out += &rest[..a];
        match value(&rest[a..b]) {
            Some(v) => out += &round_away(v).to_string(),
            None => out += &rest[a..b],
        }
        rest = &rest[b..];
    }
    out + rest
}

/// Where the number of shots is in `2x10(c)`: after a count of barrels.
fn shots_at(s: &str) -> Option<(usize, usize)> {
    let digits = |from: usize| s[from..].bytes().take_while(u8::is_ascii_digit).count();
    let first = digits(0);
    if first > 0 && s[first..].starts_with(['x', 'X', '×']) {
        let from = first + s[first..].chars().next().map_or(0, char::len_utf8);
        let n = digits(from);
        if n > 0 {
            return Some((from, from + n));
        }
    }
    (first > 0).then_some((0, first))
}

/// The different clips of `10(m)/15(c)` or `16(c) or 32(c)`.
fn clips_of(ammo: &str) -> Vec<&str> {
    ammo.split(" or ").flat_map(|s| s.split('/')).map(str::trim).collect()
}

fn weapon_skill(category: &str, spec: &str) -> String {
    match category {
        "Bows" | "Crossbows" => "Archery",
        "Assault Rifles" | "Carbines" | "Machine Pistols" | "Submachine Guns" => "Automatics",
        "Blades" => "Blades",
        "Clubs" | "Improvised Weapons" => "Clubs",
        "Exotic Melee Weapons" => return format!("Exotic Melee Weapon ({spec})"),
        "Exotic Ranged Weapons" | "Special Weapons" => return format!("Exotic Ranged Weapon ({spec})"),
        "Flamethrowers" => "Exotic Ranged Weapon (Flamethrowers)",
        "Laser Weapons" => "Exotic Ranged Weapon (Laser Weapons)",
        "Assault Cannons"
        | "Grenade Launchers"
        | "Missile Launchers"
        | "Light Machine Guns"
        | "Medium Machine Guns"
        | "Heavy Machine Guns" => "Heavy Weapons",
        "Shotguns" | "Sniper Rifles" | "Sporting Rifles" => "Longarms",
        "Throwing Weapons" => "Throwing Weapons",
        "Unarmed" => "Unarmed Combat",
        _ => "Pistols",
    }
    .to_string()
}

/// The clip in use: the guid of the ammunition and the number of shots.
fn clip(weapon: &Element) -> Option<(&str, i32)> {
    let slot = weapon.int("activeammoslot").max(1) as usize;
    if let Some(c) = weapon.child("clips").and_then(|l| l.named("clip").nth(slot - 1)) {
        return Some((c.text("id"), c.int("count"))).filter(|c| c.1 > 0);
    }
    // How Chummer used to write it.
    let old = if slot == 1 { String::new() } else { slot.to_string() };
    let shots = weapon.int(&format!("ammoremaining{old}"));
    Some((weapon.text(&format!("ammoloaded{old}")), shots)).filter(|c| c.1 > 0 && !c.0.is_empty())
}

/// A weapon, or something weapons are mounted on.
fn holds_guns(e: &Element) -> bool {
    matches!(&*e.name, "weapon" | "weaponmount" | "mod" | "cyberware")
}

fn by_guid<'a>(ch: &'a Character, guid: &str) -> Option<&'a Element> {
    if matches!(guid, "" | NO_ID) {
        return None;
    }
    items::chain(ch, &items::find(ch, guid)?).last().copied()
}

/// The gear a weapon is loaded from: that in its vehicle, or its owner's.
fn supply<'a>(ch: &'a Character, weapon: &str) -> Option<&'a Element> {
    let path = items::find(ch, weapon)?;
    let top = items::chain(ch, &path)[0];
    if top.name == "vehicle" { top } else { &ch.root }.child("gears")
}

fn supply_mut<'a>(ch: &'a mut Character, weapon: &str) -> &'a mut Element {
    let path = items::find(ch, weapon).filter(|p| items::chain(ch, p)[0].name == "vehicle");
    let owner = match path {
        Some(p) => items::at_mut(ch, &p[..2]).expect("just found"),
        None => &mut ch.root,
    };
    owner.child_or_add("gears")
}

/// The guids of everything that is in the clip of a weapon.
pub(crate) fn in_clips(ch: &Character) -> Vec<String> {
    fn walk(w: &Element, out: &mut Vec<String>) {
        out.extend(
            w.child("clips").into_iter().flat_map(|l| l.named("clip")).map(|c| c.text("id").to_string()),
        );
        out.extend(clip(w).map(|c| c.0.to_string()));
        inside(w).filter(|c| holds_guns(c)).for_each(|c| walk(c, out));
    }
    let mut out = Vec::new();
    ch.items("weapons", "weapon").for_each(|w| walk(w, &mut out));
    ch.items("vehicles", "vehicle").for_each(|v| walk(v, &mut out));
    out.retain(|g| !matches!(&**g, "" | NO_ID));
    out
}

impl Engine<'_> {
    pub(crate) fn weapons(&self, skills: &[Skill], limit: i32) -> Vec<Weapon> {
        fn add(
            eng: &Engine,
            e: &Element,
            up: Option<&Element>,
            on: Option<(&Element, Numbers)>,
            s: &[Skill],
            limit: i32,
            out: &mut Vec<Weapon>,
        ) {
            out.push(eng.weapon(e, up, on, s, limit));
            let under = e.child("underbarrel").into_iter().flat_map(|l| l.named("weapon"));
            under.for_each(|u| add(eng, u, Some(e), on, s, limit, out));
        }
        let mut out = Vec::new();
        self.ch.items("weapons", "weapon").for_each(|e| add(self, e, None, None, skills, limit, &mut out));
        for v in self.ch.items("vehicles", "vehicle") {
            fn guns<'e>(e: &'e Element, out: &mut Vec<&'e Element>) {
                for c in inside(e).filter(|c| holds_guns(c)) {
                    match &*c.name {
                        "weapon" => out.push(c),
                        _ => guns(c, out),
                    }
                }
            }
            let mut all = Vec::new();
            guns(v, &mut all);
            let rules = VehicleRules { no_limits: self.ch.root.flag("ignorerules"), ..self.set.vehicles };
            let on = Some((v, vehicles::numbers(v, rules, "")));
            all.into_iter().for_each(|e| add(self, e, None, on, skills, limit, &mut out));
        }
        out
    }

    fn weapon(
        &self,
        e: &Element,
        up: Option<&Element>,
        on: Option<(&Element, Numbers)>,
        skills: &[Skill],
        limit: i32,
    ) -> Weapon {
        let category = e.text("category");
        let (skill, key) = match on {
            // Whoever fires it uses Gunnery.
            Some(_) => (skills.iter().find(|s| !s.knowledge && s.name == "Gunnery"), "Gunnery".to_string()),
            None => find_skill(e, skills),
        };
        let accessories: Vec<&Element> = accessories(e).collect();
        let loaded = clip(e).map(|(guid, shots)| (by_guid(self.ch, guid), guid, shots));
        // A pile can be smaller than its clip claims if it was changed elsewhere.
        let loaded = loaded.filter(|(gear, guid, _)| gear.is_some() || matches!(*guid, "" | NO_ID));
        let wireless = e.flag("wirelesson");

        let mut changes = Vec::new();
        let label = |x: &Element| x.text("name").to_string();
        if let Some(b) = e.child("wirelessweaponbonus").filter(|b| wireless && full(b)) {
            changes.push(Change { label: "Wireless".into(), rating: e.int("rating"), e: b });
        }
        for a in &accessories {
            changes.push(Change { label: label(a), rating: a.int("rating"), e: a });
            if let Some(b) = a.child("wirelessweaponbonus").filter(|_| wireless && a.flag("wirelesson")) {
                changes.push(Change {
                    label: format!("{} (wireless)", label(a)),
                    rating: a.int("rating"),
                    e: b,
                });
            }
        }
        if let Some((Some(gear), ..)) = loaded {
            self.ammo_changes(e, gear, &mut changes);
        }
        let smart = wireless && {
            let on = |a: &&Element| a.text("name").starts_with("Smartgun") && a.flag("wirelesson");
            let same_type = |p: &&Element| e.flag("included") && p.text("type") == e.text("type");
            accessories.iter().any(on)
                || up
                    .filter(same_type)
                    .is_some_and(|p| self::accessories(p).filter(|a| a.flag("included")).any(|a| on(&a)))
        };
        let case = Case {
            e,
            rating: e.int("rating"),
            skill,
            throwing: category == "Throwing Weapons" || key == "Throwing Weapons",
            key,
            limit: on.map_or(limit, |(_, n)| n.handling.0),
            vehicle: on,
            limb: self.limb_of(e),
            accessories,
            changes,
            smart,
        };
        let melee = e.text("type") == "Melee";
        let (ammo, holds) = self.ammo(&case);
        let ranges = if melee && e.text("range").is_empty() { Vec::new() } else { self.ranges(&case) };
        Weapon {
            guid: e.text("guid").into(),
            name: [e.text("weaponname"), e.text("name")]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or("")
                .to_string(),
            category: category.to_string(),
            vehicle: on.map_or(String::new(), |(v, _)| {
                [v.text("vehiclename"), v.text("name")]
                    .into_iter()
                    .find(|n| !n.is_empty())
                    .unwrap_or("")
                    .into()
            }),
            pilot_pool: self.pilot_pool(&case),
            part_of: up.map_or("", |u| u.text("name")).to_string(),
            equipped: e.text("equipped") != "False",
            melee,
            pool: self.weapon_pool(&case),
            accuracy: self.accuracy(&case, up),
            damage: self.damage(&case),
            ap: self.ap(&case),
            mode: mode(&case),
            rc: if melee || case.throwing || category == "Unarmed" { dash() } else { self.recoil(&case) },
            ammo,
            reach: if melee { self.reach(&case) } else { dash() },
            conceal: self.conceal(&case),
            range_dice: if ranges.is_empty() { [0; 4] } else { self.range_dice(&case) },
            ranges,
            holds,
            needs_ammo: e.text("requireammo") != "False",
            loaded: loaded.map(|(gear, guid, shots)| Loaded {
                guid: gear.map_or("", |_| guid).into(),
                name: gear.map(label).unwrap_or_default(),
                shots,
            }),
            wireless: std::iter::once(e)
                .chain(case.accessories.iter().copied())
                .any(has_wireless)
                .then_some(wireless),
            skill: case.key,
        }
    }

    /// What ammunition does, and what is in it (such as the head of an arrow).
    fn ammo_changes<'a>(&self, weapon: &Element, gear: &'a Element, out: &mut Vec<Change<'a>>) {
        // Weapons that fire flechettes anyway use other values.
        let flechette = weapon.text("damage").contains("(f)") && weapon.text("ammocategory") != "Gear";
        let of = |n: &str| gear.child(n).filter(|b| full(b));
        let e = of("flechetteweaponbonus").filter(|_| flechette).or_else(|| of("weaponbonus"));
        if let Some(e) = e {
            out.push(Change { label: gear.text("name").into(), rating: gear.int("rating"), e });
        }
        inside(gear)
            .filter(|g| g.text("equipped") != "False")
            .for_each(|g| self.ammo_changes(weapon, g, out));
    }

    /// The attributes of the limb a cyberweapon is in.
    fn limb_of(&self, e: &Element) -> Option<(i32, i32)> {
        if !e.flag("cyberware") {
            return None;
        }
        let path = items::find(self.ch, e.text("parentid"))?;
        let chain = items::chain(self.ch, &path);
        let of = |name: &str| {
            let a = self.attrs.iter().find(|a| a.abbrev == name)?;
            let values = chain.iter().rev().filter(|w| w.name == "cyberware");
            values.map(|w| self.limb_attribute(w, name, a.max, a.augmented_max)).find(|v| *v > 0)
        };
        Some((of("AGI")?, of("STR")?))
    }

    /// The value of a formula.
    fn number(&self, c: &Case, text: &str, rating: i32) -> Option<Decimal> {
        expr::eval(text, &|n| {
            Some(match n {
                "Rating" => rating,
                "Physical" => c.limit,
                "STR" if c.vehicle.is_some() => c.vehicle?.1.body,
                "AGI" if c.vehicle.is_some() => c.vehicle?.1.pilot,
                "STR" => {
                    c.limb.map_or(self.total("STR"), |l| l.1)
                        + if c.throwing { self.value("ThrowSTR", "") } else { 0 }
                }
                "AGI" => c.limb.map_or(self.total("AGI"), |l| l.0),
                n => self.attrs.iter().find(|a| a.abbrev == n)?.total,
            } as f64)
        })
    }

    /// Everything that adds to a number.
    fn added(&self, c: &Case, field: &str) -> Vec<(String, i32)> {
        let each = |x: &Change| {
            let v = round_away(self.number(c, x.text(field)?, x.rating)?);
            (v != 0).then(|| (x.label.clone(), v))
        };
        c.changes.iter().filter_map(each).collect()
    }

    /// Improvements for a category of weapons, or for a skill.
    fn for_category(&self, c: &Case, kind: &str) -> Vec<(String, i32)> {
        let category = match c.e.text("category") {
            "Unarmed" => "Unarmed Combat",
            other => other,
        };
        let mut names = vec![category];
        if c.key != category {
            names.push(&c.key);
        }
        names.extend(category.strip_prefix("Cyberware "));
        names.into_iter().filter(|n| !n.is_empty()).flat_map(|n| self.parts(kind, n, By::Value)).collect()
    }

    /// Improvements that name this weapon (`[contains]` a word), or none.
    fn for_name(&self, c: &Case, kind: &str) -> Vec<(String, i32)> {
        let name = c.e.text("name");
        let fits = |n: &str| match n.strip_prefix("[contains]") {
            Some(part) => name.to_lowercase().contains(&part.to_lowercase()),
            None => n.is_empty() || n == name,
        };
        let mut out = Vec::new();
        let mut names: Vec<&str> =
            self.imps.iter().filter(|i| i.kind == kind).map(|i| &*i.improved).filter(|n| fits(n)).collect();
        names.sort();
        names.dedup();
        for n in names {
            let all = self.used(kind, n, By::Value).1;
            let list = all.into_iter().filter(|i| i.improved == n);
            out.extend(list.map(|i| (self.source(i), round_away(i.value))).filter(|p| p.1 != 0));
        }
        out
    }

    fn is_fist(&self, c: &Case) -> bool {
        c.e.text("name") == "Unarmed Attack"
            || c.key == "Unarmed Combat" && self.set.unarmed_improvements_apply_to_weapons
    }

    fn smartlink(&self) -> Vec<(String, i32)> {
        let (_, used) = self.used("Smartlink", "", By::Value);
        let each = used.iter().map(|i| {
            let v = match round_away(i.value) {
                // Saves of older versions do not say how good it is.
                0 if i.source == "Gear" => 1,
                0 => 2,
                v => v,
            };
            (self.source(i), v)
        });
        each.max_by_key(|p| p.1).into_iter().collect()
    }

    fn weapon_pool(&self, c: &Case) -> Option<Stat> {
        let skill = c.skill.filter(|s| s.enabled && (s.rating > 0 || s.can_default))?;
        let mut parts = skill.pool.parts.clone();
        if let Some((agi, str)) = c.limb {
            let limb = match &*skill.attribute {
                "AGI" => agi - self.total("AGI"),
                "STR" => str - self.total("STR"),
                _ => 0,
            };
            parts.push(("The limb it is in".into(), limb));
        }
        if c.vehicle.is_some() {
            let category = c.e.text("category");
            let all = self.cat.list("weapons", "categories").find(|x| x.own_text() == category);
            let spec = all.and_then(|x| x.attr("gunneryspec")).unwrap_or("None");
            parts.extend(skill.specializations.iter().find(|s| s.0 == spec).cloned());
        } else if !c.key.contains('(') {
            let e = c.e;
            let names = [e.text("name"), e.text("category"), e.text("spec"), e.text("spec2")];
            let own = |n: &&str| skill.specializations.iter().find(|s| !n.is_empty() && s.0 == *n);
            parts.extend(names.iter().find_map(own).cloned());
        }
        if c.smart && c.vehicle.is_none_or(|(v, _)| !vehicle_has(v, |g| g.text("name") == "Smartsoft")) {
            parts.extend(self.smartlink());
            parts.extend(self.added(c, "smartlinkpool"));
        }
        parts.extend(self.parts("WeaponCategoryDice", c.e.text("category"), By::Value));
        parts.extend(self.parts("WeaponSpecificDice", c.e.text("guid"), By::Value));
        parts.extend(self.added(c, "pool"));
        parts.extend(self.added(c, "dicepool"));
        parts.retain(|p| p.1 != 0);
        Some(Stat::sum(parts))
    }

    /// What a vehicle rolls that fires on its own: Pilot and the autosoft
    /// for this weapon.
    fn pilot_pool(&self, c: &Case) -> Option<Stat> {
        let (v, n) = c.vehicle?;
        let melee = c.e.text("type") == "Melee" && self.set.vehicles.rigger5;
        let soft = if melee { "[Weapon] Melee Autosoft" } else { "[Weapon] Targeting Autosoft" };
        let names = [c.e.text("name"), c.e.text("weaponname")];
        let mut rating = None;
        let mut fits = |g: &Element| {
            let ours =
                g.text("name") == soft && !g.text("extra").is_empty() && names.contains(&g.text("extra"));
            rating = rating.max(ours.then(|| g.int("rating")));
            ours
        };
        // Those of a rigger command console count for all its drones.
        let active = self.ch.items("gears", "gear").find(|g| g.flag("active"));
        if active.is_some_and(|g| g.text("category") == "Rigger Command Consoles") {
            self.ch.items("gears", "gear").for_each(|g| any_gear(g, &mut |g| fits(g)));
        }
        list_gears(v).for_each(|g| any_gear(g, &mut |g| fits(g)));
        let mut parts = vec![("Pilot".to_string(), n.pilot)];
        parts.push(match rating {
            Some(r) => (soft.to_string(), r),
            None => (format!("No {soft} for it"), -1),
        });
        if c.smart {
            let has = |name: &'static str| vehicle_has(v, move |g| g.text("name") == name);
            let linked =
                |g: &Element| g.text("name") == "Camera" && inside(g).any(|s| s.text("name") == "Smartlink");
            if if self.set.vehicles.rigger5 { has("Smartsoft") } else { vehicle_has(v, linked) } {
                parts.push(("Smartgun".into(), 1));
            }
        }
        parts.extend(self.added(c, "pool"));
        parts.retain(|p| p.1 != 0);
        Some(Stat::sum(parts))
    }

    fn accuracy(&self, c: &Case, up: Option<&Element>) -> Shown {
        let e = c.e;
        let base = e.text("accuracy");
        let mut start = (base.to_string(), "Base".to_string());
        for x in &c.changes {
            if let Some(r) = x.text("accuracyreplace") {
                start = (r.to_string(), x.label.clone());
            }
        }
        let Some(value) = self.number(c, &start.0, c.rating) else {
            return Shown { text: base.into(), why: Vec::new() };
        };
        let mut parts = vec![(start.1, round_away(value))];
        // Sights and smartguns do not add up: only the best counts.
        let sight = |n: &str| n.starts_with("Smartgun") || n.contains("Sight");
        let (mut sights, others): (Vec<_>, Vec<_>) =
            self.added(c, "accuracy").into_iter().partition(|p| sight(&p.0));
        if let Some(p) = up.filter(|p| e.flag("included") && p.text("type") == e.text("type")) {
            let built_in = accessories(p)
                .filter(|a| a.flag("included") && a.text("name").starts_with("Smartgun"))
                .map(|a| (a.text("name").to_string(), a.int("accuracy")));
            sights.extend(built_in);
        }
        parts.extend(sights.into_iter().max_by_key(|p| p.1));
        parts.extend(others);
        parts.extend(self.for_name(c, "WeaponSkillAccuracy"));
        if !c.key.is_empty() && c.key != e.text("name") {
            parts.extend(self.parts("WeaponSkillAccuracy", &c.key, By::Value));
        }
        parts.extend(self.for_name(c, "WeaponAccuracy"));
        parts.extend(self.parts("WeaponSpecificAccuracy", e.text("guid"), By::Value));
        let (total, why) = adds_up(&parts);
        Shown { text: total.to_string(), why }
    }

    fn damage(&self, c: &Case) -> Shown {
        let e = c.e;
        let name = e.text("name");
        let mut whole = e.text("damage").to_string();
        let mut why = Vec::new();
        for x in &c.changes {
            if let Some(d) = x.text("damagereplace") {
                whole = d.to_string();
                why.push(format!("{}: {d} instead", x.label));
            }
        }
        let (number, mut kind, mut extra, blast) = split_damage(&whole);
        let Some(value) = self.number(c, &number, c.rating) else {
            let text = fill_in(&whole, &|s| self.number(c, s, c.rating)).replace("//", "/");
            return Shown { text: if text.is_empty() { "-".into() } else { text }, why };
        };
        if kind == "S" && self.is_fist(c) && self.has("UnarmedDVPhysical", "") {
            kind = "P".into();
            why.push("Unarmed damage is physical".into());
        }
        let mut parts = vec![("Base".to_string(), round_away(value))];
        for x in &c.changes {
            let mut set = |t: &str| {
                if whole != e.text("damage") && !kind.is_empty() && t.len() > 1 && !t.contains('(') {
                    extra = format!(" {t}");
                } else {
                    (kind, extra) = (t.to_string(), String::new());
                }
                why.push(format!("{}: type {t}", x.label));
            };
            if let Some(t) = x.text("damagetype") {
                set(t);
            }
            let Some(d) = x.text("damage") else { continue };
            if let Some(v) = self.number(c, d, x.rating) {
                parts.push((x.label.clone(), round_away(v)));
            } else {
                // `-2S(e)`: a number and a type at once
                let (n, k, more, _) = split_damage(d);
                if let Some(v) = self.number(c, &n, x.rating) {
                    parts.push((x.label.clone(), round_away(v)));
                    set(&(k + &more));
                }
            }
        }
        parts.extend(self.for_category(c, "WeaponCategoryDV"));
        parts.extend(self.parts("WeaponSpecificDV", e.text("guid"), By::Value));
        if self.is_fist(c) {
            parts.extend(self.parts("UnarmedDV", "", By::Value));
        }
        if self.set.more_lethal_gameplay {
            parts.push(("More lethal gameplay".into(), 2));
        }
        let (mut total, mut all) = adds_up(&parts);
        if name == "Unarmed Attack (Smashing Blow)" {
            total *= 2;
            all.push("Doubled: Smashing Blow".into());
        }
        all.extend(why);
        Shown { text: format!("{total}{kind}{extra}{blast}"), why: all }
    }

    fn ap(&self, c: &Case) -> Shown {
        let mut start = (c.e.text("ap").to_string(), "Base".to_string());
        for x in &c.changes {
            // "0" is an answer here.
            let r = x.e.text("apreplace");
            if !r.is_empty() {
                start = (r.to_string(), x.label.clone());
            }
        }
        if start.0.is_empty() {
            return dash();
        }
        let Some(value) = self.number(c, &start.0, c.rating).filter(|_| !start.0.contains("//")) else {
            return Shown { text: start.0.replace("//", "/"), why: Vec::new() };
        };
        let mut parts = vec![(start.1, round_away(value))];
        parts.extend(self.added(c, "ap"));
        parts.extend(self.for_category(c, "WeaponCategoryAP"));
        if self.is_fist(c) {
            parts.extend(self.parts("UnarmedAP", "", By::Value));
        }
        parts.extend(self.parts("WeaponSpecificAP", c.e.text("guid"), By::Value));
        let (total, why) = adds_up(&parts);
        Shown { text: if total == 0 { "-".into() } else { signed(total) }, why }
    }

    fn recoil(&self, c: &Case) -> Shown {
        // "2(3)": the second number is with everything unfolded.
        let (fixed, open) = c.e.text("rc").split_once('(').unwrap_or((c.e.text("rc"), ""));
        let n = |s: &str| self.number(c, s, c.rating).map_or(0, round_away);
        let base = n(fixed);
        let more = if open.is_empty() { 0 } else { n(open.trim_end_matches(')')) - base };
        let mut fixed = vec![("Base".to_string(), base)];
        let mut unfolded = vec![("Base, unfolded".to_string(), more)];
        let mut groups: Vec<((i32, bool), (String, i32))> = Vec::new();
        for x in &c.changes {
            let Some(v) = x.text("rc").and_then(|t| self.number(c, t, x.rating)).map(round_away) else {
                continue;
            };
            let part = (x.label.clone(), v);
            let key = (x.e.int("rcgroup"), x.e.flag("rcdeployable"));
            if key.0 != 0 && self.set.restrict_recoil {
                // Only the best of each group counts.
                match groups.iter_mut().find(|g| g.0 == key) {
                    Some(g) if g.1 .1 < v => g.1 = part,
                    Some(_) => {}
                    None => groups.push((key, part)),
                }
            } else if key.1 {
                unfolded.push(part);
            } else {
                fixed.push(part);
            }
        }
        for ((_, deploy), part) in groups {
            if deploy { &mut unfolded } else { &mut fixed }.push(part);
        }
        // A mount leaves nobody's strength to count.
        let mounted = c.vehicle.is_some() && !c.e.flag("cyberware");
        let strength = if mounted { 0 } else { self.number(c, "STR", 0).map_or(0, round_away) };
        fixed.push(("Strength".into(), (strength + 2).div_euclid(3) + 1));
        unfolded.retain(|p| p.1 != 0);
        let (total, mut why) = adds_up(&fixed);
        let (extra, whys) = adds_up(&unfolded);
        why.extend(whys.into_iter().map(|w| format!("{w} (unfolded)")));
        let text = if extra == 0 { total.to_string() } else { format!("{total} ({})", total + extra) };
        Shown { text, why }
    }

    /// The text of the ammo column, and how many shots go in.
    fn ammo(&self, c: &Case) -> (Shown, Vec<i32>) {
        let mut text = c.e.text("ammo").to_string();
        let mut why = Vec::new();
        for a in &c.accessories {
            if !a.text("ammoreplace").is_empty() {
                text = a.text("ammoreplace").into();
                why.push(format!("{}: {text}", a.text("name")));
            }
        }
        if matches!(&*text, "" | "0" | "-") {
            return (Shown { text: "-".into(), why }, Vec::new());
        }
        let percent: Vec<(String, i32)> = self.added(c, "ammobonus");
        why.extend(percent.iter().map(|(n, v)| format!("{n} {v:+}%")));
        let percent: i32 = percent.iter().map(|p| p.1).sum();
        let formulas: Vec<&Element> =
            c.accessories.iter().copied().filter(|a| !a.text("modifyammocapacity").is_empty()).collect();
        why.extend(formulas.iter().map(|a| format!("{} {}", a.text("name"), a.text("modifyammocapacity"))));
        let change = |n: i32| {
            let mut sum = n.to_string();
            for a in &formulas {
                sum = format!("({sum}){}", a.text("modifyammocapacity"));
            }
            let v = expr::eval(&sum, &|name| (name == "Weapon").then_some(n as f64)).unwrap_or(n.into());
            round_away(v + v * Decimal::from(percent) / Decimal::ONE_HUNDRED)
        };
        let mut holds = Vec::new();
        let mut shown = text.clone();
        for clip in clips_of(&text) {
            if let Some((a, b)) = shots_at(clip) {
                let n = change(clip[a..b].parse().unwrap_or(0));
                shown = shown.replacen(clip, &format!("{}{n}{}", &clip[..a], &clip[b..]), 1);
                holds.push(n);
            }
        }
        holds.retain(|n| *n > 0);
        (Shown { text: shown, why }, holds)
    }

    fn reach(&self, c: &Case) -> Shown {
        let base = self.number(c, c.e.text("reach"), c.rating).map_or(0, round_away);
        let mut parts = vec![("Base".to_string(), base)];
        parts.extend(self.added(c, "reach"));
        parts.extend(self.for_name(c, "Reach"));
        parts.extend(self.for_category(c, "WeaponCategoryReach"));
        if self.is_fist(c) {
            parts.extend(self.parts("UnarmedReach", "", By::Value));
        }
        let (total, why) = adds_up(&parts);
        Shown { text: if total == 0 { "-".into() } else { total.to_string() }, why }
    }

    fn conceal(&self, c: &Case) -> Shown {
        let base = self.number(c, c.e.text("conceal"), c.rating).map_or(0, round_away);
        let mut parts = vec![("Base".to_string(), base)];
        parts.extend(self.added(c, "conceal"));
        parts.extend(self.parts("Concealability", "", By::Value));
        let (total, why) = adds_up(&parts);
        Shown { text: if total == 0 { "0".into() } else { signed(total) }, why }
    }

    fn ranges(&self, c: &Case) -> Vec<Range> {
        let mut main = [c.e.text("range"), c.e.text("category")].into_iter().find(|s| !s.is_empty());
        for x in &c.changes {
            main = x.text("userange").or(x.text("replacerange")).or(main);
        }
        let percent: i32 = self.added(c, "rangebonus").iter().map(|p| p.1).sum();
        let mut factor = Decimal::ONE + Decimal::from(percent) / Decimal::ONE_HUNDRED;
        if !c.e.dec("rangemultiply").is_zero() {
            factor *= c.e.dec("rangemultiply");
        }
        let thrown = if c.throwing { self.value("ThrowRange", "") } else { 0 };
        let farther = if c.throwing { self.value("ThrowRangeSTR", "") } else { 0 };
        let one = |name: &str| {
            let r = self.cat.by_name("ranges", "ranges", name)?;
            let meters = |field: &str| {
                let text = r.text(field).replace("{STR}", &format!("({{STR}}+{farther})"));
                let v = self.number(c, &text, c.rating)?;
                (v >= Decimal::ZERO).then(|| round_away((v + Decimal::from(thrown)) * factor))
            };
            let all = ["short", "medium", "long", "extreme"].map(meters);
            let min = expr::eval(r.text("min"), &|_| None).map_or(0, |v| round_away(v * factor));
            let mut from = Some(min);
            let bands = all.map(|to| {
                let band = from.zip(to).map_or(String::new(), |(a, b)| format!("{a}-{b}"));
                from = to.map(|t| t + 1);
                band
            });
            (!bands[0].is_empty()).then(|| Range { name: name.into(), bands })
        };
        let second = Some(c.e.text("alternaterange")).filter(|s| !s.is_empty());
        main.into_iter().chain(second).filter_map(one).collect()
    }

    fn range_dice(&self, c: &Case) -> [i32; 4] {
        let base = self.cat.doc("ranges").and_then(|d| d.child("modifiers"));
        let mut plus: i32 = self.added(c, "rangemodifier").iter().map(|p| p.1).sum();
        plus += self.for_name(c, "WeaponRangeModifier").iter().map(|p| p.1).sum::<i32>();
        ["short", "medium", "long", "extreme"].map(|r| (base.map_or(0, |b| b.int(r)) + plus).min(0))
    }
}

fn list_gears(v: &Element) -> impl Iterator<Item = &Element> {
    v.child("gears").into_iter().flat_map(|l| l.named("gear"))
}

/// Calls `f` for a piece of gear and all in it that is in use, until one
/// answers yes.
fn any_gear(g: &Element, f: &mut dyn FnMut(&Element) -> bool) {
    if g.text("equipped") != "False" && !f(g) {
        inside(g).for_each(|c| any_gear(c, f));
    }
}

fn vehicle_has(v: &Element, what: impl Fn(&Element) -> bool) -> bool {
    let mut found = false;
    list_gears(v).for_each(|g| any_gear(g, &mut |g| what(g) && (found = true, true).1));
    found
}

fn dash() -> Shown {
    Shown { text: "-".into(), why: Vec::new() }
}

/// The sum, and the parts in words if there is more than one.
fn adds_up(parts: &[(String, i32)]) -> (i32, Vec<String>) {
    let total = parts.iter().map(|p| p.1).sum();
    let parts: Vec<_> = parts.iter().enumerate().filter(|(i, p)| *i == 0 || p.1 != 0).collect();
    let why = if parts.len() < 2 {
        Vec::new()
    } else {
        parts
            .iter()
            .map(|(i, (n, v))| if *i == 0 { format!("{n} {v}") } else { format!("{n} {v:+}") })
            .collect()
    };
    (total, why)
}

fn mode(c: &Case) -> Shown {
    let mut why = Vec::new();
    let split = |s: &str| -> Vec<String> {
        s.split('/').map(str::trim).filter(|m| !matches!(*m, "" | "0" | "-")).map(String::from).collect()
    };
    let mut modes = split(c.e.text("mode"));
    for x in &c.changes {
        for field in ["firemodereplace", "modereplace"] {
            if let Some(m) = x.text(field) {
                modes = split(m);
                why.push(format!("{}: {m} only", x.label));
            }
        }
    }
    for x in &c.changes {
        if let Some(m) = x.text("firemode") {
            modes.extend(split(m));
            why.push(format!("{}: also {m}", x.label));
        }
    }
    let order = |m: &String| ["SS", "SA", "BF", "FA"].iter().position(|o| o == m).unwrap_or(4);
    modes.sort_by_key(order);
    modes.dedup();
    Shown { text: if modes.is_empty() { "-".into() } else { modes.join("/") }, why }
}

/// The skill a weapon uses, and its name if the character does not have it.
fn find_skill<'s>(e: &Element, skills: &'s [Skill]) -> (Option<&'s Skill>, String) {
    let category = match e.text("category") {
        "Special Weapons" if !e.text("range").is_empty() => e.text("range"),
        c => c,
    };
    let named = |spec: &str| match e.text("useskill") {
        "" => weapon_skill(category, spec),
        s if s.contains("Exotic") && !s.contains('(') => format!("{s} ({spec})"),
        s => s.to_string(),
    };
    // What an exotic skill is for is written differently in older files.
    let specs = [e.text("useskillspec"), e.text("spec"), e.text("name")];
    let specs = specs.into_iter().filter(|s| !s.is_empty() && *s != "None");
    let all: Vec<String> = specs.map(named).collect();
    let find = |key: &String| skills.iter().find(|s| !s.knowledge && s.name == *key);
    match all.iter().find_map(|k| find(k).map(|s| (s, k))) {
        Some((s, k)) => (Some(s), k.clone()),
        None if named("").contains("()") => {
            // "Horns" for the goring horns: the player words this freely.
            let what =
                |s: &Skill| Some(s.name.split_once(" (")?.1.trim_end_matches([')', ' ']).to_lowercase());
            let kind = named("").replace("()", "");
            let own = e.text("name").to_lowercase();
            let near = skills
                .iter()
                .filter(|s| !s.knowledge && s.name.starts_with(&kind))
                .find(|s| what(s).is_some_and(|w| w.len() > 2 && own.contains(&w)));
            match near {
                Some(s) => (Some(s), s.name.clone()),
                None => (None, all.into_iter().next().unwrap_or(kind)),
            }
        }
        None => (None, all.into_iter().next().unwrap_or_else(|| named(""))),
    }
}

// ---- loading and firing ----

/// The ammunition the character has that fits a weapon.
pub fn ammo_for<'a>(ch: &'a Character, cat: &Catalog, weapon: &str) -> Vec<&'a Element> {
    let Some(w) = by_guid(ch, weapon).filter(|w| w.name == "weapon") else {
        return Vec::new();
    };
    let own = clip(w).map_or("", |c| c.0);
    let taken: Vec<String> = in_clips(ch).into_iter().filter(|g| g != own).collect();
    let category = match w.text("ammocategory") {
        "" => w.text("category"),
        c => c,
    };
    let kind = match w.text("weapontype") {
        "" => cat
            .list("weapons", "categories")
            .find(|c| c.own_text() == w.text("category"))
            .and_then(|c| c.attr("type"))
            .unwrap_or(""),
        t => t,
    };
    let thrown = w.text("useskill") == "Throwing Weapons" || w.text("category") == "Throwing Weapons";
    let fits = |g: &Element| {
        if taken.iter().any(|t| t == g.text("guid")) || g.dec("qty") <= Decimal::ZERO {
            return false;
        }
        let extra = g.text("extra");
        let mine = extra.is_empty() || extra == category || thrown && g.text("name") == w.text("name");
        if category == "Gear" {
            return g.text("name") == w.text("name") && mine;
        }
        let types = g.text("ammoforweapontype");
        !types.is_empty()
            && types.split(',').any(|t| t.trim() == kind)
            && (!w.text("damage").contains("(f)") || g.flag("isflechetteammo"))
            && mine
    };
    fn walk<'a>(g: &'a Element, fits: &dyn Fn(&Element) -> bool, out: &mut Vec<&'a Element>) {
        if g.name != "gear" || g.text("equipped") == "False" {
            return;
        }
        if fits(g) {
            out.push(g);
        }
        inside(g).for_each(|c| walk(c, fits, out));
    }
    let mut out = Vec::new();
    let gears = supply(ch, weapon).into_iter().flat_map(|l| l.named("gear"));
    gears.for_each(|g| walk(g, &fits, &mut out));
    out
}

/// Writes what is in the clip in use.
fn set_clip(w: &mut Element, ammo: &str, shots: i32) {
    let slot = w.int("activeammoslot").max(1) as usize;
    w.set("activeammoslot", slot);
    for n in ["", "2", "3", "4"] {
        for f in ["ammoloaded", "ammoremaining"] {
            w.remove(&format!("{f}{n}"));
        }
    }
    let new = |id: &str, shots: i32| {
        let mut c = Element::new("clip");
        c.set("count", shots);
        c.set("location", "loaded");
        c.set("id", if id.is_empty() { NO_ID } else { id });
        c
    };
    let list = w.child_or_add("clips");
    // Clips are told apart by their place in the list.
    while list.named("clip").count() < slot {
        list.push(new("", 0));
    }
    let c = list.children_mut().filter(|c| c.name == "clip").nth(slot - 1).expect("just added");
    *c = new(ammo, shots);
}

/// Empties the clips these things were in.
pub(crate) fn clear_clips(ch: &mut Character, gone: &[String]) {
    fn walk(e: &mut Element, gone: &[String]) {
        for c in e.children_mut() {
            if c.name == "clip" && gone.iter().any(|g| g == c.text("id")) {
                c.set("count", 0);
                c.set("id", NO_ID);
            } else if matches!(
                &*c.name,
                "weapon" | "weapons" | "underbarrel" | "clips" | "vehicle" | "mods" | "mod"
            ) || matches!(
                &*c.name,
                "weaponmounts" | "weaponmount" | "cyberwares" | "cyberware" | "children"
            ) {
                walk(c, gone);
            }
        }
    }
    for section in ["weapons", "vehicles"] {
        if let Some(l) = ch.root.child_mut(section) {
            walk(l, gone);
        }
    }
}

fn new_guids(e: &mut Element) {
    if e.child("guid").is_some() {
        e.set("guid", uuid::Uuid::new_v4());
    }
    e.children_mut().for_each(new_guids);
}

impl Rules<'_> {
    fn weapon_mut<'c>(&self, ch: &'c mut Character, guid: &str) -> Result<&'c mut Element, String> {
        let path = items::find(ch, guid).ok_or("the weapon is gone")?;
        let e = items::at_mut(ch, &path).expect("just found");
        if Kind::of(e) == Some(Kind::Weapon) {
            Ok(e)
        } else {
            Err("this is not a weapon".into())
        }
    }

    /// Takes the ammunition out and puts it back with the rest of its kind.
    /// Returns where it is now.
    pub fn unload(&self, ch: &mut Character, weapon: &str) -> Result<String, String> {
        let w = self.weapon_mut(ch, weapon)?;
        let id = clip(w).map_or("", |c| c.0).to_string();
        set_clip(w, "", 0);
        let Some(ammo) = by_guid(ch, &id).cloned() else {
            return Ok(String::new());
        };
        let gears = supply(ch, weapon);
        let loose = gears.is_some_and(|l| l.named("gear").any(|g| g.text("guid") == id));
        let pile = gears.and_then(|l| crate::shop::same_in(ch, l, &ammo));
        let Some(pile) = pile.filter(|p| loose && *p != id) else {
            return Ok(id);
        };
        let path = items::find(ch, &pile).expect("just found");
        let e = items::at_mut(ch, &path).expect("just found");
        e.set("qty", (e.dec("qty") + ammo.dec("qty")).normalize());
        let path = items::find(ch, &id).expect("just found");
        let (last, way) = path.split_last().expect("never empty");
        items::at_mut(ch, way).expect("just found").nodes.remove(*last);
        Ok(pile)
    }

    /// Loads a weapon with so many shots of this ammunition, or with charges
    /// if `ammo` is "". What was in it goes back to the gear. Returns how
    /// many shots went in.
    pub fn load(&self, ch: &mut Character, weapon: &str, ammo: &str, shots: i32) -> Result<i32, String> {
        if shots < 1 {
            return Err("nothing to load".into());
        }
        let mut new = ch.clone();
        let w = self.weapon_mut(&mut new, weapon)?;
        if ammo.is_empty() {
            self.unload(&mut new, weapon)?;
            set_clip(self.weapon_mut(&mut new, weapon)?, "", shots);
            *ch = new;
            return Ok(shots);
        }
        let old = clip(w).map_or("", |c| c.0).to_string();
        if !ammo_for(ch, self.catalog, weapon).iter().any(|g| g.text("guid") == ammo) {
            return Err("this ammunition does not fit".into());
        }
        let back = self.unload(&mut new, weapon)?;
        let ammo = if ammo == old { back } else { ammo.to_string() };
        let path = items::find(&new, &ammo).ok_or("the ammunition is gone")?;
        let loose = supply(&new, weapon).is_some_and(|l| l.named("gear").any(|g| g.text("guid") == ammo));
        let pile = items::at_mut(&mut new, &path).expect("just found");
        let there = pile.dec("qty");
        let take = Decimal::from(shots).min(there.floor());
        if take <= Decimal::ZERO {
            return Err("there is none left".into());
        }
        let id = if loose && take == there {
            ammo
        } else {
            let mut part = pile.clone();
            new_guids(&mut part);
            part.set("qty", take.normalize());
            pile.set("qty", (there - take).normalize());
            if take == there {
                // The last shots of a spare clip: the clip itself stays.
                let (last, way) = path.split_last().expect("never empty");
                items::at_mut(&mut new, way).expect("just found").nodes.remove(*last);
            }
            let id = part.text("guid").to_string();
            supply_mut(&mut new, weapon).push(part);
            id
        };
        let shots = round_away(take);
        set_clip(self.weapon_mut(&mut new, weapon)?, &id, shots);
        *ch = new;
        Ok(shots)
    }

    /// Uses up shots. Returns how many are left.
    pub fn fire(&self, ch: &mut Character, weapon: &str, shots: i32) -> Result<i32, String> {
        let w = self.weapon_mut(ch, weapon)?;
        let (id, there) = clip(w).map(|(id, n)| (id.to_string(), n)).ok_or("it is not loaded")?;
        if shots < 1 || shots > there {
            return Err(format!("there are only {there} shots in it"));
        }
        let left = there - shots;
        set_clip(w, if left > 0 { &id } else { "" }, left);
        if let Some(path) = items::find(ch, &id) {
            let e = items::at_mut(ch, &path).expect("just found");
            e.set("qty", left);
            if left == 0 {
                let (last, way) = path.split_last().expect("never empty");
                items::at_mut(ch, way).expect("just found").nodes.remove(*last);
            }
        }
        Ok(left)
    }

    /// Turns the wireless functions of a weapon on or off, with those of its
    /// accessories. Returns what of it is not applied.
    pub fn set_weapon_wireless(&self, ch: &mut Character, weapon: &str, on: bool) -> Vec<String> {
        let mut missing = Vec::new();
        let Some(w) = by_guid(ch, weapon) else { return missing };
        let parts = std::iter::once(w).chain(accessories(w).filter(|a| has_wireless(a)));
        let all: Vec<String> = parts.map(|e| e.text("guid").to_string()).collect();
        for guid in all {
            missing.extend(self.set_wireless(ch, &guid, on));
        }
        missing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_codes_come_apart() {
        let parts = |s: &str| {
            let (a, b, c, d) = split_damage(s);
            [a, b, c, d].join("|")
        };
        assert_eq!(parts("({STR}+3)P"), "({STR}+3)|P||");
        assert_eq!(parts("18P(f) (-1/m)"), "18|P|(f)| (-1/m)");
        assert_eq!(parts("10S (10m Radius)"), "10|S|| (10m Radius)");
        assert_eq!(parts("-2S(e)"), "-2|S|(e)|");
        assert_eq!(parts("Grenade"), "Grenade|||");
        let five = |s: &str| expr::eval(s, &|n| (n == "STR").then_some(5.0));
        assert_eq!(fill_in("({STR}+3)S/12P", &five), "8S/12P");
        assert_eq!(fill_in("({STR}+2)P + 12(e)", &five), "7P + 12(e)");
        assert_eq!(fill_in("Chemical (10m Radius)", &five), "Chemical (10m Radius)");
    }

    #[test]
    fn shots_in_a_clip() {
        let n = |s: &str| shots_at(s).map(|(a, b)| s[a..b].to_string());
        assert_eq!(n("2x10(c)").as_deref(), Some("10"));
        assert_eq!(n("100(belt)x2").as_deref(), Some("100"));
        assert_eq!(n("Energy"), None);
        assert_eq!(clips_of("10(m)/15(c)"), ["10(m)", "15(c)"]);
    }
}
