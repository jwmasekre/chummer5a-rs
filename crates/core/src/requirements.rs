//! What the books ask for before something may be bought or learned, and what
//! does not go together: the `<required>`, `<forbidden>` and `<limit>` of the
//! game data.

use crate::budget::by_priority;
use crate::catalog::Catalog;
use crate::character::Character;
use crate::dom::Element;
use crate::engine::compute;
use crate::expr;
use crate::items::{inside, Kind};
use crate::num::round_away;
use crate::settings::Settings;

/// Who wants something, and what it should go into.
#[derive(Clone, Copy)]
pub struct Asker<'a> {
    pub ch: &'a Character,
    pub settings: &'a Settings,
    pub catalog: &'a Catalog,
    /// The item it goes into, as saved.
    pub into: Option<&'a Element>,
    /// The vehicle all of this is in.
    pub around: Option<&'a Element>,
    /// "Left" or "Right" for ware with a side.
    pub side: &'a str,
}

/// The game data a saved item was made from.
fn data_of<'a>(catalog: &'a Catalog, e: &Element) -> Option<&'a Element> {
    let (doc, list) = Kind::of(e)?.list();
    let id = [e.text("sourceid"), e.text("id")].into_iter().find(|s| !s.is_empty()).unwrap_or("");
    catalog.by_id(doc, list, id).or_else(|| catalog.by_name(doc, list, e.text("name")))
}

fn is(e: &Element, wanted: &str) -> bool {
    e.text("name") == wanted || e.text("sourceid").eq_ignore_ascii_case(wanted) && !wanted.is_empty()
}

/// All ware that is in use: not loose modular limbs.
fn ware(ch: &Character) -> Vec<&Element> {
    fn walk<'a>(e: &'a Element, out: &mut Vec<&'a Element>) {
        if e.name != "cyberware" || !e.text("plugsintomodularmount").is_empty() {
            return;
        }
        out.push(e);
        inside(e).for_each(|c| walk(c, out));
    }
    let mut out = Vec::new();
    ch.items("cyberwares", "cyberware").for_each(|w| walk(w, &mut out));
    out
}

// ---- conditions on the item it goes into ----

/// Compares one saved or listed value with what is asked for.
fn compare(there: &str, asked: &str, operation: &str) -> bool {
    let (there, asked) = (there.trim(), asked.trim());
    let operation = operation.to_ascii_lowercase();
    if there.is_empty() || asked.is_empty() {
        return there.is_empty() == asked.is_empty() && matches!(&*operation, "==" | "equals");
    }
    let numbers = there.parse::<i32>().ok().zip(asked.parse::<i32>().ok());
    let more = numbers.is_some_and(|(a, b)| a > b);
    let as_much = numbers.is_some_and(|(a, b)| a >= b);
    match &*operation {
        "doesnotequal" | "notequals" | "!=" | "<>" => there != asked,
        "lessthan" => !as_much,
        "lessthanequals" | "lessthanequalto" | "lessthanorequals" | "lessthanorequalto" => !more,
        "like" | "contains" => there.to_lowercase().contains(&asked.to_lowercase()),
        "greaterthan" | ">" => more,
        "greaterthanequals"
        | "greaterthanorequals"
        | "greaterthanequalto"
        | "greaterthanorequalto"
        | ">=" => as_much,
        _ => there == asked,
    }
}

/// Whether an entry of the game data is what a filter describes.
pub(crate) fn fits(there: Option<&Element>, filter: &Element, any: bool) -> bool {
    for f in filter.children() {
        let not = f.attr("NOT").is_some();
        let result = match (&*f.name.to_ascii_uppercase(), there) {
            ("OR", _) => fits(there, f, true) != not,
            ("NOR", _) => fits(there, f, true) == not,
            ("AND", _) => fits(there, f, false) != not,
            ("NAND", _) => fits(there, f, false) == not,
            ("NONE", _) => there.is_none() != not,
            (_, None) => not,
            (_, Some(there)) => {
                let operation = f.attr("operation").unwrap_or("==");
                let mut found = there.named(&f.name).peekable();
                if operation == "exists" {
                    found.peek().is_some() != not
                } else {
                    let one = |t: &Element| {
                        let deep = t.children().next().is_some();
                        let met = if deep {
                            f.children().next().is_some() && fits(Some(t), f, f.attr("OR").is_some())
                        } else {
                            compare(t.own_text(), f.own_text(), operation)
                        };
                        met != not
                    };
                    if f.attr("checktype") == Some("all") {
                        found.all(one)
                    } else {
                        found.any(one)
                    }
                }
            }
        };
        if result == any {
            return any;
        }
    }
    !any
}

// ---- in words ----

fn list(mut names: Vec<String>, last: &str) -> String {
    names.retain(|n| !n.is_empty());
    let mut seen = Vec::new();
    names.retain(|n| !seen.contains(n) && (seen.push(n.clone()), true).1);
    let more = names.len().saturating_sub(7);
    if more > 0 {
        names.truncate(6);
        return format!("{} {last} {} others", names.join(", "), more + 1);
    }
    match names.pop() {
        Some(end) if !names.is_empty() => format!("{} {last} {end}", names.join(", ")),
        end => end.unwrap_or_default(),
    }
}

/// `<conceal operation="lessthanequals">0` -> "concealability 0 or less".
fn filter_in_words(filter: &Element, any: bool) -> String {
    let one = |f: &Element| {
        let text = f.own_text().trim();
        let not = f.attr("NOT").is_some();
        let what = match &*f.name {
            "name" | "category" | "mount" | "id" => "",
            "type" => "type",
            "spec" | "spec2" => "specialization",
            "useskill" => "skill",
            "ammocategory" | "ammoforweapontype" => "ammunition for",
            "ammo" => "ammunition",
            "conceal" => "concealability",
            "attributearray" => "configurable Matrix attributes",
            "dataprocessing" => "data processing",
            "weapontype" => "type",
            n => n,
        };
        let text = match f.attr("operation").unwrap_or("==").to_ascii_lowercase().as_str() {
            _ if matches!(&*f.name, "OR" | "AND" | "NOR" | "NAND" | "accessorymounts") => {
                let inner = filter_in_words(f, matches!(&*f.name, "OR" | "NOR"));
                let inner = if f.name == "accessorymounts" { format!("a {inner} mount") } else { inner };
                return if not || f.name.starts_with('N') { format!("not ({inner})") } else { inner };
            }
            _ if f.name == "NONE" => return "nothing else (on its own)".into(),
            "exists" if not => return format!("no {what} of its own"),
            "exists" => return what.to_string(),
            "greaterthan" => format!("over {text}"),
            "greaterthanequals" => format!("{text} or more"),
            "lessthanequals" => format!("{text} or less"),
            "contains" if matches!(&*f.name, "name" | "category") => format!("\u{201c}{text}\u{201d}"),
            _ if f.name == "id" => return String::new(),
            _ => text.to_string(),
        };
        let words = format!("{what} {text}").trim().to_string();
        if not {
            format!("not {words}")
        } else {
            words
        }
    };
    // "no skill of its own" only fine-tunes the rest of the filter.
    let parts = filter.children().filter(|f| f.attr("operation") != Some("exists") || f.name != "useskill");
    list(parts.map(one).collect(), if any { "or" } else { "and" })
}

impl Asker<'_> {
    /// One condition.
    fn met(&self, c: &Element) -> bool {
        let ch = self.ch;
        let wanted = c.own_text().trim();
        let any = |section: &str, item: &str| ch.items(section, item).any(|e| is(e, wanted));
        let grade = |field: &str| ch.root.int(field) >= wanted.parse().unwrap_or(0);
        match &*c.name {
            "group" => c.children().all(|c| self.met(c)),
            "grouponeof" => c.children().any(|c| self.met(c)),
            "weapondetails" | "geardetails" | "parentdetails" => {
                let data = self.into.map(|i| data_of(self.catalog, i).unwrap_or(i));
                fits(data, c, false)
            }
            "vehicledetails" => {
                let v = self.into.filter(|i| i.name == "vehicle").or(self.around);
                fits(v, c, false)
            }
            "accessory" => {
                let on = self.into.into_iter().flat_map(inside);
                on.into_iter().any(|a| a.name == "accessory" && is(a, wanted))
            }
            "armormod" if c.attr("sameparent").is_some() => {
                self.into.into_iter().flat_map(inside).any(|m| m.name == "armormod" && is(m, wanted))
            }
            "armormod" => ch.items("armors", "armor").flat_map(inside).any(|m| is(m, wanted)),
            n @ ("cyberware" | "bioware" | "cyberwarecontains" | "biowarecontains") => {
                let kind = if n.starts_with("bio") { Kind::Bioware } else { Kind::Cyberware };
                let count = c.attr("count").and_then(|n| n.parse().ok()).unwrap_or(1);
                let part = n.ends_with("contains");
                let fits = |w: &&Element| if part { w.text("name").contains(wanted) } else { is(w, wanted) };
                ware(ch).into_iter().filter(|w| Kind::of(w) == Some(kind)).filter(fits).count() >= count
            }
            "quality" | "characterquality" => any("qualities", "quality"),
            "metamagic" => any("metamagics", "metamagic"),
            "art" if self.settings.ignore_art => true,
            "metamagicart" if self.settings.ignore_art => true,
            "art" => any("arts", "art"),
            "metamagicart" => any("arts", "art") || any("metamagics", "metamagic"),
            "spell" => any("spells", "spell"),
            "power" => any("powers", "power"),
            "gear" => {
                let least = c.attr("minrating").and_then(|n| n.parse().ok()).unwrap_or(0);
                ch.items("gears", "gear").any(|g| is(g, wanted) && g.int("rating") >= least)
            }
            "magenabled" | "resenabled" | "depenabled" => ch.root.flag(&c.name),
            "critterpower" => any("critterpowers", "critterpower"),
            "martialart" => any("martialarts", "martialart"),
            "martialtechnique" => {
                let all = ch.items("martialarts", "martialart").flat_map(|m| m.child("martialarttechniques"));
                all.flat_map(Element::children).any(|t| is(t, wanted))
            }
            "metatypecategory" => ch.root.text("metatypecategory") == wanted,
            "spellcategory" | "spelldescriptor" => {
                let (what, count) = (c.text("name"), c.int("count"));
                let of = |s: &&Element| match &*c.name {
                    "spellcategory" => s.text("category") == what,
                    _ => s.text("descriptors").contains(what),
                };
                ch.items("spells", "spell").filter(of).count() as i32 >= count
            }
            "skill" => {
                let sheet = compute(ch, self.settings, self.catalog);
                let knowledge = c.text("type") == "Knowledge";
                let (name, spec) = (c.text("name"), c.text("spec"));
                sheet.skills.iter().any(|s| {
                    s.knowledge == knowledge
                        && s.name == name
                        && s.rating >= c.int("val")
                        && (spec.is_empty() || s.specializations.iter().any(|x| x.0 == spec))
                })
            }
            "attribute" => {
                let sheet = compute(ch, self.settings, self.catalog);
                let there = sheet.attribute(c.text("name")).map_or((0, 0), |a| (a.natural, a.total));
                there.0 >= c.int("natural") && there.1 >= c.int("total")
            }
            "ess" => self.essence(c.attr("grade"), wanted),
            "tradition" => ch.root.child("tradition").is_some_and(|t| is(t, wanted)),
            "metatype" => [ch.root.text("metatype"), ch.root.text("metatypeid")].contains(&wanted),
            "metavariant" => ch.root.text("metavariant") == wanted,
            "initiategrade" => grade("initiategrade"),
            "submersiongrade" => grade("submersiongrade"),
            "specialmodificationlimit" => {
                fn count(w: &Element) -> i32 {
                    inside(w)
                        .map(
                            |i| {
                                if i.name == "weapon" {
                                    count(i)
                                } else {
                                    i.flag("specialmodification") as i32
                                }
                            },
                        )
                        .sum()
                }
                let used: i32 = ch.items("weapons", "weapon").map(count).sum();
                let sheet = compute(ch, self.settings, self.catalog);
                used + wanted.parse().unwrap_or(1) <= sheet.special_modifications
            }
            // Nothing in the lists of items, spells and complex forms uses
            // any other. Better to let it pass than to forbid it wrongly.
            _ => true,
        }
    }

    /// Essence of so much at least; under it if it starts with a minus. With
    /// grades: what ware of these grades costs together.
    fn essence(&self, grades: Option<&str>, wanted: &str) -> bool {
        let under = wanted.strip_prefix('-');
        let limit = crate::dom::parse_dec(under.unwrap_or(wanted));
        let there = match grades {
            Some(all) => {
                let ours = |w: &&Element| all.split(',').any(|g| w.text("grade").contains(g.trim()));
                let ware = self.ch.items("cyberwares", "cyberware").filter(ours);
                ware.map(|w| crate::essence::of_ware(self.ch, self.settings, self.catalog, w)).sum()
            }
            None => compute(self.ch, self.settings, self.catalog).essence,
        };
        if under.is_some() {
            there < limit
        } else {
            there >= limit
        }
    }

    fn in_words(&self, c: &Element) -> String {
        let text = c.own_text().trim();
        match &*c.name {
            "magenabled" => "Magic".into(),
            "resenabled" => "Resonance".into(),
            "depenabled" => "Depth".into(),
            "gameplayoption" => format!("a {text} game"),
            "critterpower" => format!("the critter power {text}"),
            "metatypecategory" => format!("being one of the {text}s"),
            "skill" => {
                let spec = c.text("spec");
                let spec = if spec.is_empty() { String::new() } else { format!(" ({spec})") };
                format!("{}{spec} {}", c.text("name"), c.text("val"))
            }
            "attribute" => format!("{} {}", c.text("name"), c.int("natural").max(c.int("total"))),
            "spellcategory" => format!("{} {} spells", c.text("count"), c.text("name")),
            "spelldescriptor" => format!("{} {} spells", c.text("count"), c.text("name")),
            "gear" => match c.attr("minrating") {
                Some(r) => format!("{text} {r}"),
                None => text.to_string(),
            },
            "ess" => {
                let of = c.attr("grade").map_or("Essence".into(), |g| {
                    format!("ware of the grades {} for an Essence of", g.replace(',', ", "))
                });
                match text.strip_prefix('-') {
                    Some(n) => format!("{of} under {n}"),
                    None => format!("{of} {n} or more", n = text),
                }
            }
            "group" => list(c.children().map(|c| self.in_words(c)).collect(), "and"),
            "grouponeof" => list(c.children().map(|c| self.in_words(c)).collect(), "or"),
            "weapondetails" => match c.child("id") {
                Some(id) => self
                    .catalog
                    .by_id("weapons", "weapons", id.own_text())
                    .map_or("another weapon", |w| w.text("name"))
                    .to_string(),
                None => filter_in_words(c, false),
            },
            "geardetails" | "parentdetails" | "vehicledetails" => filter_in_words(c, false),
            "cyberwarecontains" | "biowarecontains" => format!("ware called \u{201c}{text}\u{201d}"),
            "tradition" => format!("the {text} tradition"),
            "metatype" | "metavariant" => format!("being an {text}").replace("an Tr", "a Tr"),
            "initiategrade" => format!("initiate grade {text}"),
            "submersiongrade" => format!("submersion grade {text}"),
            "specialmodificationlimit" => "a free special modification".into(),
            _ => text.to_string(),
        }
    }

    /// How many of a piece of ware there may be. C# counts the limbs a
    /// character of this kind has, or those on one side.
    fn limit(&self, data: &Element) -> Option<i32> {
        let field = match data.text("chargenlimit") {
            "" => "limit",
            _ if self.ch.created() => "limit",
            _ => "chargenlimit",
        };
        let text = match data.text(field) {
            "" => "1",
            "False" => return None,
            t => t,
        };
        let sheet = text.contains("Unaug").then(|| compute(self.ch, self.settings, self.catalog));
        let more = |slot: &str| -> i32 {
            let all = self.ch.items("improvements", "improvement");
            let all =
                all.filter(|i| i.text("improvementttype") == "AddLimb" && i.text("improvedname") == slot);
            all.map(|i| round_away(i.dec("val"))).sum()
        };
        let value = expr::eval(text, &|n| {
            let limbs = match n {
                "arm" | "leg" => 2 + more(n),
                "torso" | "skull" => 1 + more(n),
                n => return sheet.as_ref()?.attribute(n.strip_suffix("Unaug")?).map(|a| a.natural as f64),
            };
            Some(if self.side.is_empty() { limbs } else { limbs / 2 } as f64)
        });
        Some(value.map_or(1, round_away))
    }

    /// Qualities and the like can be had once, or as often as they say.
    fn enough_of(&self, data: &Element) -> Option<String> {
        let (section, item) = match &*data.name {
            "quality" => ("qualities", "quality"),
            "metamagic" | "echo" => ("metamagics", "metamagic"),
            "art" => ("arts", "art"),
            _ => return None,
        };
        let limit = self.limit(data)?;
        let name = data.text("name");
        let also: Vec<&str> = data
            .child("includeinlimit")
            .into_iter()
            .flat_map(Element::children)
            .map(Element::own_text)
            .collect();
        let ours = |e: &&Element| {
            let own = e.text("name");
            is(e, data.text("id"))
                || own == name
                || own.strip_prefix(name).is_some_and(|r| r.starts_with(" (") && item != "quality")
                || also.contains(&own)
        };
        let there = self.ch.items(section, item).filter(ours).count() as i32;
        (there >= limit).then(|| match there {
            1 => format!("{name} is there already"),
            n => format!("There are {n} levels of {name} already"),
        })
    }

    /// Qualities for certain times and kinds of characters.
    fn when(&self, data: &Element) -> Option<String> {
        let says = |f: &str| data.child(f).is_some();
        let created = self.ch.created();
        if created && says("chargenonly") {
            return Some("Only for new characters".into());
        }
        if !created && says("careeronly") {
            return Some("Only for characters in play".into());
        }
        if !created && says("onlyprioritygiven") && by_priority(self.ch) {
            return Some("Comes with a talent, by priority".into());
        }
        let id = self.ch.root.text("metatypeid");
        let only = self.catalog.by_id("metatypes", "metatypes", id)?.child("qualityrestriction")?;
        let named = |q: &Element| q.own_text() == data.text("name");
        let there = only.children().flat_map(Element::children).any(named);
        (!there).then(|| format!("Not for a {}", self.ch.root.text("metatype")))
    }

    /// Why this may not be had: empty if it may.
    pub fn problems(&self, data: &Element) -> Vec<String> {
        let mut out = Vec::new();
        if self.ch.root.flag("ignorerules") {
            return out;
        }
        if matches!(&*data.name, "cyberware" | "bioware") {
            if let Some(limit) = self.limit(data) {
                let also: Vec<&str> = data
                    .child("includeinlimit")
                    .into_iter()
                    .flat_map(Element::children)
                    .map(Element::own_text)
                    .collect();
                let name = data.text("name");
                let there = ware(self.ch)
                    .into_iter()
                    .filter(|w| w.text("name") == name || also.contains(&w.text("name")))
                    .filter(|w| self.side.is_empty() || w.text("location") == self.side)
                    .count() as i32;
                if there >= limit {
                    out.push(match there {
                        0 => format!("There is no room for {name}"),
                        1 => format!("{name} is there already"),
                        n => format!("There are {n} of {name} already"),
                    });
                }
            }
        }
        if data.child("optionaldrone").is_some() && !self.settings.vehicles.drone_mods {
            out.push("Needs the drone modification rules of Rigger 5.0, which this game does not use".into());
        }
        if data.name == "quality" {
            out.extend(self.when(data));
        }
        // The parts of a weapon mount are chosen to go together.
        let asks = |c: &&Element| c.name != "weaponmountdetails";
        if let Some(p) = self.enough_of(data) {
            out.push(p);
        }
        for f in data.named("forbidden") {
            for group in f.children().filter(asks) {
                let found: Vec<&Element> = match &*group.name {
                    "oneof" => group.children().filter(|c| self.met(c)).collect(),
                    "allof" => group.children().filter(|_| group.children().all(|c| self.met(c))).collect(),
                    _ => std::iter::once(group).filter(|c| self.met(c)).collect(),
                };
                if found.is_empty() {
                    continue;
                }
                let details = found.iter().any(|c| c.name.ends_with("details"));
                out.push(match self.into.filter(|_| details) {
                    Some(i) => format!("Does not go on {}", i.text("name")),
                    None => {
                        format!(
                            "Does not go with {}",
                            list(found.iter().map(|c| self.in_words(c)).collect(), "and")
                        )
                    }
                });
            }
        }
        for r in data.named("required") {
            for group in r.children().filter(asks) {
                let words = |last: &str, all: Vec<&Element>| {
                    list(all.into_iter().map(|c| self.in_words(c)).collect(), last)
                };
                let missing = match &*group.name {
                    "oneof" => (!group.children().any(|c| self.met(c)))
                        .then(|| words("or", group.children().collect())),
                    "allof" => {
                        let open: Vec<&Element> = group.children().filter(|c| !self.met(c)).collect();
                        (!open.is_empty()).then(|| words("and", open))
                    }
                    _ => (!self.met(group)).then(|| self.in_words(group)),
                };
                let Some(what) = missing else { continue };
                out.push(if group.name.ends_with("details") {
                    format!("Only for: {what}")
                } else {
                    format!("Needs {what}")
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(there: &str, filter: &str) -> bool {
        let there = Element::parse(there).unwrap();
        fits(Some(&there), &Element::parse(filter).unwrap(), false)
    }

    #[test]
    fn filters() {
        let gun = "<w><name>Ares Alpha</name><category>Assault Rifles</category><conceal>6</conceal>\
            <accessorymounts><mount>Stock</mount><mount>Top</mount></accessorymounts></w>";
        assert!(ok(gun, "<r><category>Assault Rifles</category></r>"));
        assert!(!ok(gun, "<r><category>Assault Rifles</category><name>X</name></r>"));
        assert!(ok(gun, "<r><OR><category>Assault Rifles</category><name>X</name></OR></r>"));
        assert!(ok(gun, "<r><category operation=\"contains\">rifle</category></r>"));
        assert!(!ok(gun, "<r><conceal operation=\"lessthanequals\">0</conceal></r>"));
        assert!(ok(gun, "<r><conceal operation=\"greaterthan\">0</conceal></r>"));
        assert!(ok(gun, "<r><useskill NOT=\"\" operation=\"exists\" /></r>"));
        assert!(ok(gun, "<r><accessorymounts><mount>Stock</mount></accessorymounts></r>"));
        assert!(!ok(gun, "<r><OR NOT=\"\"><name>Ares Alpha</name></OR></r>"));
        let filter = Element::parse("<r><OR><NONE /><name>X</name></OR></r>").unwrap();
        assert!(fits(None, &filter, false));
        assert!(!fits(None, &Element::parse("<r><name>X</name></r>").unwrap(), false));
    }

    #[test]
    fn filters_in_words() {
        let say = |s: &str| filter_in_words(&Element::parse(s).unwrap(), false);
        assert_eq!(
            say("<r><conceal operation=\"lessthanequals\">0</conceal></r>"),
            "concealability 0 or less"
        );
        assert_eq!(say("<r><OR><category>Bows</category><name>X</name></OR></r>"), "Bows or X");
    }
}
