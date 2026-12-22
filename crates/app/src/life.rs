//! The parts of the sheet for a runner's life beside the runs: contacts,
//! lifestyles, tradition, martial arts and the words about them.

use chummer_core::background::SPIRITS;
use chummer_core::catalog::Catalog;
use chummer_core::character::Currency;
use chummer_core::dom::Element;
use chummer_core::shop::Rules;
use eframe::egui::{self, RichText, Ui};

use crate::app::Open;
use crate::sheet::{little, money, Act};
use crate::theme::{mono, strong, Palette};
use crate::widgets::{card, nothing};

/// A text field that shows `value` and returns what is typed.
fn field(ui: &mut Ui, label: &str, value: &str, width: f32) -> Option<String> {
    let l = ui.label(label);
    let mut text = value.to_string();
    // Grids give a plain field no more room than it had before.
    let r = ui.add_sized([width, 26.0], egui::TextEdit::singleline(&mut text)).labelled_by(l.id);
    (r.changed() && text != value).then_some(text)
}

pub fn contacts(ui: &mut Ui, p: &Palette, o: &Open, acts: &mut Vec<Act>) {
    let all: Vec<&Element> = o.ch.items("contacts", "contact").collect();
    ui.horizontal(|ui| {
        if ui.button("New contact").clicked() {
            acts.push(Act::run(|rules, ch| {
                rules.add_contact(ch);
                Ok(Vec::new())
            }));
        }
        if let Some(b) = &o.sheet.budget {
            ui.label(format!("{} of {} contact points used", b.contacts.used, b.contacts.max));
        }
        if all.is_empty() {
            nothing(ui, p, "No contacts. Trust no one.");
        }
    });
    ui.add_space(4.0);
    ui.columns(2, |cols| {
        for (i, c) in all.into_iter().enumerate() {
            let ui = &mut cols[i % 2];
            ui.push_id(("contact", i), |ui| contact(ui, p, c, acts));
        }
    });
}

fn contact(ui: &mut Ui, p: &Palette, c: &Element, acts: &mut Vec<Act>) {
    let guid = c.text("guid");
    let mut set = |field: &'static str, value: String| {
        let guid = guid.to_string();
        acts.push(Act::run(move |rules, ch| {
            rules.set_contact(ch, &guid, field, &value).map(|()| Vec::new())
        }));
    };
    let name = if c.text("name").is_empty() { "Someone" } else { c.text("name") };
    let mut drop = false;
    card(ui, p, name, |ui| {
        let width = (ui.available_width() - 190.0) / 2.0;
        egui::Grid::new("words").num_columns(4).show(ui, |ui| {
            for (i, (label, f)) in
                [("Name", "name"), ("Role", "role"), ("Place", "location"), ("Notes", "notes")]
                    .iter()
                    .enumerate()
            {
                if let Some(t) = field(ui, label, c.text(f), width) {
                    set(f, t);
                }
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (label, f) in [("Connection", "connection"), ("Loyalty", "loyalty")] {
                let v = c.int(f);
                ui.label(label);
                if little(ui, "-", format!("Lower {f} of {name}"), v > 1).clicked() {
                    set(f, (v - 1).to_string());
                }
                ui.label(RichText::new(v.to_string()).font(mono(17.0)).color(p.accent));
                if little(ui, "+", format!("Raise {f} of {name}"), true).clicked() {
                    set(f, (v + 1).to_string());
                }
                ui.add_space(6.0);
            }
            for (label, f) in [("Group", "group"), ("Family", "family"), ("Blackmail", "blackmail")] {
                let mut on = c.flag(f);
                if ui.checkbox(&mut on, label).clicked() {
                    set(f, if on { "True" } else { "False" }.into());
                }
            }
            drop =
                little(ui, "x", format!("Drop {name}"), true).on_hover_text("Forget this contact").clicked();
        });
    });
    if drop {
        let guid = guid.to_string();
        acts.push(Act::run(move |rules, ch| rules.drop_contact(ch, &guid).map(|()| Vec::new())));
    }
}

pub fn lifestyles(ui: &mut Ui, p: &Palette, o: &Open, catalog: &Catalog, acts: &mut Vec<Act>) {
    let rules = Rules::new(&o.settings, catalog);
    card(ui, p, "Lifestyles", |ui| {
        ui.horizontal(|ui| {
            ui.menu_button("Move in somewhere", |ui| {
                for l in catalog.list("lifestyles", "lifestyles").filter(|l| l.child("hide").is_none()) {
                    let per = if l.text("increment").is_empty() { "month" } else { l.text("increment") };
                    let text = format!("{}, {}¥ a {per}", l.text("name"), money(l.dec("cost")));
                    if ui.button(text).clicked() {
                        let l = l.clone();
                        acts.push(Act::run(move |rules, ch| {
                            rules.add_lifestyle(ch, &l);
                            Ok(Vec::new())
                        }));
                        ui.close_menu();
                    }
                }
            });
        });
        for (i, l) in o.ch.items("lifestyles", "lifestyle").enumerate() {
            let guid = l.text("guid").to_string();
            let kind = l.text("baselifestyle");
            let name = if l.text("name").is_empty() { kind } else { l.text("name") };
            let months = l.int("months");
            let unit = match l.text("increment").to_lowercase() {
                u if u.is_empty() => "month".to_string(),
                u => u,
            };
            let rent = rules.rent(&o.ch, &o.sheet, &guid);
            ui.push_id(("lifestyle", i), |ui| {
                ui.horizontal(|ui| {
                    if little(ui, "x", format!("Leave {name}"), true).on_hover_text("Move out").clicked() {
                        let guid = guid.clone();
                        acts.push(Act::run(move |rules, ch| {
                            rules.drop_lifestyle(ch, &guid);
                            Ok(Vec::new())
                        }));
                    }
                    if let Some(t) = field(ui, kind, l.text("name"), 150.0) {
                        let guid = guid.clone();
                        acts.push(Act::run(move |rules, ch| {
                            rules.name_lifestyle(ch, &guid, &t).map(|()| Vec::new())
                        }));
                    }
                    let creating = !o.ch.created();
                    let least = if creating { 1 } else { 0 };
                    let r = little(ui, "-", format!("One {unit} less of {name}"), months > least);
                    if r.on_hover_text(format!("A {unit} is over")).clicked() {
                        let guid = guid.clone();
                        acts.push(Act::run(move |rules, ch| rules.use_month(ch, &guid).map(|()| Vec::new())));
                    }
                    let s = if months == 1 { "" } else { "s" };
                    ui.label(RichText::new(format!("{months} {unit}{s}")).font(mono(15.0)).color(p.accent));
                    let can = o.can_pay(Currency::Nuyen, rent);
                    let r = little(ui, "+", format!("Pay a {unit} of {name}"), can);
                    if r.on_hover_text(format!("Pay {}¥", money(rent))).clicked() {
                        acts.push(Act::run(move |rules, ch| {
                            rules.pay_rent(ch, &guid, &crate::store::now()).map(|_| Vec::new())
                        }));
                    }
                    ui.label(RichText::new(format!("{}¥ a {unit}", money(rent))).color(p.dim));
                });
            });
        }
    });
}

/// The tradition of the awakened, or the stream of technomancers.
pub fn tradition(ui: &mut Ui, p: &Palette, o: &Open, catalog: &Catalog, acts: &mut Vec<Act>) {
    let r = &o.ch.root;
    let resonance = r.flag("resenabled");
    if !resonance && !r.flag("magenabled") {
        return;
    }
    let rules = Rules::new(&o.settings, catalog);
    let there = r.child("tradition").filter(|t| !t.text("name").is_empty());
    let (what, doc) = if resonance { ("Stream", "streams") } else { ("Tradition", "traditions") };
    ui.horizontal(|ui| {
        ui.label(what);
        let shown = there.map_or("Choose", |t| t.text("name"));
        let r = egui::ComboBox::from_id_salt("tradition")
            .selected_text(shown)
            .width(230.0)
            .height(420.0)
            .show_ui(ui, |ui| {
                for t in catalog.list(doc, "traditions").filter(|t| t.child("hide").is_none()) {
                    if !rules.problems(&o.ch, t, None, "").is_empty() {
                        continue;
                    }
                    let on = there.is_some_and(|x| x.text("name") == t.text("name"));
                    if ui.selectable_label(on, t.text("name")).clicked() && !on {
                        let t = t.clone();
                        acts.push(Act::run(move |rules, ch| rules.set_tradition(ch, &t, resonance)));
                    }
                }
            });
        r.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, what));
        if let Some(t) = there {
            let drain = t.text("drain").replace(['{', '}'], "");
            if !drain.is_empty() {
                let word = if resonance { "fading" } else { "drain" };
                ui.label(RichText::new(format!("{word} {drain}")).color(p.dim));
            }
        }
    });
    let own = there.filter(|t| {
        let data = catalog.by_name("traditions", "traditions", "Custom");
        !resonance && data.is_some_and(|d| d.text("id").eq_ignore_ascii_case(t.text("sourceid")))
    });
    if let Some(t) = own {
        shape(ui, t, catalog, acts);
    }
}

/// A tradition of one's own.
fn shape(ui: &mut Ui, t: &Element, catalog: &Catalog, acts: &mut Vec<Act>) {
    let mut set = |f: &'static str, v: String| {
        acts.push(Act::run(move |rules, ch| rules.shape_tradition(ch, f, &v).map(|()| Vec::new())));
    };
    ui.horizontal(|ui| {
        if let Some(n) = field(ui, "Called", t.text("name"), 200.0) {
            set("name", n);
        }
    });
    let mut choose = |ui: &mut Ui, label: String, f: &'static str, options: Vec<&str>| {
        ui.horizontal(|ui| {
            ui.label(&label);
            let there = t.text(f).replace(['{', '}'], "");
            let r = egui::ComboBox::from_id_salt(f).selected_text(there).width(200.0).show_ui(ui, |ui| {
                for x in options {
                    if ui.selectable_label(t.text(f) == x, x.replace(['{', '}'], "")).clicked() {
                        set(f, x.to_string());
                    }
                }
            });
            r.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, &label));
        });
    };
    let names = |list: &str| catalog.list("traditions", list).map(|x| x.text("name")).collect::<Vec<_>>();
    choose(ui, "Drain".into(), "drain", names("drainattributes"));
    for s in SPIRITS {
        let what = s.trim_start_matches("spirit");
        choose(ui, format!("Spirits of {what}"), s, names("spirits"));
    }
}

pub fn martial_arts(ui: &mut Ui, p: &Palette, o: &Open, catalog: &Catalog, acts: &mut Vec<Act>) {
    let rules = Rules::new(&o.settings, catalog);
    let price = |cost: i32| match cost {
        0 => "free".to_string(),
        n => format!("{n} karma"),
    };
    let can = |cost: i32| o.can_pay(Currency::Karma, cost.into());
    card(ui, p, "Martial arts", |ui| {
        ui.horizontal(|ui| {
            ui.menu_button("Learn a style", |ui| {
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    let known =
                        |n: &str| o.ch.items("martialarts", "martialart").any(|a| a.text("name") == n);
                    let all = catalog.list("martialarts", "martialarts");
                    for a in all.filter(|a| a.child("hide").is_none() && a.child("isquality").is_none()) {
                        if known(a.text("name")) || !rules.problems(&o.ch, a, None, "").is_empty() {
                            continue;
                        }
                        let cost = rules.martial_art_cost(&o.ch, a, "");
                        let text = format!("{}, {}", a.text("name"), price(cost));
                        if ui.add_enabled(can(cost), egui::Button::new(text)).clicked() {
                            let a = a.clone();
                            acts.push(Act::run(move |rules, ch| {
                                rules.add_martial_art(ch, &a, &crate::store::now())
                            }));
                            ui.close_menu();
                        }
                    }
                });
            });
        });
        let mut any = false;
        for art in o.ch.items("martialarts", "martialart") {
            any = true;
            let guid = art.text("guid").to_string();
            let name = art.text("name");
            let mut forget = |ui: &mut Ui, e: &Element| {
                let r = little(ui, "x", format!("Forget {}", e.text("name")), true);
                let hint = "Forget it. In play the karma for it only comes back by undoing it in the ledger";
                if r.on_hover_text(hint).clicked() {
                    let guid = e.text("guid").to_string();
                    acts.push(Act::run(move |rules, ch| {
                        rules.drop_martial_art(ch, &guid).map(|()| Vec::new())
                    }));
                }
            };
            ui.horizontal(|ui| {
                forget(ui, art);
                ui.label(RichText::new(name).font(strong(17.0)));
            });
            for t in art.child("martialarttechniques").into_iter().flat_map(Element::children) {
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    forget(ui, t);
                    ui.label(t.text("name"));
                });
            }
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                ui.push_id(&guid, |ui| {
                    let r = ui.menu_button("Learn a technique", |ui| {
                        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                            let all = rules.techniques(&o.ch, art);
                            if all.is_empty() {
                                ui.label("This style has nothing more to teach.");
                            }
                            for t in all {
                                let cost = rules.martial_art_cost(&o.ch, t, &guid);
                                let text = format!("{}, {}", t.text("name"), price(cost));
                                if ui.add_enabled(can(cost), egui::Button::new(text)).clicked() {
                                    let (t, guid) = (t.clone(), guid.clone());
                                    acts.push(Act::run(move |rules, ch| {
                                        rules.add_technique(ch, &guid, &t, &crate::store::now())
                                    }));
                                    ui.close_menu();
                                }
                            }
                        });
                    });
                    let label = format!("Learn a technique of {name}");
                    r.response
                        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
                });
            });
        }
        if !any {
            nothing(ui, p, "No styles.");
        }
    });
}

pub fn dossier(ui: &mut Ui, p: &Palette, o: &Open, acts: &mut Vec<Act>) {
    let r = &o.ch.root;
    let mut set = |f: &'static str, v: String| {
        acts.push(Act::run(move |_, ch| {
            ch.root.set(f, v);
            Ok(Vec::new())
        }));
    };
    card(ui, p, "Vitals", |ui| {
        let width = (ui.available_width() / 3.0 - 130.0).max(90.0);
        egui::Grid::new("vitals").num_columns(6).spacing([12.0, 8.0]).show(ui, |ui| {
            // Older files call it sex.
            let gender =
                if r.child("gender").is_none() && r.child("sex").is_some() { "sex" } else { "gender" };
            for (i, (name, f)) in [
                ("Street name", "alias"),
                ("Name", "name"),
                ("Player", "playername"),
                ("Gender", gender),
                ("Age", "age"),
                ("Height", "height"),
                ("Weight", "weight"),
                ("Hair", "hair"),
                ("Eyes", "eyes"),
                ("Skin", "skin"),
            ]
            .into_iter()
            .enumerate()
            {
                if let Some(t) = field(ui, name, r.text(f), width) {
                    set(f, t);
                }
                if i % 3 == 2 {
                    ui.end_row();
                }
            }
        });
    });
    ui.columns(2, |cols| {
        for (i, (name, f)) in [
            ("Description", "description"),
            ("Background", "background"),
            ("Concept", "concept"),
            ("Notes", "notes"),
            ("Game notes", "gamenotes"),
        ]
        .into_iter()
        .enumerate()
        {
            card(&mut cols[i % 2], p, name, |ui| {
                let mut text = r.text(f).to_string();
                let edit = egui::TextEdit::multiline(&mut text).desired_rows(4).desired_width(f32::INFINITY);
                let shown = ui.add(edit);
                shown.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, name));
                if shown.changed() && text != r.text(f) {
                    set(f, text);
                }
            });
        }
    });
}
