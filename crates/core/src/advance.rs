//! Spending karma. The costs are in the [`Sheet`].

use rust_decimal::Decimal;

use crate::catalog::Catalog;
use crate::character::{Character, Currency, Undo};
use crate::create::{Part, With};
use crate::dom::{Element, Node};
use crate::engine::{compute, Sheet};
use crate::shop::Rules;

#[derive(Debug, Clone, PartialEq)]
pub enum Advance {
    /// One more point; by the short name.
    Attribute(String),
    /// One more point; by guid.
    Skill(String),
    SkillGroup(String),
    /// A skill's guid and what to specialize in.
    Specialize(String, String),
    /// A knowledge skill or language of its own: name and category.
    NewKnowledge(String, String),
    /// By the id in the game data, and what the spell needs to be told.
    Spell(String, String),
    ComplexForm(String, String),
}

pub(crate) const EMPTY_GUID: &str = "00000000-0000-0000-0000-000000000000";

pub(crate) fn skills(ch: &mut Character) -> impl Iterator<Item = &mut Element> {
    let lists = ch.root.child_mut("newskills").into_iter().flat_map(Element::children_mut);
    lists.filter(|l| matches!(l.name.as_str(), "skills" | "knoskills")).flat_map(Element::children_mut)
}

pub(crate) fn groups(ch: &mut Character) -> impl Iterator<Item = &mut Element> {
    let list = ch.root.child_mut("newskills").and_then(|s| s.child_mut("groups"));
    list.into_iter().flat_map(Element::children_mut)
}

fn add(e: Option<&mut Element>, by: i32) -> Result<(), &'static str> {
    let e = e.ok_or("it is gone")?;
    let karma = e.int("karma") + by;
    if karma < 0 {
        return Err("no karma was spent on it");
    }
    e.set("karma", karma);
    Ok(())
}

impl Rules<'_> {
    /// What something costs now, or why it cannot be had.
    pub fn karma_cost(&self, sheet: &Sheet, a: &Advance) -> Result<i32, String> {
        let no = |what: &str| format!("{what} cannot be raised any further");
        let skill = |guid: &str| sheet.skills.iter().find(|s| s.guid == guid).ok_or("there is no such skill");
        let known = |guid: &str| !guid.is_empty();
        Ok(match a {
            Advance::Attribute(n) => sheet.attribute(n).and_then(|a| a.raise).ok_or_else(|| no(n))?,
            Advance::Skill(g) if known(g) => {
                let s = skill(g)?;
                s.raise.ok_or_else(|| no(&s.name))?
            }
            Advance::SkillGroup(g) if known(g) => {
                let g =
                    sheet.skill_groups.iter().find(|x| x.guid == *g).ok_or("there is no such skill group")?;
                g.raise.ok_or_else(
                    || {
                        if g.broken {
                            format!("{} is broken up", g.name)
                        } else {
                            no(&g.name)
                        }
                    },
                )?
            }
            Advance::Specialize(g, name) if known(g) => {
                let s = skill(g)?;
                if name.trim().is_empty() {
                    return Err("a specialization needs a name".into());
                }
                if s.specializations.iter().any(|x| x.0.eq_ignore_ascii_case(name.trim())) {
                    return Err(format!("{} has that specialization already", s.name));
                }
                s.specialize.ok_or_else(|| format!("{} cannot be specialized", s.name))?
            }
            Advance::NewKnowledge(name, _) => {
                let name = name.trim();
                if name.is_empty() {
                    return Err("a skill needs a name".into());
                }
                if sheet.skills.iter().any(|s| s.knowledge && s.name.eq_ignore_ascii_case(name)) {
                    return Err(format!("there is a skill called {name} already"));
                }
                self.settings.karma("karmanewknowledgeskill")
            }
            Advance::Spell(id, _) => match self.catalog.by_id("spells", "spells", id) {
                Some(s) if s.text("category") == "Rituals" => sheet.ritual_cost,
                Some(_) => sheet.spell_cost,
                None => return Err("there is no such spell".into()),
            },
            Advance::ComplexForm(id, _) => match self.catalog.by_id("complexforms", "complexforms", id) {
                Some(_) => sheet.complex_form_cost,
                None => return Err("there is no such complex form".into()),
            },
            _ => return Err("this file does not say which one it is, so it cannot be changed here".into()),
        })
    }

    /// Spends karma. On failure the character stays as it was.
    pub fn advance(&self, ch: &mut Character, a: &Advance, date: &str) -> Result<i32, String> {
        let creating = !ch.created();
        if creating {
            let part = match a {
                Advance::Attribute(n) => Some(Part::Attribute(n.clone())),
                Advance::Skill(g) => Some(Part::Skill(g.clone())),
                Advance::SkillGroup(g) => Some(Part::SkillGroup(g.clone())),
                _ => None,
            };
            if let Some(p) = part {
                return self.invest(ch, &p, With::Karma, true).map(|()| 0);
            }
        }
        let sheet = compute(ch, self.settings, self.catalog);
        let mut cost = self.karma_cost(&sheet, a)?;
        let learned = match a {
            Advance::Spell(id, _) => self.catalog.by_id("spells", "spells", id),
            Advance::ComplexForm(id, _) => self.catalog.by_id("complexforms", "complexforms", id),
            _ => None,
        };
        let problems = learned.map(|d| self.problems(ch, d, None, "")).unwrap_or_default();
        if !problems.is_empty() && !self.lenient {
            return Err(problems.join(". "));
        }
        let mut new = ch.clone();
        let (reason, undo) = match a {
            Advance::Attribute(n) => {
                let from = sheet.attribute(n).expect("priced above").natural;
                let list = new.root.child_mut("attributes").into_iter().flat_map(Element::children_mut);
                add(list.into_iter().find(|e| e.text("name") == n), 1)?;
                if n == "EDG" {
                    // Edge that was burned comes back first.
                    burned_edge_back(&mut new);
                }
                (format!("Attribute {n} {from} -> {}", from + 1), Undo::new("ImproveAttribute", n))
            }
            Advance::Skill(g) => {
                let s = sheet.skills.iter().find(|s| s.guid == *g).expect("priced above");
                add(skills(&mut new).find(|e| e.text("guid") == g), 1)?;
                let what = if s.knowledge { "Knowledge Skill" } else { "Active Skill" };
                let kind = if s.learned == 0 { "AddSkill" } else { "ImproveSkill" };
                (format!("{what} {} {} -> {}", s.name, s.learned, s.learned + 1), Undo::new(kind, g))
            }
            Advance::SkillGroup(g) => {
                let s = sheet.skill_groups.iter().find(|s| s.guid == *g).expect("priced above");
                add(groups(&mut new).find(|e| e.text("id") == g), 1)?;
                let kind = if s.rating == 0 { "AddSkill" } else { "ImproveSkillGroup" };
                (format!("Skill Group {} {} -> {}", s.name, s.rating, s.rating + 1), Undo::new(kind, g))
            }
            Advance::Specialize(g, name) => {
                let s = sheet.skills.iter().find(|s| s.guid == *g).expect("priced above");
                let e = specialization(name.trim(), false);
                let guid = e.text("guid").to_string();
                let to = skills(&mut new).find(|e| e.text("guid") == g).ok_or("it is gone")?;
                to.child_or_add("specs").push(e);
                let reason = format!("Learned Specialization {} ({})", s.name, name.trim());
                (reason, Undo::new("AddSpecialization", &guid))
            }
            Advance::NewKnowledge(name, category) => {
                let e = knowledge_skill(self.catalog, name.trim(), category);
                let guid = e.text("guid").to_string();
                new.root.child_or_add("newskills").child_or_add("knoskills").push(e);
                if creating {
                    // Points or karma follow.
                    *ch = new;
                    return Ok(0);
                }
                // Now that it is there, the usual price of the first point.
                let sheet = compute(&new, self.settings, self.catalog);
                cost = self.karma_cost(&sheet, &Advance::Skill(guid.clone()))?;
                add(skills(&mut new).find(|e| e.text("guid") == guid), 1)?;
                (format!("Knowledge Skill {} 0 -> 1", name.trim()), Undo::new("AddSkill", &guid))
            }
            Advance::Spell(id, extra) => {
                let data = self.catalog.by_id("spells", "spells", id).expect("priced above");
                let e = spell(data, extra);
                let (guid, name) = (e.text("guid").to_string(), data.text("name"));
                new.root.child_or_add("spells").push(e);
                (format!("Learned Spell {name}"), Undo::new("AddSpell", &guid))
            }
            Advance::ComplexForm(id, extra) => {
                let data = self.catalog.by_id("complexforms", "complexforms", id).expect("priced above");
                let e = complex_form(data, extra);
                let (guid, name) = (e.text("guid").to_string(), data.text("name"));
                new.root.child_or_add("complexforms").push(e);
                (format!("Learned Complex Form {name}"), Undo::new("AddComplexForm", &guid))
            }
        };
        if cost > 0 {
            let amount = -Decimal::from(cost);
            new.charge(Currency::Karma, amount, &reason, date, undo).map_err(|_| {
                format!("this costs {cost} karma, and there are {}", ch.balance(Currency::Karma))
            })?;
        }
        // Magic is the limit of adept powers.
        self.keep_powers(ch, &mut new, &mut Vec::new());
        *ch = new;
        Ok(if creating { 0 } else { cost })
    }
}

/// Removes what a karma expense bought.
pub(crate) fn take_back(ch: &mut Character, kind: &str, object: &str) -> Result<(), &'static str> {
    if object.is_empty() {
        return Err("it does not say what");
    }
    let drop = |list: Option<&mut Element>, field: &str| {
        let list = list.ok_or("it is gone")?;
        let before = list.nodes.len();
        list.nodes.retain(|n| !matches!(n, Node::Element(e) if e.text(field) == object));
        if list.nodes.len() < before {
            Ok(())
        } else {
            Err("it is gone")
        }
    };
    match kind {
        "ImproveAttribute" => {
            let list = ch.root.child_mut("attributes").into_iter().flat_map(Element::children_mut);
            add(list.into_iter().find(|e| e.text("name") == object), -1)
        }
        "AddSkill" | "ImproveSkill" | "ImproveSkillGroup" => {
            // Older files name the group instead of giving its guid.
            if let Some(g) = groups(ch).find(|g| [g.text("id"), g.text("name")].contains(&object)) {
                return add(Some(g), -1);
            }
            let s = skills(ch).find(|e| e.text("guid") == object).ok_or("it is gone")?;
            add(Some(s), -1)?;
            // A knowledge skill nobody knows any more is not worth keeping.
            if kind == "AddSkill" && s.int("karma") == 0 && s.int("base") == 0 && s.flag("isknowledge") {
                return drop(ch.root.child_mut("newskills").and_then(|s| s.child_mut("knoskills")), "guid");
            }
            Ok(())
        }
        "AddSpecialization" | "SkillSpec" => {
            let has = |e: &Element| {
                e.child("specs").is_some_and(|l| l.named("spec").any(|s| s.text("guid") == object))
            };
            let s = skills(ch).find(|e| has(e)).ok_or("it is gone")?;
            drop(s.child_mut("specs"), "guid")
        }
        "AddSpell" => drop(ch.root.child_mut("spells"), "guid"),
        "AddComplexForm" => drop(ch.root.child_mut("complexforms"), "guid"),
        _ => Err("not here yet"),
    }
}

fn burned_edge_back(ch: &mut Character) {
    if let Some(l) = ch.root.child_mut("improvements") {
        l.nodes.retain(|n| !matches!(n, Node::Element(i) if i.text("improvementsource") == "BurnedEdge"));
    }
}

fn copy(e: &mut Element, data: &Element, fields: &str) {
    for f in fields.split_whitespace() {
        let (f, default) = f.split_once('=').unwrap_or((f, ""));
        let text = if data.text(f).is_empty() { default } else { data.text(f) };
        e.set(f, text);
    }
}

pub(crate) fn specialization(name: &str, free: bool) -> Element {
    let mut e = Element::new("spec");
    e.set("guid", uuid::Uuid::new_v4());
    e.set("name", name);
    e.set("free", if free { "True" } else { "False" });
    e.set("expertise", "False");
    e
}

pub(crate) fn new_item(name: &str, data: &Element) -> Element {
    let mut e = Element::new(name);
    e.set("sourceid", data.text("id"));
    e.set("guid", uuid::Uuid::new_v4());
    e
}

pub(crate) fn spell(data: &Element, extra: &str) -> Element {
    let mut e = new_item("spell", data);
    copy(&mut e, data, "name");
    e.set("descriptors", data.text("descriptor"));
    copy(&mut e, data, "category type range damage elements duration dv useskill");
    for f in ["limited", "extended", "customextended", "alchemical"] {
        e.set(f, "False");
    }
    if data.text("descriptor").split(',').any(|d| d.trim() == "Extended Area") {
        e.set("extended", "True");
    }
    copy(&mut e, data, "source page");
    e.set("extra", extra);
    copy(&mut e, data, "notes");
    e.set("notesColor", "Chocolate");
    e.set("freebonus", "False");
    e.set("barehandedadept", "False");
    e.set("improvementsource", "Spell");
    e.set("grade", 0);
    e
}

fn complex_form(data: &Element, extra: &str) -> Element {
    let mut e = new_item("complexform", data);
    copy(&mut e, data, "name useskill target duration fv");
    e.set("extra", extra);
    copy(&mut e, data, "source page notes");
    e.set("notesColor", "Chocolate");
    e.set("grade", 0);
    e
}

fn knowledge_skill(cat: &Catalog, name: &str, category: &str) -> Element {
    let data = cat.by_name("skills", "knowledgeskills", name);
    let mut e = Element::new("skill");
    e.set("guid", uuid::Uuid::new_v4());
    e.set("suid", data.map_or(EMPTY_GUID, |d| d.text("id")));
    e.set("isknowledge", "True");
    e.set("skillcategory", category);
    for f in ["requiresgroundmovement", "requiresswimmovement", "requiresflymovement"] {
        e.set(f, "False");
    }
    e.set("karma", 0);
    e.set("base", 0);
    e.set("notes", "");
    e.set("notesColor", "Chocolate");
    e.set("name", name);
    e.child_or_add("specs");
    e.set("type", category);
    e.set("isnativelanguage", "False");
    e
}

/// The categories a knowledge skill can have.
pub const KNOWLEDGE: [&str; 5] = ["Academic", "Interest", "Language", "Professional", "Street"];
