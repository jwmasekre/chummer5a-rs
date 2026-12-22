//! Qualities, initiation, adept powers and foci: what they do is compared
//! with Chummer's test characters, then they are bought and taken back.

use std::collections::BTreeMap;

use chummer_core::bonus::{create, questions, Context, Source};
use chummer_core::catalog::Catalog;
use chummer_core::character::{Character, Currency};
use chummer_core::dom::{Element, Node};
use chummer_core::engine::compute;
use chummer_core::items::{Kind, Make};
use chummer_core::settings::Settings;
use chummer_core::shop::{Order, Rules};
use chummer_core::traits::{bonded, power_levels, Lesson, Path};
use rust_decimal::Decimal;

mod common;
use common::each;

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
        return format!("{kind} val={} if={}{}", n("val"), i.text("condition"), i.text("exclude"));
    }
    // New things have a new guid each time.
    let guid =
        |t: &str| if t.len() == 36 && t.matches('-').count() == 4 { "*".into() } else { format!("{t:?}") };
    format!(
        "{kind} {} unique={} val={} min={} max={} aug={} augmax={} if={} not={} for={} rating={}",
        guid(i.text("improvedname")),
        guid(i.text("unique")),
        n("val"),
        n("min"),
        n("max"),
        n("aug"),
        n("augmax"),
        i.text("condition"),
        i.text("exclude"),
        i.text("target"),
        i.int("rating"),
    )
}

/// Answers the questions of a bonus so that it does what it does in the file.
fn answers(ctx: Context, bonus: &Element, from: &Source, theirs: &[&Element], extra: &str) -> String {
    let mut given: Vec<String> = Vec::new();
    let mut names: Vec<&str> =
        theirs.iter().flat_map(|i| [i.text("improvedname"), i.text("target")]).collect();
    // Qualities that were given have their own names.
    let given_ones = ctx.ch.items("qualities", "quality").filter(|q| names.contains(&q.text("guid")));
    let given_ones: Vec<&str> = given_ones.map(|q| q.text("name")).collect();
    names.extend(given_ones);
    loop {
        let choice = given.join("\n");
        let asked = questions(ctx, bonus, &Source { choice: &choice, ..*from });
        let Some(q) = asked.get(given.len()) else { return choice };
        let hit = names.iter().position(|n| q.options.iter().any(|o| o == n || format!("{o}Base") == **n));
        given.push(match hit {
            Some(i) => names.remove(i).trim_end_matches("Base").to_string(),
            None => match q.options.iter().find(|o| extra.split(", ").any(|e| e == **o)) {
                Some(o) => o.clone(),
                None => extra.to_string(),
            },
        });
    }
}

#[test]
fn traits_do_the_same() {
    let (mut checked, mut wrong) = (BTreeMap::<&str, i32>::new(), Vec::new());
    each(|name, ch, sheet, settings, catalog| {
        let ctx = Context { ch, sheet, catalog };
        for (list, item, doc, data_list, kind) in [
            ("qualities", "quality", "qualities", "qualities", "Quality"),
            ("powers", "power", "powers", "powers", "Power"),
            ("metamagics", "metamagic", "metamagic", "metamagics", "Metamagic"),
            ("metamagics", "metamagic", "echoes", "echoes", "Echo"),
            ("critterpowers", "critterpower", "critterpowers", "powers", "CritterPower"),
        ] {
            for e in ch.items(list, item) {
                let guid = e.text("guid");
                let theirs: Vec<&Element> = ch
                    .items("improvements", "improvement")
                    .filter(|i| i.text("sourcename") == guid && i.text("improvementsource") == kind)
                    .collect();
                let data = catalog.by_id(doc, data_list, id(e));
                let data = data.or_else(|| catalog.by_name(doc, data_list, e.text("name")));
                // What it did when the file was saved: the game data has changed.
                let data = data.and_then(|d| d.child("bonus"));
                let mut b = e.child("bonus").filter(|b| b.children().next().is_some()).or(data).cloned();
                if let (Some(b), Some(d)) = (&mut b, data) {
                    b.attrs = d.attrs.clone();
                }
                let Some(mut b) = b.filter(|_| !theirs.is_empty()) else { continue };
                // It was spelled differently once.
                for n in b.children_mut().filter(|n| n.name == "metageneticlimit") {
                    n.name = "metageniclimit".into();
                }
                let rating = match kind {
                    "Power" => power_levels(ch, sheet, settings, e).total(),
                    "Metamagic" => ch.root.int("initiategrade"),
                    "Echo" => ch.root.int("submersiongrade"),
                    _ => 1,
                };
                let from = Source { kind, name: guid, label: e.text("name"), rating, choice: "" };
                let choice = answers(ctx, &b, &from, &theirs, e.text("extra"));
                let made = create(ctx, &b, &Source { choice: &choice, ..from });
                let mut ours: Vec<String> =
                    made.improvements.iter().filter(|i| i.text("sourcename") == guid).map(facts).collect();
                // The first of its kind may do more.
                if let Some(b) = e.child("firstlevelbonus").filter(|_| ours.len() < theirs.len()) {
                    let made = create(ctx, b, &Source { choice: "", ..from });
                    ours.extend(made.improvements.iter().map(facts));
                }
                let mut theirs: Vec<String> = theirs.into_iter().map(facts).collect();
                ours.sort();
                theirs.sort();
                *checked.entry(kind).or_default() += 1;
                // This one was made when these did other things; one may have
                // been given an empty text, one names what it is for elsewhere.
                let known = name == "Davis Jones" || ["Wanted", "Master Archer"].contains(&e.text("name"));
                if ours != theirs && !known {
                    let only = |a: &[String], b: &[String]| {
                        a.iter().filter(|x| !b.contains(x)).cloned().collect::<Vec<_>>().join("\n    ")
                    };
                    wrong.push(format!(
                        "{name}: {}\n  - {}\n  + {}\n  {:?}",
                        e.text("name"),
                        only(&theirs, &ours),
                        only(&ours, &theirs),
                        made.missing
                    ));
                }
            }
        }
    });
    assert!(wrong.is_empty(), "{} of {checked:?} differ:\n{}", wrong.len(), wrong.join("\n"));
}

/// Everything in the game data that does something does all of it.
#[test]
fn nothing_is_left_out() {
    let root = common::root();
    let catalog = chummer_data::load_catalog(&root.join("Chummer/data")).unwrap();
    let ch = chummer_data::load_character(&root.join("Chummer.Tests/TestFiles/Munin_Career.chum5")).unwrap();
    let settings = chummer_core::settings::Settings::default();
    let sheet = chummer_core::engine::compute(&ch, &settings, &catalog);
    let ctx = Context { ch: &ch, sheet: &sheet, catalog: &catalog };
    let mut out = BTreeMap::<String, Vec<String>>::new();
    for (doc, list) in [
        ("qualities", "qualities"),
        ("powers", "powers"),
        ("powers", "enhancements"),
        ("metamagic", "metamagics"),
        ("metamagic", "arts"),
        ("echoes", "echoes"),
        ("critterpowers", "powers"),
        ("mentors", "mentors"),
        ("paragons", "mentors"),
    ] {
        for d in catalog.list(doc, list) {
            let fields = ["bonus", "firstlevelbonus", "naturalweapons"];
            let own = fields.iter().filter_map(|f| d.child(f));
            let gifts =
                d.child("choices").into_iter().flat_map(Element::children).filter_map(|c| c.child("bonus"));
            for b in own.chain(gifts) {
                let label = d.text("name");
                let mut from = Source { kind: "Quality", name: "x", label, rating: 1, choice: "" };
                // The first of everything there is to choose.
                let mut choice = String::new();
                loop {
                    let asked = questions(ctx, b, &Source { choice: &choice, ..from });
                    let given = if choice.is_empty() { 0 } else { choice.split('\n').count() };
                    let Some(q) = asked.get(given) else { break };
                    let a = q.options.first().map_or("x", |o| o.as_str());
                    choice = if given == 0 { a.into() } else { format!("{choice}\n{a}") };
                }
                from.choice = &choice;
                for m in create(ctx, b, &from).missing {
                    let what = m.split_once(": ").map_or(&*m, |m| m.1).to_string();
                    out.entry(what).or_default().push(format!("{list}/{label}"));
                }
            }
        }
    }
    let out: Vec<String> = out.into_iter().map(|(what, of)| format!("{what}: {}", of.join(", "))).collect();
    let known = [
        // Not in Chummer's data, and what Chummer does not know either.
        "Mass Sight Removal is not in the game data: qualities/Free Insect Spirit: Burster Firefly",
        "“astralreputation”: qualities/Conjuring Geas",
        "“defensetest”: qualities/Cyclopean Eye",
        "“uneducated”: powers/Uneducated",
        // To do.
        "“selectexpertise”: qualities/Inspired",
        "“selectinherentaiprogram”: qualities/Inherent Program",
    ];
    let new: Vec<_> = out.iter().filter(|o| !known.contains(&&***o)).collect();
    assert!(new.is_empty() && out.len() == known.len(), "{out:#?}");
}

const DAY: &str = "2080-05-01T20:00:00";

/// Answers so that things come out with this `extra`.
fn answer(rules: &Rules, ch: &Character, data: &Element, kind: &str, extra: &str) -> String {
    let mut given: Vec<String> = Vec::new();
    loop {
        let choice = given.join("\n");
        let asked = rules.questions(ch, data, kind, &choice);
        let Some(q) = asked.get(given.len()) else { return choice };
        let fits = |o: &&String| **o == extra || extra.split(", ").any(|e| e == **o);
        given.push(match q.options.iter().find(fits) {
            Some(o) => o.clone(),
            None if q.free => {
                if extra.is_empty() {
                    "x".into()
                } else {
                    extra.into()
                }
            }
            None => q.options[0].clone(),
        });
    }
}

fn improvements(ch: &Character, of: &str) -> Vec<String> {
    let all = ch.items("improvements", "improvement").filter(|i| i.text("sourcename") == of);
    let mut all: Vec<String> = all.map(|i| format!("{} {}", i.text("improvementsource"), facts(i))).collect();
    all.sort();
    all
}

/// Takes away every quality and adept power and gives it back: the same is
/// written, and it does the same.
#[test]
fn traits_are_written_the_same() {
    let (mut checked, mut wrong) = (0, Vec::new());
    each(|name, ch, _, settings, catalog| {
        let rules = Rules { lenient: true, ..Rules::new(settings, catalog) };
        let mut ch = ch.clone();
        ch.root.set("created", "True");
        let qualities: Vec<Element> = ch.items("qualities", "quality").cloned().collect();
        let powers: Vec<Element> = ch.items("powers", "power").cloned().collect();
        for (e, kind) in qualities.iter().map(|q| (q, "Quality")).chain(powers.iter().map(|p| (p, "Power"))) {
            let (doc, guid) = (if kind == "Quality" { "qualities" } else { "powers" }, e.text("guid"));
            let Some(data) = catalog.by_id(doc, doc, id(e)) else { continue };
            let mut back = ch.clone();
            let extra = e.text("extra");
            let new = if kind == "Quality" {
                if rules.remove_quality(&mut back, guid, true, DAY).is_err() {
                    continue;
                }
                assert!(improvements(&back, guid).is_empty());
                let choice = answer(&rules, &back, data, kind, extra);
                rules.add_quality(&mut back, data, &choice, false, DAY)
            } else {
                rules.set_power(&mut back, guid, 0).unwrap();
                if back.items("powers", "power").any(|p| p.text("guid") == guid) {
                    continue; // has free levels
                }
                let choice = answer(&rules, &back, data, kind, extra);
                rules.add_power(&mut back, data, &choice, e.int("rating"))
            };
            let new = match new {
                Ok(r) => r.guid,
                Err(why) => {
                    if !why.contains("karma") {
                        wrong.push(format!("{name}: {}: {why}", e.text("name")));
                    }
                    continue;
                }
            };
            checked += 1;
            let again = back.items(doc, if kind == "Quality" { "quality" } else { "power" });
            let again = again.into_iter().find(|q| q.text("guid") == new).unwrap();
            for f in e.children() {
                let (a, b) = (f.own_text().trim(), again.text(&f.name).trim());
                let number = a.parse::<f64>().ok().is_some_and(|x| b.parse::<f64>().ok() == Some(x));
                // These are the player's, are new, or were changed in the data.
                let skip =
                    "guid id sourceid notes notesColor source page discounted weaponguid sourcename free \
                    contributetobp doublecareer metagenetic implemented bp action adeptway maxlevel";
                // Two were renamed, one saved before there was "mutant"; and
                // powers at 0, a skill not chosen and a quality of a
                // metatype cannot be had like that again.
                let known = ["name", "mutant", "contributetolimit"].contains(&&*f.name)
                    || f.name == "rating" && a == "0"
                    || a.is_empty() && e.text("name") == "Enthralling Performance"
                    || a == "MetatypeRemovable";
                let marked = f.name == "extra" && a.is_empty() && b == "x";
                if a != b && !number && !marked && !known && !skip.split_whitespace().any(|s| s == f.name) {
                    wrong.push(format!("{name}: {}/{}: {a:?} {b:?}", e.text("name"), f.name));
                }
            }
        }
    });
    assert!(checked > 250, "{checked}");
    assert!(wrong.is_empty(), "{} of {checked}:\n{}", wrong.len(), wrong.join("\n"));
}

/// What the log says was paid is what it costs to have it again.
#[test]
fn karma_paid_is_karma_asked() {
    let mut seen = Vec::new();
    each(|name, ch, _, settings, catalog| {
        let rules = Rules::new(settings, catalog);
        for x in ch.items("expenses", "expense").filter(|x| x.text("type") == "Karma") {
            let Some(u) = x.child("undo") else { continue };
            let object = u.text("objectid");
            let mut back = ch.clone();
            let cost = match u.text("karmatype") {
                "AddQuality" => {
                    let q = ch.items("qualities", "quality").find(|q| q.text("guid") == object);
                    let Some(q) = q.cloned() else { continue };
                    rules.undo(&mut back, x.text("guid")).unwrap();
                    let data = catalog.by_name("qualities", "qualities", q.text("name")).unwrap();
                    let choice = answer(&rules, &back, data, "Quality", q.text("extra"));
                    rules.add_quality(&mut back, data, &choice, false, DAY).unwrap().cost
                }
                "ImproveInitiateGrade" => {
                    let g =
                        ch.items("initiationgrades", "initiationgrade").find(|g| g.text("guid") == object);
                    let Some(g) = g else { continue };
                    let submersion = g.flag("res");
                    let learned = |e: &&Element| e.int("grade") == g.int("grade");
                    let mut what: Vec<&Element> =
                        ch.items("metamagics", "metamagic").filter(learned).collect();
                    what.extend(ch.items("arts", "art").filter(learned));
                    if !what.is_empty() {
                        assert!(rules.undo(&mut back, x.text("guid")).is_err(), "{name}");
                    }
                    what.iter().for_each(|m| rules.unlearn(&mut back, m.text("guid")).unwrap());
                    let before = improvement_kinds(&back);
                    rules.undo(&mut back, x.text("guid")).unwrap();
                    assert!(improvement_kinds(&back) != before);
                    let way = Path {
                        submersion,
                        group: g.flag("group"),
                        ordeal: g.flag("ordeal"),
                        schooling: g.flag("schooling"),
                    };
                    let cost = rules.initiate(&mut back, way, DAY).unwrap();
                    assert_eq!(improvement_kinds(&back), before);
                    let lesson = if submersion { Lesson::Echo } else { Lesson::Metamagic };
                    assert_eq!(rules.lesson_cost(&back, lesson), 0, "the first is free");
                    cost.into()
                }
                _ => continue,
            };
            assert_eq!(cost, -x.dec("amount"), "{name}: {}", x.text("reason"));
            assert_eq!(back.balance(Currency::Karma), ch.balance(Currency::Karma), "{name}");
            seen.push(x.text("reason").to_string());
        }
    });
    seen.sort();
    assert_eq!(
        seen,
        [
            "Gained Positive Quality Apt Pupil",
            "Gained Positive Quality Hawk Eye",
            "Gained Positive Quality Privileged Family Name",
            "Gained Positive Quality Spirit Whisperer",
            "Initiate Grade 0 -> 1",
            "Submersion Grade 0 -> 1"
        ]
    );
}

fn improvement_kinds(ch: &Character) -> Vec<String> {
    let mut all: Vec<String> = ch.items("improvements", "improvement").map(facts).collect();
    all.sort();
    all
}

/// Someone with everything it takes, and plenty of karma.
fn adept() -> (Settings, Catalog, Character) {
    let root = common::root();
    let catalog = chummer_data::load_catalog(&root.join("Chummer/data")).unwrap();
    let file = root.join("Chummer.Tests/TestFiles/Munin_Career.chum5");
    let mut ch = chummer_data::load_character(&file).unwrap();
    ch.root.set("adept", "True");
    ch.root.set("magsplitadept", 3);
    ch.record_manual(Currency::Karma, 5000.into(), "test", DAY).unwrap();
    ch.record_manual(Currency::Nuyen, 5_000_000.into(), "test", DAY).unwrap();
    (Settings::default(), catalog, ch)
}

/// Magic that was lost with Essence stays lost, and how much of the loss
/// dates from the start is written for all three special attributes. A mystic
/// adept loses power points with it.
fn without_losses(ch: &Character) -> String {
    let mut ch = ch.clone();
    ch.root.child_or_add("improvements").nodes.retain(|n| match n {
        Node::Element(i) => !i.text("improvementsource").starts_with("EssenceLoss"),
        _ => true,
    });
    ch.root.set("magsplitadept", 3);
    ch.to_xml()
}

/// What Essence costs may be written in another place afterwards.
fn first_difference(a: &str, b: &str) -> Option<String> {
    let sorted = |t: &str| {
        // Older versions did not write this one, or as a number.
        let mut all: Vec<&str> = t.lines().filter(|l| !l.contains("<addtorating>")).collect();
        all.sort();
        all.join("\n")
    };
    let (a, b) = (&sorted(a), &sorted(b));
    let at = a.lines().zip(b.lines()).find(|(a, b)| a != b);
    at.map(|(a, b)| format!("{} / {}", a.trim(), b.trim())).or((a.len() != b.len()).then(|| "length".into()))
}

/// Every quality, power, metamagic, echo and enhancement can be had by
/// someone, and leaves nothing behind.
#[test]
fn everything_leaves_nothing_behind() {
    let (settings, catalog, mut start) = adept();
    let rules = Rules { lenient: true, ..Rules::new(&settings, &catalog) };
    start.root.set("submersiongrade", 1);
    // So that both have the same lists, empty or not.
    let lists = [
        "critterpowers",
        "metamagics",
        "arts",
        "enhancements",
        "powers",
        "mentorspirits",
        "contacts",
        "martialarts",
        "spells",
        "weapons",
        "gears",
        "cyberwares",
        "limitmodifiers",
        "newskills",
    ];
    for l in lists {
        start.root.child_or_add(l);
    }
    rules.refresh(&mut start);
    let all: Vec<(&str, &str, &str)> = vec![
        ("qualities", "qualities", "Quality"),
        ("powers", "powers", "Power"),
        ("metamagic", "metamagics", "Metamagic"),
        ("echoes", "echoes", "Echo"),
        ("metamagic", "arts", "Art"),
        ("powers", "enhancements", "Enhancement"),
    ];
    let work: Vec<(&str, &Element)> =
        all.into_iter().flat_map(|(d, l, k)| catalog.list(d, l).map(move |e| (k, e))).collect();
    let try_one = |kind: &str, d: &Element| -> Option<String> {
        let name = d.text("name");
        let mut ch = start.clone();
        let choice = answer(&rules, &ch, d, kind, "");
        let r = match kind {
            "Quality" => rules.add_quality(&mut ch, d, &choice, false, DAY),
            "Power" => rules.add_power(&mut ch, d, &choice, 1),
            "Metamagic" => rules.learn(&mut ch, Lesson::Metamagic, d, &choice, DAY),
            "Echo" => rules.learn(&mut ch, Lesson::Echo, d, &choice, DAY),
            "Art" => rules.learn(&mut ch, Lesson::Art, d, &choice, DAY),
            _ => rules.learn(&mut ch, Lesson::Enhancement, d, &choice, DAY),
        };
        let r = match r {
            Ok(r) => r,
            Err(e) => return Some(format!("{name}: {e}")),
        };
        // It survives being saved.
        let saved = ch.to_xml();
        if Character::parse(&saved).map(|c| c.to_xml()).ok().as_deref() != Some(&*saved) {
            return Some(format!("{name}: is not saved"));
        }
        let logged = ch.items("expenses", "expense").count() > start.items("expenses", "expense").count();
        let done = if logged {
            let last = ch.items("expenses", "expense").last().unwrap().text("guid").to_string();
            rules.undo(&mut ch, &last)
        } else {
            match kind {
                "Quality" => rules.remove_quality(&mut ch, &r.guid, true, DAY).map(|_| ()),
                "Power" => rules.set_power(&mut ch, &r.guid, 0),
                _ => rules.unlearn(&mut ch, &r.guid),
            }
        };
        if let Err(e) = done {
            return Some(format!("{name}: {e}"));
        }
        // This one is an adept for the sake of this test alone.
        ch.root.set("adept", "True");
        first_difference(&without_losses(&ch), &without_losses(&start)).map(|d| format!("{name}: {d}"))
    };
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
    let part = |some: &[(&str, &Element)]| -> Vec<String> {
        some.iter().filter_map(|(k, d)| try_one(k, d)).collect()
    };
    let wrong: Vec<String> = std::thread::scope(|s| {
        let all: Vec<_> = work.chunks(work.len() / threads + 1).map(|c| s.spawn(move || part(c))).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    assert!(work.len() > 1000, "{}", work.len());
    assert!(wrong.is_empty(), "{} of {}:\n{}", wrong.len(), work.len(), wrong.join("\n"));
}

/// Bonding foci costs karma and makes them work; ending it stops that.
#[test]
fn foci_are_bonded_and_let_go() {
    let (settings, catalog, mut ch) = adept();
    let rules = Rules::new(&settings, &catalog);
    rules.refresh(&mut ch);
    let sheet = |ch: &Character| compute(ch, &settings, &catalog);
    let buy = |ch: &mut Character, name: &str, choice: &str| {
        let data = catalog.by_name("gear", "gears", name).unwrap_or_else(|| panic!("no {name}"));
        let make = Make { rating: 2, choice, ..Make::default() };
        let zero = Decimal::ZERO;
        let kind = Kind::Gear;
        let order =
            Order { kind, data, make, into: "", markup: zero, discount: false, free: true, stack: false };
        let lenient = Rules { lenient: true, ..rules };
        lenient.buy(ch, &order, DAY).unwrap().guid
    };
    let already = bonded(&ch).len();
    let power = buy(&mut ch, "Power Focus", "");
    let before = (sheet(&ch).attribute("MAG").unwrap().total, ch.to_xml());
    let r = rules.bond(&mut ch, &power, "", DAY).unwrap();
    assert_eq!(r.cost, 12.into()); // force 2 x 6
    assert_eq!(bonded(&ch).len(), already + 1);
    assert!(rules.bond(&mut ch, &power, "", DAY).unwrap_err().contains("bonded already"));
    let last = ch.items("expenses", "expense").last().unwrap().text("guid").to_string();
    rules.undo(&mut ch, &last).unwrap();
    assert_eq!(first_difference(&ch.to_xml(), &before.1), None);

    // A Qi Focus gives levels of a power. Its cost and the power's effect
    // come and go with the bond.
    let qi = buy(&mut ch, "Qi Focus", "");
    let data = {
        let gear = ch.items("gears", "gear").find(|g| g.text("guid") == qi).unwrap();
        gear.clone()
    };
    let asked = rules.questions(&ch, &data, "Gear", "");
    assert_eq!(asked.len(), 1);
    assert!(asked[0].options.iter().any(|o| o == "Combat Sense"));
    let dodge = |ch: &Character| {
        let all = ch.items("improvements", "improvement");
        all.filter(|i| i.text("improvementttype") == "Dodge").map(|i| i.int("val")).sum::<i32>()
    };
    assert_eq!(dodge(&ch), 0);
    let r = rules.bond(&mut ch, &qi, "Combat Sense", DAY).unwrap();
    assert_eq!((r.cost, dodge(&ch)), (4.into(), 1), "{:?}", r.missing);
    let p = ch.items("powers", "power").find(|p| p.text("name") == "Combat Sense").unwrap();
    let levels = power_levels(&ch, &sheet(&ch), &settings, p);
    assert_eq!((levels.bought, levels.free), (0, 1));
    let guid = p.text("guid").to_string();
    rules.set_power(&mut ch, &guid, 1).unwrap();
    assert_eq!(dodge(&ch), 2);
    rules.unbond(&mut ch, &qi).unwrap();
    assert_eq!(dodge(&ch), 1, "the level that was paid for stays");
    rules.set_power(&mut ch, &guid, 0).unwrap();
    assert_eq!(dodge(&ch), 0);
    assert!(ch.items("powers", "power").all(|p| p.text("name") != "Combat Sense"));
}

/// A mentor spirit asks who it is and then what it gives.
#[test]
fn mentors_give_their_gifts() {
    let (settings, catalog, mut ch) = adept();
    let rules = Rules { lenient: true, ..Rules::new(&settings, &catalog) };
    let old: Vec<String> = ch
        .items("qualities", "quality")
        .filter(|q| q.text("name") == "Mentor Spirit")
        .map(|q| q.text("guid").to_string())
        .collect();
    for g in old {
        rules.remove_quality(&mut ch, &g, true, DAY).unwrap();
    }
    let data = catalog.by_name("qualities", "qualities", "Mentor Spirit").unwrap();
    let ask = |choice: &str| rules.questions(&ch, data, "Quality", choice);
    assert_eq!(ask("").len(), 1);
    let cat = ask("Cat");
    assert_eq!(cat.len(), 3, "one gift of each set: {cat:?}");
    let choice = format!("Cat\n{}\n{}", cat[1].options[1], cat[2].options[1]);
    assert_eq!(ask(&choice).len(), 3);
    let before = ch.balance(Currency::Karma);
    let r = rules.add_quality(&mut ch, data, &choice, false, DAY).unwrap();
    assert_eq!(before - ch.balance(Currency::Karma), r.cost);
    assert!(r.missing.is_empty(), "{:?}", r.missing);
    let mentor = ch.items("mentorspirits", "mentorspirit").next().unwrap();
    assert_eq!((mentor.text("name"), mentor.text("extrachoice1").is_empty()), ("Cat", false));
    let q = ch.items("qualities", "quality").find(|q| q.text("guid") == r.guid).unwrap();
    assert_eq!(q.text("extra"), "Cat");
    assert!(improvements(&ch, mentor.text("guid")).iter().any(|i| i.contains("\"Sneaking\"")));
    let light = ch.items("powers", "power").find(|p| p.text("name") == "Light Body").unwrap();
    assert!(power_levels(&ch, &compute(&ch, &settings, &catalog), &settings, light).free > 0);
    rules.remove_quality(&mut ch, &r.guid, true, DAY).unwrap();
    assert_eq!(ch.items("mentorspirits", "mentorspirit").count(), 0);
    assert!(ch.items("powers", "power").all(|p| p.text("name") != "Light Body"));
}

/// The rules say no when they should.
#[test]
fn limits_are_kept() {
    let (settings, catalog, mut ch) = adept();
    let rules = Rules::new(&settings, &catalog);
    let quality = |n: &str| catalog.by_name("qualities", "qualities", n).unwrap();
    // This one has a level of three.
    let tough = quality("High Pain Tolerance");
    for _ in 0..2 {
        assert_eq!(rules.add_quality(&mut ch, tough, "", false, DAY).unwrap().cost, 14.into());
    }
    assert!(rules.add_quality(&mut ch, tough, "", false, DAY).unwrap_err().contains("3 levels"));
    assert!(rules.add_quality(&mut ch, quality("Magician"), "", false, DAY).is_err());
    // Buying off costs twice its worth, and is undone.
    let r = rules.add_quality(&mut ch, quality("Bad Luck"), "", false, DAY).unwrap();
    assert_eq!(r.cost, Decimal::ZERO);
    assert_eq!(rules.remove_quality(&mut ch, &r.guid, false, DAY), Ok(24));
    let last = ch.items("expenses", "expense").last().unwrap().text("guid").to_string();
    rules.undo(&mut ch, &last).unwrap();
    assert!(ch.items("qualities", "quality").any(|q| q.text("name") == "Bad Luck"));

    // Grades stop at Magic, and the second metamagic of a grade costs.
    let magic = compute(&ch, &settings, &catalog).attribute("MAG").unwrap().total;
    let way = Path::default();
    while rules.initiate(&mut ch, way, DAY).is_ok() {}
    assert_eq!(
        ch.root.int("initiategrade"),
        compute(&ch, &settings, &catalog).attribute("MAG").unwrap().total
    );
    assert!(ch.root.int("initiategrade") >= magic);
    let lesson = Lesson::Metamagic;
    let learn = |ch: &mut Character, n: &str| {
        rules.learn(ch, lesson, catalog.by_name("metamagic", "metamagics", n).unwrap(), "", DAY)
    };
    let open = (1..=ch.root.int("initiategrade")).count() - 1; // one has taught Shielding
    let easy: Vec<String> = catalog
        .list("metamagic", "metamagics")
        .filter(|m| m.child("required").is_none() && m.text("magician") == "True")
        .map(|m| m.text("name").to_string())
        .filter(|n| n != "Shielding")
        .collect();
    for (i, n) in easy.iter().enumerate() {
        let cost = learn(&mut ch, n).unwrap().cost;
        assert_eq!(cost, if i < open { 0.into() } else { 15.into() }, "{n}");
    }
    assert!(learn(&mut ch, &easy[0]).unwrap_err().contains("there already"));

    // Power points are limited.
    let power = catalog.by_name("powers", "powers", "Improved Reflexes").unwrap();
    let err = rules.add_power(&mut ch, power, "", 3).unwrap_err();
    assert!(err.contains("power points") || err.contains("goes up"), "{err}");
}
