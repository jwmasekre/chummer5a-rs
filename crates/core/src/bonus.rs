//! Turns the `<bonus>` of an item into improvements.
//!
//! Most kinds of bonus are rows of [`crate::bonus_table`]; the others are
//! ported one by one. A kind this program does not know is reported in
//! [`Made::missing`], never dropped in silence.

use rust_decimal::Decimal;

use crate::bonus_table::SIMPLE;
use crate::catalog::Catalog;
use crate::character::Character;
use crate::dom::Element;
use crate::engine::Sheet;
use crate::expr;
use crate::num::round_away;

/// What formulas and choices look at.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub ch: &'a Character,
    pub sheet: &'a Sheet,
    pub catalog: &'a Catalog,
}

impl Context<'_> {
    /// The value of a formula such as `Rating * 2` or `{STR} + 1`. `vars`
    /// are extra names, tried in order, so put longer ones first.
    pub fn value(&self, formula: &str, rating: i32, vars: &[(&str, Decimal)]) -> Option<Decimal> {
        let mut text = expr::fixed_value(formula, rating).trim_start_matches('+').to_string();
        for (name, v) in vars {
            if text.contains(name) {
                text =
                    text.replace(&format!("{{{name}}}"), &format!("({v})")).replace(name, &format!("({v})"));
            }
        }
        expr::eval(&text, &|name| {
            if name == "Rating" {
                return Some(rating as f64);
            }
            let (abbrev, part) = name.split_at_checked(3)?;
            let a = self.sheet.attribute(abbrev)?;
            Some(match part {
                "" => a.total,
                "Unaug" | "Natural" => a.natural,
                "Minimum" => a.min,
                "Maximum" => a.max,
                _ => return None,
            } as f64)
        })
    }
}

/// Who a bonus comes from.
pub struct Source<'a> {
    /// `Gear`, `Armor`, `Cyberware`, ...
    pub kind: &'a str,
    /// The guid of the item, or that and a suffix such as `Pair`.
    pub name: &'a str,
    /// What players call it.
    pub label: &'a str,
    pub rating: i32,
    /// What the player chose, if the bonus asks: one line for each question.
    pub choice: &'a str,
}

/// What a bonus turned into.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Made {
    pub improvements: Vec<Element>,
    pub limit_modifiers: Vec<Element>,
    /// What was chosen; saved as the item's `extra`.
    pub chosen: String,
    /// Effects that are not applied, and why.
    pub missing: Vec<String>,
    /// Things that exist because of the bonus, and the character's list they
    /// go into.
    pub objects: Vec<(&'static str, Element)>,
    /// What the character now is, such as `magician`.
    pub flags: Vec<String>,
    /// Free specializations, with the id of the skill in the game data.
    pub specializations: Vec<(String, Element)>,
    /// Numbers of the character that go up.
    pub adds: Vec<(&'static str, Decimal)>,
}

impl Made {
    pub fn add(&mut self, other: Made) {
        self.improvements.extend(other.improvements);
        self.limit_modifiers.extend(other.limit_modifiers);
        self.missing.extend(other.missing);
        self.objects.extend(other.objects);
        self.flags.extend(other.flags);
        self.adds.extend(other.adds);
        self.specializations.extend(other.specializations);
    }

    /// Notes what was chosen.
    pub(crate) fn choose(&mut self, what: &str) {
        if !self.chosen.is_empty() && !what.is_empty() {
            self.chosen += ", ";
        }
        self.chosen += what;
    }

    /// Hands everything over to the character.
    pub fn apply(self, ch: &mut Character) {
        for (list, items) in [("improvements", self.improvements), ("limitmodifiers", self.limit_modifiers)] {
            if items.is_empty() {
                continue;
            }
            let list = ch.root.child_or_add(list);
            items.into_iter().for_each(|e| list.push(e));
        }
        for (list, e) in self.objects {
            let to = list.split('/').fold(&mut ch.root, |at, l| at.child_or_add(l));
            to.push(e);
        }
        for f in self.flags {
            ch.root.set(&f, "True");
        }
        for (id, spec) in self.specializations {
            if let Some(s) = crate::advance::skills(ch).find(|s| s.text("suid").eq_ignore_ascii_case(&id)) {
                s.child_or_add("specs").push(spec);
            }
        }
        for (name, by) in self.adds {
            let now = ch.root.dec(name) + by;
            ch.root.set(name, now.normalize());
        }
    }
}

/// Something the player has to pick.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choice {
    pub question: String,
    pub options: Vec<String>,
    /// Whether anything else may be typed in.
    pub free: bool,
}

/// The player's answers, and the questions in the order they come up. Later
/// ones can depend on earlier answers: a mentor spirit has choices of its own.
#[derive(Default)]
pub struct Answers<'a> {
    given: Vec<&'a str>,
    pub asked: Vec<Choice>,
    /// Set by the game data, not by the player.
    pub(crate) fixed: bool,
}

impl<'a> Answers<'a> {
    /// One answer to a line.
    pub fn new(text: &'a str) -> Self {
        Answers { given: text.split('\n').collect(), ..Answers::default() }
    }

    /// An answer the game data gives.
    pub(crate) fn fixed(text: &'a str) -> Self {
        Answers { fixed: true, ..Answers::new(text) }
    }

    /// The first answer, for things that take one without asking.
    pub(crate) fn first(&self) -> &'a str {
        self.given.first().copied().unwrap_or("")
    }

    pub(crate) fn ask(
        &mut self,
        what: &str,
        label: &str,
        mut options: Vec<String>,
        free: bool,
    ) -> Option<String> {
        let mut seen = std::collections::HashSet::new();
        options.retain(|o| !o.is_empty() && seen.insert(o.clone()));
        let free = free || options.is_empty();
        self.repeat(Choice { question: format!("{what} for {label}"), options, free })
    }

    /// Passes a question of something else on.
    pub(crate) fn repeat(&mut self, q: Choice) -> Option<String> {
        let answer = self.given.get(self.asked.len()).filter(|a| !a.trim().is_empty());
        self.asked.push(q);
        answer.map(|a| a.to_string())
    }
}

/// An improvement to be written; see [`Improvement`](crate::improvement).
#[derive(Default)]
pub(crate) struct New<'a> {
    pub improved: &'a str,
    pub kind: &'a str,
    pub unique: &'a str,
    pub value: Decimal,
    pub min: i32,
    pub max: i32,
    pub augmented: Decimal,
    pub augmented_max: i32,
    pub exclude: &'a str,
    pub condition: &'a str,
    pub add_to_rating: bool,
    pub target: &'a str,
    /// 1 if not given.
    pub rating: Option<i32>,
}

/// Fields in the order Chummer writes them.
pub(crate) fn improvement(from: &Source, n: New) -> Element {
    let mut e = Element::new("improvement");
    if !n.unique.is_empty() {
        e.set("unique", n.unique);
    }
    e.set("target", n.target);
    e.set("improvedname", n.improved);
    e.set("sourcename", from.name);
    e.set("min", n.min);
    e.set("max", n.max);
    e.set("aug", n.augmented);
    e.set("augmax", n.augmented_max);
    e.set("val", n.value);
    // Limit modifiers have no rating.
    e.set("rating", n.rating.unwrap_or((n.kind != "LimitModifier") as i32));
    e.set("exclude", n.exclude);
    e.set("condition", n.condition);
    e.set("improvementttype", n.kind);
    e.set("improvementsource", from.kind);
    e.set("custom", "False");
    e.set("customname", "");
    e.set("customid", "");
    e.set("customgroup", "");
    e.set("addtorating", n.add_to_rating as i32);
    e.set("enabled", 1);
    e.set("order", 0);
    e.set("notes", "");
    e.set("notesColor", "Chocolate");
    e
}

/// An improvement that only says that essence loss changed an attribute.
pub(crate) fn essence_loss(source: &str, attribute: &str, min: i32, max: i32, augmented: i32) -> Element {
    let from = Source { kind: source, name: "", label: "", rating: 0, choice: "" };
    let n = New {
        improved: attribute,
        kind: "Attribute",
        min,
        max,
        augmented: augmented.into(),
        ..New::default()
    };
    improvement(&from, n)
}

fn text_of<'a>(node: &'a Element, from: &'a str) -> &'a str {
    match from {
        "." => node.own_text().trim(),
        _ => from.strip_prefix('=').unwrap_or_else(|| node.text(from)),
    }
}

/// Kinds with a plain value whose `precedence` (or `group`) attribute decides
/// what they stack with.
const RANKED: [(&str, &str); 7] = [
    ("armor", "Armor"),
    ("firearmor", "FireArmor"),
    ("coldarmor", "ColdArmor"),
    ("electricityarmor", "ElectricityArmor"),
    ("dodge", "Dodge"),
    ("skillwire", "Skillwire"),
    ("skillsoftaccess", "SkillsoftAccess"),
];

/// `name`, type of improvement: these pick a skill, category and so on by
/// name and give it a bonus.
const NAMED: [(&str, &str); 5] = [
    ("specificskill", "Skill"),
    ("skillcategory", "SkillCategory"),
    ("skillgroup", "SkillGroup"),
    ("skillattribute", "SkillAttribute"),
    ("skilllinkedattribute", "SkillLinkedAttribute"),
];

/// Kinds that only ask something and remember the answer.
const ASKED: [(&str, &str); 6] = [
    ("selecttext", "Text"),
    ("selecttradition", "Tradition"),
    ("selectrestricted", "Restricted"),
    ("selectarmor", "Text"),
    ("selectcyberware", "Text"),
    ("selectweapon", "Text"),
];

pub fn create(ctx: Context, bonus: &Element, from: &Source) -> Made {
    create_with(ctx, bonus, from, &mut Answers::new(from.choice))
}

/// The same, with answers that other bonuses share.
pub(crate) fn create_with(ctx: Context, bonus: &Element, from: &Source, answers: &mut Answers) -> Made {
    let mut made = Made::default();
    let unique = bonus.attr("unique").unwrap_or("");
    for node in bonus.children() {
        if crate::grants::grant(ctx, node, from, unique, &mut made, answers) {
            continue;
        }
        let choice = question(ctx, node)
            .and_then(|(what, options, free)| answers.ask(what, from.label, options, free))
            .unwrap_or_default();
        made.choose(&choice);
        one(ctx, node, &Source { choice: &choice, ..*from }, unique, &mut made);
    }
    made
}

/// Everything a bonus asks, given the answers so far.
pub fn questions(ctx: Context, bonus: &Element, from: &Source) -> Vec<Choice> {
    let mut answers = Answers::new(from.choice);
    create_with(ctx, bonus, from, &mut answers);
    answers.asked
}

fn one(ctx: Context, node: &Element, from: &Source, unique: &str, made: &mut Made) {
    let name = node.name.to_lowercase();
    let value = |s: &str| ctx.value(s, from.rating, &[]).unwrap_or_default();
    let whole = |s: &str| round_away(value(s));
    let ranked = |n: &Element| match n.attr("precedence") {
        Some(p) => format!("precedence{p}"),
        None => unique.to_string(),
    };
    let mut push = |n: New| made.improvements.push(improvement(from, n));

    if let Some(r) = SIMPLE.iter().find(|r| r.0 == name) {
        push(New {
            improved: text_of(node, r.1),
            kind: r.2,
            unique: if r.3.is_empty() { unique } else { text_of(node, r.3) },
            value: value(text_of(node, r.4)),
            min: whole(text_of(node, r.5)),
            max: whole(text_of(node, r.6)),
            condition: text_of(node, r.7),
            ..New::default()
        });
        return;
    }
    if let Some((_, kind)) = RANKED.iter().find(|r| r.0 == name) {
        let group = node.attr("group").filter(|_| node.attr("precedence").is_none());
        let unique = group.map_or_else(|| ranked(node), |g| format!("group{g}"));
        push(New { kind, unique: &unique, value: value(node.own_text()), ..New::default() });
        return;
    }
    if let Some((_, kind)) = NAMED.iter().find(|r| r.0 == name) {
        let improved = node.text("name");
        if improved.is_empty() {
            return;
        }
        // The skill kinds may carry their precedence on the name.
        let unique = match node.child("name").filter(|n| n.attr("precedence").is_some()) {
            Some(n)
                if node.attr("precedence").is_none() && !matches!(*kind, "SkillCategory" | "SkillGroup") =>
            {
                ranked(n)
            }
            _ if matches!(*kind, "SkillCategory" | "SkillGroup") => unique.to_string(),
            _ => ranked(node),
        };
        let base = || New {
            improved,
            kind,
            unique: &unique,
            condition: node.text("condition"),
            add_to_rating: node.flag("applytorating"),
            ..New::default()
        };
        if *kind != "Skill" {
            push(New { value: value(node.text("bonus")), exclude: node.text("exclude"), ..base() });
            return;
        }
        if !node.text("bonus").is_empty() {
            push(New { value: value(node.text("bonus")), ..base() });
        }
        if node.flag("disablespecializationeffects") {
            let kind = "DisableSpecializationEffects";
            push(New {
                kind,
                unique: &unique,
                condition: node.text("condition"),
                improved,
                ..New::default()
            });
        }
        if !node.text("max").is_empty() {
            push(New { max: whole(node.text("max")), ..base() });
        }
        if !node.text("misceffect").is_empty() {
            push(New { target: node.text("misceffect"), add_to_rating: false, ..base() });
        }
        return;
    }
    if let Some((_, kind)) = ASKED.iter().find(|r| r.0 == name) {
        if from.choice.is_empty() {
            made.missing.push(format!("{}: nothing was chosen", from.label));
            return;
        }
        push(New { improved: from.choice, kind, unique, ..New::default() });
        return;
    }

    match name.as_str() {
        "specificattribute" => {
            let mut improved = node.text("name").to_string();
            let max = node.text("max");
            let max = match max.strip_suffix("-natural") {
                Some(m) => {
                    let natural =
                        ctx.ch.items("attributes", "attribute").find(|a| a.text("name") == improved);
                    whole(m) - natural.map_or(0, |a| a.int("metatypemax"))
                }
                None => whole(max),
            };
            let unique = match node.child("name").filter(|n| n.attr("precedence").is_some()) {
                Some(n) if node.attr("precedence").is_none() => ranked(n),
                _ => ranked(node),
            };
            if node.child("affectbase").is_some() {
                improved += "Base";
            }
            push(New {
                improved: &improved,
                kind: "Attribute",
                unique: &unique,
                min: whole(node.text("min")),
                max,
                augmented: value(node.text("val")),
                augmented_max: whole(node.text("aug")),
                condition: node.text("condition"),
                ..New::default()
            });
        }
        "conditionmonitor" => {
            for (field, kind) in [
                ("physical", "PhysicalCM"),
                ("stun", "StunCM"),
                ("threshold", "CMThreshold"),
                ("thresholdoffset", "CMThresholdOffset"),
                ("sharedthresholdoffset", "CMSharedThresholdOffset"),
                ("overflow", "CMOverflow"),
            ] {
                if let Some(f) = node.child(field).filter(|f| !f.own_text().is_empty()) {
                    push(New { kind, unique: &ranked(f), value: value(f.own_text()), ..New::default() });
                }
            }
        }
        // Dice that come with a type of their own do not add up.
        "initiativedice" | "initiativepass" => {
            let unique = node.attr("precedence").map_or(name.clone(), |p| format!("precedence{p}"));
            push(New {
                kind: "InitiativeDice",
                unique: &unique,
                value: value(node.own_text()),
                ..New::default()
            });
        }
        "limitmodifier" => {
            let bonus = value(node.text("value"));
            let guid = uuid::Uuid::new_v4().to_string();
            let condition = node.text("condition");
            push(New {
                improved: &guid,
                kind: "LimitModifier",
                unique,
                value: bonus,
                condition,
                ..New::default()
            });
            let mut e = Element::new("limitmodifier");
            e.set("guid", guid);
            e.set("name", from.label);
            e.set("limit", node.text("limit"));
            e.set("bonus", round_away(bonus));
            e.set("condition", condition);
            e.set("candelete", "False");
            e.set("notes", "");
            e.set("notesColor", "Chocolate");
            made.limit_modifiers.push(e);
        }
        "walkmultiplier" | "runmultiplier" | "sprintbonus" => {
            let kind = match name.as_str() {
                "walkmultiplier" => "WalkMultiplier",
                "runmultiplier" => "RunMultiplier",
                _ => "SprintBonus",
            };
            let improved = node.text("category");
            for (field, suffix) in [("val", ""), ("percent", "Percent")] {
                let v = value(node.text(field));
                if !improved.is_empty() && !v.is_zero() {
                    push(New {
                        improved,
                        kind: &format!("{kind}{suffix}"),
                        unique,
                        value: v,
                        ..New::default()
                    });
                }
            }
        }
        "spellcategory" | "spellcategorydicepool" => push(New {
            improved: node.text("name"),
            kind: "SpellCategory",
            unique,
            value: value(node.text("val")),
            ..New::default()
        }),
        "lifestylecost" => push(New {
            improved: node.attr("lifestyle").unwrap_or(""),
            kind: "LifestyleCost",
            unique,
            value: value(node.own_text()),
            condition: node.attr("condition").unwrap_or(""),
            ..New::default()
        }),
        "reach" => push(New {
            improved: node.attr("name").unwrap_or(""),
            kind: "Reach",
            unique,
            value: value(node.own_text()),
            ..New::default()
        }),
        "addlimb" => push(New {
            improved: node.text("limbslot"),
            kind: "AddLimb",
            unique: &ranked(node),
            value: value(node.text("val")),
            ..New::default()
        }),
        "selectskill" | "activesoft" | "hardwires" | "weaponskillaccuracy" => {
            let fixed = match name.as_str() {
                "hardwires" => node.attr("select").unwrap_or(""),
                "weaponskillaccuracy" => node.text("name"),
                _ => "",
            };
            let improved = if from.choice.is_empty() { fixed } else { from.choice };
            if improved.is_empty() {
                made.missing.push(format!("{}: no skill was chosen", from.label));
                return;
            }
            match name.as_str() {
                "activesoft" => {
                    push(New {
                        improved,
                        kind: "Activesoft",
                        unique,
                        value: value(node.text("val")),
                        ..New::default()
                    });
                    if node.child("addknowledge").is_some() {
                        made.missing.push(format!("{}: the knowledge skill it adds", from.label));
                    }
                }
                "hardwires" => {
                    let value = value(node.own_text());
                    push(New { improved, kind: "Hardwire", unique: improved, value, ..New::default() });
                }
                "weaponskillaccuracy" => {
                    let value = value(node.text("value"));
                    push(New { improved, kind: "WeaponSkillAccuracy", unique, value, ..New::default() });
                }
                _ => {
                    let add_to_rating = node.flag("applytorating");
                    let base = || New { improved, kind: "Skill", unique, add_to_rating, ..New::default() };
                    if !node.text("val").is_empty() {
                        push(New { value: value(node.text("val")), ..base() });
                    }
                    if node.flag("disablespecializationeffects") {
                        let kind = "DisableSpecializationEffects";
                        push(New { improved, kind, unique, ..New::default() });
                    }
                    if !node.text("max").is_empty() {
                        push(New { max: whole(node.text("max")), ..base() });
                    }
                }
            }
        }
        "weaponspecificdice" => {
            let weapon = weapons(ctx, node).into_iter().find(|w| w.text("name") == from.choice);
            match weapon {
                Some(w) => push(New {
                    improved: w.text("guid"),
                    kind: "WeaponSpecificDice",
                    unique,
                    value: value(node.own_text()),
                    ..New::default()
                }),
                None => made.missing.push(format!("{}: no weapon was chosen", from.label)),
            }
        }
        // The side a cyberlimb is on is the item's own business.
        "selectside" => {}
        _ => made.missing.push(format!("{}: \u{201c}{}\u{201d}", from.label, node.name)),
    }
}

/// The weapons a `weaponspecificdice` or `selectweapon` lets the player pick.
fn weapons<'a>(ctx: Context<'a>, node: &Element) -> Vec<&'a Element> {
    let details = node.attr("weapondetails").unwrap_or("");
    // The one condition in the data files is about how a weapon is loaded.
    let loads: Vec<&str> =
        ["(c)", "(d)", "(cy)"].into_iter().filter(|a| details.contains(&format!("'{a}'"))).collect();
    let banned = details.split_once("name != '").and_then(|(_, r)| r.split('\'').next()).unwrap_or("");
    ctx.ch
        .items("weapons", "weapon")
        .filter(|w| node.attr("type").is_none_or(|t| w.text("type") == t))
        .filter(|w| w.text("name") != "Unarmed Attack" || node.attr("includeunarmed") == Some("True"))
        .filter(|w| loads.is_empty() || loads.iter().any(|l| w.text("ammo").contains(l)))
        .filter(|w| banned.is_empty() || w.text("name") != banned)
        .collect()
}

/// The first thing a bonus asks the player, if anything.
pub fn choice(ctx: Context, bonus: &Element, label: &str) -> Option<Choice> {
    let from = Source { kind: "", name: "", label, rating: 1, choice: "" };
    questions(ctx, bonus, &from).into_iter().next()
}

/// What a part of a bonus asks: what for, the options, and whether anything
/// else will do.
fn question(ctx: Context, n: &Element) -> Option<(&'static str, Vec<String>, bool)> {
    let ask = |what: &'static str, options: Vec<String>, free: bool| Some((what, options, free));
    let names = |doc: &str, list: &str, keep: &dyn Fn(&Element) -> bool| -> Vec<String> {
        let all = ctx.catalog.list(doc, list).filter(|e| e.child("hide").is_none() && keep(e));
        all.map(|e| e.text("name").to_string()).collect()
    };
    match n.name.as_str() {
        "selecttext" => match (n.attr("xml"), n.attr("xpath")) {
            (Some(file), Some(path)) => {
                let doc = ctx.catalog.doc(file.trim_end_matches(".xml"));
                let found = doc.map(|d| select(d, path)).unwrap_or_default();
                ask("Choice", found, n.attr("allowedit") == Some("True"))
            }
            _ => ask("Description", Vec::new(), true),
        },
        "selecttradition" => ask("Tradition", names("traditions", "traditions", &|_| true), false),
        "selectrestricted" => ask("Restricted item", Vec::new(), true),
        "selectarmor" => {
            let fits = |e: &Element| {
                e.child("mods").is_some_and(|m| m.named("name").any(|n| n.own_text() == "Custom Fit"))
            };
            ask("Armor", names("armor", "armors", &fits), false)
        }
        "selectcyberware" => {
            let c = n.text("category");
            ask(
                "Cyberware",
                names("cyberware", "cyberwares", &|e| c.is_empty() || e.text("category") == c),
                false,
            )
        }
        "selectweapon" | "weaponspecificdice" => {
            let found = weapons(ctx, n);
            if found.is_empty() {
                return ask("Weapon", Vec::new(), true);
            }
            ask("Weapon", found.iter().map(|w| w.text("name").to_string()).collect(), false)
        }
        "selectskill" | "activesoft" => ask("Skill", skills(ctx, n), knowledge(n)),
        "hardwires" if n.attr("select").is_none() => ask("Skill", skills(ctx, n), knowledge(n)),
        "weaponskillaccuracy" => n.child("selectskill").and_then(|s| ask("Skill", skills(ctx, s), false)),
        "skillsoft" => ask("Knowledge skill", names("skills", "knowledgeskills", &|_| true), true),
        _ => None,
    }
}

fn knowledge(node: &Element) -> bool {
    ["knowledgeskills", "knowledgeskill"]
        .iter()
        .any(|a| node.attr(a).is_some_and(|v| v.eq_ignore_ascii_case("true")))
}

pub(crate) fn skills(ctx: Context, node: &Element) -> Vec<String> {
    let list = |attr: &str| -> Vec<String> {
        node.attr(attr)
            .unwrap_or("")
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    };
    let (mut only, not) = (list("skillcategory"), list("excludecategory"));
    if let Some(l) = node.child("skillcategories") {
        only.extend(l.named("category").map(|c| c.own_text().trim().to_string()));
    }
    let least = node.attr("minimumrating").and_then(|n| n.parse().ok()).unwrap_or(0);
    let (names, no_names) = (list("limittoskill"), list("excludeskill"));
    let (groups, no_groups) = (list("skillgroup"), list("excludeskillgroup"));
    let attributes = list("limittoattribute");
    let ok = |l: &[String], v: &str| l.is_empty() || l.iter().any(|x| x == v);
    let bad = |l: &[String], v: &str| l.iter().any(|x| x == v);
    let mut out: Vec<String> = ctx
        .sheet
        .skills
        .iter()
        .filter(|s| s.knowledge == knowledge(node) && s.rating >= least)
        .filter(|s| ok(&only, &s.category) && !bad(&not, &s.category))
        .filter(|s| ok(&names, &s.name) && !bad(&no_names, &s.name))
        .filter(|s| ok(&groups, &s.group) && !bad(&no_groups, &s.group))
        .filter(|s| ok(&attributes, &s.attribute))
        .map(|s| s.name.clone())
        .collect();
    if knowledge(node) {
        let all = ctx.catalog.list("skills", "knowledgeskills");
        out.extend(all.filter(|e| ok(&only, e.text("category"))).map(|e| e.text("name").to_string()));
    }
    out.sort();
    out
}

/// The few XPath forms the data files use to list options:
/// `/chummer/a/b[category = 'X']/name | /chummer/c/*`.
fn select(root: &Element, path: &str) -> Vec<String> {
    let mut out = Vec::new();
    for path in path.split('|') {
        let mut at = vec![root];
        for step in path.trim().trim_start_matches("/chummer").split('/').filter(|s| !s.is_empty()) {
            let (name, test) = step.split_once('[').unwrap_or((step, ""));
            let test = test
                .trim_end_matches(']')
                .split_once('=')
                .map(|(a, b)| (a.trim(), b.trim().trim_matches('\'')));
            at = at
                .into_iter()
                .flat_map(Element::children)
                .filter(|e| name == "*" || e.name == name)
                .filter(|e| test.is_none_or(|(field, v)| e.text(field) == v))
                .collect();
        }
        out.extend(at.into_iter().map(|e| match e.text("name") {
            "" => e.own_text().trim().to_string(),
            n => n.to_string(),
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_from_data_files() {
        let d = "<chummer><gears><gear><name>A</name><category>Toxins</category></gear>\
                 <gear><name>B</name><category>Food</category></gear></gears><s><c>X</c><d>Y</d></s></chummer>";
        let d = Element::parse(d).unwrap();
        assert_eq!(select(&d, "/chummer/gears/gear[category = 'Toxins']"), ["A"]);
        assert_eq!(select(&d, "/chummer/gears/gear/name | /chummer/s/*"), ["A", "B", "X", "Y"]);
    }

    #[test]
    fn unknown_bonuses_are_reported() {
        let ch = Character::parse("<character/>").unwrap();
        let (sheet, catalog) = (Sheet::default(), Catalog::default());
        let ctx = Context { ch: &ch, sheet: &sheet, catalog: &catalog };
        let b = Element::parse("<bonus><surprise>Rating</surprise><teleport>1</teleport></bonus>").unwrap();
        let from = Source { kind: "Gear", name: "g", label: "Thing", rating: 3, choice: "" };
        let made = create(ctx, &b, &from);
        assert_eq!(made.improvements.len(), 1);
        assert_eq!(made.improvements[0].int("val"), 3);
        assert_eq!(made.missing.len(), 1);
    }
}
