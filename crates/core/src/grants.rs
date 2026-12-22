//! The bonuses of qualities, powers, mentors and the like that do more than
//! add to a number: they hand out powers, qualities and gear, open skills,
//! or ask several questions.

use rust_decimal::Decimal;

use crate::bonus::{improvement, Answers, Context, Made, New, Source};
use crate::dom::Element;
use crate::items::{Builder, Kind, Make};
use crate::num::round_away;
use crate::traits;

const ATTRIBUTES: [&str; 12] =
    ["BOD", "AGI", "REA", "STR", "CHA", "INT", "LOG", "WIL", "EDG", "MAG", "RES", "DEP"];

/// What one bonus is being turned into.
struct Grant<'a, 'b> {
    ctx: Context<'a>,
    from: &'b Source<'b>,
    unique: &'b str,
    made: &'b mut Made,
}

impl Grant<'_, '_> {
    fn push(&mut self, n: New) {
        let n = New { unique: if n.unique.is_empty() { self.unique } else { n.unique }, ..n };
        self.made.improvements.push(improvement(self.from, n));
    }

    /// The common shape: a name and a number.
    fn plain(&mut self, kind: &str, improved: &str, value: &str) {
        let value = self.value(value);
        self.push(New { improved, kind, value, ..New::default() });
    }

    fn value(&self, s: &str) -> Decimal {
        self.ctx.value(s, self.from.rating, &[]).unwrap_or_default()
    }

    fn whole(&self, s: &str) -> i32 {
        round_away(self.value(s))
    }

    /// Something of its own that exists because of this bonus.
    fn object(&mut self, list: &'static str, kind: &str, e: Element) {
        let guid = e.text("guid").to_string();
        self.made.objects.push((list, e));
        self.push(New { improved: &guid, kind, ..New::default() });
    }

    fn names(&self, doc: &str, list: &str) -> Vec<String> {
        let all = self.ctx.catalog.list(doc, list).filter(|e| e.child("hide").is_none());
        all.map(|e| e.text("name").to_string()).collect()
    }

    fn missing(&mut self, what: &str) {
        self.made.missing.push(format!("{}: {what}", self.from.label));
    }

    fn data(&mut self, doc: &str, list: &str, name: &str) -> Option<&Element> {
        let cat = self.ctx.catalog;
        let found = cat.by_name(doc, list, name).or_else(|| cat.by_id(doc, list, name));
        if found.is_none() {
            self.missing(&format!("{name} is not in the game data"));
        }
        found
    }

    /// Whether the character is an adept, or is becoming one.
    fn is(&self, what: &str) -> bool {
        self.ctx.ch.root.flag(what) || self.made.flags.iter().any(|f| f == what)
    }

    /// Asks, unless there is only one answer. `None` if nothing was chosen.
    fn ask(&mut self, answers: &mut Answers, what: &str, options: Vec<String>, free: bool) -> Option<String> {
        if let ([one], false) = (&*options, free) {
            return Some(one.clone());
        }
        let got = answers.ask(what, self.from.label, options, free);
        if got.is_none() {
            self.missing("nothing was chosen");
        }
        got
    }

    fn chose(&mut self, what: &str) {
        self.made.choose(what);
    }
}

/// The bonus may say what is chosen for what it gives; otherwise the player
/// does.
fn with<T>(node: &Element, answers: &mut Answers, f: impl FnOnce(&mut Answers) -> T) -> T {
    match node.attr("select").unwrap_or("") {
        "" => f(answers),
        given => f(&mut Answers::fixed(given)),
    }
}

fn texts(node: &Element, name: &str) -> Vec<String> {
    node.named(name).map(|n| n.own_text().trim().to_string()).filter(|t| !t.is_empty()).collect()
}

/// What there is to choose from, in the way of life modules.
fn one_of(node: &Element) -> Vec<String> {
    let all = node.child("options").into_iter().flat_map(Element::children);
    all.map(|o| o.own_text().trim().to_string()).filter(|t| !t.is_empty()).collect()
}

/// The flag a tab of Chummer's stands for, and how improvements write it.
pub(crate) const TABS: [(&str, &str, &str); 7] = [
    ("magician", "Magician", "magician"),
    ("adept", "Adept", "adept"),
    ("technomancer", "Technomancer", "technomancer"),
    ("advanced programs", "Advanced Programs", "advancedprograms"),
    ("critter", "Critter", "critter"),
    ("cyberware", "Cyberware", "cyberwaredisabled"),
    ("initiation", "Initiation", "initiationdisabled"),
];

pub(crate) const SPECIAL: [(&str, &str); 3] =
    [("MAG", "magenabled"), ("RES", "resenabled"), ("DEP", "depenabled")];

/// Applies a bonus; `false` if it is not one of these.
pub(crate) fn grant(
    ctx: Context,
    node: &Element,
    from: &Source,
    unique: &str,
    made: &mut Made,
    answers: &mut Answers,
) -> bool {
    let mut g = Grant { ctx, from, unique, made };
    let text = node.own_text().trim();
    let attr = |n: &str| node.attr(n).unwrap_or("");
    match &*node.name.to_lowercase() {
        "fadingvalue" => g.plain("FadingValue", attr("specific"), text),
        "drainvalue" => g.plain("DrainValue", attr("specific"), text),
        "movementreplace" => {
            let kind = match node.text("speed") {
                "run" => "RunSpeed",
                "sprint" => "SprintSpeed",
                _ => "WalkSpeed",
            };
            let one = node.text("category");
            let all = if one.is_empty() { vec!["Ground", "Swim", "Fly"] } else { vec![one] };
            all.into_iter().for_each(|c| g.plain(kind, c, node.text("val")));
        }
        "disablecyberwaregrade" => {
            let unique = "disablecyberwaregrade";
            g.push(New { improved: text, kind: "DisableCyberwareGrade", unique, ..New::default() })
        }
        "disablebiowaregrade" => {
            let unique = "disablebiowaregrade";
            g.push(New { improved: text, kind: "DisableBiowareGrade", unique, ..New::default() })
        }
        n @ ("limitspellcategory" | "allowspellcategory" | "blockspelldescriptor") => {
            let kind = match n {
                "limitspellcategory" => "LimitSpellCategory",
                "allowspellcategory" => "AllowSpellCategory",
                _ => "BlockSpellDescriptor",
            };
            let mut what = text.to_string();
            if what.is_empty() {
                let mut all: Vec<String> =
                    ctx.catalog.list("spells", "categories").map(|c| c.own_text().to_string()).collect();
                let not: Vec<&str> = attr("exclude").split(',').map(str::trim).collect();
                all.retain(|c| !not.contains(&&**c));
                let Some(c) = g.ask(answers, "Spell category", all, false) else { return true };
                g.chose(&c);
                what = c;
            }
            g.plain(kind, &what, "");
        }
        "cyberseeker" => {
            g.push(New { improved: text, kind: "Seeker", rating: Some(0), ..New::default() });
        }
        "spellcategorydrain" => {
            let mut what = node.text("category").to_string();
            if what.is_empty() {
                let all =
                    ctx.catalog.list("spells", "categories").map(|c| c.own_text().to_string()).collect();
                let Some(c) = g.ask(answers, "Spell category", all, false) else { return true };
                g.chose(&c);
                what = c;
            }
            g.plain("SpellCategoryDrain", &what, node.text("val"));
        }
        "nuyenamt" => g.plain("Nuyen", attr("condition"), text),
        "addskillspecializationoption" => {
            let mut all = node.child("skills").map(|s| texts(s, "skill")).unwrap_or_default();
            all.extend(texts(node, "skill"));
            for s in all {
                let unique = node.text("spec");
                g.push(New { improved: &s, kind: "SkillSpecializationOption", unique, ..New::default() });
            }
        }
        "freespells" => {
            if let Some(a) = node.attr("attribute") {
                let n = New { improved: a, kind: "FreeSpellsATT", unique: attr("limit"), ..New::default() };
                g.push(n);
            } else if let Some(s) = node.attr("skill") {
                let n = New { improved: s, kind: "FreeSpellsSkill", unique: attr("limit"), ..New::default() };
                g.push(n);
            } else {
                g.plain("FreeSpells", "", text);
            }
        }
        "actiondicepool" => {
            let mut what = node.text("name").to_string();
            if what.is_empty() {
                let of = attr("category");
                let all = ctx.catalog.list("actions", "actions");
                let all = all.filter(|a| of.is_empty() || a.text("category").contains(of));
                let names = all.map(|a| a.text("name").to_string()).collect();
                let Some(a) = g.ask(answers, "Action", names, false) else { return true };
                g.chose(&a);
                what = a;
            }
            g.plain("ActionDicePool", &what, node.text("val"));
        }
        "spelldicepool" => {
            let what = if node.text("id").is_empty() { node.text("name") } else { node.text("id") };
            g.plain("SpellDicePool", what, node.text("val"));
        }
        n @ ("weaponcategorydv" | "weaponcategorydice") => {
            let kind = if n.ends_with("dv") { "WeaponCategoryDV" } else { "WeaponCategoryDice" };
            let mut what = node.text("name").to_string();
            let options = match (node.child("selectskill"), node.child("selectcategory")) {
                (Some(s), _) => Some(crate::bonus::skills(ctx, s)),
                (_, Some(c)) => Some(texts(c, "category")),
                _ => None,
            };
            if let Some(all) = options {
                let Some(c) = g.ask(answers, "Kind of weapon", all, false) else { return true };
                g.chose(&c);
                what = c;
            }
            g.plain(kind, &what, node.text("bonus"));
        }
        "newspellkarmacost" => {
            let (value, improved) = (g.value(text), attr("type"));
            let condition = attr("condition");
            g.push(New { improved, kind: "NewSpellKarmaCost", value, condition, ..New::default() });
        }
        "availability" => {
            let (value, improved) = (g.value(text), attr("id"));
            let condition = attr("condition");
            g.push(New { improved, kind: "Availability", value, condition, ..New::default() });
        }
        "knowledgeskillpoints" => g.plain("FreeKnowledgeSkills", "", text),
        "restrictedgear" => {
            let value = g.value(if text.is_empty() { node.text("availability") } else { text });
            let rating = Some(if node.text("amount").is_empty() { 1 } else { g.whole(node.text("amount")) });
            g.push(New { kind: "RestrictedGear", value, rating, ..New::default() });
        }
        "prototypetranshuman" => {
            let more = g.value(text);
            g.made.adds.push(("prototypetranshuman", more));
            g.plain("PrototypeTranshuman", text, "");
        }
        "dealerconnection" => {
            let Some(c) = g.ask(answers, "Kind of vehicle", texts(node, "category"), false) else {
                return true;
            };
            g.chose(&c);
            g.push(New { kind: "DealerConnection", unique: &c, ..New::default() });
        }
        "blackmarketdiscount" => {
            let all = ctx.catalog.list("options", "blackmarketpipelinecategories");
            let all = all.map(|c| c.own_text().to_string()).collect();
            let Some(c) = g.ask(answers, "Kind of goods", all, false) else { return true };
            g.chose(&c);
            g.plain("BlackMarketDiscount", &c, "");
        }
        "skillgroupdisablechoice" => {
            let mut all = texts(node, "skillgroup");
            if all.is_empty() {
                all = ctx.sheet.skill_groups.iter().map(|s| s.name.clone()).collect();
            }
            let Some(c) = g.ask(answers, "Skill group", all, false) else { return true };
            g.chose(&c);
            g.plain("SkillGroupDisable", &c, "");
        }
        n @ ("swapskillattribute" | "swapskillspecattribute") => {
            let spec = n.contains("spec");
            let kind = if spec { "SwapSkillSpecAttribute" } else { "SwapSkillAttribute" };
            let mut all = texts(node, "attribute");
            if all.is_empty() {
                all = ATTRIBUTES[..8].iter().map(|a| a.to_string()).collect();
            }
            let Some(a) = g.ask(answers, "Attribute", all, false) else { return true };
            let mut skills = texts(node, "limittoskill");
            if skills.is_empty() {
                skills = ctx.sheet.skills.iter().filter(|s| !s.knowledge).map(|s| s.name.clone()).collect();
            }
            let Some(s) = g.ask(answers, "Skill", skills, false) else { return true };
            let exclude = if spec { node.text("spec") } else { "" };
            g.push(New { improved: &a, kind, target: &s, exclude, ..New::default() });
        }
        "selectlimit" => {
            let limits = ["Physical", "Mental", "Social"].map(String::from).to_vec();
            let Some(l) = g.ask(answers, "Limit", limits, false) else { return true };
            g.chose(&l);
            let value = g.value(node.text("val"));
            let improved = if node.child("affectbase").is_some() { format!("{l}Base") } else { l.clone() };
            g.push(New {
                improved: &improved,
                kind: &format!("{l}Limit"),
                value,
                augmented: value,
                rating: Some(0),
                ..New::default()
            });
        }
        "penaltyfreesustain" => {
            let force = node.text("force");
            let value = if force.is_empty() { i32::MAX.into() } else { g.value(force) };
            let rating = Some(if node.text("count").is_empty() { 1 } else { g.whole(node.text("count")) });
            g.push(New { kind: "PenaltyFreeSustain", value, rating, ..New::default() });
        }
        "skillgrouplevel" => {
            let mut what = node.text("name").to_string();
            if what.is_empty() {
                let given = one_of(node);
                let all = ctx.sheet.skill_groups.iter().map(|s| s.name.clone()).collect();
                let all = if given.is_empty() { all } else { given };
                let Some(c) = g.ask(answers, "Skill group", all, false) else { return true };
                g.chose(&c);
                what = c;
            }
            g.level("SkillGroupLevel", &what, node);
        }
        // Life modules raise what a character is and knows.
        "attributelevel" => {
            let mut what = node.text("name").to_string();
            if what.is_empty() {
                let Some(c) = g.ask(answers, "Attribute", one_of(node), false) else { return true };
                g.chose(&c);
                what = c;
            }
            g.level("Attributelevel", &what, node);
        }
        "skilllevel" => {
            let mut what = node.text("name").to_string();
            if what.is_empty() {
                let mut all = one_of(node);
                if all.is_empty() {
                    let node = node.child("selectskill").unwrap_or(node);
                    all = crate::bonus::skills(ctx, node);
                }
                let Some(c) = g.ask(answers, "Skill", all, false) else { return true };
                g.chose(&c);
                what = c;
            }
            g.level("SkillLevel", &what, node);
            if !node.text("spec").is_empty() {
                g.specialization(&what, node.text("spec"));
            }
        }
        // Which skills these are is up to the player.
        "knowledgeskilllevel" => g.level("FreeKnowledgeSkills", "", node),
        "addskillspecialization" => g.specialization(node.text("skill"), node.text("spec")),
        "qualitylevel" => g.push(New {
            improved: attr("group"),
            kind: "QualityLevel",
            value: g.value(text),
            ..New::default()
        }),
        // Read where the quality is made that it is about.
        "pushtext" => {}
        n @ ("focusbindingkarmacost" | "focusbindingkarmamultiplier") => {
            let kind =
                if n.ends_with("cost") { "FocusBindingKarmaCost" } else { "FocusBindingKarmaMultiplier" };
            let value = g.value(node.text("val"));
            let (improved, target) = (node.text("name"), node.text("extracontains"));
            g.push(New { improved, kind, value, target, ..New::default() });
        }
        "critterpowerlevels" => {
            for p in node.named("power") {
                g.plain("CritterPowerLevel", p.text("name"), p.text("val"));
            }
        }
        "livingpersona" => {
            for (field, kind) in [
                ("devicerating", "DeviceRating"),
                ("programlimit", "ProgramLimit"),
                ("attack", "Attack"),
                ("sleaze", "Sleaze"),
                ("dataprocessing", "DataProcessing"),
                ("firewall", "Firewall"),
                ("matrixcm", "MatrixCM"),
            ] {
                let t = node.text(field);
                if t.is_empty() {
                    continue;
                }
                let t = t.replace("Rating", &from.rating.to_string());
                let t = if t.parse::<f64>().is_ok_and(|v| v > 0.0) && !t.starts_with('+') {
                    format!("+{t}")
                } else {
                    t
                };
                g.plain(&format!("LivingPersona{kind}"), &t, "");
            }
        }
        "enableattribute" => {
            for name in texts(node, "name") {
                let Some((_, flag)) = SPECIAL.iter().find(|s| s.0.eq_ignore_ascii_case(&name)) else {
                    g.missing(&format!("{name} is no attribute"));
                    continue;
                };
                g.made.flags.push(flag.to_string());
                let unique = "enableattribute";
                let n = New { improved: &name, kind: "Attribute", unique, rating: Some(0), ..New::default() };
                g.push(n);
            }
        }
        "replaceattributes" => {
            for r in node.named("replaceattribute") {
                let (min, max) = (g.whole(r.text("min")), g.whole(r.text("max")));
                let augmented_max = g.whole(r.text("aug"));
                let (improved, kind) = (r.text("name"), "ReplaceAttribute");
                g.push(New { improved, kind, min, max, augmented_max, ..New::default() });
            }
        }
        n @ ("enabletab" | "disabletab") => {
            for name in texts(node, "name") {
                let known = TABS.iter().find(|t| t.0 == name.to_lowercase());
                let Some((_, improved, flag)) = known else {
                    g.missing(&format!("the tab {name}"));
                    continue;
                };
                g.made.flags.push(flag.to_string());
                g.push(New { improved, kind: "SpecialTab", unique: n, rating: Some(0), ..New::default() });
            }
        }
        "unlockskills" => {
            let options: Vec<String> = text.split(',').map(|o| o.trim().to_string()).collect();
            let Some(which) = g.ask(answers, "Skills", options, false) else { return true };
            let target = attr("name");
            g.push(New { improved: &which, kind: "SpecialSkills", target, ..New::default() });
            let there = |id: &str| {
                let have = ctx.ch.root.child("newskills").and_then(|s| s.child("skills"));
                have.is_some_and(|s| s.children().any(|s| s.text("suid").eq_ignore_ascii_case(id)))
            };
            for s in traits::special_skills(ctx.catalog, &which, target) {
                if !there(s.text("id")) {
                    g.made.objects.push(("newskills/skills", traits::active_skill(s)));
                }
            }
        }
        "selectattribute" | "selectattributes" => {
            let nodes: Vec<&Element> = match node.name.ends_with('s') {
                true => node.named("selectattribute").collect(),
                false => vec![node],
            };
            let mut chosen: Vec<String> = Vec::new();
            for n in nodes {
                let mut all = texts(n, "attribute");
                if all.is_empty() {
                    let not = texts(n, "excludeattribute");
                    all = ATTRIBUTES.iter().map(|a| a.to_string()).filter(|a| !not.contains(a)).collect();
                }
                all.retain(|a| SPECIAL.iter().find(|s| s.0 == a).is_none_or(|s| g.is(s.1)));
                let Some(a) = g.ask(answers, "Attribute", all, false) else { return true };
                let (min, max) = (g.whole(n.text("min")), g.whole(n.text("max")));
                let (augmented, augmented_max) = (g.value(n.text("val")), g.whole(n.text("aug")));
                let base = if n.child("affectbase").is_some() { "Base" } else { "" };
                g.push(New {
                    improved: &format!("{a}{base}"),
                    kind: "Attribute",
                    min,
                    max,
                    augmented,
                    augmented_max,
                    ..New::default()
                });
                chosen.push(a);
            }
            if chosen.iter().all(|c| *c == chosen[0]) {
                chosen.truncate(1);
                chosen.iter().for_each(|c| g.chose(c));
            } else {
                for a in ATTRIBUTES {
                    let n = chosen.iter().filter(|c| **c == a).count();
                    if n > 0 {
                        g.chose(&format!("{a} ({n})"));
                    }
                }
            }
        }
        "critterpowers" => {
            for p in node.named("power") {
                let name = p.own_text().trim();
                let Some(d) = g.data("critterpowers", "powers", name).cloned() else { continue };
                let rating = p.attr("rating").map_or(0, |r| g.whole(r));
                let e = with(p, answers, |a| traits::critter_power(ctx, &d, rating, g.made, a));
                g.object("critterpowers", "CritterPower", e);
            }
        }
        "optionalpowers" => {
            let count = node.attr("count").map_or(1, |c| g.whole(c).max(1));
            let all: Vec<(String, &str, &str)> = node
                .named("optionalpower")
                .map(|p| {
                    let (name, extra) = (p.own_text().trim(), p.attr("select").unwrap_or(""));
                    let shown = if extra.is_empty() { name.into() } else { format!("{name} ({extra})") };
                    (shown, name, extra)
                })
                .collect();
            for _ in 0..count {
                let options = all.iter().map(|p| p.0.clone()).collect();
                let Some(which) = g.ask(answers, "Optional power", options, false) else { return true };
                let Some((_, name, extra)) = all.iter().find(|p| p.0 == which) else { return true };
                let Some(d) = g.data("critterpowers", "powers", name).cloned() else { continue };
                let e = traits::critter_power(ctx, &d, 0, g.made, &mut Answers::fixed(extra));
                g.object("critterpowers", "CritterPower", e);
            }
        }
        "naturalweapon" => {
            let mut d = Element::new("weapon");
            d.set("id", traits::NO_ID);
            for (field, default) in [
                ("name", ""),
                ("category", "Critter"),
                ("type", "Melee"),
                ("reach", "0"),
                ("accuracy", "Physical"),
                ("damage", "({STR})S"),
                ("ap", "0"),
                ("mode", "0"),
                ("rc", "0"),
                ("conceal", "0"),
                ("avail", "0"),
                ("cost", "0"),
                ("ammo", "0"),
                ("useskill", ""),
                ("useskillspec", ""),
                ("source", ""),
                ("page", ""),
            ] {
                let given = node.text(field);
                d.set(field, if given.is_empty() { default } else { given });
            }
            let make = Make { from: from.name, ..Make::default() };
            let e = Builder::new(ctx).build(Kind::Weapon, &d, &make, None);
            g.object("weapons", "Weapon", e);
        }
        "addweapon" => {
            let name = if node.text("name").is_empty() { text } else { node.text("name") };
            let Some(d) = g.data("weapons", "weapons", name).cloned() else { return true };
            let mut b = Builder::new(ctx);
            let e = b.build(Kind::Weapon, &d, &Make { from: from.name, ..Make::default() }, None);
            g.made.add(b.made);
            g.object("weapons", "Weapon", e);
        }
        "addgear" => {
            let mut b = Builder::new(ctx);
            let e = gear(&mut b, node, from.name, answers);
            g.made.add(b.made);
            if let Some(e) = e {
                g.object("gears", "Gear", e);
            }
        }
        "addware" => {
            let kind = if node.text("type") == "Bioware" { Kind::Bioware } else { Kind::Cyberware };
            let mut b = Builder::new(ctx);
            let found = b.find(kind, node.text("name"));
            let e = found.map(|d| {
                let grade = Some(node.text("grade")).filter(|g| !g.is_empty()).unwrap_or("None");
                let make = Make { rating: node.int("rating"), grade, from: from.name, ..Make::default() };
                b.build(kind, d, &make, None)
            });
            g.made.add(b.made);
            if let Some(e) = e {
                g.object("cyberwares", "FreeWare", e);
            }
        }
        "addqualities" | "addquality" => {
            let all: Vec<&Element> = match node.name.ends_with('s') {
                true => node.named("addquality").collect(),
                false => vec![node],
            };
            for l in node.named("qualitylevel") {
                let (improved, value) = (l.attr("group").unwrap_or(""), g.value(l.own_text()));
                g.push(New { improved, kind: "QualityLevel", value, ..New::default() });
            }
            for q in all {
                let options = one_of(q);
                let name = match options.is_empty() {
                    true => q.own_text().trim().to_string(),
                    false => match g.ask(answers, "Quality", options, false) {
                        Some(n) => n,
                        None => continue,
                    },
                };
                let Some(d) = g.data("qualities", "qualities", &name).cloned() else {
                    continue;
                };
                let count = q.attr("rating").map_or(1, |r| g.whole(r).max(1));
                for _ in 0..count {
                    let pays = q.attr("contributetobp") == Some("True");
                    let e = with(q, answers, |a| traits::quality(ctx, &d, "Improvement", pays, g.made, a));
                    g.object("qualities", "SpecificQuality", e);
                }
            }
        }
        "selectquality" => {
            let names = texts(node, "quality");
            let Some(name) = g.ask(answers, "Quality", names, false) else { return true };
            let Some(d) = g.data("qualities", "qualities", &name).cloned() else { return true };
            let q = node.named("quality").find(|q| q.own_text().trim() == name);
            let pays = q.is_some_and(|q| q.attr("contributetobp") == Some("True"));
            let e = with(q.unwrap_or(node), answers, |a| {
                traits::quality(ctx, &d, "Improvement", pays, g.made, a)
            });
            g.chose(&name);
            g.object("qualities", "SpecificQuality", e);
        }
        n @ ("addmetamagic" | "addecho" | "addart") => {
            let (doc, list, to, kind) = match n {
                "addmetamagic" => ("metamagic", "metamagics", "metamagics", "Metamagic"),
                "addecho" => ("echoes", "echoes", "metamagics", "Echo"),
                _ => ("metamagic", "arts", "arts", "Art"),
            };
            let Some(d) = g.data(doc, list, text).cloned() else { return true };
            let e = with(node, answers, |a| match kind {
                "Art" => traits::art(ctx, &d, -1, g.made, a),
                _ => traits::metamagic(ctx, &d, kind, -1, false, g.made, a),
            });
            g.object(to, kind, e);
        }
        "martialart" => {
            let Some(d) = g.data("martialarts", "martialarts", text) else { return true };
            let e = traits::martial_art(d);
            g.object("martialarts", "MartialArt", e);
        }
        "specificpower" => free_power(&mut g, node, node.text("name"), answers),
        "selectpowers" | "selectpower" => {
            if !g.is("adept") {
                return true;
            }
            let all: Vec<&Element> = match node.name.ends_with('s') {
                true => node.named("selectpower").collect(),
                false => vec![node],
            };
            for p in all {
                let only: Vec<&str> = p
                    .attr("limittopowers")
                    .unwrap_or("")
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect();
                let mut names = g.names("powers", "powers");
                names.retain(|n| only.is_empty() || only.contains(&&**n));
                let Some(name) = g.ask(answers, "Adept power", names, false) else { return true };
                free_power(&mut g, p, &name, answers);
            }
        }
        n @ ("addspirit" | "limitspiritcategory" | "selectsprite" | "addsprite") => {
            let sprites = n.contains("sprite");
            let kind = match n {
                "addspirit" => "AddSpirit",
                "limitspiritcategory" => "LimitSpiritCategory",
                _ => "AddSprite",
            };
            let mut all = texts(node, "spirit");
            if all.is_empty() && sprites {
                let c =
                    ctx.catalog.list("critters", "metatypes").chain(ctx.catalog.list("critters", "critters"));
                let c = c.filter(|c| c.text("category").contains("Sprites"));
                all = c.map(|c| c.text("name").to_string()).collect();
            } else if all.is_empty() {
                all = g.names("traditions", "spirits");
            }
            let what = if sprites { "Sprite" } else { "Spirit" };
            let Some(s) = g.ask(answers, what, all, false) else { return true };
            if node.text("addtoselected") != "False" {
                g.chose(&s);
            }
            g.plain(kind, &s, "");
        }
        n @ ("selectspell" | "addspell") => {
            let mut name = text.to_string();
            if n == "selectspell" {
                let of = attr("category");
                let all = ctx.catalog.list("spells", "spells").filter(|s| s.child("hide").is_none());
                let all = all.filter(|s| of.is_empty() || s.text("category") == of);
                let all = all.map(|s| s.text("name").to_string()).collect();
                let Some(s) = g.ask(answers, "Spell", all, false) else { return true };
                g.chose(&s);
                name = s;
            }
            let Some(d) = g.data("spells", "spells", &name).cloned() else { return true };
            let mut extra = String::new();
            if d.child("bonus").is_some_and(|b| b.child("selecttext").is_some()) {
                extra = answers.ask("Description", d.text("name"), Vec::new(), true).unwrap_or_default();
            }
            let mut e = crate::advance::spell(&d, &extra);
            e.set("grade", -1);
            for f in ["alchemical", "extended", "limited", "barehandedadept"] {
                if attr(f) == "True" {
                    e.set(f, "True");
                }
            }
            g.object("spells", "Spell", e);
        }
        n @ ("selectmentorspirit" | "selectparagon") => {
            let (doc, kind) = match n {
                "selectparagon" => ("paragons", "Paragon"),
                _ => ("mentors", "MentorSpirit"),
            };
            let all = g.names(doc, "mentors");
            let what = if kind == "Paragon" { "Paragon" } else { "Mentor spirit" };
            let Some(name) = g.ask(answers, what, all, false) else { return true };
            let Some(d) = g.data(doc, "mentors", &name).cloned() else { return true };
            g.chose(d.text("name"));
            let e = traits::mentor(ctx, &d, kind, g.made, answers);
            let guid = e.text("guid").to_string();
            g.made.objects.push(("mentorspirits", e));
            g.push(New { improved: &guid, kind, unique: d.text("id"), ..New::default() });
        }
        "addcontact" => {
            let mut e = traits::contact();
            for f in ["loyalty", "connection"] {
                e.set(f, if node.text(f).is_empty() { 1 } else { g.whole(node.text(f)) });
            }
            if node.child("group").is_some() {
                e.set("group", "True");
            }
            let guid = e.text("guid").to_string();
            g.made.objects.push(("contacts", e));
            g.push(New { improved: &guid, kind: "AddContact", unique: &guid, ..New::default() });
            g.bind_contact(node, &guid);
        }
        "selectcontact" => {
            let all: Vec<&Element> = ctx.ch.items("contacts", "contact").collect();
            let names = all.iter().map(|c| c.text("name").to_string()).collect::<Vec<_>>();
            let free = names.is_empty();
            let Some(name) = g.ask(answers, "Contact", names, free) else { return true };
            g.chose(&name);
            if let Some(c) = all.iter().find(|c| c.text("name") == name) {
                g.bind_contact(node, c.text("guid"));
            }
        }
        _ => return false,
    }
    true
}

impl Grant<'_, '_> {
    /// A level of something: 1 if it does not say how many.
    fn level(&mut self, kind: &str, improved: &str, node: &Element) {
        self.plain(kind, improved, if node.text("val").is_empty() { "1" } else { node.text("val") });
    }

    /// A specialization that comes free with a skill.
    fn specialization(&mut self, skill: &str, name: &str) {
        let data = self.ctx.catalog.by_name("skills", "skills", skill);
        let id = data.map_or("", |d| d.text("id")).to_string();
        let mut have = self.ctx.ch.root.child("newskills").and_then(|s| s.child("skills")).into_iter();
        if id.is_empty() || !have.any(|l| l.children().any(|s| s.text("suid").eq_ignore_ascii_case(&id))) {
            return self.missing(&format!("the specialization {name}: there is no skill {skill}"));
        }
        let e = crate::advance::specialization(name, true);
        let unique = e.text("guid").to_string();
        self.push(New { improved: skill, kind: "SkillSpecialization", unique: &unique, ..New::default() });
        self.made.specializations.push((id, e));
    }

    fn bind_contact(&mut self, node: &Element, guid: &str) {
        if !node.text("forcedloyalty").is_empty() {
            self.plain("ContactForcedLoyalty", guid, node.text("forcedloyalty"));
        }
        for (field, kind) in [("free", "ContactMakeFree"), ("forcegroup", "ContactForceGroup")] {
            if node.child(field).is_some() {
                self.plain(kind, guid, "");
            }
        }
    }
}

/// Levels of an adept power, or power points for it, at no cost.
fn free_power(g: &mut Grant, node: &Element, name: &str, answers: &mut Answers) {
    if !g.is("adept") {
        return;
    }
    let Some(d) = g.data("powers", "powers", name).cloned() else { return };
    let (ctx, instead) = (g.ctx, node.child("bonusoverride"));
    let e = traits::power(ctx, &d, instead, g.made, answers);
    let extra = e.text("extra").to_string();
    let same = |p: &Element| p.text("name") == d.text("name") && p.text("extra") == extra;
    let there = ctx.ch.items("powers", "power").any(same)
        || g.made.objects.iter().any(|(l, p)| *l == "powers" && same(p));
    if !there {
        g.made.objects.push(("powers", e));
    }
    let points = !node.text("pointsperlevel").is_empty();
    let kind = if points { "AdeptPowerFreePoints" } else { "AdeptPowerFreeLevels" };
    let rating = if d.flag("levels") { g.whole(node.text("val")) } else { 1 };
    let shown = if extra.is_empty() { name.to_string() } else { format!("{name} ({extra})") };
    if node.name == "selectpower" {
        g.chose(&shown);
    }
    let n = New { improved: d.text("name"), kind, unique: &extra, rating: Some(rating), ..New::default() };
    g.made.improvements.push(improvement(g.from, n));
}

/// An `<addgear>` with the things in it.
fn gear(b: &mut Builder, node: &Element, from: &str, answers: &mut Answers) -> Option<Element> {
    let (name, category) = (node.text("name"), node.text("category"));
    let all = b.ctx.catalog.list("gear", "gears").filter(|g| g.text("name") == name);
    let mut all = all.filter(|g| category.is_empty() || g.text("category") == category);
    let Some(data) = all.next() else {
        b.missing(format!("{name} is not in the game data"));
        return None;
    };
    let qty = if node.dec("quantity").is_zero() { Decimal::ONE } else { node.dec("quantity") };
    let given = node.child("name").and_then(|n| n.attr("select")).unwrap_or(node.text("extra"));
    let mut choice = given.to_string();
    let asks = data.child("bonus").filter(|_| given.is_empty());
    let source = Source { kind: "Gear", name: "", label: name, rating: 1, choice: "" };
    for q in asks.map(|b2| crate::bonus::questions(b.ctx, b2, &source)).unwrap_or_default() {
        choice = answers.repeat(q).unwrap_or_default();
    }
    let choice = &*choice;
    let make = Make { rating: node.int("rating"), qty, choice, from, ..Make::default() };
    let mut e = b.build(Kind::Gear, data, &make, None);
    let guid = e.text("guid").to_string();
    for c in node.child("children").into_iter().flat_map(Element::children) {
        if let Some(c) = gear(b, c, &guid, answers) {
            e.child_or_add("children").push(c);
        }
    }
    Some(e)
}
