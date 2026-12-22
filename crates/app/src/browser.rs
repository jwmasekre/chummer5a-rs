//! Looks things up in the game data.

use chummer_core::catalog::Catalog;
use chummer_core::dom::Element;
use eframe::egui::{self, RichText};

use crate::theme::{strong, Palette};
use crate::widgets::{card, nothing};

/// Label, file, list.
const LISTS: [(&str, &str, &str); 24] = [
    ("Qualities", "qualities", "qualities"),
    ("Metatypes", "metatypes", "metatypes"),
    ("Skills", "skills", "skills"),
    ("Knowledge skills", "skills", "knowledgeskills"),
    ("Weapons", "weapons", "weapons"),
    ("Weapon accessories", "weapons", "accessories"),
    ("Armor", "armor", "armors"),
    ("Armor mods", "armor", "mods"),
    ("Gear", "gear", "gears"),
    ("Cyberware", "cyberware", "cyberwares"),
    ("Bioware", "bioware", "biowares"),
    ("Vehicles and drones", "vehicles", "vehicles"),
    ("Vehicle mods", "vehicles", "mods"),
    ("Spells", "spells", "spells"),
    ("Adept powers", "powers", "powers"),
    ("Complex forms", "complexforms", "complexforms"),
    ("Programs", "programs", "programs"),
    ("Metamagics", "metamagic", "metamagics"),
    ("Echoes", "echoes", "echoes"),
    ("Martial arts", "martialarts", "martialarts"),
    ("Mentor spirits", "mentors", "mentors"),
    ("Critters", "critters", "metatypes"),
    ("Critter powers", "critterpowers", "powers"),
    ("Lifestyles", "lifestyles", "lifestyles"),
];

#[derive(Default)]
pub struct State {
    list: usize,
    search: String,
    selected: String,
}

pub fn show(ui: &mut egui::Ui, p: &Palette, st: &mut State, catalog: &Catalog) {
    egui::SidePanel::left("lists").exact_width(190.0).resizable(false).show_inside(ui, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (i, (label, _, _)) in LISTS.iter().enumerate() {
                if ui.selectable_label(st.list == i, *label).clicked() {
                    st.list = i;
                    st.selected.clear();
                }
            }
        });
    });
    let (label, doc, list) = LISTS[st.list];
    egui::SidePanel::left("entries").exact_width(370.0).resizable(false).show_inside(ui, |ui| {
        ui.add(
            egui::TextEdit::singleline(&mut st.search)
                .hint_text(format!("Search {}", label.to_lowercase()))
                .desired_width(f32::INFINITY),
        );
        let words = st.search.to_lowercase();
        let found: Vec<&Element> = catalog
            .list(doc, list)
            .filter(|e| e.child("hide").is_none())
            .filter(|e| list != "metatypes" || !catalog.hides_book(e.text("source")))
            .filter(|e| {
                let text = format!("{} {} {}", e.text("name"), e.text("category"), e.text("source"));
                let text = text.to_lowercase();
                words.split_whitespace().all(|w| text.contains(w))
            })
            .collect();
        ui.label(RichText::new(format!("{} entries", found.len())).color(p.dim));
        let height = ui.text_style_height(&egui::TextStyle::Button) + 8.0;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, height, found.len(), |ui, rows| {
            for e in &found[rows] {
                ui.horizontal(|ui| {
                    let id = e.text("id");
                    if ui.selectable_label(st.selected == id, e.text("name")).clicked() {
                        st.selected = id.to_string();
                    }
                    ui.label(RichText::new(e.text("category")).small().color(p.dim));
                });
            }
        });
    });
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.add_space(4.0);
        match catalog.by_id(doc, list, &st.selected) {
            Some(e) => {
                card(ui, p, e.text("name"), |ui| {
                    let book = catalog
                        .list("books", "books")
                        .find(|b| b.text("code") == e.text("source"))
                        .map_or(e.text("source"), |b| b.text("name"));
                    ui.label(RichText::new(format!("{book}, page {}", e.text("page"))).color(p.accent));
                    crate::books::effects(ui, p, catalog, e);
                    crate::books::passage(ui, p, e);
                    ui.add_space(6.0);
                    fields(ui, p, e, 0);
                });
            }
            None => nothing(ui, p, "Pick an entry to see its details."),
        }
    });
}

fn fields(ui: &mut egui::Ui, p: &Palette, e: &Element, depth: usize) {
    for f in e.children() {
        if depth == 0 && matches!(f.name.as_str(), "id" | "name" | "source" | "page") {
            continue;
        }
        let nested = f.children().next().is_some();
        if !nested && f.own_text().is_empty() && f.attrs.is_empty() {
            continue;
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_space(depth as f32 * 18.0);
            ui.label(RichText::new(&f.name).font(strong(16.0)).color(if nested { p.primary } else { p.dim }));
            ui.label(f.own_text());
            for (k, v) in &f.attrs {
                ui.label(RichText::new(format!("{k}: {v}")).color(p.dim));
            }
        });
        // Data files are not nested deeper than this.
        if nested && depth < 12 {
            fields(ui, p, f, depth + 1);
        }
    }
}
