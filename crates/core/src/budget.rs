//! What a character in creation has to spend, and what is left of it.
//!
//! Nothing is charged while a character is being created. Everything is
//! added up from what the character has, each time it changes.

use rust_decimal::Decimal;

use crate::bonus::Context;
use crate::catalog::Catalog;
use crate::character::Character;
use crate::dom::Element;
use crate::engine::{By, Engine, Sheet, Skill};
use crate::items::{Kind, Prices};
use crate::num::{div_away, round_away};
use crate::settings::Settings;
use crate::traits::{binding_cost, bonded, grade_price, Path};

/// Points of one kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pool {
    pub used: i32,
    pub max: i32,
}

impl Pool {
    pub fn left(self) -> i32 {
        self.max - self.used
    }

    fn over(self) -> i32 {
        (self.used - self.max).max(0)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Budget {
    /// Karma that is left, and what the rest went on.
    pub karma: i32,
    pub karma_max: i32,
    pub karma_spent: Vec<(&'static str, i32)>,
    pub attributes: Pool,
    pub special: Pool,
    pub skills: Pool,
    pub skill_groups: Pool,
    pub knowledge: Pool,
    pub contacts: Pool,
    /// Extra points for powerful contacts (the quality Friends in High Places).
    pub high_places: Pool,
    pub spells: Pool,
    pub complex_forms: Pool,
    /// Karma worth of qualities, as far as the limits look at it.
    pub positive: i32,
    pub negative: i32,
    pub nuyen: Decimal,
    pub nuyen_max: Decimal,
    /// How much karma may be turned into nuyen.
    pub nuyen_karma_max: Decimal,
    /// What is left of money for stolen goods, if there is any.
    pub stolen: Option<Decimal>,
}

/// Whether the build method hands out points by priority.
pub fn by_priority(ch: &Character) -> bool {
    matches!(ch.root.text("buildmethod"), "Priority" | "SumtoTen")
}

impl Engine<'_> {
    /// Improvements about something, and those about nothing in particular.
    fn about(&self, kind: &str, name: &str) -> Vec<(Decimal, i32, i32)> {
        let mut list = self.used(kind, name, By::Value).1;
        if !name.is_empty() {
            let all = self.used(kind, "", By::Value).1;
            list.extend(all.into_iter().filter(|i| i.improved.is_empty()));
        }
        list.into_iter().map(|i| (i.value, i.min, i.max)).collect()
    }

    /// Changes the cost of going from one rating to another. `from` is the
    /// rating that has to reach the minimum of an improvement.
    fn stretch(&self, cost: i32, lower: i32, upper: i32, from: i32, kinds: &[(&str, &str)]) -> i32 {
        let (mut extra, mut times) = (Decimal::ZERO, Decimal::ONE);
        for (kind, name) in kinds {
            for (value, min, max) in self.about(kind, name).into_iter().filter(|i| i.1 <= from) {
                let top = if max == 0 { upper } else { upper.min(max) };
                extra += value * Decimal::from(top - lower.max(min - 1));
            }
            for (value, ..) in self.about(&format!("{kind}Multiplier"), name).iter().filter(|i| i.1 <= from) {
                times *= value / Decimal::ONE_HUNDRED;
            }
        }
        round_away(Decimal::from(cost) * times + extra)
    }

    /// The same for points, whose limits work a little differently.
    fn points(&self, spent: i32, off: i32, kinds: &[(&str, &str)]) -> i32 {
        let (mut extra, mut times) = (Decimal::ZERO, Decimal::ONE);
        for (kind, name) in kinds {
            for (value, min, max) in self.about(kind, name).into_iter().filter(|i| i.1 <= spent) {
                let top = if max == 0 { spent } else { spent.min(max) };
                extra += value * Decimal::from(top - min - off);
            }
            for (value, ..) in self.about(&format!("{kind}Multiplier"), name).iter().filter(|i| i.1 <= spent)
            {
                times *= value / Decimal::ONE_HUNDRED;
            }
        }
        round_away(Decimal::from(spent) * times + extra).max(0)
    }

    fn active_range(&self, s: &Skill, lower: i32, upper: i32) -> i32 {
        if lower >= upper {
            return 0;
        }
        let each = self.set.karma("karmaimproveactiveskill");
        let mut cost = triangle(lower, upper) * each;
        if lower == 0 {
            cost += self.set.karma("karmanewactiveskill") - each;
        }
        let kinds = [("ActiveSkillKarmaCost", &*s.name), ("SkillCategoryKarmaCost", &s.category)];
        self.stretch(cost, lower, upper, lower, &kinds).max(0)
    }

    fn specializations(&self, s: &Skill, count: i32, unit: &str) -> i32 {
        let kind = "SkillCategorySpecializationKarmaCost";
        let (mut extra, mut times) = (Decimal::ZERO, Decimal::ONE);
        for (value, ..) in self.about(kind, &s.category).iter().filter(|i| i.1 <= s.learned) {
            extra += value * Decimal::from(count);
        }
        for (value, ..) in
            self.about(&format!("{kind}Multiplier"), &s.category).iter().filter(|i| i.1 <= s.learned)
        {
            times *= value / Decimal::ONE_HUNDRED;
        }
        round_away(Decimal::from(self.set.karma(unit) * count) * times + extra)
    }

    /// The karma in a skill. `mates` are the skills of its group.
    fn skill_karma(&self, s: &Skill, mates: &[&Skill], priority: bool) -> i32 {
        let total = s.learned;
        let b = &s.build;
        if s.knowledge {
            let each = self.set.karma("karmaimproveknowledgeskill");
            let mut cost = triangle(b.lower, total) * each;
            if b.lower == 0 && cost > 0 {
                cost += self.set.karma("karmanewknowledgeskill") - each;
            }
            let kinds = [("KnowledgeSkillKarmaCost", &*s.name), ("SkillCategoryKarmaCost", &s.category)];
            let cost = if total > b.lower { self.stretch(cost, b.lower, total, total, &kinds) } else { 0 };
            let floors =
                [&s.name, &s.category].map(|n| self.used("KnowledgeSkillKarmaCostMinimum", n, By::Value).1);
            let floor = floors
                .iter()
                .flatten()
                .filter(|i| total > b.lower && (i.max == 0 || total <= i.max) && i.min <= total)
                .map(|i| round_away(i.value))
                .min();
            let cost = floor.map_or(cost, |f| cost.max(f));
            let count = if b.specializations_from_karma { b.paid_specializations } else { 0 };
            return (cost + self.specializations(s, count, "karmaknospecialization")).max(0);
        }
        if total == 0 {
            return 0;
        }
        let cost = if b.group.1 > 0 {
            let upper = mates.iter().map(|m| m.learned).min().unwrap_or(total);
            // Free levels, as life modules give them, are not paid for on top.
            let above = upper.max(b.lower + b.group.1);
            self.active_range(s, b.lower, upper - b.group.1) + self.active_range(s, above, total)
        } else {
            self.active_range(s, b.lower, total)
        };
        let count = if b.specializations_from_karma || !priority { b.paid_specializations } else { 0 };
        (cost + self.specializations(s, count, "karmaspecialization")).max(0)
    }

    fn group_karma(&self, name: &str, levels: i32, mates: &[&Skill]) -> i32 {
        if levels == 0 {
            return 0;
        }
        let upper = mates.iter().filter(|m| m.enabled).map(|m| m.learned).min().unwrap_or(0);
        let lower = upper - levels;
        let steps = triangle(lower, upper);
        let unit = if steps == 1 { "karmanewskillgroup" } else { "karmaimproveskillgroup" };
        let mut kinds = vec![("SkillGroupKarmaCost", name)];
        let mut categories: Vec<&str> = mates.iter().map(|s| &*s.category).collect();
        categories.sort();
        categories.dedup();
        kinds.extend(categories.into_iter().map(|c| ("SkillGroupCategoryKarmaCost", c)));
        self.stretch(steps * self.set.karma(unit), lower, upper, lower, &kinds).max(0)
    }

    /// Spells, rituals and preparations beyond the free ones; the power
    /// points a mystic adept bought.
    fn magic(&self, sheet: &Sheet, out: &mut Budget) -> i32 {
        let root = &self.ch.root;
        let kinds = ["FreeSpells", "FreeSpellsATT", "FreeSpellsSkill"];
        if !root.flag("magician") && !root.flag("adept") && !kinds.iter().any(|k| self.has(k, "")) {
            return 0;
        }
        let all: Vec<&Element> = self.ch.items("spells", "spell").collect();
        let counted = || all.iter().filter(|s| s.int("grade") == 0 && !s.flag("freebonus"));
        let ritual = |s: &Element| s.text("category") == "Rituals";
        let mut spells = counted().filter(|s| !s.flag("alchemical") && !ritual(s)).count() as i32;
        let touch = counted()
            .filter(|s| !s.flag("alchemical") && !ritual(s) && matches!(s.text("range"), "T" | "T (A)"))
            .count() as i32;
        let mut rituals = counted().filter(|s| !s.flag("alchemical") && ritual(s)).count() as i32;
        let mut preparations = counted().filter(|s| s.flag("alchemical")).count() as i32;

        let free = root.int("spelllimit");
        spells += self.mastery(sheet, free);
        let (mut more, mut more_touch) = (self.value("SpellLimit", "") + self.value("FreeSpells", ""), 0);
        let mut add = |value: i32, how: &str| {
            let v = if how.contains("half") { div_away(value, 2) } else { value };
            *(if how.contains("touchonly") { &mut more_touch } else { &mut more }) += v;
        };
        for i in self.used("FreeSpellsATT", "", By::Value).1 {
            add(sheet.total(&i.improved), &i.unique);
        }
        for i in self.used("FreeSpellsSkill", "", By::Value).1 {
            let Some(s) = sheet.skills.iter().find(|s| !s.knowledge && s.name == i.improved) else {
                continue;
            };
            add(s.learned, &i.unique);
            let known = |spec: &str| all.iter().any(|x| x.text("category") == spec && !x.flag("freebonus"));
            spells -= s.specializations.iter().filter(|x| known(&x.0)).count() as i32;
        }

        let mut bought = if self.mystic_adept() { root.int("magsplitadept").max(0) } else { 0 };
        if self.set.mystic_adept_second_magic {
            bought = 0;
        }
        if self.set.creation.spells_as_power_points {
            spells += free.min(bought);
            bought = (bought - free).max(0);
        }
        spells -= touch.min(more_touch);
        let used = spells.max(0) + rituals + preparations;
        out.spells = Pool { used, max: free + more };
        let mut left = (free + more).max(0);
        for n in [&mut spells, &mut rituals, &mut preparations] {
            let covered = (*n).clamp(0, left);
            *n -= covered;
            left -= covered;
        }
        bought * self.set.karma("karmamysadpp")
            + spells.max(0) * sheet.spell_cost
            + rituals * sheet.ritual_cost
            + preparations * sheet.preparation_cost
    }

    /// How many free spells go to qualities that can be had for them.
    fn mastery(&self, sheet: &Sheet, free: i32) -> i32 {
        let unit = self.set.karma("karmaspell");
        if free <= 0 || unit == 0 || sheet.spell_cost > unit {
            return 0;
        }
        let bp: i32 = self
            .ch
            .items("qualities", "quality")
            .filter(|q| q.flag("canbuywithspellpoints"))
            .map(|q| q.int("bp"))
            .sum();
        free.min(bp * self.set.karma("karmaquality") / unit)
    }

    fn qualities(&self, sheet: &Sheet, out: &mut Budget) -> i32 {
        let c = &self.set.creation;
        let each = self.set.karma("karmaquality");
        // Counts for the karma; counts for the limit.
        let sum = |kind: &str, bp: bool, limit: Option<bool>| -> i32 {
            self.ch
                .items("qualities", "quality")
                .filter(|q| q.text("qualitytype") == kind)
                .filter(|q| {
                    let (counts_bp, counts_limit) = quality_counts(self.ch, q);
                    (!bp || counts_bp) && limit.is_none_or(|l| l == counts_limit)
                })
                .map(|q| q.int("bp"))
                .sum::<i32>()
                * each
        };
        let groups: i32 =
            self.contacts("Contact").filter(|c| c.flag("group")).map(|c| self.contact_cost(c)).sum::<i32>()
                * self.set.karma("karmacontact");
        let free = round_away(self.used("FreePositiveQualities", "", By::Value).0 * Decimal::from(each));
        let over = |v: i32, limit: i32| if c.exceed_positive_doubled { v + (v - limit).max(0) } else { v };

        out.positive = over(sum("Positive", false, Some(true)) + groups - free, c.quality_limit);
        let mut positive = sum("Positive", true, Some(true)) + groups - free;
        positive -= self.mastery(sheet, self.ch.root.int("spelllimit")) * self.set.karma("karmaspell");
        let positive = over(positive, c.quality_limit) + sum("Positive", true, Some(false));

        let enemies = if c.enemies {
            let all = self.contacts("Enemy").filter(|e| !e.flag("free"));
            all.map(|e| e.int("connection") + e.int("loyalty")).sum::<i32>() * self.set.karma("karmaenemy")
        } else {
            0
        };
        let free = self.value("FreeNegativeQualities", "");
        let floor = |v: i32| if c.exceed_negative_no_bonus { v.max(-c.quality_limit) } else { v };
        let counted = if c.enemies_count_as_qualities { enemies } else { 0 };
        // Negative qualities have a negative cost.
        out.negative = -floor(sum("Negative", false, Some(true)) + counted - free);
        let negative =
            floor(sum("Negative", true, Some(true)) + enemies - free) + sum("Negative", true, Some(false));
        positive + negative + sum("LifeModule", true, None)
    }

    fn contacts(&self, kind: &'static str) -> impl Iterator<Item = &Element> {
        self.ch.items("contacts", "contact").filter(move |c| match c.text("type") {
            "" => kind == "Contact",
            t => t == kind,
        })
    }

    pub(crate) fn contact_cost(&self, c: &Element) -> i32 {
        if c.flag("free") {
            return 0;
        }
        let mut cost = c.int("connection") + c.int("loyalty") + c.flag("family") as i32;
        if c.flag("blackmail") {
            cost += 2;
        }
        (cost + self.value("ContactKarmaDiscount", "")).max(2 + self.value("ContactKarmaMinimum", ""))
    }
}

/// Whether a quality counts for the karma spent, and for the limit.
pub(crate) fn quality_counts(ch: &Character, q: &Element) -> (bool, bool) {
    let on = |i: &&Element| i.text("enabled").is_empty() || i.flag("enabled") || i.int("enabled") > 0;
    let improved = |kind: &str| {
        let all = ch.items("improvements", "improvement").filter(on);
        all.filter(|i| i.text("improvementttype") == kind).collect::<Vec<_>>()
    };
    let origin = q.text("qualitysource");
    if matches!(origin, "Metatype" | "MetatypeRemovable" | "Heritage")
        || (is_metagenic(q) && metagenic_limit(ch) > 0)
    {
        return (false, false);
    }
    let (name, id) = (q.text("name"), q.text("sourceid"));
    let ways = ["The Beast's Way", "The Spiritual Way"];
    if name == "Mentor Spirit" && ch.items("qualities", "quality").any(|o| ways.contains(&o.text("name"))) {
        return (false, false);
    }
    let free = improved("FreeQuality")
        .iter()
        .any(|i| i.text("improvedname") == name || (!id.is_empty() && i.text("improvedname") == id));
    let set = |field: &str| q.text(field).is_empty() || q.flag(field);
    let limit = set("contributetolimit") && !free && origin != "MetatypeRemovedAtChargen";
    (set("contributetobp") && !free, limit)
}

pub(crate) fn is_metagenic(q: &Element) -> bool {
    // It was misspelled in older files.
    q.flag("metagenic") || q.flag("metagenetic")
}

/// How much karma of metagenic qualities a changeling may have.
pub fn metagenic_limit(ch: &Character) -> i32 {
    ch.items("improvements", "improvement")
        .filter(|i| i.text("improvementttype") == "MetageneticLimit")
        .map(|i| round_away(i.dec("val")))
        .sum()
}

/// The sum of `lower + 1 ..= upper`.
fn triangle(lower: i32, upper: i32) -> i32 {
    (upper * (upper + 1) - lower * (lower + 1)) / 2
}

pub(crate) fn budget(ch: &Character, set: &Settings, cat: &Catalog, sheet: &Sheet) -> Budget {
    let e = Engine::new(ch, set, cat);
    let ctx = Context { ch, sheet, catalog: cat };
    let root = &ch.root;
    let c = &set.creation;
    let priority = by_priority(ch);
    let mut out = Budget {
        // Older files have their own; it comes from the settings now.
        karma_max: match root.text("buildkarma") {
            "" => c.karma,
            _ => root.int("buildkarma"),
        },
        ..Budget::default()
    };
    let mut spent: Vec<(&'static str, i32)> = Vec::new();

    let metatype = root.int("metatypebp");
    spent.push(match (priority, c.metatype_costs_karma) {
        (true, _) => ("Metatype", metatype),
        (false, true) => ("Metatype", metatype * c.metatype_multiplier),
        (false, false) => ("Metatype", 0),
    });

    // Contacts.
    let expression = |text: &str| round_away(ctx.value(text, 0, &[]).unwrap_or_default());
    let friends = e.has("FriendsInHighPlaces", "");
    out.contacts.max = expression(&c.contact_points);
    out.high_places.max = if friends { sheet.attribute("CHA").map_or(0, |a| a.natural) * 4 } else { 0 };
    for x in e.contacts("Contact").filter(|x| !x.flag("group")) {
        let to = if friends && x.int("connection") >= 8 { &mut out.high_places } else { &mut out.contacts };
        to.used += e.contact_cost(x);
    }
    spent.push(("Contacts", out.contacts.over() + out.high_places.over()));
    spent.push(("Qualities", e.qualities(sheet, &mut out)));
    let metagenic: i32 = ch
        .items("qualities", "quality")
        .filter(|q| is_metagenic(q) && metagenic_limit(ch) > 0)
        .filter(|q| !matches!(q.text("qualitysource"), "Metatype" | "MetatypeRemovable" | "Heritage"))
        .map(|q| q.int("bp"))
        .sum();
    if metagenic == 1 {
        spent.push(("Metagenic qualities", 1));
    }

    // Attributes.
    out.attributes.max = root.int("totalattributes");
    out.special.max = root.int("totalspecial");
    let mut karma = 0;
    for a in &sheet.attributes {
        let special = matches!(&*a.abbrev, "EDG" | "MAG" | "MAGAdept" | "RES" | "DEP");
        if a.abbrev == "ESS" {
            continue;
        }
        let points = e.saved_attribute(&a.abbrev).map_or(0, |x| x.int("base").max(0));
        if priority {
            let used = e.points(points, 1, &[("AttributePointCost", &a.abbrev)]);
            *(if special { &mut out.special.used } else { &mut out.attributes.used }) += used;
        }
        if a.karma > 0 {
            let mut from = a.floor;
            if set.alternate_attribute_karma && !special {
                from -= e.saved_attribute(&a.abbrev).map_or(0, |x| x.int("metatypemin") - 1);
            }
            if set.karma_before_points {
                from -= points;
            }
            let cost = triangle(from, from + a.karma) * set.karma("karmaattribute");
            let top = a.floor + a.karma;
            karma += e.stretch(cost, a.floor, top, top, &[("AttributeKarmaCost", &a.abbrev)]).max(0);
        }
    }
    spent.push(("Attributes", karma));

    let mut arts = 0;
    for a in ch.items("martialarts", "martialart").filter(|a| !a.flag("isquality")) {
        let known = a.child("martialarttechniques").map_or(0, |t| t.children().count()) as i32;
        arts += a.int("cost") + (known - 1).max(0) * set.karma("karmatechnique");
    }
    spent.push(("Martial arts", arts));

    // Skills.
    let saved = root.child("newskills");
    if priority {
        out.skills.max = saved.map_or(0, |s| s.int("skillptsmax"));
        out.skill_groups.max = saved.map_or(0, |s| s.int("skillgrpsmax"));
    }
    let (mut active, mut knowledge, mut groups) = (0, 0, 0);
    for g in saved.and_then(|s| s.child("groups")).into_iter().flat_map(|g| g.named("group")) {
        let name = g.text("name");
        let mates: Vec<&Skill> = sheet.skills.iter().filter(|s| !s.knowledge && s.group == name).collect();
        groups += e.group_karma(name, g.int("karma"), &mates);
        let mut kinds = vec![("SkillGroupPointCost", name)];
        let mut categories: Vec<&str> = mates.iter().map(|s| &*s.category).collect();
        categories.sort();
        categories.dedup();
        kinds.extend(categories.into_iter().map(|c| ("SkillGroupCategoryPointCost", c)));
        if priority {
            out.skill_groups.used += e.points(g.int("base"), 0, &kinds);
        }
    }
    for s in &sheet.skills {
        let mates: Vec<&Skill> = match s.group.is_empty() || s.knowledge {
            true => Vec::new(),
            false => sheet.skills.iter().filter(|o| !o.knowledge && o.group == s.group).collect(),
        };
        let cost = e.skill_karma(s, &mates, priority);
        let kinds = match s.knowledge {
            true => [("KnowledgeSkillPointCost", &*s.name), ("SkillCategoryPointCost", &*s.category)],
            false => [("ActiveSkillPointCost", &*s.name), ("SkillCategoryPointCost", &*s.category)],
        };
        let from_points = !s.build.specializations_from_karma && s.enabled && (priority || s.knowledge);
        let specs = if from_points { s.build.paid_specializations } else { 0 };
        let own = e.points(s.build.points, 0, &kinds) + specs;
        if s.knowledge {
            knowledge += cost;
            out.knowledge.used += own;
        } else {
            active += cost;
            if priority {
                out.skills.used += own;
            }
        }
    }
    out.knowledge.max = expression(&c.knowledge_points) + e.value("FreeKnowledgeSkills", "");
    if priority {
        // Active skill points can make up for missing knowledge points.
        out.skills.used += out.knowledge.over();
    }
    spent.extend([("Skill groups", groups), ("Skills", active), ("Knowledge skills", knowledge)]);
    spent.push(("Nuyen", round_away(root.dec("nuyenbp"))));

    // Magic and the Matrix.
    spent.push(("Magic", e.magic(sheet, &mut out)));
    spent.push(("Bonded foci", bonded(ch).into_iter().map(|g| binding_cost(ch, set, g)).sum()));
    let mut services = 0;
    for s in ch.items("spirits", "spirit") {
        services += s.int("services") * set.karma("karmaspirit");
        if s.flag("fettered") && s.text("type") != "Sprite" {
            services += s.int("force") * set.karma("karmaspiritfettering");
        }
    }
    spent.push(("Spirits and sprites", services));
    out.complex_forms = Pool {
        used: ch.items("complexforms", "complexform").filter(|f| f.int("grade") == 0).count() as i32,
        max: root.int("cfplimit"),
    };
    spent.push(("Complex forms", out.complex_forms.over() * sheet.complex_form_cost));
    spent.push(("Programs", programs(ch, set)));

    let mut grades = 0;
    for g in ch.items("initiationgrades", "initiationgrade") {
        let how = Path {
            submersion: g.flag("res"),
            group: g.flag("group"),
            ordeal: g.flag("ordeal"),
            schooling: g.flag("schooling"),
        };
        let n = g.int("grade");
        let lessons = ch.items("metamagics", "metamagic").filter(|m| m.int("grade") == n).count() as i32;
        grades += grade_price(set, how, n) + (lessons - 1).max(0) * set.karma("karmametamagic");
    }
    let own = ch.items("enhancements", "enhancement").count();
    let in_powers = ch.items("powers", "power").filter_map(|p| p.child("enhancements"));
    let enhancements = own + in_powers.map(|l| l.children().count()).sum::<usize>();
    grades += enhancements as i32 * 2;
    if root.flag("groupmember") && root.flag("magenabled") {
        grades += set.karma("karmajoingroup");
    }
    spent.push(("Initiation", grades));
    let critter = ch.items("critterpowers", "critterpower").map(|p| p.int("karma")).sum();
    spent.push(("Critter powers", critter));

    out.karma = out.karma_max - spent.iter().map(|s| s.1).sum::<i32>();
    spent.retain(|s| s.1 != 0);
    out.karma_spent = spent;

    // Nuyen.
    let stolen = e.used("Nuyen", "Stolen", By::Value).0;
    out.nuyen_karma_max = c.nuyen_karma + e.used("NuyenMaxBP", "", By::Value).0;
    let karma = root.dec("nuyenbp").min(out.nuyen_karma_max);
    let vars = [("Karma", karma), ("PriorityNuyen", root.dec("startingnuyen"))];
    out.nuyen_max = ctx.value(&c.nuyen, 0, &vars).unwrap_or_default().round_dp(4)
        + e.used("Nuyen", "", By::Value).0
        - stolen;
    let prices = Prices { ctx, geneware: sheet.geneware_cost };
    let (mut cost, mut hot) = (Decimal::ZERO, Decimal::ZERO);
    for list in ["cyberwares", "armors", "weapons", "gears", "vehicles", "drugs"] {
        for item in root.child(list).into_iter().flat_map(Element::children) {
            let price = match Kind::of(item) {
                Some(_) => prices.total(item, &[]),
                None => drug(item),
            };
            *(if !stolen.is_zero() && item.flag("stolen") { &mut hot } else { &mut cost }) += price;
        }
    }
    cost += ch.items("lifestyles", "lifestyle").map(|l| e.lifestyle(l, sheet)).sum::<Decimal>();
    let schooled = ch.items("initiationgrades", "initiationgrade").filter(|g| g.flag("schooling")).count();
    cost += Decimal::from(10_000 * schooled as i64);
    out.nuyen = out.nuyen_max - cost;
    out.stolen = (!stolen.is_zero()).then_some(stolen - hot);
    out
}

/// A drug from the drug list, or one made of parts, each with its level.
fn drug(d: &Element) -> Decimal {
    let parts = d.child("drugcomponents").into_iter().flat_map(Element::children);
    let made: Decimal = parts.map(|p| p.dec("cost") * Decimal::from(p.int("level").max(1))).sum();
    (if made.is_zero() { d.dec("cost") } else { made }) * d.dec("quantity")
}

fn programs(ch: &Character, set: &Settings) -> i32 {
    let all = || {
        ch.items("aiprograms", "aiprogram").filter(|p| p.text("candelete").is_empty() || p.flag("candelete"))
    };
    let is_advanced = |p: &Element| p.flag("isadvancedprogram");
    let mut normal = all().filter(|p| !is_advanced(p)).count() as i32;
    let advanced = all().filter(|p| is_advanced(p)).count() as i32;
    let (free, free_advanced) = (ch.root.int("ainormalprogramlimit"), ch.root.int("aiadvancedprogramlimit"));
    // Points for advanced programs pay for ordinary ones too.
    normal -= (normal - free).max(0).min((free_advanced - advanced).max(0));
    (normal - free).max(0) * set.karma("karmanewaiprogram")
        + (advanced - free_advanced).max(0) * set.karma("karmanewaiadvancedprogram")
}
