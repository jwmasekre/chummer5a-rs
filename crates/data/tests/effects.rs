//! What entries of the real game data do, in words.

use std::path::Path;

use chummer_core::catalog::Catalog;
use chummer_core::effects::effects;
use chummer_data::load_catalog;

fn catalog() -> Catalog {
    load_catalog(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Chummer/data")).unwrap()
}

#[test]
fn qualities_in_words() {
    let catalog = catalog();
    let of = |doc: &str, list: &str, name: &str| {
        let e = catalog.list(doc, list).find(|e| e.text("name") == name).unwrap_or_else(|| panic!("{name}"));
        let e = effects(&catalog, e);
        assert!(!e.more, "{name}: {:?}", e.lines);
        e.lines.join("; ")
    };
    let quality = |name: &str| of("qualities", "qualities", name);
    assert_eq!(quality("Toughness"), "+1 die to resist damage");
    assert_eq!(quality("Catlike"), "+2 dice on Sneaking");
    assert_eq!(
        quality("First Impression"),
        "-1 notoriety; +2 dice on Social Active skills (Meeting people the first time)"
    );
    assert_eq!(quality("Lucky"), "-1 notoriety; +1 to the highest Edge");
    assert_eq!(quality("High Pain Tolerance"), "+1 box before wound penalties start");
    assert_eq!(quality("Ambidextrous"), "Uses both hands equally well");
    assert_eq!(
        quality("Magician"),
        "Gives a Magic attribute; Can have spells and spirits; Can learn the skills of: Magician"
    );
    assert_eq!(of("bioware", "biowares", "Toxin Extractor"), "+rating dice to resist toxins");
}

/// Most of the qualities with an effect have words for it, and none of the
/// words are the names the data uses.
#[test]
fn most_have_words() {
    let catalog = catalog();
    let (mut all, mut silent, mut more) = (0, Vec::new(), 0);
    for (doc, list) in [("qualities", "qualities"), ("powers", "powers"), ("bioware", "biowares")] {
        for e in catalog
            .list(doc, list)
            .filter(|e| e.child("bonus").is_some_and(|b| b.children().next().is_some()))
        {
            let words = effects(&catalog, e);
            all += 1;
            more += i32::from(words.more);
            if words.lines.is_empty() {
                silent.push(e.text("name").to_string());
            }
            for l in &words.lines {
                assert!(
                    !l.contains("LimitCondition") && !l.contains("/character") && !l.contains("()"),
                    "{l}"
                );
                assert!(!l.contains("  ") && !l.ends_with(' '), "{l}");
            }
        }
    }
    println!("{all} with effects, {} without words, {more} with only some: {silent:?}", silent.len());
    assert!(silent.len() * 3 < all as usize, "{} of {all}", silent.len());
}
