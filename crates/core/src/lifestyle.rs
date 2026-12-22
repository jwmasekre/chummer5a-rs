//! What a lifestyle costs.

use std::collections::BTreeMap;

use rust_decimal::Decimal;

use crate::bonus::Context;
use crate::dom::Element;
use crate::engine::{By, Engine, Sheet};
use crate::improvement::Improvement;

/// The weeks in a month, the way Chummer counts them.
const WEEKS: Decimal = Decimal::from_parts(434_812, 0, 0, false, 5);

fn percent(v: Decimal) -> Decimal {
    Decimal::ONE + v / Decimal::ONE_HUNDRED
}

fn qualities(l: &Element) -> impl Iterator<Item = &Element> {
    let all = l.child("lifestylequalities").into_iter().flat_map(Element::children);
    all.filter(|q| q.text("lifestylequalitysource") != "BuiltIn")
}

impl Engine<'_> {
    /// All the months of a lifestyle that are paid for.
    pub(crate) fn lifestyle(&self, l: &Element, sheet: &Sheet) -> Decimal {
        self.lifestyle_month(l, sheet, true) * Decimal::from(l.int("months"))
    }

    /// One month (or week, or day). Some improvements only help once.
    pub(crate) fn lifestyle_month(&self, l: &Element, sheet: &Sheet, once: bool) -> Decimal {
        let ctx = Context { ch: self.ch, sheet, catalog: self.cat };
        let paid = |q: &Element| !q.flag("free") && !(q.flag("uselpcost") && l.flag("allowbonuslp"));
        let cost = |q: &Element| match q.flag("free") {
            true => Decimal::ZERO,
            false => ctx.value(q.text("cost"), 0, &[]).unwrap_or_default(),
        };
        let times = |q: &Element, field: &str| if paid(q) { percent(q.dec(field)) } else { Decimal::ONE };
        let outing = |q: &Element| q.text("lifestylequalitytype") == "Entertainment";
        let contract = |q: &Element| q.text("lifestylequalitytype") == "Contracts";
        let asset = |q: &Element| q.text("category").contains("Asset");

        let base = l.dec("cost");
        let mut total = Decimal::ZERO;
        if !l.flag("trustfund") {
            total = base * qualities(l).map(|q| times(q, "basemultiplier")).product::<Decimal>();
            let (area, comforts, security) = (l.dec("area"), l.dec("comforts"), l.dec("security"));
            total *= Decimal::ONE + (area + comforts + security) / Decimal::TEN;
            total += area * l.dec("costforarea").max(l.dec("costforearea"))
                + comforts * l.dec("costforcomforts")
                + security * l.dec("costforsecurity");
            for part in [true, false] {
                let some = || {
                    qualities(l).filter(|q| match part {
                        true => outing(q) && asset(q),
                        false => !outing(q) && !contract(q),
                    })
                };
                total *= some().map(|q| times(q, "multiplier")).product::<Decimal>();
                total += some().map(cost).sum::<Decimal>();
            }
            let mates = l.dec("roommates");
            total = (total * (Decimal::ONE + mates / Decimal::TEN)).max(Decimal::ZERO);
            if l.flag("splitcostwithroommates") {
                total /= mates + Decimal::ONE;
            }
        }

        let (mut dependents, mut metatype, mut other) = (Decimal::ZERO, Decimal::ZERO, Decimal::ONE);
        for i in self.lifestyle_improvements(l, sheet, once) {
            let dependent = self.ch.items("qualities", "quality").any(|q| {
                q.text("name").contains("Dependent") && q.text("guid").eq_ignore_ascii_case(&i.source_name)
            });
            match i.source.as_str() {
                "Quality" if dependent => dependents += i.value,
                "Heritage" | "Metatype" | "Metavariant" => metatype += i.value,
                _ => other *= percent(i.value),
            }
        }
        total *= percent(dependents) * percent(metatype) * other;

        let service = |q: &&Element| outing(q) && !asset(q);
        total *= qualities(l).filter(service).map(|q| times(q, "multiplier")).product::<Decimal>();
        total += qualities(l).filter(service).map(cost).sum::<Decimal>();
        let more: Decimal = qualities(l).filter(service).map(|q| times(q, "basemultiplier")).product();
        if more != Decimal::ONE {
            total += base * more;
        }
        if !l.text("percentage").is_empty() {
            total *= l.dec("percentage") / Decimal::ONE_HUNDRED;
        }
        let contracts: Decimal = qualities(l).filter(|q| contract(q)).map(cost).sum();
        total
            + match l.text("increment") {
                "Day" => contracts / (WEEKS * Decimal::from(7)),
                "Week" => contracts / WEEKS,
                _ => contracts,
            }
    }

    fn lifestyle_improvements(&self, l: &Element, sheet: &Sheet, once: bool) -> Vec<&Improvement> {
        let base = l.text("baselifestyle");
        let kind = |i: &Improvement| {
            i.kind == "LifestyleCost" || (i.kind == "BasicLifestyleCost" && l.text("type") == "Standard")
        };
        let mut out: Vec<&Improvement> = Vec::new();
        for k in ["LifestyleCost", "BasicLifestyleCost"] {
            let all = self.used(k, "", By::Value).1;
            out.extend(all.into_iter().filter(|i| kind(i) && (i.improved.is_empty() || i.improved == base)));
        }
        if !once {
            return out;
        }
        // Those that help once go to the most expensive lifestyles.
        for about in ["", base] {
            let mut groups: BTreeMap<&str, Vec<&Improvement>> = BTreeMap::new();
            let fits = |i: &&Improvement| kind(i) && i.condition == "once" && i.improved == about;
            self.imps.iter().filter(fits).for_each(|i| groups.entry(&i.unique).or_default().push(i));
            if groups.is_empty() {
                continue;
            }
            let mut all: Vec<&Element> = self.ch.items("lifestyles", "lifestyle").collect();
            all.retain(|x| about.is_empty() || x.text("baselifestyle") == base);
            let price = |x: &&Element| {
                self.lifestyle_month(x, sheet, false)
                    * match x.text("increment") {
                        "Day" => WEEKS / Decimal::from(7),
                        "Week" => WEEKS,
                        _ => Decimal::ONE,
                    }
            };
            all.sort_by_key(|x| std::cmp::Reverse(price(x)));
            let Some(place) = all.iter().position(|x| x.text("guid") == l.text("guid")) else { continue };
            for mut g in groups.into_values() {
                g.sort_by_key(|i| i.value);
                out.extend(g.get(place).copied());
            }
        }
        out
    }
}
