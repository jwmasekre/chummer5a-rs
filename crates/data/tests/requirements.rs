//! What Chummer's test characters own is what they may own.

mod common;

use chummer_core::character::Character;
use chummer_core::dom::{Element, Node};
use chummer_core::items::{at_mut, chain, find, inside, Kind};
use chummer_core::shop::Rules;

fn all<'a>(e: &'a Element, out: &mut Vec<&'a Element>) {
    out.push(e);
    inside(e).for_each(|c| all(c, out));
}

#[test]
fn characters_may_have_what_they_have() {
    let (mut checked, mut odd) = (0, Vec::new());
    common::each(|file, ch, _, settings, catalog| {
        let rules = Rules::new(settings, catalog);
        let mut items = Vec::new();
        let sections = [
            ("gears", "gear"),
            ("armors", "armor"),
            ("weapons", "weapon"),
            ("cyberwares", "cyberware"),
            ("vehicles", "vehicle"),
        ];
        for (section, item) in sections {
            ch.items(section, item).for_each(|e| all(e, &mut items));
        }
        for e in items {
            // Parts that came with something need not fit.
            if e.flag("included") || !e.text("parentid").is_empty() || e.text("capacity") == "[*]" {
                continue;
            }
            let (doc, list) = Kind::of(e).unwrap().list();
            let Some(data) = catalog.by_name(doc, list, e.text("name")) else { continue };
            // As it was just before this was bought.
            let mut before: Character = ch.clone();
            let path = find(&before, e.text("guid")).unwrap();
            let (last, way) = path.split_last().unwrap();
            let Node::Element(_) = at_mut(&mut before, way).unwrap().nodes.remove(*last) else { panic!() };
            let into = chain(&before, way).last().copied();
            checked += 1;
            let p = rules.problems(&before, data, into, e.text("location"));
            if !p.is_empty() {
                odd.push(format!("{file}: {}: {}", e.text("name"), p.join(". ")));
            }
        }
        for (section, doc, item) in
            [("spells", "spells", "spell"), ("complexforms", "complexforms", "complexform")]
        {
            for e in ch.items(section, item) {
                let Some(data) = catalog.by_name(doc, doc, e.text("name")) else { continue };
                checked += 1;
                let p = rules.problems(ch, data, None, "");
                if !p.is_empty() {
                    odd.push(format!("{file}: {}: {}", e.text("name"), p.join(". ")));
                }
            }
        }
        for (section, item, doc, list) in [
            ("qualities", "quality", "qualities", "qualities"),
            ("powers", "power", "powers", "powers"),
            ("metamagics", "metamagic", "metamagic", "metamagics"),
            ("metamagics", "metamagic", "echoes", "echoes"),
        ] {
            for e in ch.items(section, item) {
                let Some(data) = catalog.by_name(doc, list, e.text("name")) else { continue };
                if section == "qualities" && e.text("qualitysource") != "Selected" {
                    continue;
                }
                let mut before = ch.clone();
                let guid = e.text("guid");
                let l = before.root.child_mut(section).unwrap();
                l.nodes.retain(|n| !matches!(n, Node::Element(x) if x.text("guid") == guid));
                checked += 1;
                let p = rules.problems(&before, data, None, "");
                if !p.is_empty() {
                    odd.push(format!("{file}: {}: {}", e.text("name"), p.join(". ")));
                }
            }
        }
    });
    odd.sort();
    assert!(checked > 900, "{checked}");
    // Its pistol has the trigger removed but no smartgun to fire it with. The
    // book does ask for one, so this is right.
    // The games of these two use the drone rules, but the files do not say so.
    odd.retain(|o| {
        !(o.contains("the drone modification rules") && (o.starts_with("Se") || o.starts_with("Mi")))
    });
    odd.retain(|o| !o.starts_with("BLUE: Trigger Removal: Needs Smartgun System, Internal"));
    // An adept, and this quality is for magicians.
    odd.retain(|o| !(o.starts_with("Soma") && o.contains("Witness My Hate")));
    assert!(odd.is_empty(), "{} of {checked}:\n{}", odd.len(), odd.join("\n"));
}
