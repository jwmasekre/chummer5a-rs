//! The window for buying things, and the one for selling them.

use std::collections::HashSet;

use chummer_core::bonus::{self, Choice, Context};
use chummer_core::catalog::Catalog;
use chummer_core::character::Currency;
use chummer_core::dom::Element;
use chummer_core::engine::{compute, Sheet};
use chummer_core::items::{self, Kind, Make, Prices};
use chummer_core::shop::{Order, Receipt, Rules};
use chummer_core::vehicles::mount_options;
use chummer_core::weapons::Weapon;
use eframe::egui::{self, RichText, Ui};
use rust_decimal::Decimal;

use crate::app::Open;
use crate::sheet::{money, Notice};
use crate::theme::{heading, mono, strong, Palette};
use crate::widgets::nothing;

/// What a purchase would do, worked out on a copy of the character.
struct Quote {
    receipt: Result<Receipt, String>,
    changes: Vec<String>,
}

pub struct Market {
    /// What can be bought here, each with the categories that fit.
    kinds: Vec<(Kind, Vec<String>)>,
    kind: usize,
    /// The guid and name of the item it goes into, if any.
    into: Option<(String, String)>,
    search: String,
    category: String,
    selected: String,
    rating: i32,
    qty: i32,
    grade: String,
    choice: String,
    side: &'static str,
    price: f64,
    mount: String,
    /// How a weapon mount is built: visibility, flexibility and control.
    built: [String; 3],
    markup: f64,
    discount: bool,
    free: bool,
    stack: bool,
    /// The gamemaster allows what the books do not.
    lenient: bool,
    /// Also list what does not fit.
    everything: bool,
    /// The ids of what does not fit, and what that was worked out for.
    unfit: (String, HashSet<String>),
    quote: Option<(String, Quote)>,
    problem: String,
    /// What was just bought.
    bought: String,
}

/// Which grades this ware comes in for this character.
fn grades<'a>(o: &Open, catalog: &'a Catalog, kind: Kind, data: &Element) -> Vec<&'a str> {
    let has =
        |what: &str| o.ch.items("improvements", "improvement").any(|i| i.text("improvementttype") == what);
    let (adapsin, burnout) = (has("Adapsin"), has("BurnoutsWay"));
    let banned: Vec<&str> =
        data.child("bannedgrades").into_iter().flat_map(|l| l.named("grade")).map(|g| g.own_text()).collect();
    if !data.text("forcegrade").is_empty() {
        let forced = data.text("forcegrade");
        return catalog
            .by_name(kind.list().0, "grades", forced)
            .map(|g| g.text("name"))
            .into_iter()
            .collect();
    }
    catalog
        .list(kind.list().0, "grades")
        .filter(|g| o.settings.has_book_of(g))
        .map(|g| g.text("name"))
        .filter(|g| *g != "None" && !banned.contains(g))
        .filter(|g| g.contains("(Adapsin)") == (adapsin && kind == Kind::Cyberware))
        .filter(|g| !g.contains("Burnout's Way") || burnout)
        .collect()
}

/// Everything a bonus could ask is asked once, whichever bonus it is.
fn question(o: &Open, catalog: &Catalog, data: &Element) -> Option<Choice> {
    let ctx = Context { ch: &o.ch, sheet: &o.sheet, catalog };
    let name = data.text("name");
    let asked = ["bonus", "pairbonus", "wirelessbonus"]
        .iter()
        .filter_map(|b| data.child(b))
        .find_map(|b| bonus::choice(ctx, b, name));
    asked.or_else(|| {
        let ammo = data.child("ammoforweapontype").filter(|a| a.attr("noextra").is_none())?;
        let fits = catalog.list("weapons", "categories").filter(|c| c.attr("type") == Some(ammo.own_text()));
        let options: Vec<String> = fits.map(|c| c.own_text().to_string()).collect();
        let free = options.is_empty();
        Some(Choice { question: format!("Weapon type for {name}"), options, free })
    })
}

/// The numbers a player looks at that differ between two sheets.
pub fn changes(a: &Sheet, b: &Sheet) -> Vec<String> {
    let mut out = Vec::new();
    let mut say = |name: &str, a: String, b: String| {
        if a != b {
            out.push(format!("{name} {a} to {b}"));
        }
    };
    say("Essence", format!("{:.2}", a.essence), format!("{:.2}", b.essence));
    for x in &a.attributes {
        if let Some(y) = b.attribute(&x.abbrev).filter(|_| !matches!(&*x.abbrev, "ESS" | "MAGAdept" | "INI"))
        {
            say(&x.abbrev, x.total.to_string(), y.total.to_string());
        }
    }
    let stats = [
        ("Armor", &a.armor, &b.armor),
        ("Dodge", &a.dodge, &b.dodge),
        ("Soak", &a.damage_resistance, &b.damage_resistance),
        ("Physical limit", &a.limit_physical, &b.limit_physical),
        ("Mental limit", &a.limit_mental, &b.limit_mental),
        ("Social limit", &a.limit_social, &b.limit_social),
        ("Physical monitor", &a.physical_cm, &b.physical_cm),
        ("Stun monitor", &a.stun_cm, &b.stun_cm),
    ];
    for (name, x, y) in stats {
        say(name, x.value.to_string(), y.value.to_string());
    }
    let dice = |s: &Sheet| format!("{}+{}d6", s.initiative.value, s.initiative.dice);
    say("Initiative", dice(a), dice(b));
    for x in &a.weapons {
        let Some(y) = b.weapons.iter().find(|y| y.guid == x.guid) else { continue };
        let values = |w: &Weapon| {
            let pool = w.pool.as_ref().map_or("-".into(), |p| p.value.to_string());
            let rest = [&w.accuracy, &w.damage, &w.ap, &w.mode, &w.rc, &w.ammo, &w.reach, &w.conceal];
            std::iter::once(pool).chain(rest.map(|s| s.text.clone())).collect::<Vec<_>>()
        };
        let names = ["pool", "accuracy", "damage", "AP", "mode", "recoil", "ammo", "reach", "concealability"];
        for ((n, x1), y1) in names.iter().zip(values(x)).zip(values(y)) {
            say(&format!("{} {n}", x.name), x1, y1);
        }
    }
    let mut skills = 0;
    for x in a.skills.iter().filter(|s| s.enabled) {
        if let Some(y) = b.skills.iter().find(|y| y.guid == x.guid && y.pool.value != x.pool.value) {
            skills += 1;
            if skills <= 4 {
                say(&x.name, x.pool.value.to_string(), y.pool.value.to_string());
            }
        }
    }
    if skills > 4 {
        out.push(format!("and {} more skills", skills - 4));
    }
    let new = b.situational.iter().filter(|s| !a.situational.contains(s));
    out.extend(new.cloned());
    out
}

impl Market {
    /// For something new of these kinds.
    pub fn new(kinds: &[Kind]) -> Market {
        Market::with(kinds.iter().map(|k| (*k, Vec::new())).collect(), None)
    }

    /// For something that goes into an item.
    pub fn into(guid: &str, name: &str, kinds: Vec<(Kind, Vec<String>)>) -> Market {
        Market::with(kinds, Some((guid.to_string(), name.to_string())))
    }

    fn with(kinds: Vec<(Kind, Vec<String>)>, into: Option<(String, String)>) -> Market {
        Market {
            kinds,
            kind: 0,
            into,
            search: String::new(),
            category: String::new(),
            selected: String::new(),
            rating: 1,
            qty: 1,
            grade: "Standard".into(),
            choice: String::new(),
            side: "Left",
            price: 0.0,
            mount: String::new(),
            built: Default::default(),
            markup: 0.0,
            discount: false,
            free: false,
            stack: true,
            lenient: false,
            everything: false,
            unfit: Default::default(),
            quote: None,
            problem: String::new(),
            bought: String::new(),
        }
    }

    /// Shows the window. Returns whether it stays open.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        o: &mut Open,
        catalog: &Catalog,
        notice: &mut Option<Notice>,
    ) -> bool {
        let mut open = true;
        let screen = ctx.screen_rect().size();
        let shown = egui::Modal::new("market".into()).show(ctx, |ui| {
            ui.set_width((screen.x - 80.0).min(1060.0));
            ui.set_height((screen.y - 110.0).clamp(300.0, 700.0));
            ui.horizontal(|ui| {
                let title = match &self.into {
                    Some((_, name)) => format!("ADD TO {}", name.to_uppercase()),
                    None => "BLACK MARKET".to_string(),
                };
                ui.label(RichText::new(title).font(heading(20.0)).color(p.primary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Done").clicked() {
                        open = false;
                    }
                    let left = format!("{}¥", money(o.left(Currency::Nuyen)));
                    ui.label(RichText::new(left).font(mono(18.0)).color(p.warm));
                });
            });
            if self.kinds.len() > 1 {
                ui.horizontal(|ui| {
                    for (i, (k, _)) in self.kinds.iter().enumerate() {
                        if ui.selectable_label(self.kind == i, k.label()).clicked() {
                            self.kind = i;
                            self.selected.clear();
                            self.category.clear();
                        }
                    }
                });
            }
            ui.separator();
            let height = ui.available_height();
            ui.horizontal_top(|ui| {
                let width = ui.available_width();
                ui.allocate_ui(egui::vec2(width * 0.46, height), |ui| {
                    ui.vertical(|ui| self.list(ui, p, o, catalog));
                });
                ui.separator();
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical().id_salt("offer").auto_shrink(false).show(ui, |ui| {
                        self.offer(ui, p, o, catalog, notice);
                    });
                });
            });
        });
        open && !shown.should_close()
    }

    fn list(&mut self, ui: &mut Ui, p: &Palette, o: &Open, catalog: &Catalog) {
        let (kind, fits) = &self.kinds[self.kind];
        let (kind, (doc, list)) = (*kind, kind.list());
        let into = self.into.as_ref().and_then(|(guid, _)| {
            let path = items::find(&o.ch, guid)?;
            items::chain(&o.ch, &path).last().copied()
        });
        let free_mounts: Vec<&str> = match into.filter(|_| kind == Kind::Accessory) {
            Some(w) => {
                let (slots, used) = items::mounts(w);
                slots.into_iter().filter(|s| !used.contains(s)).collect()
            }
            None => Vec::new(),
        };
        // Worked out only when the character or the list changed.
        let key = format!("{} {} {}", o.edits, self.kind, self.side);
        if self.unfit.0 != key {
            let rules = Rules::new(&o.settings, catalog);
            let bad =
                catalog.list(doc, list).filter(|e| !rules.problems(&o.ch, e, into, self.side).is_empty());
            self.unfit = (key, bad.map(|e| e.text("id").to_string()).collect());
        }
        let (unfit, everything) = (&self.unfit.1, self.everything);
        let allowed = |e: &Element| {
            if !everything && unfit.contains(e.text("id")) {
                return false;
            }
            if e.child("hide").is_some() || e.text("name").starts_with("Essence ") {
                return false;
            }
            let category = e.text("category");
            // The other parts of a mount are chosen with it.
            if kind == Kind::WeaponMount && category != "Size" {
                return false;
            }
            if !fits.is_empty() && !fits.iter().any(|f| f == category) {
                return false;
            }
            match (kind, into) {
                (_, None) => e.child("requireparent").is_none(),
                (Kind::Accessory, _) => {
                    let mounts = e.text("mount");
                    mounts.is_empty()
                        || mounts.split('/').any(|m| m == "Internal" || free_mounts.contains(&m))
                }
                // What says how much room it takes in armor belongs there.
                (Kind::Gear, Some(i)) if i.name == "armor" => !e.text("armorcapacity").is_empty(),
                _ => true,
            }
        };
        let all: Vec<&Element> = catalog.list(doc, list).filter(|e| allowed(e)).collect();
        ui.horizontal(|ui| {
            let search = ui.label("Find");
            ui.add(egui::TextEdit::singleline(&mut self.search).desired_width(170.0)).labelled_by(search.id);
            let mut categories: Vec<&str> =
                all.iter().map(|e| e.text("category")).filter(|c| !c.is_empty()).collect();
            categories.sort();
            categories.dedup();
            if categories.len() > 1 {
                let shown = if self.category.is_empty() { "All categories" } else { &self.category };
                egui::ComboBox::from_id_salt("category")
                    .selected_text(shown.to_string())
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.category, String::new(), "All categories");
                        for c in categories {
                            ui.selectable_value(&mut self.category, c.to_string(), c);
                        }
                    });
            }
        });
        ui.checkbox(&mut self.everything, "Also show what does not fit")
            .on_hover_text("What the books do not let this character have, or not here");
        let words = self.search.to_lowercase();
        let found: Vec<&Element> = all
            .into_iter()
            .filter(|e| self.category.is_empty() || e.text("category") == self.category)
            .filter(|e| {
                let text =
                    format!("{} {} {}", e.text("name"), e.text("category"), e.text("source")).to_lowercase();
                words.split_whitespace().all(|w| text.contains(w))
            })
            .collect();
        if found.is_empty() {
            nothing(ui, p, "Nothing here fits.");
        }
        let height = ui.text_style_height(&egui::TextStyle::Button) + 8.0;
        egui::ScrollArea::vertical().id_salt("goods").auto_shrink(false).show_rows(
            ui,
            height,
            found.len(),
            |ui, rows| {
                for e in &found[rows] {
                    ui.horizontal(|ui| {
                        let id = e.text("id");
                        let mut name = RichText::new(e.text("name"));
                        if self.unfit.1.contains(id) {
                            name = name.color(p.dim);
                        }
                        if ui.selectable_label(self.selected == id, name).clicked() {
                            self.select(e, kind, o, catalog);
                        }
                        ui.label(RichText::new(e.text("category")).small().color(p.dim));
                    });
                }
            },
        );
    }

    fn select(&mut self, e: &Element, kind: Kind, o: &Open, catalog: &Catalog) {
        self.selected = e.text("id").to_string();
        self.choice.clear();
        self.mount.clear();
        self.built = Default::default();
        self.problem.clear();
        self.bought.clear();
        self.lenient = false;
        self.rating = 1;
        self.qty = e.int("costfor").max(1);
        self.price = items::price_range(e).map_or(0.0, |(lo, _)| lo.to_string().parse().unwrap_or(0.0));
        if kind.is_ware() {
            let all = grades(o, catalog, kind, e);
            if !all.contains(&&*self.grade) {
                self.grade = all.first().map_or("Standard", |g| g).to_string();
            }
        }
    }

    fn offer(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        o: &mut Open,
        catalog: &Catalog,
        notice: &mut Option<Notice>,
    ) {
        let kind = self.kinds[self.kind].0;
        let Some(data) = catalog.by_id(kind.list().0, kind.list().1, &self.selected) else {
            nothing(ui, p, "Pick something to see what it costs.");
            return;
        };
        let name = data.text("name");
        let category = match data.text("category") {
            "" => String::new(),
            c => format!("{c}, "),
        };
        ui.label(RichText::new(name).font(strong(22.0)).color(p.accent));
        let book = catalog.list("books", "books").find(|b| b.text("code") == data.text("source"));
        let book = book.map_or(data.text("source"), |b| b.text("name"));
        ui.label(RichText::new(format!("{category}{book} {}", data.text("page"))).color(p.dim));

        let into = self.into.as_ref().map_or("", |i| &i.0).to_string();
        let path = items::find(&o.ch, &into);
        let chain = path.as_ref().map(|p| items::chain(&o.ch, p)).unwrap_or_default();
        let parent = chain.last().copied();
        let ctx = Context { ch: &o.ch, sheet: &o.sheet, catalog };
        let ratings = items::ratings(ctx, kind, data, parent);
        let grade = if kind.is_ware() { Some((kind, &*self.grade)) } else { None };
        let prices = Prices { ctx, geneware: Decimal::ONE };
        let (avail, law) =
            prices.availability(data.text("avail"), (self.rating, ratings.map_or(1, |r| r.0).into()), grade);
        let law = match law {
            "R" => " restricted",
            "F" => " forbidden",
            _ => "",
        };
        ui.label(format!("Availability {avail}{law}"));
        let facts = [
            ("Handling", "handling"),
            ("Speed", "speed"),
            ("Acceleration", "accel"),
            ("Body", "body"),
            ("Pilot", "pilot"),
            ("Sensor", "sensor"),
            ("Seats", "seats"),
            ("Slots", "slots"),
            ("Armor", "armor"),
            ("Damage", "damage"),
            ("AP", "ap"),
            ("Mode", "mode"),
            ("Ammo", "ammo"),
            ("Accuracy", "accuracy"),
            ("Recoil", "rc"),
            ("Device rating", "devicerating"),
            (
                "Capacity",
                if parent.is_some_and(|e| e.name == "armor") { "armorcapacity" } else { "capacity" },
            ),
            ("Mount", "mount"),
        ];
        let facts: Vec<String> = facts
            .iter()
            .filter(|(_, f)| !matches!(data.text(f), "" | "0" | "-"))
            .map(|(n, f)| format!("{n} {}", data.text(f)))
            .collect();
        if !facts.is_empty() {
            ui.label(facts.join(" · "));
        }
        ui.add_space(6.0);

        let asked = question(o, catalog, data);
        let mounts: Vec<String> = match parent.filter(|_| kind == Kind::Accessory) {
            Some(w) => {
                let (slots, used) = items::mounts(w);
                let open = |m: &&str| *m == "Internal" || slots.contains(m) && !used.contains(m);
                data.text("mount").split('/').filter(open).map(String::from).collect()
            }
            None => Vec::new(),
        };
        if !mounts.is_empty() && !mounts.contains(&self.mount) {
            self.mount = mounts[0].clone();
        }
        let ways = match parent.filter(|_| kind == Kind::WeaponMount) {
            Some(v) => mount_options(catalog, data, v).to_vec(),
            None => Vec::new(),
        };
        for ((_, options), chosen) in ways.iter().zip(&mut self.built) {
            if !options.iter().any(|x| x.text("name") == chosen) {
                *chosen = options.first().map_or("", |x| x.text("name")).to_string();
            }
        }
        egui::Grid::new("terms").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            if let Some((lo, hi)) = ratings {
                self.rating = self.rating.clamp(lo, hi);
                let l = ui.label("Rating");
                ui.add(egui::Slider::new(&mut self.rating, lo..=hi)).labelled_by(l.id);
                ui.end_row();
            } else {
                self.rating = 0;
            }
            if kind == Kind::Gear {
                let l = ui.label("Quantity");
                ui.add(egui::DragValue::new(&mut self.qty).range(1..=100_000)).labelled_by(l.id);
                ui.end_row();
            }
            if kind.is_ware() {
                ui.label("Grade");
                let all = grades(o, catalog, kind, data);
                egui::ComboBox::from_id_salt("grade").selected_text(&self.grade).width(220.0).show_ui(
                    ui,
                    |ui| {
                        for g in all {
                            ui.selectable_value(&mut self.grade, g.to_string(), g);
                        }
                    },
                );
                ui.end_row();
                if data.child("selectside").is_some() && parent.is_none_or(|p| p.text("location").is_empty())
                {
                    ui.label("Side");
                    ui.horizontal(|ui| {
                        for s in ["Left", "Right"] {
                            ui.selectable_value(&mut self.side, s, s);
                        }
                    });
                    ui.end_row();
                }
            }
            if mounts.len() > 1 {
                ui.label("Mount");
                ui.horizontal(|ui| {
                    for m in &mounts {
                        ui.selectable_value(&mut self.mount, m.clone(), m);
                    }
                });
                ui.end_row();
            }
            for ((what, options), chosen) in ways.iter().zip(&mut self.built) {
                ui.label(*what);
                egui::ComboBox::from_id_salt(what).selected_text(chosen.clone()).width(260.0).show_ui(
                    ui,
                    |ui| {
                        for x in options {
                            let (name, slots) = (x.text("name"), x.int("slots"));
                            let text = match slots {
                                0 => name.to_string(),
                                1 => format!("{name} (+1 slot)"),
                                n => format!("{name} (+{n} slots)"),
                            };
                            ui.selectable_value(chosen, name.to_string(), text);
                        }
                    },
                );
                ui.end_row();
            }
            if let Some(c) = &asked {
                let l = ui.label(c.question.split(" for ").next().unwrap_or("Choice"));
                ui.vertical(|ui| {
                    if !c.options.is_empty() {
                        let shown = if self.choice.is_empty() { "Choose" } else { &self.choice };
                        egui::ComboBox::from_id_salt("choice")
                            .selected_text(shown.to_string())
                            .width(260.0)
                            .show_ui(ui, |ui| {
                                for x in &c.options {
                                    ui.selectable_value(&mut self.choice, x.clone(), x);
                                }
                            });
                    }
                    if c.free {
                        ui.add(egui::TextEdit::singleline(&mut self.choice).desired_width(260.0))
                            .labelled_by(l.id);
                    }
                });
                ui.end_row();
            }
            if let Some((lo, hi)) = items::price_range(data) {
                let l = ui.label("Price");
                let f = |d: Decimal| d.to_string().parse::<f64>().unwrap_or(0.0);
                let drag = egui::DragValue::new(&mut self.price).range(f(lo)..=f(hi)).suffix("¥");
                ui.add(drag).labelled_by(l.id).on_hover_text(format!("{} to {}", money(lo), money(hi)));
                ui.end_row();
            }
            let l = ui.label("Markup");
            ui.add(egui::DragValue::new(&mut self.markup).range(-99.0..=1000.0).suffix("%"))
                .labelled_by(l.id)
                .on_hover_text("What the seller adds to the list price, or takes off");
            ui.end_row();
            ui.label("");
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.free, "Free").on_hover_text("Found, given or stolen: costs nothing");
                ui.checkbox(&mut self.discount, "Black market pipeline").on_hover_text("10% off");
                if kind == Kind::Gear && parent.is_none() {
                    ui.checkbox(&mut self.stack, "Add to pile")
                        .on_hover_text("If there is more of the same already");
                }
            });
            ui.end_row();
        });

        let decimal = |f: f64| Decimal::try_from(f).unwrap_or_default().round_dp(2);
        let (choice, grade, mount) = (self.choice.trim().to_string(), self.grade.clone(), self.mount.clone());
        let built = self.built.clone();
        let options: Vec<&str> = built.iter().map(|b| b.as_str()).filter(|b| !b.is_empty()).collect();
        let order = Order {
            kind,
            data,
            make: Make {
                options: &options,
                rating: self.rating,
                qty: if kind == Kind::Gear { self.qty.into() } else { Decimal::ONE },
                grade: &grade,
                choice: &choice,
                side: self.side,
                price: Some(decimal(self.price)),
                mount: &mount,
                extra_mount: "",
                from: "",
                improve: true,
            },
            into: &into,
            markup: decimal(self.markup),
            discount: self.discount,
            free: self.free,
            stack: self.stack,
        };
        let settings = o.settings.clone();
        let rules = Rules { lenient: self.lenient, ..Rules::new(&settings, catalog) };
        let unfit = !rules.problems(&o.ch, data, parent, self.side).is_empty();

        // Worked out only when something changed.
        let key = format!(
            "{} {} {built:?} {kind:?} {} {} {grade} {choice} {} {} {mount} {} {} {} {} {}",
            o.edits,
            self.selected,
            self.rating,
            self.qty,
            self.side,
            self.price,
            self.markup,
            self.discount,
            self.free,
            self.stack,
            self.lenient,
        );
        if self.quote.as_ref().is_none_or(|(k, _)| *k != key) {
            let mut copy = o.ch.clone();
            copy.root.set("nuyen", 1_000_000_000_000u64);
            let receipt = rules.buy(&mut copy, &order, "");
            let changes = changes(&o.sheet, &compute(&copy, &settings, catalog));
            self.quote = Some((key, Quote { receipt, changes }));
        }
        let quote = &self.quote.as_ref().expect("just made").1;
        ui.add_space(8.0);
        let balance = o.left(Currency::Nuyen);
        let waiting = asked.is_some() && choice.is_empty();
        let mut ready = !waiting;
        match &quote.receipt {
            Ok(r) => {
                let short = r.cost > balance;
                ready &= o.can_pay(Currency::Nuyen, r.cost);
                let color = if short { p.danger } else { p.warm };
                ui.label(RichText::new(format!("{}¥", money(r.cost))).font(mono(28.0)).color(color));
                if short {
                    let text = format!("{}¥ short", money(r.cost - balance));
                    ui.label(RichText::new(text).color(p.danger));
                }
                for c in &quote.changes {
                    ui.label(RichText::new(c).color(p.accent));
                }
                for w in &r.warnings {
                    ui.label(RichText::new(w).color(p.warm));
                }
                if !waiting {
                    for m in &r.missing {
                        ui.label(RichText::new(format!("Not applied yet: {m}")).color(p.warm));
                    }
                }
            }
            Err(e) => {
                ready = false;
                ui.label(RichText::new(e).color(p.danger));
            }
        }
        if unfit {
            ui.checkbox(&mut self.lenient, "The gamemaster allows it");
        }
        if waiting {
            ui.label(RichText::new("Make a choice above first.").color(p.dim));
        }
        ui.add_space(4.0);
        let text = RichText::new(if self.free { "Take" } else { "Buy" }).font(strong(19.0));
        if ui.add_enabled(ready, egui::Button::new(text).min_size(egui::vec2(120.0, 36.0))).clicked() {
            let mut result = Err(String::new());
            let date = crate::store::now();
            o.edit(catalog, |ch| result = rules.buy(ch, &order, &date));
            match result {
                Ok(r) => {
                    let what = if r.cost.is_zero() {
                        format!("Got {name}.")
                    } else {
                        format!("Bought {name} for {}¥.", money(r.cost))
                    };
                    self.problem.clear();
                    self.bought = what.clone();
                    *notice = Some(Notice { text: what, bad: false, more: r.missing });
                }
                Err(e) => self.problem = e,
            }
            self.quote = None;
        }
        if !self.problem.is_empty() {
            ui.label(RichText::new(&self.problem).color(p.danger));
        } else if !self.bought.is_empty() {
            ui.label(RichText::new(&self.bought).color(p.accent));
        }
        ui.add_space(6.0);
        crate::books::effects(ui, p, catalog, data);
        crate::books::passage(ui, p, data);
    }
}

/// Asks what to do with something that is no longer wanted.
pub struct Selling {
    pub guid: String,
    pub name: String,
    percent: f64,
    problem: String,
}

impl Selling {
    pub fn new(guid: &str, name: &str) -> Selling {
        Selling { guid: guid.into(), name: name.into(), percent: 50.0, problem: String::new() }
    }

    /// Returns whether it stays open.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        o: &mut Open,
        catalog: &Catalog,
        notice: &mut Option<Notice>,
    ) -> bool {
        let settings = o.settings.clone();
        let rules = Rules::new(&settings, catalog);
        let mut open = true;
        let shown = egui::Modal::new("selling".into()).show(ctx, |ui| {
            ui.set_width(430.0);
            ui.label(RichText::new(&self.name).font(strong(20.0)).color(p.accent));
            let price = rules.price(&o.ch, &o.sheet, &self.guid).unwrap_or_default();
            ui.label(format!("Worth {}¥ with everything in it.", money(price)));
            let mut percent = self.percent;
            ui.horizontal(|ui| {
                let l = ui.label("Sell for");
                ui.add(egui::DragValue::new(&mut percent).range(0.0..=100.0).suffix("%")).labelled_by(l.id);
            });
            self.percent = percent;
            ui.add_space(8.0);
            let share = Decimal::try_from(percent).unwrap_or_default().round_dp(2);
            ui.horizontal(|ui| {
                let mut result = None;
                if ui.button("Sell").clicked() {
                    let date = crate::store::now();
                    o.edit(catalog, |ch| result = Some(rules.sell(ch, &self.guid, share, &date)));
                }
                if ui
                    .button("Throw away")
                    .on_hover_text("Gone, for nothing. This cannot be undone.")
                    .clicked()
                {
                    o.edit(catalog, |ch| result = Some(rules.remove(ch, &self.guid).map(|_| Decimal::ZERO)));
                }
                if ui.button("Cancel").clicked() {
                    open = false;
                }
                match result {
                    Some(Ok(got)) => {
                        open = false;
                        let text = if got.is_zero() {
                            format!("{} is gone.", self.name)
                        } else {
                            format!("Sold {} for {}¥.", self.name, money(got))
                        };
                        *notice = Some(Notice { text, bad: false, more: Vec::new() });
                    }
                    Some(Err(e)) => self.problem = e,
                    None => {}
                }
            });
            if !self.problem.is_empty() {
                ui.label(RichText::new(&self.problem).color(p.danger));
            }
        });
        open && !shown.should_close()
    }
}
