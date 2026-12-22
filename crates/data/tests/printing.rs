//! Printing and exporting every one of Chummer's test characters.

mod common;

use chummer_core::character::Track;
use chummer_core::dom::Element;
use chummer_core::paper::{self, Parts};
use chummer_core::print::{self, Options};

use common::each;

/// The numbers other programs read are those of the sheet, and both formats
/// can be read again.
#[test]
fn exports() {
    each(|name, ch, sheet, set, cat| {
        let e = print::character(ch, set, cat, sheet, Options::default());
        for (f, v) in [
            ("armor", sheet.armor.value),
            ("physicalcm", sheet.physical_cm.value),
            ("stuncmfilled", ch.filled(Track::Stun)),
            ("limitsocial", sheet.limit_social.value),
            ("initdice", sheet.initiative.dice),
        ] {
            assert_eq!(e.text(f), v.to_string(), "{name}: {f}");
        }
        // Importers look for the second one, which has the attributes in it.
        let attributes: Vec<_> = e.named("attributes").collect();
        assert_eq!(attributes.len(), 2, "{name}");
        let body = attributes[1].named("attribute").find(|a| a.text("name_english") == "BOD").unwrap();
        assert_eq!(body.int("total"), sheet.total("BOD"), "{name}");
        // Every item is there, with a price that can be read.
        for (section, item) in
            [("weapons", "weapon"), ("armors", "armor"), ("gears", "gear"), ("cyberwares", "cyberware")]
        {
            let all = e.child(section).unwrap();
            assert_eq!(all.children().count(), ch.items(section, item).count(), "{name}: {section}");
            all.children().for_each(|x| assert!(x.text("cost").replace(',', "").parse::<f64>().is_ok()));
        }
        // The points of the powers add up to what the sheet says.
        if let Some((used, _)) = sheet.power_points {
            let sum: rust_decimal::Decimal = ch_powers(&e).map(|p| p.dec("totalpoints")).sum();
            assert_eq!(sum, used, "{name}");
        }
        let doc = print::document(vec![e]);
        assert_eq!(Element::parse(&doc.to_xml()).unwrap().child("character").unwrap().text("alias"), {
            let c = doc.child("character").unwrap();
            c.text("alias")
        });
        let json = print::to_json(&doc);
        assert!(json.contains("\"name_english\": \"BOD\""));
        if let Some(dir) = std::env::var_os("PRINT_TO") {
            let dir = std::path::Path::new(&dir);
            std::fs::write(dir.join(format!("{name}.xml")), doc.to_xml()).unwrap();
            std::fs::write(dir.join(format!("{name}.json")), json).unwrap();
        }
    });
}

fn ch_powers(e: &Element) -> impl Iterator<Item = &Element> {
    e.child("powers").into_iter().flat_map(Element::children)
}

#[test]
fn sheets() {
    let mut all = Vec::new();
    each(|name, ch, sheet, set, cat| {
        let runner = (print::character(ch, set, cat, sheet, Options::default()), sheet.situational.clone());
        for (what, parts) in [("full", Parts { ledger: true, ..Parts::FULL }), ("play", Parts::PLAY)] {
            let html = paper::html(name, std::slice::from_ref(&runner), &parts);
            for tag in ["article", "section", "table", "ul", "dl", "div"] {
                let open =
                    html.matches(&format!("<{tag}>")).count() + html.matches(&format!("<{tag} ")).count();
                assert_eq!(open, html.matches(&format!("</{tag}>")).count(), "{name}: {tag}");
            }
            if let Some(dir) = std::env::var_os("PRINT_TO") {
                std::fs::write(std::path::Path::new(&dir).join(format!("{name} {what}.html")), html).unwrap();
            }
        }
        let text = paper::text(std::slice::from_ref(&runner), &Parts::FULL);
        assert!(text.contains(&format!("BOD {}", {
            let a = sheet.attribute("BOD").unwrap();
            if a.total == a.natural {
                a.total.to_string()
            } else {
                format!("{} ({})", a.natural, a.total)
            }
        })));
        if let Some(dir) = std::env::var_os("PRINT_TO") {
            std::fs::write(std::path::Path::new(&dir).join(format!("{name}.txt")), text).unwrap();
        }
        all.push(runner);
    });
    let party = paper::html("Everyone", &all, &Parts::SUMMARY);
    assert_eq!(party.matches("<article").count(), 34);
    if let Some(dir) = std::env::var_os("PRINT_TO") {
        std::fs::write(std::path::Path::new(&dir).join("party.html"), party).unwrap();
    }
}

/// What a player writes, or a campaign sends, is only ever text on the page.
#[test]
fn nothing_in_a_character_runs() {
    let mut e =
        Element::parse("<character><alias>&lt;script&gt;x&lt;/script&gt;</alias></character>").unwrap();
    e.push(Element::with_text("mainmugshotbase64", "iVBOR\"><script>"));
    e.push(Element::with_text("background", "<img src=x onerror=y>\nsecond line"));
    let html = paper::html("</title><script>", &[(e, vec!["<b>".into()])], &Parts::FULL);
    assert!(!html.contains("<script") && !html.contains("<img") && !html.contains("<b>&lt;"));
    assert!(html.contains("&lt;img src=x onerror=y&gt;<br>second line"));
}
