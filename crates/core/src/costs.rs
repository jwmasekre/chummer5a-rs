//! What karma buys, and for how much.

use rust_decimal::Decimal;

use crate::dom::Element;
use crate::engine::{By, Engine, Skill, SkillGroup};
use crate::num::round_away;

impl Engine<'_> {
    /// The factor left when improvements of a kind each take something off.
    pub(crate) fn less(&self, kind: &str) -> Decimal {
        let list = self.used(kind, "", By::Value).1;
        list.iter().fold(Decimal::ONE, |f, i| f - (Decimal::ONE - i.value / Decimal::ONE_HUNDRED))
    }

    /// Applies what `kinds` (each with what it is about) add to a cost and
    /// multiply it by. `level` is the rating being bought. Improvements that are about
    /// nothing in particular count too.
    fn adjust(&self, cost: i32, unit: i32, level: i32, kinds: &[(&str, &str)]) -> i32 {
        let (mut extra, mut times) = (Decimal::ZERO, Decimal::ONE);
        for (kind, about) in kinds {
            let fits = |min: i32, max: i32| (max == 0 || level <= max) && min <= level;
            let of = |kind: &str| {
                let mut list = self.used(kind, about, By::Value).1;
                if !kind.starts_with("SkillGroupCategory") {
                    let all = self.used(kind, "", By::Value).1;
                    list.extend(all.into_iter().filter(|i| i.improved.is_empty()));
                }
                list
            };
            extra += of(kind).iter().filter(|i| fits(i.min, i.max)).map(|i| i.value).sum::<Decimal>();
            for i in of(&format!("{kind}Multiplier")).iter().filter(|i| fits(i.min, i.max)) {
                times *= i.value / Decimal::ONE_HUNDRED;
            }
        }
        round_away(Decimal::from(cost) * times + extra).max(unit.min(1))
    }

    pub(crate) fn attribute_cost(&self, name: &str, value: i32, max: i32, metatype_min: i32) -> Option<i32> {
        let special = match name {
            "MAG" => self.ch.root.flag("magenabled"),
            "MAGAdept" => {
                self.ch.root.flag("magenabled") && self.mystic_adept() && self.set.mystic_adept_second_magic
            }
            "RES" => self.ch.root.flag("resenabled"),
            "DEP" => self.ch.root.flag("depenabled"),
            "ESS" => false,
            _ => true,
        };
        if !special || value >= max {
            return None;
        }
        let unit = self.set.karma("karmaattribute");
        let mut cost = (value + 1) * unit;
        if self.set.alternate_attribute_karma && !matches!(name, "EDG" | "MAG" | "MAGAdept" | "RES" | "DEP") {
            cost -= (metatype_min - 1) * unit;
        }
        Some(self.adjust(cost, unit, value + 1, &[("AttributeKarmaCost", name)]))
    }

    pub(crate) fn mystic_adept(&self) -> bool {
        self.ch.root.flag("adept") && self.ch.root.flag("magician")
    }

    /// The next point costs more the higher it is, the first a flat price.
    fn step(&self, rating: i32, new: &str, improve: &str) -> (i32, i32) {
        if rating == 0 {
            let unit = self.set.karma(new);
            (unit, unit)
        } else {
            let unit = self.set.karma(improve);
            ((rating + 1) * unit, unit)
        }
    }

    pub(crate) fn skill_cost(&self, s: &Skill, all: &[Skill]) -> Option<i32> {
        if s.learned >= s.max || s.native_language || !s.enabled {
            return None;
        }
        let level = s.learned + 1;
        if s.knowledge {
            let (cost, unit) = self.step(s.learned, "karmanewknowledgeskill", "karmaimproveknowledgeskill");
            let kinds = [("KnowledgeSkillKarmaCost", &*s.name), ("SkillCategoryKarmaCost", &s.category)];
            let cost = self.adjust(cost, unit, level, &kinds);
            // Some qualities set a floor of their own.
            let floors = [&s.name, &s.category]
                .into_iter()
                .flat_map(|n| self.used("KnowledgeSkillKarmaCostMinimum", n, By::Value).1);
            let floor = floors.filter(|i| (i.max == 0 || level <= i.max) && i.min <= level);
            let floor = floor.map(|i| round_away(i.value)).min();
            return Some(floor.map_or(cost, |f| cost.max(f)));
        }
        let (cost, unit) = self.step(s.learned, "karmanewactiveskill", "karmaimproveactiveskill");
        let mut change = 0;
        if self.set.compensate_group_karma && !s.group.is_empty() {
            // A house rule: catching up with the rest of the group costs no
            // more than raising the group would have.
            let mates = || all.iter().filter(|o| o.group == s.group && o.enabled && o.guid != s.guid);
            if mates().map(|o| o.learned).min().is_some_and(|m| m > s.learned) {
                let group = self.step(s.learned, "karmanewskillgroup", "karmaimproveskillgroup").0;
                change = group - cost * (mates().count() as i32 + 1);
            }
        }
        let kinds = [("ActiveSkillKarmaCost", &*s.name), ("SkillCategoryKarmaCost", &s.category)];
        let total = self.adjust(cost + change, i32::MIN, level, &kinds);
        Some(total.max(unit.min(1) + change))
    }

    pub(crate) fn specialization_cost(&self, s: &Skill, saved: &Element) -> Option<i32> {
        let exotic = !saved.text("specific").is_empty();
        if s.learned <= 0 || exotic || s.native_language || !s.enabled {
            return None;
        }
        let blocked = self.has("BlockSkillSpecializations", &s.name)
            || self.has("BlockSkillCategorySpecializations", &s.category);
        if blocked {
            return None;
        }
        let unit = self.set.karma(if s.knowledge { "karmaknospecialization" } else { "karmaspecialization" });
        let kinds = [("SkillCategorySpecializationKarmaCost", &*s.category)];
        Some(self.adjust(unit, unit, s.learned, &kinds))
    }

    pub(crate) fn skill_groups(&self, skills: &[Skill]) -> Vec<SkillGroup> {
        let saved = self.ch.root.child("newskills").and_then(|s| s.child("groups"));
        let group = |g: &Element| {
            let name = g.text("name");
            let members: Vec<&Skill> = skills.iter().filter(|s| !s.knowledge && s.group == name).collect();
            let usable: Vec<&&Skill> = members.iter().filter(|s| s.enabled).collect();
            let rating = usable.iter().map(|s| s.learned).min().unwrap_or(0);
            let special =
                self.set.specializations_break_groups && usable.iter().any(|s| !s.specializations.is_empty());
            let broken = usable.len() > 1 && (special || usable.iter().any(|s| s.learned != rating));
            let mut categories: Vec<&str> = members.iter().map(|s| &*s.category).collect();
            categories.sort();
            categories.dedup();
            let disabled = usable.is_empty()
                || self.has("SkillGroupDisable", name)
                || categories.iter().any(|c| self.has("SkillGroupCategoryDisable", c));
            let max = if self.ch.created() { self.set.max_skill } else { self.set.max_skill_create };
            let raise = (!broken && !disabled && rating < max).then(|| {
                let (cost, unit) = self.step(rating, "karmanewskillgroup", "karmaimproveskillgroup");
                let mut kinds = vec![("SkillGroupKarmaCost", name)];
                kinds.extend(categories.iter().map(|c| ("SkillGroupCategoryKarmaCost", *c)));
                self.adjust(cost, unit, rating + 1, &kinds)
            });
            SkillGroup { guid: g.text("id").to_string(), name: name.to_string(), rating, broken, raise }
        };
        saved.into_iter().flat_map(|s| s.named("group")).map(group).collect()
    }

    pub(crate) fn spell_cost(&self, category: &str) -> i32 {
        self.adjust(self.set.karma("karmaspell"), 0, 0, &[("NewSpellKarmaCost", category)]).max(0)
    }

    pub(crate) fn complex_form_cost(&self) -> i32 {
        self.adjust(self.set.karma("karmanewcomplexform"), 0, 0, &[("NewComplexFormKarmaCost", "-")]).max(0)
    }
}
