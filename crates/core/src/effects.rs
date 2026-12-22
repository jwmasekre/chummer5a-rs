//! What something does, in plain words, from the bonuses in its data.

use crate::catalog::Catalog;
use crate::dom::Element;

/// Things that raise or lower a test, a limit or a resistance by a number.
const COUNTED: &[(&str, &str)] = &[
    ("damageresistance", "dice to resist damage"),
    ("dodge", "dice to dodge"),
    ("surprise", "dice on surprise tests"),
    ("memory", "dice on memory tests"),
    ("composure", "dice on composure tests"),
    ("judgeintentions", "dice to judge intentions"),
    ("judgeintentionsdefense", "dice against someone judging their intentions"),
    ("fatigueresist", "dice to resist fatigue"),
    ("radiationresist", "dice to resist radiation"),
    ("spellresistance", "dice to resist spells"),
    ("detectionspellresist", "dice to resist detection spells"),
    ("mentalmanipulationresist", "dice to resist mental manipulation spells"),
    ("physicalillusionresist", "dice to resist physical illusions"),
    ("manaillusionresist", "dice to resist mana illusions"),
    ("decreaseintresist", "dice to resist spells that lower intuition"),
    ("decreaselogresist", "dice to resist spells that lower logic"),
    ("drainresist", "dice to resist drain"),
    ("fadingresist", "dice to resist fading"),
    ("physicalcmrecovery", "dice to heal physical damage"),
    ("stuncmrecovery", "dice to heal stun damage"),
    ("physicallimit", "physical limit"),
    ("mentallimit", "mental limit"),
    ("sociallimit", "social limit"),
    ("armor", "armor"),
    ("firearmor", "armor against fire"),
    ("coldarmor", "armor against cold"),
    ("electricityarmor", "armor against electricity"),
    ("initiative", "initiative"),
    ("initiativepass", "initiative dice"),
    ("reach", "reach"),
    ("unarmedreach", "reach when unarmed"),
    ("unarmeddv", "damage when unarmed"),
    ("notoriety", "notoriety"),
    ("publicawareness", "public awareness"),
    ("adeptpowerpoints", "power points"),
    ("drainvalue", "drain of all spells"),
    ("essencepenalty", "essence"),
];

/// Ways to be exposed to something: the bonus, what it is, how it gets in.
const EXPOSED: &[&str] = &["contact", "ingestion", "inhalation", "injection"];

/// Bonuses that only ask something, which the pickers do themselves.
const SILENT: &[&str] = &["selecttext", "selectside", "selecttradition"];

/// What the bonuses of an entry of the game data do.
pub struct Effects {
    pub lines: Vec<String>,
    /// There are more, which are not put into words.
    pub more: bool,
}

fn signed(value: &str) -> String {
    let value = value.trim();
    let words = value.replace("Rating", "rating").replace(" ", "").replace('*', " × ");
    if value.starts_with('-') || value.starts_with('+') {
        words
    } else {
        format!("+{words}")
    }
}

fn attribute(short: &str) -> &str {
    match short {
        "BOD" => "Body",
        "AGI" => "Agility",
        "REA" => "Reaction",
        "STR" => "Strength",
        "CHA" => "Charisma",
        "INT" => "Intuition",
        "LOG" => "Logic",
        "WIL" => "Willpower",
        "EDG" => "Edge",
        "MAG" => "Magic",
        "RES" => "Resonance",
        "DEP" => "Depth",
        "ESS" => "Essence",
        x => x,
    }
}

/// Something with the choice that was made for it: "Allergy (Gold)".
fn chosen(e: &Element) -> String {
    match e.attr("select") {
        Some(s) => format!("{} ({s})", e.own_text()),
        None => e.own_text().to_string(),
    }
}

/// The words for what one bonus does. `None` when there are none, or when
/// it has a part that they would leave out.
fn line(catalog: &Catalog, b: &Element) -> Option<Vec<String>> {
    let knows = |names: &[&str]| b.children().all(|c| names.contains(&&*c.name));
    let when = match b.text("condition") {
        "" => String::new(),
        "not(/spell/alchemical)" => " (not for alchemy)".into(),
        // A question to the character's file, which reads as nothing.
        x if x.contains("()") || x.starts_with('/') => return None,
        x => format!(" ({})", catalog.phrase(x)),
    };
    let but = match b.text("exclude") {
        "" => String::new(),
        x => format!(", but not {x}"),
    };
    let name = b.text("name");
    let value = b.own_text();
    let one = |s: String| Some(vec![s]);
    if let Some((_, what)) = COUNTED.iter().find(|(n, _)| *n == b.name) {
        let ok = b.children().next().is_none() && !value.trim().is_empty();
        return ok.then(|| vec![format!("{} {what}", signed(value))]);
    }
    match &*b.name {
        "specificskill" | "skillgroup" | "skillcategory"
            if knows(&["name", "bonus", "condition", "exclude"]) =>
        {
            let what = match &*b.name {
                "specificskill" => name.to_string(),
                "skillgroup" => format!("the {name} skill group"),
                _ => format!("{name} skills"),
            };
            one(format!("{} dice on {what}{but}{when}", signed(b.text("bonus"))))
        }
        "skillattribute" | "skilllinkedattribute" if knows(&["name", "bonus", "condition"]) => {
            one(format!("{} dice on skills with {}{when}", signed(b.text("bonus")), attribute(name)))
        }
        "specificattribute" if knows(&["name", "val", "min", "max"]) => {
            let parts = [("val", ""), ("min", "to the lowest "), ("max", "to the highest ")];
            let parts = parts.iter().filter(|(f, _)| !b.text(f).is_empty());
            Some(parts.map(|(f, w)| format!("{} {w}{}", signed(b.text(f)), attribute(name))).collect())
        }
        "limitmodifier" if knows(&["limit", "value", "condition"]) => {
            one(format!("{} {} limit{when}", signed(b.text("value")), b.text("limit").to_lowercase()))
        }
        "spellcategory" if knows(&["name", "val", "condition"]) => {
            one(format!("{} dice on {name} spells{when}", signed(b.text("val"))))
        }
        "conditionmonitor" => b
            .children()
            .map(|c| {
                let v = signed(c.own_text());
                Some(match &*c.name {
                    "physical" => format!("{v} boxes on the physical condition monitor"),
                    "stun" => format!("{v} boxes on the stun condition monitor"),
                    "threshold" => format!("{v} boxes between wound penalties"),
                    "thresholdoffset" | "sharedthresholdoffset" => {
                        format!("{v} boxes before wound penalties start")
                    }
                    "overflow" => format!("{v} boxes of overflow"),
                    _ => return None,
                })
            })
            .collect(),
        "specificpower" if knows(&["name", "val"]) => one(match b.text("val") {
            "" => format!("Adept power: {name}"),
            v => format!("Adept power: {name}, level {}", v.replace("Rating", "rating")),
        }),
        "critterpowers" => {
            one(format!("Powers: {}", b.children().map(chosen).collect::<Vec<_>>().join(", ")))
        }
        "addqualities" => {
            one(format!("Also gives: {}", b.children().map(chosen).collect::<Vec<_>>().join(", ")))
        }
        "enableattribute" if knows(&["name"]) => one(format!("Gives a {} attribute", attribute(name))),
        "enabletab" => {
            let all = b.children().map(|c| match c.own_text() {
                "critter" => "critter powers",
                "magician" => "spells and spirits",
                "adept" => "adept powers",
                "technomancer" => "complex forms and sprites",
                x => x,
            });
            one(format!("Can have {}", all.collect::<Vec<_>>().join(" and ")))
        }
        "unlockskills" if b.attrs.is_empty() => one(match value {
            "Magician" | "Adept" | "Aware" | "Explorer" | "Technomancer" => {
                format!("Can learn the skills of: {value}")
            }
            _ => format!("Can learn skills from: {}", value.replace(',', ", ")),
        }),
        "skillgroupdisable" => one(format!("Cannot use the {value} skill group")),
        "skilldisable" => one(format!("Cannot use {value}")),
        "blockskillcategorydefaulting" => one(format!("Cannot default on {value} skills")),
        "disablecyberwaregrade" => one(format!("Cannot have {value} cyberware")),
        "disablebiowaregrade" => one(format!("Cannot have {value} bioware")),
        "lifestylecost" if b.attrs.is_empty() => one(format!("{}% lifestyle cost", signed(value))),
        "walkmultiplier" | "runmultiplier" if knows(&["category", "val"]) => {
            let how = if b.name == "walkmultiplier" { "walking" } else { "running" };
            one(format!(
                "{} to the {how} multiplier ({})",
                signed(b.text("val")),
                b.text("category").to_lowercase()
            ))
        }
        "livingpersona" => {
            let all = b.children().map(|c| {
                let what = match &*c.name {
                    "attack" => "attack",
                    "sleaze" => "sleaze",
                    "dataprocessing" => "data processing",
                    "firewall" => "firewall",
                    _ => return None,
                };
                Some(format!("{} {what} of the living persona", signed(c.own_text())))
            });
            all.collect()
        }
        "skillcategorykarmacostmultiplier" if knows(&["name", "val"]) => {
            one(format!("{name} skills cost {}% of the usual karma", b.text("val")))
        }
        "skillcategorypointcostmultiplier" if knows(&["name", "val"]) => {
            one(format!("{name} skills cost {}% of the usual skill points", b.text("val")))
        }
        "ambidextrous" => one("Uses both hands equally well".into()),
        "unarmeddvphysical" => one("Unarmed attacks do physical damage".into()),
        _ => None,
    }
}

/// What an entry does. Nothing for something without bonuses.
pub fn effects(catalog: &Catalog, data: &Element) -> Effects {
    let mut out = Effects { lines: Vec::new(), more: false };
    let mut all: Vec<&Element> = data.child("bonus").into_iter().flat_map(Element::children).collect();
    all.retain(|b| !SILENT.contains(&&*b.name));
    // The same against several ways to be poisoned is one line.
    for (kind, many) in [("toxin", "toxins"), ("pathogen", "diseases")] {
        for end in ["resist", "immune"] {
            let way = |b: &Element| {
                let way = b.name.strip_prefix(kind)?.strip_suffix(end)?.to_string();
                EXPOSED.contains(&&*way).then_some(way)
            };
            while let Some(first) = all.iter().find(|b| way(b).is_some()).copied() {
                let same = |b: &Element| way(b).filter(|_| b.own_text() == first.own_text());
                let ways: Vec<String> = all.iter().filter_map(|b| same(b)).collect();
                all.retain(|b| same(b).is_none());
                let by = match ways.len() {
                    4 => String::new(),
                    _ => format!(" by {}", ways.join(" or ")),
                };
                out.lines.push(match end {
                    "immune" => format!("Immune to {many}{by}"),
                    _ => format!("{} dice to resist {many}{by}", signed(first.own_text())),
                });
            }
        }
    }
    for b in all {
        match line(catalog, b) {
            Some(lines) => out.lines.extend(lines),
            None => out.more = true,
        }
    }
    for l in &mut out.lines {
        if l.starts_with("+1 ") || l.starts_with("-1 ") {
            *l = l.replacen("1 dice ", "1 die ", 1).replacen("1 boxes ", "1 box ", 1);
        }
    }
    out
}
