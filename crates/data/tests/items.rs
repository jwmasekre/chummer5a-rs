//! Makes the items of Chummer's test characters again and compares.

use std::collections::BTreeMap;

use chummer_core::advance::Advance;
use chummer_core::bonus::{create, Context, Source};
use chummer_core::catalog::Catalog;
use chummer_core::character::{Character, Currency};
use chummer_core::dom::{Element, Node};
use chummer_core::items::{at_mut, find, inside, Builder, Kind, Make, INSIDE};
use chummer_core::settings::Settings;
use chummer_core::shop::Rules;
use rust_decimal::Decimal;

mod common;
use common::each;

/// Every item of a character with the items around it, innermost first.
fn all(ch: &Character) -> Vec<(&Element, Vec<&Element>)> {
    fn walk<'c>(e: &'c Element, around: &[&'c Element], out: &mut Vec<(&'c Element, Vec<&'c Element>)>) {
        out.push((e, around.to_vec()));
        let mut inner = vec![e];
        inner.extend(around);
        inside(e).for_each(|c| walk(c, &inner, out));
    }
    let mut out = Vec::new();
    let sections = [
        ("gears", "gear"),
        ("armors", "armor"),
        ("weapons", "weapon"),
        ("cyberwares", "cyberware"),
        ("vehicles", "vehicle"),
    ];
    for (s, i) in sections {
        ch.items(s, i).for_each(|e| walk(e, &[], &mut out));
    }
    out
}

fn id(e: &Element) -> &str {
    if e.text("sourceid").is_empty() {
        e.text("id")
    } else {
        e.text("sourceid")
    }
}

fn facts(i: &Element) -> String {
    let kind = i.text("improvementttype");
    let n = |f: &str| i.dec(f).normalize();
    if kind == "LimitModifier" {
        // The name is a new guid each time. Older versions gave these the
        // item's name as unique name, and kept the condition elsewhere.
        return format!("{kind} val={} if={}{}", n("val"), i.text("condition"), i.text("exclude"));
    }
    format!(
        "{kind} {:?} unique={} val={} min={} max={} aug={} augmax={} if={} not={} rating={}",
        i.text("improvedname"),
        i.text("unique"),
        n("val"),
        n("min"),
        n("max"),
        n("aug"),
        n("augmax"),
        i.text("condition"),
        i.text("exclude"),
        i.flag("addtorating") || i.int("addtorating") > 0,
    )
}

#[test]
fn bonuses_become_the_same_improvements() {
    let (mut checked, mut wrong) = (0, Vec::new());
    each(|name, ch, sheet, _, catalog| {
        let ctx = Context { ch, sheet, catalog };
        for (e, _) in all(ch) {
            let guid = e.text("guid");
            for (field, suffix) in [("bonus", ""), ("pairbonus", "Pair")] {
                let source = format!("{guid}{suffix}");
                let mut theirs: Vec<String> = ch
                    .items("improvements", "improvement")
                    .filter(|i| i.text("sourcename") == source)
                    .map(facts)
                    .collect();
                // The unique name is an attribute that gear does not keep.
                let data = Kind::of(e).map(|k| k.list()).and_then(|(d, l)| catalog.by_id(d, l, id(e)));
                let mut bonus = e.child(field).cloned();
                if let (Some(b), Some(d)) = (&mut bonus, data.and_then(|d| d.child(field))) {
                    b.attrs = d.attrs.clone();
                }
                let Some(b) = bonus.filter(|_| !theirs.is_empty()) else {
                    continue;
                };
                let from = Source {
                    kind: Kind::of(e).unwrap().source(),
                    name: &source,
                    label: e.text("name"),
                    rating: e.int("rating"),
                    choice: e.text("extra"),
                };
                let made = create(ctx, &b, &from);
                let mut ours: Vec<String> = made.improvements.iter().map(facts).collect();
                ours.sort();
                theirs.sort();
                checked += 1;
                // An empty text, which older versions let through; a focus
                // whose power has to be chosen; one bonded twice; and
                // Adapsin, whose bonus was of another kind back then.
                let known = ["Autosoft", "Qi Focus", "Weapon Focus", "Adapsin"];
                if ours != theirs && !known.iter().any(|k| e.text("name").ends_with(k)) {
                    wrong.push(format!(
                        "{name}: {}\n  {theirs:?}\n  {ours:?} {:?}",
                        e.text("name"),
                        made.missing
                    ));
                }
            }
        }
    });
    assert!(wrong.is_empty(), "{} of {checked} differ:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn items_are_written_the_same() {
    let mut diff: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let (mut checked, mut unknown) = (0, 0);
    each(|name, ch, sheet, _, catalog| {
        let ctx = Context { ch, sheet, catalog };
        for (e, around) in all(ch) {
            let kind = Kind::of(e).unwrap();
            let (doc, list) = kind.list();
            let Some(data) = catalog.by_id(doc, list, id(e)) else {
                unknown += 1;
                continue;
            };
            let included = around.last().filter(|_| e.flag("included")).map_or("", |v| v.text("guid"));
            let make = Make {
                rating: e.int("rating"),
                qty: e.dec("qty"),
                grade: e.text("grade"),
                choice: e.text("extra"),
                side: e.text("location"),
                price: e.text("cost").parse().ok(),
                mount: e.text("mount"),
                extra_mount: e.text("extramount"),
                from: if e.text("parentid").is_empty() { included } else { e.text("parentid") },
                ..Make::default()
            };
            // Weapons are on a mount, not part of it.
            let parent = around.first().copied().filter(|p| kind != Kind::Weapon || p.name == "weapon");
            let ours = Builder::new(ctx).build(kind, data, &make, parent);
            checked += 1;
            if e.text("name") == "Unarmed Attack" {
                continue; // not bought: every character has it
            }
            for f in e.children() {
                let (a, b) = (f.own_text().trim(), ours.text(&f.name).trim());
                let number = a.parse::<f64>().ok().is_some_and(|x| b.parse::<f64>().ok() == Some(x));
                if a != b && !number {
                    let key = format!("{}/{}", e.name, f.name);
                    diff.entry(key).or_default().push(format!("{name} {}: {a:?} {b:?}", e.text("name")));
                }
            }
        }
    });
    assert!(checked > 1900, "{checked} compared, {unknown} no longer in the data");
    // What players change afterwards, what is new each time, and what the
    // game data has changed since these characters were saved.
    let expected = |field: &str, n: usize| {
        let field = field.split_once('/').unwrap().1;
        let always = "guid sourceid id weaponguid location equipped notes active bonded armorname gearname \
            vehiclename ammoname equuipped markup forcedvalue prototypetranshuman minrating maxrating capacity armorcapacity blocksmounts firingmode \
            damage page overclocked rating";
        let revised =
            "avail cost category extra name programlimit subsystems devicerating accuracy allowaccessory \
            accel offroadaccel ammo ap mode mount rc reach requireammo sizecategory spec spec2";
        always.split_whitespace().any(|f| f == field)
            || n <= 25 && revised.split_whitespace().any(|f| f == field)
    };
    let odd: Vec<_> = diff.iter().filter(|(k, v)| !expected(k, v.len())).collect();
    assert!(odd.is_empty(), "{odd:#?}");
}

fn rules<'a>(settings: &'a Settings, catalog: &'a Catalog) -> Rules<'a> {
    Rules::new(settings, catalog)
}

/// What the log says was paid is what the item costs.
#[test]
fn prices_match_what_was_paid() {
    let (mut checked, mut wrong) = (0, Vec::new());
    each(|name, ch, sheet, settings, catalog| {
        for x in ch.items("expenses", "expense") {
            let Some(u) = x.child("undo") else { continue };
            let object = u.text("objectid");
            let Some(path) = find(ch, object) else {
                continue;
            };
            // As it was when it was bought: the same number of them, and
            // nothing in it but what it came with.
            let mut then = ch.clone();
            let e = at_mut(&mut then, &path).unwrap();
            if e.name == "gear" {
                e.set("qty", u.dec("qty"));
            }
            for l in INSIDE {
                if let Some(l) = e.child_mut(l) {
                    l.nodes.retain(|n| matches!(n, Node::Element(c) if c.flag("included") || c.text("parentid") == object));
                }
            }
            let price = rules(settings, catalog).price(&then, sheet, object).unwrap();
            checked += 1;
            let paid = -x.dec("amount");
            // Soma's player has added 20% to what they bought in play.
            let markup = if name.starts_with("Soma") { Decimal::new(12, 1) } else { Decimal::ONE };
            // 19% this once.
            let psyche = x.text("reason").ends_with("Psyche") && paid == Decimal::from(714);
            if price != paid && price * markup != paid && !psyche {
                wrong.push(format!("{name}: {} {paid}, we say {price}", x.text("reason")));
            }
        }
    });
    assert!(wrong.is_empty(), "{} of {checked} differ:\n{}", wrong.len(), wrong.join("\n"));
}

/// Pair bonuses and essence losses, worked out again, are those in the file.
#[test]
fn nothing_changes_without_a_reason() {
    let mut wrong = Vec::new();
    each(|name, ch, _, settings, catalog| {
        let mut again = ch.clone();
        rules(settings, catalog).refresh(&mut again);
        let of = |ch: &Character| {
            let l = ch.items("improvements", "improvement");
            let mut l: Vec<String> =
                l.map(|i| format!("{} {}", i.text("improvementsource"), facts(i))).collect();
            l.sort();
            l
        };
        let (a, b) = (of(ch), of(&again));
        // This one was last opened by an older version, which did not work
        // out the loss for a Depth it does not have.
        let known = |x: &String| name == "Draught" && x.contains("\"DEP\"");
        if a != b && !b.iter().any(known) {
            let gone: Vec<_> = a.iter().filter(|x| !b.contains(x)).collect();
            let new: Vec<_> = b.iter().filter(|x| !a.contains(x)).collect();
            wrong.push(format!("{name}: {} -> {}\n  gone {gone:?}\n  new {new:?}", a.len(), b.len()));
        }
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Taking an entry of the log back and buying the same again costs the same.
#[test]
fn karma_can_be_taken_back_and_spent_again() {
    let mut seen = Vec::new();
    each(|name, ch, _, settings, catalog| {
        let rules = rules(settings, catalog);
        for x in ch.items("expenses", "expense").filter(|x| x.text("type") == "Karma") {
            let object = x.child("undo").map_or("", |u| u.text("objectid"));
            let mut back = ch.clone();
            if object.is_empty() || rules.undo(&mut back, x.text("guid")).is_err() {
                continue;
            }
            // Old files name the group instead of giving its guid.
            let mut groups = ch.root.child("newskills").and_then(|s| s.child("groups")).unwrap().children();
            let Some(group) = groups.find(|g| [g.text("id"), g.text("name")].contains(&object)) else {
                continue; // for qualities and magic there is another test
            };
            let what = Advance::SkillGroup(group.text("id").into());
            assert_eq!(
                rules.advance(&mut back, &what, "").map(Decimal::from),
                Ok(-x.dec("amount")),
                "{name}"
            );
            assert_eq!(back.balance(Currency::Karma), ch.balance(Currency::Karma));
            seen.push(x.text("reason").to_string());
        }
    });
    assert_eq!(seen, ["Skill Group Engineering 0 -> 1"]);
}
