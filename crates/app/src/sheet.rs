//! The character sheet.

use chummer_core::advance::Advance;
use chummer_core::bonus::Context;
use chummer_core::budget::by_priority;
use chummer_core::catalog::Catalog;
use chummer_core::character::{Character, Currency, Track};
use chummer_core::create::Part;
use chummer_core::dom::Element;
use chummer_core::engine::{Skill, Stat};
use chummer_core::items::{self, Kind, Prices};
use chummer_core::shop::{takes, Rules};
use chummer_core::traits::{self, Lesson, Path};
use chummer_core::vehicles::{self, mount_name, pair};
use chummer_core::weapons::{ammo_for, Shown, Weapon};
use eframe::egui::{self, RichText, Ui, Vec2};
use rust_decimal::Decimal;

use crate::app::Open;
use crate::books;
use crate::dice_panel::Test;
use crate::learn::{Learn, What};
use crate::life;
use crate::making::{self, stepper, Making};
use crate::market::{Market, Selling};
use crate::roster::{calling, species};
use crate::theme::{heading, mono, strong, Palette};
use crate::traits::{Asking, Bond, Pick, Picker};
use crate::widgets::{breakdown, card, monitor, nothing, stat_tile, tile, tile_size};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// Only for new characters.
    Creation,
    #[default]
    Overview,
    Skills,
    Combat,
    Gear,
    Vehicles,
    Magic,
    Contacts,
    Ledger,
    Bio,
}

impl Tab {
    const ALL: [(Tab, &'static str); 10] = [
        (Tab::Creation, "Creation"),
        (Tab::Overview, "Overview"),
        (Tab::Skills, "Skills"),
        (Tab::Combat, "Combat"),
        (Tab::Gear, "Gear & ware"),
        (Tab::Vehicles, "Vehicles"),
        (Tab::Magic, "Magic & Matrix"),
        (Tab::Contacts, "Contacts"),
        (Tab::Ledger, "Ledger"),
        (Tab::Bio, "Dossier"),
    ];
}

/// How the last thing that was tried went.
pub struct Notice {
    pub text: String,
    pub bad: bool,
    /// Effects that are not applied yet.
    pub more: Vec<String>,
}

/// A change to the character. Returns effects that are not applied.
type Deed = Box<dyn FnOnce(&Rules, &mut Character) -> Result<Vec<String>, String>>;

impl Act {
    pub fn run(f: impl FnOnce(&Rules, &mut Character) -> Result<Vec<String>, String> + 'static) -> Act {
        Act::Do(Box::new(f))
    }
}

/// Something asked for while the sheet was drawn.
pub enum Act {
    Do(Deed),
    Buy(&'static [Kind]),
    /// Guid and name.
    AddTo(String, String),
    Sell(String, String),
    Equip(String, bool),
    Wireless(String, bool),
    /// The guid of a weapon and a number of shots.
    Fire(String, i32),
    /// The guids of a weapon and of ammunition ("": charges), and shots.
    Load(String, String, i32),
    Unload(String),
    Spend(Advance),
    Learn(What),
    /// The guid of the expense.
    Undo(String),
    Pick(Pick),
    Ask(Asking),
    /// The guid of an adept power and how many levels are paid for.
    Power(String, i32),
    Discount(String, bool),
    PowerPoint,
    /// The guid of a focus.
    Unbond(String),
    Unlearn(String),
    /// The guid of a vehicle, which monitor, and the boxes filled.
    Damage(String, &'static str, i32),
}

/// Spends karma and says how it went.
pub fn spend(o: &mut Open, catalog: &Catalog, a: &Advance, lenient: bool) -> Notice {
    let settings = o.settings.clone();
    let rules = Rules { lenient, ..Rules::new(&settings, catalog) };
    let mut result = Ok(0);
    o.edit(catalog, |ch| result = rules.advance(ch, a, &crate::store::now()));
    match result {
        Ok(cost) => {
            let text = match o.ch.created() {
                true => format!("Done, for {cost} karma. The ledger can undo it."),
                false => "Done.".into(),
            };
            Notice { text, bad: false, more: Vec::new() }
        }
        Err(e) => Notice { text: format!("That did not work: {e}."), bad: true, more: Vec::new() },
    }
}

fn act(st: &mut State, o: &mut Open, catalog: &Catalog, act: Act) {
    let settings = o.settings.clone();
    let rules = Rules::new(&settings, catalog);
    st.notice = None;
    let creating = !o.ch.created();
    match act {
        Act::Do(f) => {
            let mut result = Ok(Vec::new());
            o.edit(catalog, |ch| result = f(&rules, ch));
            st.notice = match result {
                Ok(more) if more.is_empty() => None,
                Ok(more) => Some(Notice { text: "Done, but not all of it counts.".into(), bad: false, more }),
                Err(e) => {
                    Some(Notice { text: format!("That did not work: {e}."), bad: true, more: Vec::new() })
                }
            };
        }
        // Nothing was paid yet, so there is nothing to sell or to lose.
        Act::Sell(guid, _) if creating => {
            self::act(st, o, catalog, Act::run(move |rules, ch| rules.remove(ch, &guid).map(|_| Vec::new())))
        }
        Act::Ask(Asking::Drop(guid, _)) if creating => {
            let gone = move |rules: &Rules, ch: &mut Character| {
                rules.remove_quality(ch, &guid, true, "").map(|_| Vec::new())
            };
            self::act(st, o, catalog, Act::run(gone))
        }
        Act::Buy(kinds) => st.market = Some(Market::new(kinds)),
        Act::AddTo(guid, name) => {
            let kinds = takes(&o.ch, catalog, &guid);
            st.market = Some(Market::into(&guid, &name, kinds));
        }
        Act::Sell(guid, name) => st.selling = Some(Selling::new(&guid, &name)),
        Act::Equip(guid, on) => o.edit(catalog, |ch| rules.set_equipped(ch, &guid, on)),
        Act::Wireless(guid, on) => {
            let mut more = Vec::new();
            let weapon = o.sheet.weapons.iter().any(|w| w.guid == guid);
            o.edit(catalog, |ch| {
                more = if weapon {
                    rules.set_weapon_wireless(ch, &guid, on)
                } else {
                    rules.set_wireless(ch, &guid, on)
                }
            });
            if !more.is_empty() {
                let text = "Wireless is on, but not all of it counts.".into();
                st.notice = Some(Notice { text, bad: false, more });
            }
        }
        Act::Fire(guid, n) => {
            let mut result = Ok(0);
            o.edit(catalog, |ch| result = rules.fire(ch, &guid, n));
            st.notice = result.err().map(|e| Notice { text: format!("{e}."), bad: true, more: Vec::new() });
        }
        Act::Load(guid, ammo, n) => {
            let mut result = Ok(0);
            o.edit(catalog, |ch| result = rules.load(ch, &guid, &ammo, n));
            st.notice = match result {
                Ok(got) if got < n => {
                    let text = format!("Only {got} of {n} shots: that was all there is.");
                    Some(Notice { text, bad: false, more: Vec::new() })
                }
                Ok(_) => None,
                Err(e) => Some(Notice { text: format!("Not loaded: {e}."), bad: true, more: Vec::new() }),
            };
        }
        Act::Unload(guid) => o.edit(catalog, |ch| {
            let _ = rules.unload(ch, &guid);
        }),
        Act::Spend(a) => st.notice = Some(spend(o, catalog, &a, false)),
        Act::Learn(what) => st.learn = Some(Learn::new(what)),
        Act::Pick(pick) => st.picker = Some(Picker::new(pick)),
        Act::Ask(a) => st.asking = Some(a),
        Act::Power(..) | Act::Discount(..) | Act::PowerPoint | Act::Unbond(_) | Act::Unlearn(_) => {
            let mut result = Ok(None);
            o.edit(catalog, |ch| {
                result = match &act {
                    Act::Power(guid, n) => rules.set_power(ch, guid, *n).map(|_| None),
                    Act::Discount(guid, on) => rules.set_discount(ch, guid, *on).map(|_| None),
                    Act::Unbond(guid) => rules.unbond(ch, guid).map(|_| None),
                    Act::Unlearn(guid) => rules.unlearn(ch, guid).map(|_| None),
                    _ => rules.buy_power_point(ch, &crate::store::now()).map(Some),
                }
            });
            st.notice = match result {
                Ok(None) => None,
                Ok(Some(_)) if creating => None,
                Ok(Some(cost)) => {
                    let text = format!("One more power point, for {cost} karma.");
                    Some(Notice { text, bad: false, more: Vec::new() })
                }
                Err(e) => {
                    Some(Notice { text: format!("That did not work: {e}."), bad: true, more: Vec::new() })
                }
            };
        }
        Act::Damage(guid, field, n) => o.edit(catalog, |ch| {
            if let Some(path) = items::find(ch, &guid) {
                if let Some(v) = items::at_mut(ch, &path) {
                    v.set(field, n);
                }
            }
        }),
        Act::Undo(guid) => {
            let mut result = Ok(());
            o.edit(catalog, |ch| result = rules.undo(ch, &guid));
            st.notice = Some(match result {
                Ok(()) => Notice { text: "Undone.".into(), bad: false, more: Vec::new() },
                Err(e) => Notice { text: format!("Not undone: {e}."), bad: true, more: Vec::new() },
            });
        }
    }
}

pub struct State {
    making: Making,
    market: Option<Market>,
    selling: Option<Selling>,
    learn: Option<Learn>,
    picker: Option<Picker>,
    asking: Option<Asking>,
    notice: Option<Notice>,
    pub tab: Tab,
    skill_filter: String,
    all_skills: bool,
    currency: Currency,
    amount: String,
    reason: String,
    ledger_error: String,
    portrait: Option<Option<egui::TextureHandle>>,
}

impl State {
    /// Closes what is in front of the sheet.
    pub fn close_windows(&mut self) {
        (self.market, self.selling, self.learn, self.picker, self.asking) = (None, None, None, None, None);
    }

    /// Where to start with a character.
    pub fn new(o: &Open) -> State {
        let new = !o.ch.created();
        State { tab: if new { Tab::Creation } else { Tab::Overview }, all_skills: new, ..State::default() }
    }
}

impl Default for State {
    fn default() -> Self {
        State {
            making: Making::default(),
            market: None,
            selling: None,
            learn: None,
            picker: None,
            asking: None,
            notice: None,
            tab: Tab::default(),
            skill_filter: String::new(),
            all_skills: false,
            currency: Currency::Karma,
            amount: String::new(),
            reason: String::new(),
            ledger_error: String::new(),
            portrait: None,
        }
    }
}

/// Shows the open character. Returns the test that was clicked, if any.
pub fn show(ui: &mut Ui, p: &Palette, st: &mut State, o: &mut Open, catalog: &Catalog) -> Option<Test> {
    let mut test = None;
    header(ui, p, st, o);
    for w in &o.warnings {
        ui.label(RichText::new(w).color(p.warm));
    }
    let creating = !o.ch.created();
    if creating {
        making::bar(ui, p, o);
    } else if st.tab == Tab::Creation {
        st.tab = Tab::Overview;
    }
    if let Some(n) = &st.notice {
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&n.text).color(if n.bad { p.danger } else { p.accent }));
            if !n.more.is_empty() {
                ui.label(RichText::new(format!("Not applied yet: {}.", n.more.join(", "))).color(p.warm));
            }
            close = ui.small_button("OK").clicked();
        });
        if close {
            st.notice = None;
        }
    }
    ui.horizontal_wrapped(|ui| {
        // The ledger starts with play.
        for (tab, name) in
            Tab::ALL.into_iter().filter(|t| t.0 != if creating { Tab::Ledger } else { Tab::Creation })
        {
            ui.selectable_value(&mut st.tab, tab, name);
        }
    });
    ui.add_space(6.0);
    let mut acts = Vec::new();
    let id = format!("{:?}", st.tab);
    egui::ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, |ui| {
        // room for the scroll bar
        ui.set_width(ui.available_width() - 8.0);
        match st.tab {
            Tab::Creation => making::page(ui, p, &mut st.making, o, catalog, &mut acts),
            Tab::Overview => overview(ui, p, o, catalog, &mut test, &mut acts),
            Tab::Skills => skills(ui, p, st, o, &mut test, &mut acts),
            Tab::Combat => combat(ui, p, o, catalog, &mut test, &mut acts),
            Tab::Gear => gear(ui, p, o, catalog, &mut acts),
            Tab::Vehicles => garage(ui, p, o, catalog, &mut acts),
            Tab::Magic => magic(ui, p, o, catalog, &mut acts),
            Tab::Contacts => life::contacts(ui, p, o, &mut acts),
            Tab::Ledger => ledger(ui, p, st, o, catalog, &mut acts),
            Tab::Bio => life::dossier(ui, p, o, &mut acts),
        }
    });
    for a in acts {
        act(st, o, catalog, a);
    }
    let ctx = ui.ctx().clone();
    if st.market.as_mut().is_some_and(|m| !m.show(&ctx, p, o, catalog, &mut st.notice)) {
        st.market = None;
    }
    if st.selling.as_mut().is_some_and(|m| !m.show(&ctx, p, o, catalog, &mut st.notice)) {
        st.selling = None;
    }
    if st.making.modules.as_mut().is_some_and(|m| !m.show(&ctx, p, o, catalog, &mut st.notice)) {
        st.making.modules = None;
    }
    if st.learn.as_mut().is_some_and(|m| !m.show(&ctx, p, o, catalog, &mut st.notice)) {
        st.learn = None;
    }
    if st.picker.as_mut().is_some_and(|m| !m.show(&ctx, p, o, catalog, &mut st.notice)) {
        st.picker = None;
    }
    if st.asking.as_mut().is_some_and(|m| !m.show(&ctx, p, o, catalog, &mut st.notice)) {
        st.asking = None;
    }
    test
}

/// A button that spends karma, if there is anything to spend it on.
fn raise(
    ui: &mut Ui,
    o: &Open,
    what: &str,
    cost: Option<i32>,
    a: impl FnOnce() -> Advance,
    acts: &mut Vec<Act>,
) {
    let Some(cost) = cost.filter(|_| o.ch.created()) else {
        return;
    };
    let enough = o.can_pay(Currency::Karma, cost.into());
    let r =
        ui.add_enabled(enough, egui::Button::new(RichText::new(format!("+1 for {cost}")).small()).small());
    let label = format!("Raise {what}");
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enough, &label));
    let r = r.on_hover_text(format!("{label} for {cost} karma"));
    let r = r.on_disabled_hover_text(format!("{label} takes {cost} karma, more than there is"));
    if r.clicked() {
        acts.push(Act::Spend(a()));
    }
}

pub fn money(d: Decimal) -> String {
    let s = d.round_dp(2).normalize().to_string();
    let (sign, s) = s.strip_prefix('-').map_or(("", s.as_str()), |s| ("-", s));
    let (whole, fraction) = s.split_once('.').unwrap_or((s, ""));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    let dot = if fraction.is_empty() { "" } else { "." };
    format!("{sign}{out}{dot}{fraction}")
}

fn header(ui: &mut Ui, p: &Palette, st: &mut State, o: &Open) {
    let picture = st.portrait.get_or_insert_with(|| {
        crate::roster::portrait(&o.ch)
            .map(|i| ui.ctx().load_texture("portrait", i, egui::TextureOptions::LINEAR))
    });
    ui.horizontal(|ui| {
        if let Some(t) = picture {
            ui.image((t.id(), Vec2::splat(84.0)));
            ui.add_space(4.0);
        }
        ui.vertical(|ui| {
            ui.label(RichText::new(o.ch.display_name().to_uppercase()).font(heading(28.0)).color(p.text));
            let phase = if o.ch.created() { "Career" } else { "In creation" };
            let line = format!("{} · {} · {phase} · {}", species(&o.ch), calling(&o.ch), o.settings.name);
            ui.label(RichText::new(line).font(strong(16.0)).color(p.accent));
            ui.horizontal(|ui| {
                let figure = |ui: &mut Ui, name: &str, v: String| {
                    ui.label(RichText::new(name).color(p.dim));
                    ui.label(RichText::new(v).font(mono(16.0)).color(p.warm));
                    ui.add_space(10.0);
                };
                figure(ui, "Karma", money(o.left(Currency::Karma)));
                figure(ui, "Nuyen", format!("{}¥", money(o.left(Currency::Nuyen))));
                figure(ui, "Essence", format!("{:.2}", o.sheet.essence));
                figure(ui, "Street cred", o.sheet.street_cred.to_string());
                figure(ui, "Notoriety", o.sheet.notoriety.to_string());
            });
        });
    });
    ui.add_space(4.0);
}

/// Attributes this character can use.
fn attribute_shown(o: &Open, abbrev: &str) -> bool {
    let on = |f: &str| o.ch.root.flag(f);
    match abbrev {
        "MAG" => on("magenabled"),
        "RES" => on("resenabled"),
        "DEP" => on("depenabled"),
        // Initiative and Essence are shown elsewhere.
        "INI" | "ESS" | "MAGAdept" => false,
        _ => true,
    }
}

fn overview(
    ui: &mut Ui,
    p: &Palette,
    o: &mut Open,
    catalog: &Catalog,
    test: &mut Option<Test>,
    acts: &mut Vec<Act>,
) {
    card(ui, p, "Attributes", |ui| {
        if !o.ch.created() {
            making::legend(ui, p, by_priority(&o.ch));
        }
        let size = tile_size(ui, 84.0, 82.0);
        ui.horizontal_wrapped(|ui| {
            for a in o.sheet.attributes.iter().filter(|a| attribute_shown(o, &a.abbrev)) {
                let sub = if a.total == a.natural {
                    format!("max {}", a.max)
                } else {
                    format!("{} natural", a.natural)
                };
                let points = by_priority(&o.ch);
                let room = if o.ch.created() || !points { 28.0 } else { 56.0 };
                let layout = egui::Layout::top_down(egui::Align::Center);
                ui.allocate_ui_with_layout(size + Vec2::new(0.0, room), layout, |ui| {
                    tile(ui, p, size, &a.abbrev, &a.total.to_string(), &sub, false).on_hover_ui(|ui| {
                        breakdown(ui, p, &a.abbrev, &a.parts, a.total);
                        ui.label(format!("Maximum {}, augmented {}", a.max, a.augmented_max));
                    });
                    raise(ui, o, &a.abbrev, a.raise, || Advance::Attribute(a.abbrev.clone()), acts);
                    if !o.ch.created() {
                        ui.vertical(|ui| {
                            let part = Part::Attribute(a.abbrev.clone());
                            stepper(ui, p, o, &part, &a.abbrev, points, acts);
                        });
                    }
                });
            }
        });
    });

    let mut edit: Option<(Track, i32)> = None;
    let mut edge = None;
    ui.columns(2, |cols| {
        card(&mut cols[0], p, "Condition", |ui| {
            let s = &o.sheet;
            ui.horizontal_top(|ui| {
                let boxes = (s.physical_cm.value, s.cm_overflow);
                let name = if s.is_ai { "Core" } else { "Physical" };
                if let Some(v) = monitor(ui, p, name, o.ch.filled(Track::Physical), boxes, s.cm_threshold) {
                    edit = Some((Track::Physical, v));
                }
                ui.add_space(18.0);
                if s.stun_cm.value > 0 {
                    let boxes = (s.stun_cm.value, 0);
                    if let Some(v) = monitor(ui, p, "Stun", o.ch.filled(Track::Stun), boxes, s.cm_threshold) {
                        edit = Some((Track::Stun, v));
                    }
                }
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    let total = s.total("EDG");
                    let used = o.ch.edge_used();
                    ui.label(RichText::new("Edge").font(strong(16.0)));
                    let left = RichText::new(format!("{} / {total}", total - used)).font(mono(24.0));
                    ui.label(left.color(p.accent));
                    if ui.add_enabled(used < total, egui::Button::new("Spend")).clicked() {
                        edge = Some(used + 1);
                    }
                    if ui.add_enabled(used > 0, egui::Button::new("Regain")).clicked() {
                        edge = Some(used - 1);
                    }
                });
            });
            if s.wound_modifier != 0 {
                let text = format!("Wound modifier {}", s.wound_modifier);
                ui.label(RichText::new(text).font(strong(17.0)).color(p.danger));
            }
            if s.sustaining_penalty != 0 {
                let text = format!("Sustaining {}", s.sustaining_penalty);
                ui.label(RichText::new(text).font(strong(17.0)).color(p.warm));
            }
        });
        let ui = &mut cols[1];
        card(ui, p, "Limits", |ui| {
            let size = tile_size(ui, 88.0, 64.0);
            ui.horizontal_wrapped(|ui| {
                let s = &o.sheet;
                stat_tile(ui, p, size, "Physical", &s.limit_physical, false);
                stat_tile(ui, p, size, "Mental", &s.limit_mental, false);
                stat_tile(ui, p, size, "Social", &s.limit_social, false);
                if attribute_shown(o, "MAG") {
                    tile(ui, p, size, "Astral", &s.limit_astral.to_string(), "", false);
                }
            });
        });
        card(ui, p, "Initiative and movement", |ui| {
            let size = tile_size(ui, 105.0, 64.0);
            let s = &o.sheet;
            ui.horizontal_wrapped(|ui| {
                let i = &s.initiative;
                tile(ui, p, size, "Initiative", &format!("{}+{}d6", i.value, i.dice), "", false);
                if let Some(i) = &s.astral_initiative {
                    tile(ui, p, size, "Astral", &format!("{}+{}d6", i.value, i.dice), "", false);
                }
                if let Some((walk, run, sprint)) = s.movement {
                    let n = |d: Decimal| d.round_dp(1).normalize().to_string();
                    tile(ui, p, size, "Walk / run", &format!("{}/{}", n(walk), n(run)), "", false)
                        .on_hover_text("Meters per combat turn");
                    tile(ui, p, size, "Sprint", &format!("+{}", n(sprint)), "", false)
                        .on_hover_text("Meters per hit");
                }
            });
        });
    });
    if let Some((track, v)) = edit {
        let max = match track {
            Track::Physical => o.sheet.physical_cm.value + o.sheet.cm_overflow,
            Track::Stun => o.sheet.stun_cm.value,
        };
        o.edit(catalog, |ch| ch.set_filled(track, v, max));
    }
    if let Some(v) = edge {
        let total = o.sheet.total("EDG");
        o.edit(catalog, |ch| ch.set_edge_used(v, total));
    }

    card(ui, p, "Tests", |ui| {
        let size = tile_size(ui, 118.0, 64.0);
        let s = &o.sheet;
        ui.horizontal_wrapped(|ui| {
            let mut roll = |ui: &mut Ui, name: &str, stat: &Stat| {
                if stat_tile(ui, p, size, name, stat, true).clicked() {
                    *test = Some(Test { name: name.into(), pool: stat.value, limit: None });
                }
            };
            roll(ui, "Dodge", &s.dodge);
            roll(ui, "Soak", &s.damage_resistance);
            roll(ui, "Surprise", &s.surprise);
            roll(ui, "Composure", &s.composure);
            roll(ui, "Judge intentions", &s.judge_intentions);
            roll(ui, "Memory", &s.memory);
            roll(ui, "Lift and carry", &s.lift_carry);
            for (name, v) in [("Physical recovery", s.physical_recovery), ("Stun recovery", s.stun_recovery)]
            {
                if tile(ui, p, size, name, &v.to_string(), "", true).clicked() {
                    *test = Some(Test { name: name.into(), pool: v, limit: None });
                }
            }
        });
    });
    if !o.sheet.situational.is_empty() {
        card(ui, p, "Situational modifiers", |ui| {
            for s in &o.sheet.situational {
                ui.label(s);
            }
        });
    }
    qualities(ui, p, o, acts);
}

/// A button with a name for screen readers and tests.
pub fn named(ui: &mut Ui, text: &str, name: String, on: bool) -> egui::Response {
    let r = ui.add_enabled(on, egui::Button::new(text));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, on, &name));
    r
}

/// A small button with a name for screen readers and tests.
pub fn little(ui: &mut Ui, text: &str, name: String, on: bool) -> egui::Response {
    let r = ui.add_enabled(on, egui::Button::new(RichText::new(text).font(mono(13.0))).small());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, on, &name));
    r
}

fn qualities(ui: &mut Ui, p: &Palette, o: &Open, acts: &mut Vec<Act>) {
    card(ui, p, "Qualities", |ui| {
        ui.horizontal(|ui| {
            if ui.button("Gain a quality").clicked() {
                acts.push(Act::Pick(Pick::Quality));
            }
        });
        ui.columns(2, |cols| {
            for (ui, kind) in cols.iter_mut().zip(["Positive", "Negative"]) {
                let color = if kind == "Positive" { p.accent } else { p.warm };
                ui.label(RichText::new(kind).font(strong(16.0)).color(color));
                let mut seen: Vec<String> = Vec::new();
                let all = || o.ch.items("qualities", "quality").filter(|q| q.text("qualitytype") == kind);
                for q in all() {
                    let name = titled(q);
                    if seen.contains(&name) {
                        continue;
                    }
                    // Levels are the same quality more than once.
                    let levels: Vec<&Element> = all().filter(|x| titled(x) == name).collect();
                    let given = |q: &&&Element| match q.text("qualitysource") {
                        "Selected" | "LifeModule" => false,
                        "MetatypeRemovable" => o.ch.created(),
                        _ => true,
                    };
                    let bought = levels.iter().rev().find(|q| !given(q));
                    ui.horizontal(|ui| {
                        match bought {
                            Some(q) => {
                                if little(ui, "x", format!("Remove {name}"), true)
                                    .on_hover_text("Buy it off or take it away")
                                    .clicked()
                                {
                                    let drop = Asking::Drop(q.text("guid").into(), name.clone());
                                    acts.push(Act::Ask(drop));
                                }
                            }
                            None => {
                                ui.add_space(35.0);
                            }
                        }
                        let mut text = name.clone();
                        if levels.len() > 1 {
                            text += &format!(" ×{}", levels.len());
                        }
                        let color = if bought.is_some() { p.text } else { p.dim };
                        books::name(ui, RichText::new(text).color(color), q).on_hover_ui(|ui| {
                            ui.label(format!("{} {}", q.text("source"), q.text("page")));
                            ui.label(format!("{} karma", q.text("bp")));
                            if bought.is_none() {
                                ui.label("Comes with something else");
                            }
                            if !q.text("notes").is_empty() {
                                ui.label(q.text("notes"));
                            }
                        });
                    });
                    seen.push(name);
                }
                if seen.is_empty() {
                    nothing(ui, p, "None.");
                }
            }
        });
    });
}

/// A name with the choice that was made for it: "Allergy (Gold)".
fn titled(e: &Element) -> String {
    match e.text("extra") {
        "" => e.text("name").to_string(),
        extra => format!("{} ({extra})", e.text("name")),
    }
}

fn skills(ui: &mut Ui, p: &Palette, st: &mut State, o: &Open, test: &mut Option<Test>, acts: &mut Vec<Act>) {
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut st.skill_filter).hint_text("Find a skill").desired_width(220.0),
        );
        ui.checkbox(&mut st.all_skills, "Show skills without a rating");
        if ui.button("New knowledge skill").clicked() {
            acts.push(Act::Learn(What::Knowledge));
        }
    });
    let filter = st.skill_filter.to_lowercase();
    let shown = |k: &&Skill| {
        (k.rating > 0 || k.native_language || st.all_skills || !filter.is_empty())
            && k.enabled
            && format!("{} {} {}", k.name, k.category, k.group).to_lowercase().contains(&filter)
    };
    let groups: Vec<_> = o
        .sheet
        .skill_groups
        .iter()
        .filter(|g| g.name.to_lowercase().contains(&filter))
        .filter(|g| g.rating > 0 && !g.broken || st.all_skills)
        .filter(|g| o.sheet.skills.iter().any(|k| k.group == g.name && k.enabled))
        .collect();
    if !groups.is_empty() {
        let creating = !o.ch.created();
        card(ui, p, "Skill groups", |ui| {
            if creating {
                making::legend(ui, p, by_priority(&o.ch));
            }
            let across = (ui.available_width() / if creating { 345.0 } else { 230.0 }).max(1.0) as usize;
            egui::Grid::new("groups").num_columns(across * 3).spacing([10.0, 4.0]).show(ui, |ui| {
                for (i, g) in groups.into_iter().enumerate() {
                    ui.label(RichText::new(&g.name).font(strong(17.0)));
                    let text = if g.broken { "broken".into() } else { g.rating.to_string() };
                    ui.label(RichText::new(text).font(mono(15.0)).color(p.accent));
                    let what = format!("{} group", g.name);
                    ui.horizontal(|ui| {
                        raise(ui, o, &what, g.raise, || Advance::SkillGroup(g.guid.clone()), acts);
                        if creating {
                            let part = Part::SkillGroup(g.guid.clone());
                            stepper(ui, p, o, &part, &what, by_priority(&o.ch), acts);
                        }
                        ui.add_space(14.0);
                    });
                    if (i + 1) % across == 0 {
                        ui.end_row();
                    }
                }
            });
        });
    }
    ui.columns(2, |cols| {
        for (ui, knowledge) in cols.iter_mut().zip([false, true]) {
            card(ui, p, if knowledge { "Knowledge" } else { "Active skills" }, |ui| {
                let list: Vec<&Skill> =
                    o.sheet.skills.iter().filter(|k| k.knowledge == knowledge).filter(shown).collect();
                if list.is_empty() {
                    nothing(ui, p, "No skills to show.");
                }
                // The name takes what the fixed parts of a row leave.
                let fixed = match (o.ch.created(), knowledge) {
                    (true, _) => 290.0,
                    (false, false) => 370.0,
                    (false, true) => 440.0,
                };
                let name = (ui.available_width() - fixed).max(90.0);
                egui::Grid::new(knowledge).num_columns(4).striped(true).min_col_width(30.0).show(ui, |ui| {
                    for k in list {
                        skill_row(ui, p, o, k, name, test, acts);
                        ui.end_row();
                    }
                });
            });
        }
    });
}

fn skill_row(
    ui: &mut Ui,
    p: &Palette,
    o: &Open,
    k: &Skill,
    name_width: f32,
    test: &mut Option<Test>,
    acts: &mut Vec<Act>,
) {
    if k.native_language {
        ui.label(RichText::new("N").font(mono(16.0)).color(p.accent)).on_hover_text("Native language");
    } else if k.pool.value == 0 {
        ui.label(RichText::new("-").color(p.dim)).on_hover_text("Cannot be used untrained");
    } else {
        let text = RichText::new(format!("{:>2}", k.pool.value)).font(mono(17.0)).color(p.accent);
        let button = ui.add(egui::Button::new(text).min_size(Vec2::new(40.0, 0.0)));
        if button.on_hover_ui(|ui| breakdown(ui, p, &k.name, &k.pool.parts, k.pool.value)).clicked() {
            *test = Some(Test { name: k.name.clone(), pool: k.pool.value, limit: None });
        }
    }
    ui.vertical(|ui| {
        ui.set_width(name_width);
        ui.label(RichText::new(&k.name).font(strong(17.0)));
        if k.specializations.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (name, bonus) in &k.specializations {
                let text = RichText::new(format!("{name} +{bonus}")).small().color(p.warm);
                if ui.add(egui::Button::new(text).small().frame(false)).clicked() && k.pool.value > 0 {
                    *test = Some(Test {
                        name: format!("{} ({name})", k.name),
                        pool: k.pool.value + bonus,
                        limit: None,
                    });
                }
                if !o.ch.created() && little(ui, "x", format!("Remove {name} of {}", k.name), true).clicked()
                {
                    let (guid, name) = (k.guid.clone(), name.clone());
                    acts.push(Act::run(move |rules, ch| {
                        rules.unspecialize(ch, &guid, &name).map(|()| Vec::new())
                    }));
                }
            }
            if !o.ch.created() && by_priority(&o.ch) && k.paid_specializations() > 0 {
                let mut on = k.specializes_with_karma();
                let r = ui.checkbox(&mut on, RichText::new("karma").small());
                if r.on_hover_text("Pay the specializations with karma, not skill points").clicked() {
                    let guid = k.guid.clone();
                    acts.push(Act::run(move |rules, ch| {
                        rules.specialize_with_karma(ch, &guid, on);
                        Ok(Vec::new())
                    }));
                }
            }
        });
    });
    let hover = if k.group.is_empty() {
        "Attribute and rating".to_string()
    } else {
        format!("Attribute and rating. Part of the {} group", k.group)
    };
    ui.label(RichText::new(format!("{} {}", k.attribute, k.rating)).font(mono(14.0)).color(p.dim))
        .on_hover_text(hover);
    // A cell even when there is no button, so the columns stay in line.
    ui.horizontal(|ui| {
        raise(ui, o, &k.name, k.raise, || Advance::Skill(k.guid.clone()), acts);
        if !o.ch.created() {
            if k.knowledge {
                let guid = k.guid.clone();
                if little(ui, "x", format!("Forget {}", k.name), true).clicked() {
                    acts.push(Act::run(move |rules, ch| {
                        rules.drop_knowledge(ch, &guid);
                        Ok(Vec::new())
                    }));
                }
            }
            if k.category == "Language" {
                let mut on = k.native_language;
                let r = ui.checkbox(&mut on, RichText::new("native").small());
                let label = format!("{} is native", k.name);
                r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, &label));
                if r.clicked() {
                    let guid = k.guid.clone();
                    acts.push(Act::run(move |rules, ch| {
                        rules.set_native(ch, &guid, on).map(|()| Vec::new())
                    }));
                }
            }
            if !k.native_language {
                let points = k.knowledge || by_priority(&o.ch);
                stepper(ui, p, o, &Part::Skill(k.guid.clone()), &k.name, points, acts);
            }
        }
        let may = o.ch.created() || k.learned > 0 && !k.native_language;
        if let Some(cost) = k.specialize.filter(|_| may) {
            let r =
                ui.add(egui::Button::new(RichText::new("+ spec").small().color(p.dim)).small().frame(false));
            let label = format!("Specialize {}", k.name);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
            if r.on_hover_text(format!("Another specialization, {cost} karma")).clicked() {
                acts.push(Act::Learn(What::Specialization(k.guid.clone(), k.name.clone())));
            }
        }
    });
}

fn combat(
    ui: &mut Ui,
    p: &Palette,
    o: &Open,
    catalog: &Catalog,
    test: &mut Option<Test>,
    acts: &mut Vec<Act>,
) {
    let s = &o.sheet;
    card(ui, p, "Defense", |ui| {
        let size = tile_size(ui, 118.0, 64.0);
        ui.horizontal_wrapped(|ui| {
            for (name, stat, click) in
                [("Armor", &s.armor, false), ("Soak", &s.damage_resistance, true), ("Dodge", &s.dodge, true)]
            {
                if stat_tile(ui, p, size, name, stat, click).clicked() {
                    *test = Some(Test { name: name.into(), pool: stat.value, limit: None });
                }
            }
            if s.armor_encumbrance != 0 {
                tile(ui, p, size, "Encumbrance", &s.armor_encumbrance.to_string(), "", false)
                    .on_hover_text("Penalty to Agility and Reaction, already counted");
            }
        });
    });
    card(ui, p, "Weapons", |ui| weapons(ui, p, o, catalog, test, acts));
    ui.columns(2, |cols| {
        for (ui, (title, list, name, kind, empty)) in cols.iter_mut().zip([
            ("Weapons carried", "weapons", "weapon", &[Kind::Weapon], "No weapons."),
            ("Armor", "armors", "armor", &[Kind::Armor], "No armor."),
        ]) {
            card(ui, p, title, |ui| {
                buy_button(ui, if list == "weapons" { "Buy a weapon" } else { "Buy armor" }, kind, acts);
                tree(
                    &mut Shelf { p, o, catalog, acts: Some(acts) },
                    ui,
                    o.ch.items(list, name).collect(),
                    list,
                    empty,
                )
            });
        }
    });
}

fn weapons(
    ui: &mut Ui,
    p: &Palette,
    o: &Open,
    catalog: &Catalog,
    test: &mut Option<Test>,
    acts: &mut Vec<Act>,
) {
    if o.sheet.weapons.is_empty() {
        nothing(ui, p, "No weapons.");
        return;
    }
    let why = |r: egui::Response, w: &Shown| {
        if !w.why.is_empty() {
            r.on_hover_text(w.why.join("\n"));
        }
    };
    egui::ScrollArea::horizontal().show(ui, |ui| {
        egui::Grid::new("weapons").num_columns(10).striped(true).spacing([18.0, 8.0]).show(ui, |ui| {
            for h in ["Pool", "Weapon", "Acc", "Damage", "AP", "Mode", "RC", "Reach", "Ammo", "Wireless"] {
                ui.label(RichText::new(h).font(strong(15.0)).color(p.dim));
            }
            ui.end_row();
            for w in &o.sheet.weapons {
                match w.pool.as_ref().filter(|s| s.value > 0) {
                    Some(pool) => {
                        let v = pool.value;
                        let text = RichText::new(format!("{v:>2}")).font(mono(17.0)).color(p.accent);
                        let parts = pool.parts.iter().enumerate().map(|(i, (n, v))| {
                            if i == 0 {
                                format!("{n} {v}")
                            } else {
                                format!("{n} {v:+}")
                            }
                        });
                        let hover = format!("{}\n{}", w.skill, parts.collect::<Vec<_>>().join("\n"));
                        let r = ui.button(text).on_hover_text(hover);
                        let label = format!("Attack with {}, {v} dice", w.name);
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
                        if r.clicked() {
                            let limit = w.accuracy.text.parse().ok();
                            *test = Some(Test { name: w.name.clone(), pool: v, limit });
                        }
                    }
                    None => {
                        ui.label(RichText::new("-").color(p.dim))
                            .on_hover_text(format!("No {} skill", w.skill));
                    }
                }
                ui.vertical(|ui| {
                    ui.set_min_width(210.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let color = if w.equipped { p.text } else { p.dim };
                    ui.label(RichText::new(&w.name).font(strong(17.0)).color(color)).on_hover_ui(|ui| {
                        ui.label(&w.category);
                        ui.label(format!("Concealability {}", w.conceal.text));
                        if !w.equipped {
                            ui.label("Not equipped");
                        }
                    });
                    if !w.vehicle.is_empty() {
                        ui.label(RichText::new(format!("on {}", w.vehicle)).small().color(p.warm));
                        if let Some(pilot) = &w.pilot_pool {
                            let text = format!("On its own: {} dice", pilot.value);
                            let r = ui.button(RichText::new(text).small());
                            let parts = pilot.parts.iter().map(|(n, v)| format!("{n} {v:+}"));
                            let why = parts.collect::<Vec<_>>().join("\n");
                            if r.on_hover_text(why).clicked() {
                                let name = format!("{} on {}", w.name, w.vehicle);
                                let limit = w.accuracy.text.parse().ok();
                                *test = Some(Test { name, pool: pilot.value, limit });
                            }
                        }
                    }
                    if !w.part_of.is_empty() {
                        ui.label(RichText::new(format!("on {}", w.part_of)).small().color(p.dim));
                    }
                    for r in &w.ranges {
                        let far = |b: &String| b.rsplit('-').next().unwrap_or("").to_string();
                        let bands: Vec<String> = r.bands.iter().map(far).filter(|b| !b.is_empty()).collect();
                        let text = format!("{} m", bands.join(" / "));
                        ui.label(RichText::new(text).small().color(p.dim)).on_hover_ui(|ui| {
                            ui.label(format!("Ranges: {}", r.name));
                            let names = ["Short", "Medium", "Long", "Extreme"];
                            for ((n, b), d) in names.iter().zip(&r.bands).zip(w.range_dice) {
                                if !b.is_empty() {
                                    ui.label(format!("{n} {b} m: {d} dice"));
                                }
                            }
                        });
                    }
                });
                for v in [&w.accuracy, &w.damage, &w.ap, &w.mode, &w.rc, &w.reach] {
                    why(ui.label(RichText::new(&v.text).font(mono(15.0))), v);
                }
                ammo(ui, p, o, catalog, w, acts);
                match w.wireless {
                    Some(mut on) => {
                        let r = ui
                            .checkbox(&mut on, "")
                            .on_hover_text("Smartgun and other wireless functions of the weapon");
                        let label = format!("Wireless of {}", w.name);
                        r.widget_info(|| {
                            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, &label)
                        });
                        if r.clicked() {
                            acts.push(Act::Wireless(w.guid.clone(), on));
                        }
                    }
                    None => {
                        ui.label("");
                    }
                }
                ui.end_row();
            }
        });
    });
    ui.label(
        RichText::new(
            "Hover over a number to see what it is made of. The limit of an attack is the accuracy.",
        )
        .small()
        .color(p.dim),
    );
}

/// What is in the weapon, with a menu to shoot and to load.
fn ammo(ui: &mut Ui, p: &Palette, o: &Open, catalog: &Catalog, w: &Weapon, acts: &mut Vec<Act>) {
    let short = |n: &str| n.strip_prefix("Ammo: ").unwrap_or(n).to_string();
    if w.holds.is_empty() {
        ui.label(RichText::new(&w.ammo.text).font(mono(15.0)));
        return;
    }
    let text = match &w.loaded {
        Some(l) => {
            let of = w.holds.iter().find(|h| **h >= l.shots).unwrap_or(&l.shots);
            format!("{}/{of} {}", l.shots, short(&l.name))
        }
        None => format!("empty, {}", w.ammo.text),
    };
    let color = if w.loaded.is_some() { p.text } else { p.dim };
    let r = ui.menu_button(RichText::new(text.trim_end()).font(mono(15.0)).color(color), |ui| {
        let mut did = None;
        if let Some(l) = &w.loaded {
            ui.horizontal(|ui| {
                ui.label("Fire");
                for n in [1, 3, 6, 10, 20] {
                    let b = ui.add_enabled(n <= l.shots, egui::Button::new(n.to_string()));
                    let label = format!("Fire {n}");
                    b.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
                    if b.clicked() {
                        did = Some(Act::Fire(w.guid.clone(), n));
                    }
                }
            });
            if ui.button("Unload").clicked() {
                did = Some(Act::Unload(w.guid.clone()));
            }
            ui.separator();
        }
        if w.needs_ammo {
            let mut all = ammo_for(&o.ch, catalog, &w.guid);
            // What is in it already is no choice.
            all.retain(|g| w.loaded.as_ref().is_none_or(|l| l.guid != g.text("guid")));
            for g in &all {
                for n in &w.holds {
                    let there = g.dec("qty").normalize();
                    let text = format!("Load {n} {} (of {there})", short(g.text("name")));
                    if ui.button(text).clicked() {
                        did = Some(Act::Load(w.guid.clone(), g.text("guid").into(), *n));
                    }
                }
            }
            if all.is_empty() {
                ui.label("There is no ammunition for it.");
                if ui.button("Buy some").clicked() {
                    did = Some(Act::Buy(&[Kind::Gear]));
                }
            }
        } else {
            for n in &w.holds {
                if ui.button(format!("Fill up to {n}")).clicked() {
                    did = Some(Act::Load(w.guid.clone(), String::new(), *n));
                }
            }
        }
        if let Some(a) = did {
            acts.push(a);
            ui.close_menu();
        }
    });
    let label = format!("Ammunition of {}", w.name);
    r.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    if !w.ammo.why.is_empty() {
        r.response.on_hover_text(w.ammo.why.join("\n"));
    }
}

fn buy_button(ui: &mut Ui, text: &str, kinds: &'static [Kind], acts: &mut Vec<Act>) {
    // In a row, or it would be as wide as the card.
    ui.horizontal(|ui| {
        if ui.button(text).clicked() {
            acts.push(Act::Buy(kinds));
        }
    });
}

/// What the item lists are drawn with. Without `acts` they only show.
struct Shelf<'a> {
    p: &'a Palette,
    o: &'a Open,
    catalog: &'a Catalog,
    acts: Option<&'a mut Vec<Act>>,
}

impl Shelf<'_> {
    /// The menu of an item: what can be done with it.
    fn menu(&mut self, ui: &mut Ui, e: &Element, name: &str) {
        let (o, catalog) = (self.o, self.catalog);
        let Some(acts) = &mut self.acts else { return };
        let guid = e.text("guid");
        if guid.is_empty() || Kind::of(e).is_none() {
            return;
        }
        let r = ui.menu_button(RichText::new("...").font(mono(13.0)), |ui| {
            let mut did = None;
            if books::known(e) && ui.button("Read about it").clicked() {
                books::read(ui, e);
                ui.close_menu();
            }
            if !takes(&o.ch, catalog, guid).is_empty() && ui.button("Add something to it").clicked() {
                did = Some(Act::AddTo(guid.into(), name.into()));
            }
            // Parts that came with something go when it goes.
            let fists = e.name == "weapon" && name == "Unarmed Attack";
            let part = e.flag("included") || e.name == "weapon" && !e.text("parentid").is_empty() || fists;
            let sell = if o.ch.created() { "Sell or throw away" } else { "Remove" };
            if !part && ui.button(sell).clicked() {
                did = Some(Act::Sell(guid.into(), name.into()));
            }
            if e.child("equipped").is_some() {
                let on = e.flag("equipped");
                if ui.button(if on { "Take off" } else { "Equip" }).clicked() {
                    did = Some(Act::Equip(guid.into(), !on));
                }
            }
            let weapon = o.sheet.weapons.iter().find(|w| w.guid == guid);
            let wireless = e.child("wirelessbonus").is_some_and(|b| b.children().next().is_some());
            if wireless || weapon.is_some_and(|w| w.wireless.is_some()) {
                let on = e.flag("wirelesson");
                if ui.button(if on { "Turn wireless off" } else { "Turn wireless on" }).clicked() {
                    did = Some(Act::Wireless(guid.into(), !on));
                }
            }
            if let Some(a) = did {
                acts.push(a);
                ui.close_menu();
            }
        });
        let label = format!("Menu for {name}");
        r.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    }
}

fn tree(shelf: &mut Shelf, ui: &mut Ui, items: Vec<&Element>, salt: &str, empty: &str) {
    if items.is_empty() {
        nothing(ui, shelf.p, empty);
    }
    for (i, e) in items.into_iter().enumerate() {
        item(shelf, ui, e, &format!("{salt}/{i}"), 0);
    }
}

fn item(shelf: &mut Shelf, ui: &mut Ui, e: &Element, id: &str, depth: usize) {
    let (p, o, catalog) = (shelf.p, shelf.o, shelf.catalog);
    let name = if e.name == "weaponmount" { mount_name(e) } else { titled(e) };
    let mut text = name.clone();
    for own in ["armorname", "weaponname", "gearname", "vehiclename"] {
        if !e.text(own).is_empty() {
            text = format!("{} \u{201c}{}\u{201d}", text, e.text(own));
        }
    }
    let rating = e.int("rating");
    if rating > 0 {
        text += &format!(" R{rating}");
    }
    let count = e.dec("qty");
    if count > Decimal::ONE {
        text = format!("{} × {text}", count.normalize());
    }
    if !matches!(e.text("grade"), "" | "None" | "Standard") {
        text += &format!(" [{}]", e.text("grade"));
    }
    let off = e.text("equipped") == "False";
    let color = if off { p.dim } else { p.text };
    let label = RichText::new(text).color(color);
    let inside: Vec<&Element> = items::inside(e).collect();
    let hover = |r: egui::Response| {
        r.on_hover_ui(|ui| {
            ui.label(e.text("category"));
            if !e.text("source").is_empty() {
                ui.label(format!("{} {}", e.text("source"), e.text("page")));
            }
            if off {
                ui.label("Not equipped");
            }
            if e.flag("wirelesson") {
                ui.label("Wireless on");
            }
            let ctx = Context { ch: &o.ch, sheet: &o.sheet, catalog };
            if let Some((holds, used)) = (Prices { ctx, geneware: o.sheet.geneware_cost }).capacity(e) {
                ui.label(format!("Capacity {} of {} used", used.normalize(), holds.normalize()));
            }
            if !e.text("notes").is_empty() {
                ui.label(e.text("notes"));
            }
        });
    };
    if inside.is_empty() || depth > 12 {
        // lined up with the names that have an arrow
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            hover(books::name(ui, label, e));
            shelf.menu(ui, e, &name);
        });
        return;
    }
    let state =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), ui.id().with(id), false);
    let (_, header, _) = state
        .show_header(ui, |ui| {
            let r = ui.add(egui::Label::new(label.font(strong(17.0))).sense(egui::Sense::click()));
            shelf.menu(ui, e, &name);
            r
        })
        .body(|ui| {
            for (i, k) in inside.iter().enumerate() {
                item(shelf, ui, k, &format!("{id}/{i}"), depth + 1);
            }
        });
    if header.inner.clicked() {
        let key = ui.id().with(id);
        let mut state =
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), key, false);
        state.toggle(ui);
        state.store(ui.ctx());
    }
    hover(header.inner);
}

fn gear(ui: &mut Ui, p: &Palette, o: &Open, catalog: &Catalog, acts: &mut Vec<Act>) {
    let list = |section: &str, name: &'static str| o.ch.items(section, name).collect::<Vec<_>>();
    ui.columns(2, |cols| {
        card(&mut cols[0], p, "Gear", |ui| {
            buy_button(ui, "Buy gear", &[Kind::Gear], acts);
            tree(
                &mut Shelf { p, o, catalog, acts: Some(acts) },
                ui,
                list("gears", "gear"),
                "gear",
                "No gear.",
            )
        });
        let ui = &mut cols[1];
        card(ui, p, "Cyberware and bioware", |ui| {
            buy_button(ui, "Buy ware", &[Kind::Cyberware, Kind::Bioware], acts);
            let ware = list("cyberwares", "cyberware");
            tree(&mut Shelf { p, o, catalog, acts: Some(acts) }, ui, ware, "ware", "All flesh.")
        });
        life::lifestyles(ui, p, o, catalog, acts);
    });
}

/// The garage: every vehicle with its numbers, its slots and what is in it.
fn garage(ui: &mut Ui, p: &Palette, o: &Open, catalog: &Catalog, acts: &mut Vec<Act>) {
    card(ui, p, "Vehicles and drones", |ui| {
        buy_button(ui, "Buy a vehicle or drone", &[Kind::Vehicle], acts);
        if o.ch.items("vehicles", "vehicle").next().is_none() {
            nothing(ui, p, "No wheels, no wings.");
        }
    });
    let ctx = Context { ch: &o.ch, sheet: &o.sheet, catalog };
    for (i, v) in o.ch.items("vehicles", "vehicle").enumerate() {
        let n = vehicles::numbers(v, o.sheet.vehicle_rules, "");
        let own = v.text("vehiclename");
        let title = if own.is_empty() { v.text("name").to_string() } else { own.to_string() };
        card(ui, p, &title, |ui| {
            ui.horizontal(|ui| {
                Shelf { p, o, catalog, acts: Some(acts) }.menu(ui, v, v.text("name"));
                let text = format!("{}, {} {}", v.text("name"), v.text("source"), v.text("page"));
                ui.label(RichText::new(text).color(p.dim));
            });
            let size = tile_size(ui, 96.0, 60.0);
            ui.horizontal_wrapped(|ui| {
                for (name, value) in [
                    ("Handling", pair(n.handling)),
                    ("Speed", pair(n.speed)),
                    ("Acceleration", pair(n.accel)),
                    ("Body", n.body.to_string()),
                    ("Armor", n.armor.to_string()),
                    ("Pilot", n.pilot.to_string()),
                    ("Sensor", n.sensor.to_string()),
                    ("Seats", n.seats.to_string()),
                    ("Device", n.device_rating.to_string()),
                ] {
                    tile(ui, p, size, name, &value, "", false);
                }
            });
            ui.columns(2, |cols| {
                let ui = &mut cols[0];
                for (name, field, boxes) in [
                    ("Physical", "physicalcmfilled", n.physical_cm),
                    ("Matrix", "matrixcmfilled", n.matrix_cm),
                ] {
                    let label = format!("{name} of {title}");
                    if let Some(f) = monitor(ui, p, &label, v.int(field), (boxes, 0), 0) {
                        acts.push(Act::Damage(v.text("guid").into(), field, f));
                    }
                }
                let slots: Vec<String> = vehicles::slots(ctx, v)
                    .into_iter()
                    .filter(|s| s.1 > 0 || s.2 > 0)
                    .map(|(name, used, all)| format!("{name} {used}/{all}"))
                    .collect();
                if !slots.is_empty() {
                    ui.label(RichText::new(format!("Slots used: {}", slots.join(" · "))).color(p.warm));
                }
                let ui = &mut cols[1];
                let inside: Vec<&Element> = items::inside(v).collect();
                let salt = format!("vehicle{i}");
                tree(&mut Shelf { p, o, catalog, acts: Some(acts) }, ui, inside, &salt, "Nothing in it.");
            });
        });
    }
}

/// A table's title, its rows, and the heading and field of each column.
type Section<'a> = (&'a str, Vec<&'a Element>, &'a [(&'a str, &'a str)]);

/// With `acts` spells and forms can be taken away again.
fn table(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    rows: Vec<&Element>,
    columns: &[(&str, &str)],
    mut acts: Option<&mut Vec<Act>>,
) {
    if rows.is_empty() {
        return;
    }
    card(ui, p, title, |ui| {
        egui::Grid::new(title).num_columns(columns.len() + 1).striped(true).spacing([20.0, 6.0]).show(
            ui,
            |ui| {
                ui.label(RichText::new("Name").font(strong(15.0)).color(p.dim));
                for (h, _) in columns {
                    ui.label(RichText::new(*h).font(strong(15.0)).color(p.dim));
                }
                ui.end_row();
                for e in rows {
                    ui.horizontal(|ui| {
                        let learned = matches!(&*e.name, "spell" | "complexform");
                        if let Some(acts) = acts.as_mut().filter(|_| learned) {
                            if little(ui, "x", format!("Forget {}", titled(e)), true).clicked() {
                                let guid = e.text("guid").to_string();
                                acts.push(Act::run(move |rules, ch| {
                                    rules.forget_spell(ch, &guid).map(|()| Vec::new())
                                }));
                            }
                        }
                        books::name(ui, RichText::new(titled(e)).font(strong(17.0)), e);
                    });
                    for (_, field) in columns {
                        ui.label(e.text(field));
                    }
                    ui.end_row();
                }
            },
        );
    });
}

fn magic(ui: &mut Ui, p: &Palette, o: &Open, catalog: &Catalog, acts: &mut Vec<Act>) {
    let list = |section: &str, name: &'static str| o.ch.items(section, name).collect::<Vec<_>>();
    let tradition = o.ch.root.child("tradition").filter(|t| !t.text("name").is_empty());
    let mentors = list("mentorspirits", "mentorspirit");
    let foci = traits::foci(&o.ch);
    let powers = list("powers", "power");
    let is = |what: &str| o.ch.root.flag(what);
    let magical = is("magenabled") || is("resenabled") || is("magician") || is("adept") || is("technomancer");
    let sections: [Section; 5] = [
        (
            "Spells",
            list("spells", "spell"),
            &[
                ("Category", "category"),
                ("Type", "type"),
                ("Range", "range"),
                ("Duration", "duration"),
                ("Drain", "dv"),
            ],
        ),
        (
            "Complex forms",
            list("complexforms", "complexform"),
            &[("Target", "target"), ("Duration", "duration"), ("Fading", "fv")],
        ),
        (
            "Spirits and sprites",
            list("spirits", "spirit"),
            &[("Force", "force"), ("Services", "services"), ("Bound", "bound")],
        ),
        ("A.I. programs", list("aiprograms", "aiprogram"), &[]),
        ("Critter powers", list("critterpowers", "critterpower"), &[("Type", "type"), ("Range", "range")]),
    ];
    let empty = sections.iter().all(|s| s.1.is_empty())
        && tradition.is_none()
        && mentors.is_empty()
        && foci.is_empty()
        && powers.is_empty();
    if empty && !magical {
        nothing(ui, p, "No magic, no Resonance: just chrome and attitude.");
        life::martial_arts(ui, p, o, catalog, acts);
        return;
    }
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        card(ui, p, calling(&o.ch), |ui| {
            life::tradition(ui, p, o, catalog, acts);
            for m in mentors {
                let name = RichText::new(format!("Mentor: {}", m.text("name")));
                ui.label(name.font(strong(17.0)).color(p.accent));
                ui.label(m.text("advantage"));
                for gift in
                    ["extrachoice1", "extrachoice2"].map(|c| m.text(c)).iter().filter(|c| !c.is_empty())
                {
                    ui.label(RichText::new(format!("Chosen: {gift}")).color(p.accent));
                }
                ui.label(RichText::new(m.text("disadvantage")).color(p.dim));
            }
            ui.horizontal_wrapped(|ui| {
                if is("magician") && ui.button("Learn a spell").clicked() {
                    acts.push(Act::Learn(What::Spell));
                }
                if is("technomancer") && ui.button("Learn a complex form").clicked() {
                    acts.push(Act::Learn(What::ComplexForm));
                }
            });
        });
        let ui = &mut cols[1];
        if is("magenabled") || o.ch.root.int("initiategrade") > 0 {
            grades(ui, p, o, false, acts);
        }
        if is("resenabled") || o.ch.root.int("submersiongrade") > 0 {
            grades(ui, p, o, true, acts);
        }
    });
    if is("adept") || !powers.is_empty() {
        adept(ui, p, o, catalog, &powers, acts);
    }
    if !foci.is_empty() {
        focus_card(ui, p, o, &foci, acts);
    }
    for (title, rows, columns) in sections {
        table(ui, p, title, rows, columns, (!o.ch.created()).then_some(&mut *acts));
    }
    life::martial_arts(ui, p, o, catalog, acts);
}

/// Initiation or submersion: the grades and what they have taught.
fn grades(ui: &mut Ui, p: &Palette, o: &Open, submersion: bool, acts: &mut Vec<Act>) {
    let (title, field) =
        if submersion { ("Submersion", "submersiongrade") } else { ("Initiation", "initiategrade") };
    let grade = o.ch.root.int(field);
    let kind = if submersion { "Echo" } else { "Metamagic" };
    card(ui, p, &format!("{title}: grade {grade}"), |ui| {
        // Not every table lets new characters initiate.
        let play = o.ch.created() || o.settings.creation.initiation;
        if !play {
            nothing(ui, p, "With these rules this waits until the character is in play.");
        }
        if play {
            ui.horizontal_wrapped(|ui| {
                if ui.button(if submersion { "Submerge" } else { "Initiate" }).clicked() {
                    acts.push(Act::Ask(Asking::Grade(Path { submersion, ..Path::default() })));
                }
                let lessons: &[(&str, Lesson)] = if submersion {
                    &[("Learn an echo", Lesson::Echo)]
                } else {
                    &[
                        ("Learn a metamagic", Lesson::Metamagic),
                        ("Learn an art", Lesson::Art),
                        ("Learn an enhancement", Lesson::Enhancement),
                    ]
                };
                for (text, l) in lessons {
                    if *l == Lesson::Enhancement && !o.ch.root.flag("adept") {
                        continue;
                    }
                    if ui.add_enabled(grade > 0, egui::Button::new(*text)).clicked() {
                        acts.push(Act::Pick(Pick::Lesson(*l)));
                    }
                }
            });
        }
        let steps = o.ch.items("initiationgrades", "initiationgrade");
        let last = steps.filter(|g| g.flag("res") == submersion).max_by_key(|g| g.int("grade"));
        if let Some(g) = last.filter(|_| !o.ch.created()) {
            if ui.button("Take the last grade back").clicked() {
                let guid = g.text("guid").to_string();
                acts.push(Act::run(move |rules, ch| rules.return_grade(ch, &guid).map(|()| Vec::new())));
            }
        }
        let mut learned: Vec<(&Element, String)> = Vec::new();
        for m in o.ch.items("metamagics", "metamagic").filter(|m| m.text("improvementsource") == kind) {
            learned.push((m, kind.into()));
        }
        if !submersion {
            learned.extend(o.ch.items("arts", "art").map(|a| (a, "Art".to_string())));
            learned.extend(o.ch.items("enhancements", "enhancement").map(|e| (e, "Enhancement".to_string())));
            for power in o.ch.items("powers", "power") {
                let all = power.child("enhancements").into_iter().flat_map(Element::children);
                learned.extend(all.map(|e| (e, format!("Enhancement of {}", power.text("name")))));
            }
        }
        learned.sort_by_key(|(e, _)| e.int("grade"));
        for (e, what) in learned {
            ui.horizontal(|ui| {
                let name = titled(e);
                if play
                    && little(ui, "x", format!("Forget {name}"), true)
                        .on_hover_text("Forget this. To get karma for it back, undo it in the ledger instead")
                        .clicked()
                {
                    acts.push(Act::Unlearn(e.text("guid").into()));
                }
                books::name(ui, RichText::new(&name).font(strong(17.0)), e);
                let at = match e.int("grade") {
                    g if g > 0 => format!("{what}, grade {g}"),
                    _ => format!("{what}, given"),
                };
                ui.label(RichText::new(at).small().color(p.dim));
            });
        }
    });
}

fn adept(ui: &mut Ui, p: &Palette, o: &Open, catalog: &Catalog, powers: &[&Element], acts: &mut Vec<Act>) {
    let settings = &o.settings;
    let rules = Rules::new(settings, catalog);
    let title = match o.sheet.power_points {
        Some((used, all)) => format!("Adept powers: {} of {} points used", used.normalize(), all.normalize()),
        None => "Adept powers".into(),
    };
    card(ui, p, &title, |ui| {
        ui.horizontal(|ui| {
            if o.ch.root.flag("adept") && ui.button("Add a power").clicked() {
                acts.push(Act::Pick(Pick::Power));
            }
            if let Ok(cost) = rules.power_point_cost(&o.ch, &o.sheet) {
                if ui.button(format!("Buy a power point ({cost} karma)")).clicked() {
                    acts.push(Act::PowerPoint);
                }
            }
            if !o.ch.created() && o.ch.root.int("magsplitadept") > 0 && ui.button("Take one back").clicked() {
                acts.push(Act::run(|rules, ch| rules.return_power_point(ch).map(|()| Vec::new())));
            }
        });
        if powers.is_empty() {
            nothing(ui, p, "No powers yet.");
            return;
        }
        egui::Grid::new("powers").num_columns(5).striped(true).spacing([22.0, 6.0]).show(ui, |ui| {
            for h in ["Power", "Level", "Points each", "Action", "Way discount"] {
                ui.label(RichText::new(h).font(strong(15.0)).color(p.dim));
            }
            ui.end_row();
            for e in powers {
                let name = titled(e);
                let guid = || e.text("guid").to_string();
                books::name(ui, RichText::new(&name).font(strong(17.0)), e);
                let l = traits::power_levels(&o.ch, &o.sheet, settings, e);
                ui.horizontal(|ui| {
                    if little(ui, "-", format!("Lower {name}"), l.bought > 0).clicked() {
                        acts.push(Act::Power(guid(), l.bought - 1));
                    }
                    let mut text = if e.flag("levels") { l.total().to_string() } else { "yes".into() };
                    if l.free > 0 {
                        text += &format!(" ({} free)", l.free);
                    }
                    ui.label(RichText::new(text).font(mono(16.0)).color(p.accent));
                    if e.flag("levels")
                        && little(ui, "+", format!("Raise {name}"), l.total() < l.max).clicked()
                    {
                        acts.push(Act::Power(guid(), l.bought + 1));
                    }
                });
                ui.label(RichText::new(traits::points_each(e).normalize().to_string()).font(mono(15.0)));
                ui.label(e.text("action"));
                let mut on = e.flag("discounted");
                if on || rules.can_discount(&o.ch, e) {
                    let r = ui.checkbox(&mut on, "");
                    let label = format!("Discount for {name}");
                    r.widget_info(|| {
                        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, &label)
                    });
                    if r.clicked() {
                        acts.push(Act::Discount(guid(), on));
                    }
                } else {
                    ui.label("");
                }
                ui.end_row();
            }
        });
    });
}

fn focus_card(ui: &mut Ui, p: &Palette, o: &Open, foci: &[&Element], acts: &mut Vec<Act>) {
    let bonded: Vec<&&Element> = foci.iter().filter(|f| f.flag("bonded")).collect();
    let force: i32 = bonded.iter().map(|f| f.int("rating")).sum();
    let magic = o.sheet.total("MAG");
    let title = format!("Foci: {} of {magic} bonded, force {force} of {}", bonded.len(), magic * 5);
    card(ui, p, &title, |ui| {
        for f in foci {
            ui.horizontal(|ui| {
                let (name, guid, on) = (titled(f), f.text("guid").to_string(), f.flag("bonded"));
                let text = if on { "Unbond" } else { "Bond" };
                let r = ui.add_sized([74.0, 24.0], egui::Button::new(text));
                let label = format!("{text} {name}");
                r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
                let r = if on { r.on_hover_text("It stops working, and the karma is lost") } else { r };
                if r.clicked() {
                    acts.push(if on {
                        Act::Unbond(guid)
                    } else {
                        Act::Ask(Asking::Bond(Bond::new(&guid, &name)))
                    });
                }
                let color = if on { p.accent } else { p.text };
                ui.label(RichText::new(name).font(strong(17.0)).color(color));
                ui.label(RichText::new(format!("force {}", f.int("rating"))).font(mono(15.0)));
                if on {
                    ui.label(RichText::new("bonded").small().color(p.accent));
                }
            });
        }
    });
}

fn ledger(ui: &mut Ui, p: &Palette, st: &mut State, o: &mut Open, catalog: &Catalog, acts: &mut Vec<Act>) {
    card(ui, p, "Add an entry", |ui| {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut st.currency, Currency::Karma, "Karma");
            ui.selectable_value(&mut st.currency, Currency::Nuyen, "Nuyen");
            let amount = ui.label("Amount");
            ui.add(egui::TextEdit::singleline(&mut st.amount).desired_width(90.0)).labelled_by(amount.id);
            let reason = ui.label("Reason");
            ui.add(egui::TextEdit::singleline(&mut st.reason).desired_width(260.0)).labelled_by(reason.id);
            for (text, sign) in [("Earn", 1), ("Spend", -1)] {
                if ui.button(text).clicked() {
                    st.ledger_error.clear();
                    let amount = st.amount.replace([',', '¥', ' '], "").parse::<Decimal>();
                    let result = match amount {
                        Ok(a) if a > Decimal::ZERO => {
                            let (c, reason) = (st.currency, st.reason.trim());
                            let mut r = Ok(());
                            o.edit(catalog, |ch| {
                                r = ch.record_manual(
                                    c,
                                    a * Decimal::from(sign),
                                    reason,
                                    &crate::store::now(),
                                );
                            });
                            r
                        }
                        _ => Err("the amount must be a number above 0"),
                    };
                    match result {
                        Ok(()) => {
                            st.amount.clear();
                            st.reason.clear();
                        }
                        Err(e) => st.ledger_error = format!("Not added: {e}."),
                    }
                }
            }
        });
        if !st.ledger_error.is_empty() {
            ui.label(RichText::new(&st.ledger_error).color(p.danger));
        }
    });
    ui.columns(2, |cols| {
        for (ui, c) in cols.iter_mut().zip([Currency::Karma, Currency::Nuyen]) {
            let title = format!("{}: {}", c.label(), money(o.ch.balance(c)));
            card(ui, p, &title, |ui| {
                let mut rows: Vec<&Element> =
                    o.ch.items("expenses", "expense").filter(|e| e.text("type") == c.label()).collect();
                rows.sort_by(|a, b| b.text("date").cmp(a.text("date")));
                if rows.is_empty() {
                    nothing(ui, p, "Nothing yet.");
                }
                egui::Grid::new(c.label()).num_columns(4).striped(true).show(ui, |ui| {
                    for e in rows {
                        let v = e.dec("amount");
                        let (sign, color) = if v < Decimal::ZERO { ("", p.danger) } else { ("+", p.accent) };
                        ui.label(RichText::new(format!("{sign}{}", money(v))).font(mono(15.0)).color(color));
                        ui.label(RichText::new(e.text("date").get(..10).unwrap_or("")).small().color(p.dim));
                        let guid = e.text("guid");
                        let r = ui.add_enabled(!guid.is_empty(), egui::Button::new("Undo").small());
                        let name = format!("Undo {}", e.text("reason"));
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
                        if r.on_hover_text("Takes this back, with what it paid for").clicked() {
                            acts.push(Act::Undo(guid.to_string()));
                        }
                        ui.add(egui::Label::new(e.text("reason")).wrap());
                        ui.end_row();
                    }
                });
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_has_separators() {
        let m = |s: &str| money(s.parse().unwrap());
        assert_eq!(m("1234567.50"), "1,234,567.5");
        assert_eq!(m("-6830.000"), "-6,830");
        assert_eq!(m("999"), "999");
    }
}
