//! Comparing versions of a character.

use std::collections::{BTreeMap, BTreeSet};

use chummer_core::dom::{Element, Node};

/// The parts of a character, by name. Chummer uses one name twice.
fn parts(e: &Element) -> BTreeMap<&str, Vec<&Element>> {
    let mut out: BTreeMap<&str, Vec<&Element>> = BTreeMap::new();
    e.children().for_each(|c| out.entry(&c.name).or_default().push(c));
    out
}

/// Which parts are different.
fn changed<'a>(old: &'a Element, new: &'a Element) -> BTreeSet<&'a str> {
    let (a, b) = (parts(old), parts(new));
    a.keys().chain(b.keys()).copied().filter(|k| a.get(k) != b.get(k)).collect()
}

/// Puts two changes to the same character together, if they concern
/// different parts of it. Buying something changes the log and the balance,
/// so two purchases do not go together, but damage and a purchase do.
pub fn merge(base: &str, mine: &str, theirs: &str) -> Option<String> {
    if mine == theirs || mine == base {
        return Some(theirs.to_string());
    }
    if theirs == base {
        return Some(mine.to_string());
    }
    let [base, mine, theirs] = [base, mine, theirs].map(|t| Element::parse(t).ok());
    let (base, mine, theirs) = (base?, mine?, theirs?);
    let (a, b) = (changed(&base, &mine), changed(&base, &theirs));
    let (m, t) = (parts(&mine), parts(&theirs));
    if a.iter().any(|k| b.contains(k) && m.get(k) != t.get(k)) {
        return None;
    }
    let mut out = theirs.clone();
    for k in a {
        let at = out.nodes.iter().position(|n| matches!(n, Node::Element(e) if e.name == k));
        let at = at.unwrap_or(out.nodes.len());
        out.nodes.retain(|n| !matches!(n, Node::Element(e) if e.name == k));
        let new = m.get(k).into_iter().flatten().map(|e| Node::Element((*e).clone()));
        out.nodes.splice(at..at, new);
    }
    Some(out.to_xml())
}

/// What is different, in words for the gamemaster.
pub fn summary(old: &str, new: &str) -> Vec<String> {
    let (Ok(old), Ok(new)) = (Element::parse(old), Element::parse(new)) else {
        return vec!["It cannot be read.".into()];
    };
    let mut out = Vec::new();
    let entries = |e: &Element| -> Vec<Element> {
        e.child("expenses").into_iter().flat_map(Element::children).cloned().collect()
    };
    let before = entries(&old);
    let known: BTreeSet<&str> = before.iter().map(|e| e.text("guid")).collect();
    let after = entries(&new);
    let kept: BTreeSet<&str> = after.iter().map(|e| e.text("guid")).collect();
    let line = |e: &Element| {
        let unit = if e.text("type") == "Karma" { " karma" } else { "¥" };
        let amount = e.dec("amount").normalize();
        let plus = if amount > Default::default() { "+" } else { "" };
        format!("{}: {plus}{amount}{unit}", e.text("reason"))
    };
    out.extend(after.iter().filter(|e| !known.contains(e.text("guid"))).map(line));
    out.extend(
        before.iter().filter(|e| !kept.contains(e.text("guid"))).map(|e| format!("Undone: {}", line(e))),
    );
    if out.len() > 12 {
        let more = out.len() - 11;
        out.truncate(11);
        out.push(format!("and {more} more in the ledger"));
    }
    if old.flag("created") != new.flag("created") {
        out.push("Creation is finished".into());
    }
    let names: Vec<&str> = changed(&old, &new)
        .into_iter()
        .filter_map(|k| {
            Some(match k {
                "karma" | "nuyen" | "expenses" | "created" | "improvements" => return None,
                "attributes" => "attributes",
                "newskills" => "skills",
                "qualities" => "qualities",
                "gears" => "gear",
                "weapons" => "weapons",
                "armors" => "armor",
                "cyberwares" => "ware",
                "vehicles" => "vehicles",
                "spells" => "spells",
                "powers" => "adept powers",
                "complexforms" => "complex forms",
                "foci" | "stackedfoci" => "foci",
                "contacts" => "contacts",
                "lifestyles" => "lifestyles",
                "physicalcmfilled" | "stuncmfilled" => "damage",
                "edgeused" => "Edge",
                "initiationgrades" | "initiategrade" | "submersiongrade" => "initiation",
                "settings" | "sources" => "rules",
                _ => "other details",
            })
        })
        .collect();
    let names: BTreeSet<&str> = names.into_iter().collect();
    if !names.is_empty() {
        let names: Vec<&str> = names.into_iter().collect();
        out.push(format!("Changed: {}", names.join(", ")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(karma: i32, damage: i32, skill: i32) -> String {
        let text = format!(
            "<character><karma>{karma}</karma><same/><same>1</same><physicalcmfilled>{damage}</physicalcmfilled>\
             <newskills><a>{skill}</a></newskills></character>"
        );
        Element::parse(&text).unwrap().to_xml()
    }

    #[test]
    fn different_parts_go_together() {
        let base = with(5, 0, 1);
        assert_eq!(merge(&base, &with(3, 0, 2), &with(5, 4, 1)), Some(with(3, 4, 2)));
        assert_eq!(merge(&base, &base, &with(5, 4, 1)), Some(with(5, 4, 1)));
        assert_eq!(merge(&base, &with(3, 0, 2), &base), Some(with(3, 0, 2)));
        // The same change twice is no conflict.
        assert_eq!(merge(&base, &with(5, 4, 2), &with(5, 4, 1)), Some(with(5, 4, 2)));
    }

    #[test]
    fn the_same_part_does_not() {
        let base = with(5, 0, 1);
        assert_eq!(merge(&base, &with(3, 0, 2), &with(9, 0, 1)), None);
        assert_eq!(merge(&base, "nonsense", &with(9, 0, 1)), None);
    }

    #[test]
    fn parts_can_come_and_go() {
        let one = |s: &str| Element::parse(&format!("<c>{s}</c>")).unwrap().to_xml();
        assert_eq!(merge(&one("<a/><b/>"), &one("<b/>"), &one("<a/><b>1</b>")), Some(one("<b>1</b>")));
        assert_eq!(merge(&one("<a/>"), &one("<a/><n/>"), &one("<a>1</a>")), Some(one("<a>1</a><n/>")));
    }

    #[test]
    fn a_summary_for_the_gamemaster() {
        assert_eq!(summary(&with(5, 0, 1), &with(5, 2, 2)), ["Changed: damage, skills"]);
    }
}
