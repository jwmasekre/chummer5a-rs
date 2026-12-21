//! Improvements: the modifiers that qualities, ware, gear, powers and so on
//! give a character, and the rules for which of them stack.

use rust_decimal::Decimal;

use crate::dom::Element;

#[derive(Debug, Clone, PartialEq)]
pub struct Improvement {
    /// What it changes, such as `Attribute` or `SkillGroup`.
    pub kind: String,
    /// What kind of thing gave it, such as `Quality` or `Bioware`.
    pub source: String,
    /// The guid of the thing that gave it (sometimes a name).
    pub source_name: String,
    /// Which attribute, skill and so on it changes.
    pub improved: String,
    /// Improvements with the same unique name do not stack.
    pub unique: String,
    pub target: String,
    pub exclude: String,
    pub condition: String,
    pub value: Decimal,
    pub augmented: Decimal,
    pub min: i32,
    pub max: i32,
    pub augmented_max: i32,
    pub rating: i32,
    pub custom: bool,
    pub add_to_rating: bool,
    pub enabled: bool,
}

impl Improvement {
    pub fn from_element(e: &Element) -> Improvement {
        let s = |n: &str| e.text(n).to_string();
        Improvement {
            kind: s("improvementttype"),
            source: s("improvementsource"),
            source_name: s("sourcename"),
            improved: s("improvedname"),
            unique: s("unique"),
            target: s("target"),
            exclude: s("exclude"),
            condition: s("condition"),
            value: e.dec("val"),
            augmented: e.dec("aug"),
            min: e.int("min"),
            max: e.int("max"),
            augmented_max: e.int("augmax"),
            rating: e.int("rating"),
            custom: e.flag("custom"),
            add_to_rating: e.flag("addtorating") || e.int("addtorating") > 0,
            enabled: e.text("enabled").is_empty() || e.flag("enabled") || e.int("enabled") > 0,
        }
    }

    /// Applies without anyone having to decide: no condition, or one that
    /// only asks whether the character is in play yet.
    pub fn unconditional(&self, created: bool) -> bool {
        match self.condition.as_str() {
            "" => true,
            "career" | "/character/created" => created,
            "create" | "/character/created = false" => !created,
            _ => false,
        }
    }
}

/// Adds up improvements of one kind, following the stacking rules:
/// * without a unique name, everything counts;
/// * with one, only the highest of each unique name counts;
/// * `precedence0`: the highest of these (plus all `precedence-1`) replaces
///   everything else if it is better;
/// * `precedence1`: the sum of these does.
///
/// Improvements the player made by hand (`custom`) are added on top.
/// Returns the total and the improvements that went into it.
pub fn stack<'a>(
    list: &[&'a Improvement],
    value: impl Fn(&Improvement) -> Decimal,
) -> (Decimal, Vec<&'a Improvement>) {
    let mut total = Decimal::ZERO;
    let mut used = Vec::new();
    for custom in [false, true] {
        let mut names: Vec<&str> = Vec::new();
        for i in list.iter().filter(|i| i.custom == custom) {
            if !names.contains(&i.improved.as_str()) {
                names.push(&i.improved);
            }
        }
        for name in names {
            let group: Vec<&'a Improvement> =
                list.iter().filter(|i| i.custom == custom && i.improved == name).copied().collect();
            let (v, u) = stack_one(&group, !custom, &value);
            total += v;
            used.extend(u);
        }
    }
    (total, used)
}

fn stack_one<'a>(
    group: &[&'a Improvement],
    precedence: bool,
    value: &impl Fn(&Improvement) -> Decimal,
) -> (Decimal, Vec<&'a Improvement>) {
    let plain: Vec<&'a Improvement> = group.iter().filter(|i| i.unique.is_empty()).copied().collect();
    let sum = |l: &[&'a Improvement]| l.iter().map(|i| value(i)).sum::<Decimal>();
    let of = |u: &str| -> Vec<&'a Improvement> { group.iter().filter(|i| i.unique == u).copied().collect() };
    // the first one wins a tie, as in Chummer
    let highest = |l: Vec<&'a Improvement>| {
        l.into_iter().reduce(|best, i| if value(i) > value(best) { i } else { best })
    };

    let base = sum(&plain);
    if precedence {
        let replacement = if !of("precedence0").is_empty() {
            let mut r: Vec<_> = highest(of("precedence0")).into_iter().collect();
            r.extend(of("precedence-1"));
            Some(r)
        } else if !of("precedence1").is_empty() {
            let mut r = of("precedence1");
            r.extend(of("precedence-1"));
            Some(r)
        } else {
            None
        };
        if let Some(r) = replacement {
            let v = sum(&r);
            return if v > base { (v, r) } else { (base, plain) };
        }
    }

    let mut uniques: Vec<&str> = Vec::new();
    for i in group.iter().filter(|i| !i.unique.is_empty()) {
        if !uniques.contains(&i.unique.as_str()) {
            uniques.push(&i.unique);
        }
    }
    let mut used = plain;
    used.extend(uniques.into_iter().filter_map(|u| highest(of(u))));
    (sum(&used), used)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn imp(name: &str, unique: &str, val: i32) -> Improvement {
        let mut e = Element::new("improvement");
        e.set("improvedname", name);
        e.set("unique", unique);
        e.set("val", val);
        Improvement::from_element(&e)
    }

    fn total(l: &[Improvement]) -> i32 {
        let refs: Vec<_> = l.iter().collect();
        crate::num::round_away(stack(&refs, |i| i.value).0)
    }

    #[test]
    fn plain_improvements_add_up() {
        assert_eq!(total(&[imp("", "", 2), imp("", "", 3), imp("BOD", "", -1)]), 4);
    }

    #[test]
    fn a_unique_name_counts_once() {
        assert_eq!(total(&[imp("", "smartlink", 1), imp("", "smartlink", 2), imp("", "", 1)]), 3);
    }

    #[test]
    fn precedence_replaces_if_better() {
        assert_eq!(total(&[imp("", "precedence0", 3), imp("", "precedence0", 2), imp("", "", 1)]), 3);
        assert_eq!(total(&[imp("", "precedence0", 3), imp("", "", 5)]), 5);
        assert_eq!(total(&[imp("", "precedence0", 3), imp("", "precedence-1", -1)]), 2);
        assert_eq!(total(&[imp("", "precedence1", 2), imp("", "precedence1", 2), imp("", "", 3)]), 4);
    }

    #[test]
    fn custom_ones_are_added_on_top() {
        let mut c = imp("", "", 1);
        c.custom = true;
        assert_eq!(total(&[imp("", "precedence0", 3), c]), 4);
    }

    #[test]
    fn career_conditions_follow_the_character() {
        let mut i = imp("", "", 1);
        i.condition = "career".into();
        assert!(i.unconditional(true) && !i.unconditional(false));
        i.condition = "Must be visible".into();
        assert!(!i.unconditional(true));
    }
}
