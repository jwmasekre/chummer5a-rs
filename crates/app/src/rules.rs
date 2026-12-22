//! The rules a table plays by: Chummer's own to choose from, and copies of
//! them to change, with the books and the custom data they use.

use chummer_core::catalog::Catalog;
use chummer_core::create::{method_name, presets};
use chummer_core::dom::Element;
use chummer_core::settings::{packs, set_packs};
use chummer_data::Library;
use eframe::egui::{self, RichText, Ui};

use crate::app::Open;
use crate::making::{books_at_right, STANDARD};
use crate::theme::{strong, Palette};
use crate::widgets::{card, nothing};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Making,
    House,
    Karma,
    Books,
    Custom,
}

impl Part {
    const ALL: [(Part, &'static str); 5] = [
        (Part::Making, "New characters"),
        (Part::House, "House rules"),
        (Part::Karma, "Karma costs"),
        (Part::Books, "Books"),
        (Part::Custom, "Custom data"),
    ];
}

pub enum Action {
    /// The open character plays by these from now on.
    Use(String),
    /// Rules were written or deleted.
    Changed,
    AddFolder,
    /// Read all files again.
    Reload,
}

pub struct State {
    selected: String,
    /// The player's own rules while they are changed.
    draft: Option<Element>,
    pub part: Part,
    deleting: bool,
    notice: Option<(String, bool)>,
    /// The books there are with the packs of these rules, for those packs.
    books: Option<(String, Vec<[String; 2]>)>,
}

impl Default for State {
    fn default() -> Self {
        State {
            selected: STANDARD.into(),
            draft: None,
            part: Part::Making,
            deleting: false,
            notice: None,
            books: None,
        }
    }
}

/// A switch: its element, what it does, and whether it is on by default.
pub type Switch = (&'static str, &'static str, bool);

pub const SWITCHES: [(&str, &[Switch]); 6] = [
    (
        "Making characters",
        &[
            ("allowinitiationincreatemode", "Initiation and submersion before play", false),
            ("exceedpositivequalities", "Positive qualities can go over the limit", false),
            ("exceedpositivequalitiescostdoubled", "What goes over it costs double", false),
            ("exceednegativequalities", "Negative qualities can go over the limit", false),
            ("exceednegativequalitiesnobonus", "What goes over it gives no karma", false),
            ("unrestrictednuyen", "Any amount of karma can be turned into nuyen", false),
            ("priorityspellsasadeptpowers", "Free spells can be taken as power points instead", false),
            ("usepointsonbrokengroups", "Skill points can raise skills of a broken group", false),
            ("breakskillgroupsincreatemode", "Strict about breaking skill groups", false),
            (
                "allowpointbuyspecializationsonkarmaskills",
                "Skill points buy specializations of skills raised with karma",
                false,
            ),
            (
                "reverseattributepriorityorder",
                "Karma raises attributes before points do, which is cheaper",
                false,
            ),
            ("ignorecomplexformlimit", "No limit on the number of complex forms", false),
            ("enableenemytracking", "Enemies as contacts, like in 4th edition", false),
            ("enemykarmaqualitylimit", "Karma for enemies counts as negative qualities", true),
        ],
    ),
    (
        "Karma",
        &[
            ("dontdoublequalities", "Positive qualities cost the same in play as before it", false),
            ("dontdoublequalityrefunds", "Negative qualities are bought off at their normal price", false),
            (
                "alternatemetatypeattributekarma",
                "Attributes cost karma as if the metatype minimum was 1",
                false,
            ),
            (
                "compensateskillgroupkarmadifference",
                "Raising the last skill of a group costs no more than the group would",
                false,
            ),
            ("mysaddppcareer", "Mystic adepts can buy power points in play", false),
            ("specializationsbreakskillgroups", "Specializations break skill groups", true),
        ],
    ),
    (
        "Magic and Essence",
        &[
            ("ignoreart", "Arts from Street Grimoire are not needed", false),
            ("mysadeptsecondmagattribute", "Mystic adepts have a second Magic for adept powers", false),
            (
                "increasedimprovedabilitymodifier",
                "Improved Ability can add 1.5 times the skill, not half of it",
                false,
            ),
            (
                "esslossreducesmaximumonly",
                "Essence loss only lowers the maximum of Magic and Resonance",
                false,
            ),
            (
                "specialkarmacostbasedonshownvalue",
                "Essence loss does not make Magic and Resonance cheaper to raise",
                false,
            ),
            ("donotroundessenceinternally", "Essence is only rounded where it is shown", false),
            ("unclampattributeminimum", "Attributes can go below 0 through Essence loss", false),
        ],
    ),
    (
        "Armor and ware",
        &[
            ("noarmorencumbrance", "Armor does not encumber", false),
            ("uncappedarmoraccessorybonuses", "No limit on armor bonuses from accessories", false),
            ("armordegredation", "Armor can be damaged", false),
            ("dontusecyberlimbcalculation", "Cyberlimbs do not change attributes", false),
            ("enforcecapacity", "Things only hold what they have room for", true),
        ],
    ),
    (
        "Weapons and vehicles",
        &[
            ("morelethalgameplay", "More lethal damage, like in 4th edition", false),
            ("restrictrecoil", "Recoil compensation of the same kind does not add up (Run & Gun)", true),
            (
                "unarmedimprovementsapplytoweapons",
                "Bonuses to unarmed attacks count for weapons used with that skill",
                false,
            ),
            ("dronemods", "Drone modifications of Rigger 5.0", false),
            ("dronemodsmaximumpilot", "The maximum attribute applies to the Pilot of a drone", false),
            ("dronearmormultiplierenabled", "Limit how far the armor of drones goes up", false),
        ],
    ),
    (
        "Reputation and prices",
        &[
            (
                "usecalculatedpublicawareness",
                "Public awareness is a third of street cred and notoriety",
                false,
            ),
            ("multiplyrestrictedcost", "Restricted things cost more", false),
            ("multiplyforbiddencost", "Forbidden things cost more", false),
        ],
    ),
];

/// What Chummer has as well, but nothing here takes into account yet.
const NOT_YET: [(&str, &str); 14] = [
    ("spiritforcebasedontotalmag", "Force of spirits by total Magic"),
    ("cyberlegmovement", "Movement with cyberlegs"),
    ("allowskillregrouping", "Skill groups come back when ratings are the same"),
    ("maximumarmormodifications", "Maximum armor modifications"),
    ("freemartialartspecialization", "Martial arts give a specialization"),
    ("allowhigherstackedfoci", "Stacked foci above Force 6"),
    ("extendanydetectionspell", "Extended versions of all detection spells"),
    ("allowlimitedspellsforbarehandedadept", "Limited spells for barehanded adepts"),
    ("freespiritpowerpointsmag", "Power points of free spirits by Magic"),
    ("allowfreegrids", "Free grid subscriptions"),
    ("allowtechnomancerschooling", "Schooling for technomancers"),
    ("allowcyberwareessdiscounts", "Essence discounts by hand"),
    ("alloweditpartofbaseweapon", "Changing what is part of a weapon"),
    ("licenserestricted", "Licenses for restricted items"),
];

/// A number: element, name, smallest, largest, default.
pub type Number = (&'static str, &'static str, i32, i32, i32);

pub const MAKING: [Number; 12] = [
    ("buildpoints", "Karma to spend", 0, 5000, 25),
    ("qualitykarmalimit", "Karma in qualities, each way", 0, 1000, 25),
    ("sumtoten", "Sum of the priorities (Sum to Ten)", 0, 20, 10),
    ("nuyenmaxbp", "Karma that can become nuyen", 0, 1000, 10),
    ("nuyencarryover", "Nuyen that can be kept", 0, 10_000_000, 5000),
    ("availability", "Highest availability", 0, 100, 12),
    ("maxnumbermaxattributescreate", "Attributes at their maximum", 0, 20, 1),
    ("maxskillratingcreate", "Highest skill rating", 1, 100, 6),
    ("maxknowledgeskillratingcreate", "Highest knowledge skill rating", 1, 100, 6),
    ("maxmartialarts", "Martial arts styles", 0, 100, 1),
    ("maxmartialtechniques", "Martial arts techniques", 0, 100, 5),
    ("metatypecostskarmamultiplier", "Metatypes cost their karma times", 0, 100, 1),
];

pub const PLAY: [Number; 11] = [
    ("maxskillrating", "Highest skill rating in play", 1, 100, 12),
    ("maxknowledgeskillrating", "Highest knowledge skill rating in play", 1, 100, 12),
    ("cyberlimbattributebonuscap", "Highest bonus from cyberlimbs", 0, 100, 4),
    ("dicepenaltysustaining", "Dice lost for each sustained spell", 0, 100, 2),
    ("mininitiativedice", "Initiative dice, at least", 0, 100, 1),
    ("maxinitiativedice", "Initiative dice, at most", 0, 100, 5),
    ("minastralinitiativedice", "Astral initiative dice, at least", 0, 100, 3),
    ("maxastralinitiativedice", "Astral initiative dice, at most", 0, 100, 5),
    ("restrictedcostmultiplier", "Restricted things cost, if more, times", 1, 100, 1),
    ("forbiddencostmultiplier", "Forbidden things cost, if more, times", 1, 100, 1),
    ("dronearmorflatnumber", "Limit for the armor of drones, if there is one", 0, 100, 2),
];

pub const FORMULAS: [(&str, &str, &str); 3] = [
    ("contactpointsexpression", "Free contact points", "{CHAUnaug} * 3"),
    ("knowledgepointsexpression", "Free knowledge skill points", "({INTUnaug} + {LOGUnaug}) * 2"),
    ("chargenkarmatonuyenexpression", "Starting nuyen", "{Karma} * 2000 + {PriorityNuyen}"),
];

pub const KARMA: [(&str, &str, i32); 44] = [
    ("karmaattribute", "Attribute, times the new rating", 5),
    ("karmanewactiveskill", "New active skill", 2),
    ("karmaimproveactiveskill", "Active skill, times the new rating", 2),
    ("karmanewskillgroup", "New skill group", 5),
    ("karmaimproveskillgroup", "Skill group, times the new rating", 5),
    ("karmanewknowledgeskill", "New knowledge skill", 1),
    ("karmaimproveknowledgeskill", "Knowledge skill, times the new rating", 1),
    ("karmaspecialization", "Specialization", 7),
    ("karmaknospecialization", "Specialization of a knowledge skill", 7),
    ("karmaquality", "Quality, times its price", 1),
    ("karmacontact", "Contact, times connection and loyalty", 1),
    ("karmaenemy", "Enemy, times connection and loyalty", 1),
    ("karmacarryover", "Karma that can be kept after creation", 7),
    ("karmatechnique", "Martial arts technique", 5),
    ("karmaspell", "Spell", 5),
    ("karmaspirit", "Service of a spirit", 1),
    ("karmaspiritfettering", "Fettering a spirit, times Force", 3),
    ("karmainitiation", "Initiation, times the grade", 3),
    ("karmainitiationflat", "Initiation, on top of that", 10),
    ("karmametamagic", "Additional metamagic or echo", 15),
    ("karmaenhancement", "Enhancement", 2),
    ("karmajoingroup", "Joining a group", 5),
    ("karmamysadpp", "Power point of a mystic adept", 5),
    ("karmanewcomplexform", "Complex form", 4),
    ("karmanewaiprogram", "Program of an A.I.", 5),
    ("karmanewaiadvancedprogram", "Advanced program of an A.I.", 8),
    ("karmaalchemicalfocus", "Alchemical focus, times Force", 3),
    ("karmabanishingfocus", "Banishing focus", 2),
    ("karmabindingfocus", "Binding focus", 2),
    ("karmacenteringfocus", "Centering focus", 3),
    ("karmacounterspellingfocus", "Counterspelling focus", 2),
    ("karmadisenchantingfocus", "Disenchanting focus", 3),
    ("karmaflexiblesignaturefocus", "Flexible signature focus", 3),
    ("karmamaskingfocus", "Masking focus", 3),
    ("karmapowerfocus", "Power focus", 6),
    ("karmaqifocus", "Qi focus", 2),
    ("karmaritualspellcastingfocus", "Ritual spellcasting focus", 2),
    ("karmaspellcastingfocus", "Spellcasting focus", 2),
    ("karmaspellshapingfocus", "Spell shaping focus", 3),
    ("karmasummoningfocus", "Summoning focus", 2),
    ("karmasustainingfocus", "Sustaining focus", 2),
    ("karmaweaponfocus", "Weapon focus", 3),
    ("karmacomplexformoption", "Option of a complex form", 2),
    ("karmaimprovecomplexform", "Raising a complex form", 1),
];

const METHODS: [&str; 4] = ["Priority", "SumtoTen", "Karma", "LifeModule"];

fn write(flag: bool) -> &'static str {
    if flag {
        "True"
    } else {
        "False"
    }
}

fn number(ui: &mut Ui, e: &mut Element, (key, name, least, most, or): Number) {
    let there = if e.text(key).is_empty() { or } else { e.int(key) };
    let mut v = there;
    ui.horizontal(|ui| {
        // A number typed by hand can be outside until it is changed here.
        let r = ui.add(egui::DragValue::new(&mut v).range(least..=most).clamp_existing_to_range(false));
        ui.label(name).labelled_by(r.id);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::DragValue, true, name));
        if r.changed() && v != there {
            e.set(key, v);
        }
    });
}

fn switch(ui: &mut Ui, e: &mut Element, (key, name, or): Switch) {
    let mut on = if e.text(key).is_empty() { or } else { e.flag(key) };
    if ui.checkbox(&mut on, name).changed() {
        e.set(key, write(on));
    }
}

/// A combo box that can be found by its name.
fn choose(ui: &mut Ui, name: &str, shown: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let r = egui::ComboBox::from_id_salt(name).selected_text(shown).width(250.0).show_ui(ui, add);
        r.response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, name));
        ui.label(name);
    });
}

impl State {
    pub fn unsaved(&self) -> bool {
        self.draft.is_some()
    }

    pub fn say(&mut self, text: String, bad: bool) {
        self.notice = Some((text, bad));
    }

    pub fn show_rules(&mut self, id: &str) {
        if self.draft.is_none() {
            self.selected = id.into();
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        library: &mut Library,
        open: Option<&Open>,
    ) -> Option<Action> {
        let mut out = None;
        if library.rules(&self.selected).is_none() {
            self.selected = STANDARD.into();
            self.draft = None;
        }
        egui::SidePanel::left("rules").exact_width(420.0).resizable(false).show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .button("Add rules file…")
                    .on_hover_text("A file from Chummer's settings folder")
                    .clicked()
                {
                    let file = rfd::FileDialog::new().add_filter("Chummer rules", &["xml"]).pick_file();
                    if let Some(f) = file {
                        match library.import_rules(&f) {
                            Ok(id) => {
                                self.show_rules(&id);
                                self.say("The rules were added.".into(), false);
                                out = Some(Action::Changed);
                            }
                            Err(e) => self.say(format!("The rules were not added. {e}"), true),
                        }
                    }
                }
                if ui
                    .button("Add folder…")
                    .on_hover_text("Your Chummer folder, or one with custom data")
                    .clicked()
                {
                    out = Some(Action::AddFolder);
                }
            });
            ui.add_space(4.0);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let all: Vec<&Element> = presets(library.base()).collect();
                for own in [true, false] {
                    let some: Vec<&&Element> =
                        all.iter().filter(|r| library.is_own(r.text("id")) == own).collect();
                    if some.is_empty() {
                        continue;
                    }
                    let title = if own { "Yours" } else { "Chummer's" };
                    ui.label(RichText::new(title).font(strong(16.0)).color(p.primary));
                    for r in some {
                        let id = r.text("id");
                        let on = self.selected == id;
                        // One thing at a time: what is changed is saved first.
                        let can = on || self.draft.is_none();
                        let label = egui::SelectableLabel::new(on, r.text("name").trim());
                        ui.horizontal(|ui| {
                            if ui.add_enabled(can, label).clicked() && !on {
                                self.selected = id.into();
                                self.notice = None;
                            }
                            books_at_right(ui, p, r, library.base());
                        });
                    }
                    ui.add_space(8.0);
                }
            });
        });
        let frame = egui::Frame::new().inner_margin(egui::Margin { left: 14, ..Default::default() });
        frame.show(ui, |ui| self.details(ui, p, library, open)).inner.or(out)
    }

    /// The selected rules.
    fn details(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        library: &mut Library,
        open: Option<&Open>,
    ) -> Option<Action> {
        let mut out = None;
        let id = self.selected.clone();
        let own = library.is_own(&id);
        let mut e = match (&self.draft, library.rules(&id)) {
            (Some(d), _) => d.clone(),
            (None, Some(r)) => r.clone(),
            (None, None) => {
                nothing(ui, p, "There are no rules: the game data did not load.");
                return out;
            }
        };
        let before = e.clone();

        ui.horizontal(|ui| {
            if own {
                let l = ui.label("Name");
                let mut name = e.text("name").to_string();
                let edit = egui::TextEdit::singleline(&mut name).font(strong(20.0)).desired_width(330.0);
                if ui.add(edit).labelled_by(l.id).changed() {
                    e.set("name", name);
                }
                let dirty = self.draft.is_some();
                if ui.add_enabled(dirty, egui::Button::new("Save rules")).clicked() {
                    match library.save_rules(&e) {
                        Ok(_) => {
                            self.draft = None;
                            self.say("Saved.".into(), false);
                            out = Some(Action::Changed);
                        }
                        Err(e) => self.say(format!("The rules were not saved. {e}"), true),
                    }
                }
                if ui.add_enabled(dirty, egui::Button::new("Discard changes")).clicked() {
                    self.draft = None;
                }
            } else {
                ui.label(RichText::new(e.text("name").trim()).font(strong(22.0)).color(p.accent));
            }
        });
        // Saved or thrown away: what was drawn so far is old.
        if own && self.draft.is_none() && before != *library.rules(&id).unwrap_or(&before) {
            return out;
        }
        ui.horizontal_wrapped(|ui| {
            let idle = self.draft.is_none();
            let text = if own { "Copy" } else { "Make my own copy" };
            if ui.add_enabled(idle, egui::Button::new(text)).clicked() {
                let mut copy = e.clone();
                copy.set("id", "");
                copy.set("name", format!("{} (mine)", e.text("name").trim()));
                match library.save_rules(&copy) {
                    Ok(id) => {
                        self.selected = id;
                        self.say("This is your copy. Change what your table does differently.".into(), false);
                        out = Some(Action::Changed);
                    }
                    Err(e) => self.say(format!("The rules were not copied. {e}"), true),
                }
            }
            if own {
                if self.deleting {
                    ui.label(RichText::new("Delete these rules?").color(p.danger));
                    if ui.button("Yes, delete").clicked() {
                        self.deleting = false;
                        self.draft = None;
                        match library.delete_rules(&id) {
                            Ok(()) => {
                                self.say("Deleted. The file is still there, ending in .bak.".into(), false);
                                out = Some(Action::Changed);
                            }
                            Err(e) => self.say(format!("The rules were not deleted. {e}"), true),
                        }
                    }
                    if ui.button("No").clicked() {
                        self.deleting = false;
                    }
                } else if ui.add_enabled(idle, egui::Button::new("Delete…")).clicked() {
                    self.deleting = true;
                }
            }
            if let Some(o) = open {
                let name = o.ch.display_name();
                if o.ch.root.text("settings").eq_ignore_ascii_case(&id) {
                    ui.label(RichText::new(format!("{name} plays by these rules.")).color(p.accent));
                } else {
                    // Another way of making characters would need another
                    // character.
                    let same = o.ch.created() || o.ch.root.text("buildmethod") == e.text("buildmethod");
                    let b = ui.add_enabled(idle && same, egui::Button::new(format!("Use for {name}")));
                    let b = b.on_disabled_hover_text(if same {
                        "Save the changes first"
                    } else {
                        "These rules make characters in another way than this one was started"
                    });
                    if b.clicked() {
                        out = Some(Action::Use(id.clone()));
                    }
                }
            }
        });
        if library.rules(&id).is_none() {
            return out;
        }
        if own {
            if let Some(f) = library.file_of(&id) {
                let text = format!(
                    "In a campaign the players get this from you. Otherwise they need the file: {}",
                    f.display()
                );
                ui.label(RichText::new(text).small().color(p.dim));
            }
        }
        if let Some((text, bad)) = &self.notice {
            ui.label(RichText::new(text).color(if *bad { p.danger } else { p.accent }));
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (part, name) in Part::ALL {
                ui.selectable_value(&mut self.part, part, RichText::new(name).font(strong(17.0)));
            }
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt("part").auto_shrink(false).show(ui, |ui| match self.part {
            Part::Making => ui.add_enabled_ui(own, |ui| making(ui, p, &mut e, library.base())).inner,
            Part::House => ui.add_enabled_ui(own, |ui| house(ui, p, &mut e, library.base())).inner,
            Part::Karma => ui.add_enabled_ui(own, |ui| karma(ui, p, &mut e)).inner,
            Part::Books => ui.add_enabled_ui(own, |ui| self.pick_books(ui, p, &mut e, library)).inner,
            Part::Custom => {
                if custom(ui, p, &mut e, library, own) {
                    out = Some(Action::Reload);
                }
            }
        });
        if own && e != before {
            self.draft = Some(e);
        }
        out
    }

    fn pick_books(&mut self, ui: &mut Ui, p: &Palette, e: &mut Element, library: &Library) {
        let on: Vec<String> = packs(e).into_iter().filter(|x| x.1).map(|x| x.0).collect();
        let key = format!("{} {}", library.hides_german(), on.join("\n"));
        if self.books.as_ref().is_none_or(|b| b.0 != key) {
            let (catalog, _) = library.with_packs(on.iter().map(String::as_str));
            let all = catalog.list("books", "books").filter(|b| b.child("hide").is_none());
            let mut all: Vec<[String; 2]> =
                all.map(|b| [b.text("code").to_string(), b.text("name").to_string()]).collect();
            all.sort_by(|a, b| a[1].cmp(&b[1]));
            self.books = Some((key, all));
        }
        let all = &self.books.as_ref().expect("just made").1;
        let mut used: Vec<String> = e
            .child("books")
            .into_iter()
            .flat_map(|b| b.named("book"))
            .map(|b| b.own_text().trim().to_string())
            .collect();
        let before = used.clone();
        card(ui, p, "Books in play", |ui| {
            ui.horizontal(|ui| {
                let there = all.iter().filter(|b| used.contains(&b[0])).count();
                ui.label(format!("{there} of {}. What is in the others is not offered.", all.len()));
                if ui.button("All").clicked() {
                    // Those that are not shown stay as they are.
                    used.retain(|u| !all.iter().any(|b| b[0] == *u));
                    used.extend(all.iter().map(|b| b[0].clone()));
                }
                if ui.button("Only the core rules").clicked() {
                    used = vec!["SR5".into()];
                }
            });
            ui.add_space(4.0);
            columns(ui, 380.0, all, |ui, [code, name]| {
                let mut on = used.contains(code);
                // Nothing works without the core rules.
                let r =
                    ui.add_enabled(code != "SR5", egui::Checkbox::new(&mut on, format!("{name} ({code})")));
                if r.changed() {
                    used.retain(|u| u != code);
                    if on {
                        used.push(code.clone());
                    }
                }
            });
        });
        if used != before {
            let list = e.child_or_add("books");
            list.nodes.clear();
            used.iter().for_each(|u| list.push(Element::with_text("book", u.as_str())));
        }
    }
}

/// Spreads things over as many columns as there is room for.
fn columns<T>(ui: &mut Ui, width: f32, all: &[T], mut each: impl FnMut(&mut Ui, &T)) {
    let n = ((ui.available_width() / width) as usize).max(1);
    let rows = all.len().div_ceil(n).max(1);
    ui.columns(n, |cols| {
        for (some, ui) in all.chunks(rows).zip(cols) {
            some.iter().for_each(|x| each(ui, x));
        }
    });
}

fn making(ui: &mut Ui, p: &Palette, e: &mut Element, catalog: &Catalog) {
    card(ui, p, "How characters are made", |ui| {
        let now = e.text("buildmethod").to_string();
        choose(ui, "Method", method_name(&now), |ui| {
            for m in METHODS {
                if ui.selectable_label(now == m, method_name(m)).clicked() {
                    e.set("buildmethod", m);
                }
            }
        });
        if now == "Priority" {
            ui.horizontal(|ui| {
                let mut text = e.text("priorityarray").to_string();
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(80.0));
                if r.changed() {
                    let text = text.to_uppercase();
                    let letters = text.chars().filter(|c| ('A'..='E').contains(c)).take(5);
                    e.set("priorityarray", letters.collect::<String>());
                }
                let l = ui.label("Priorities to hand out");
                r.labelled_by(l.id);
                if e.text("priorityarray").len() != 5 {
                    ui.label(RichText::new("Five letters, such as ABCDE").color(p.danger));
                }
            });
        }
        if matches!(&*now, "Priority" | "SumtoTen") {
            let table = e.text("prioritytable").to_string();
            choose(ui, "Table of priorities", &table, |ui| {
                for t in catalog.list("priorities", "prioritytables") {
                    if ui.selectable_label(table == t.own_text(), t.own_text()).clicked() {
                        e.set("prioritytable", t.own_text());
                    }
                }
            });
        }
        ui.add_space(6.0);
        columns(ui, 400.0, &MAKING, |ui, n| number(ui, e, *n));
        switch(ui, e, ("metatypecostskarma", "Metatypes cost karma (Point Buy and Life Modules)", true));
    });
    card(ui, p, "Formulas", |ui| {
        for (key, name, or) in FORMULAS {
            ui.horizontal(|ui| {
                let mut text = if e.text(key).is_empty() { or } else { e.text(key) }.to_string();
                let edit = egui::TextEdit::singleline(&mut text)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(360.0);
                let r = ui.add(edit);
                if r.changed() {
                    e.set(key, &text);
                }
                let l = ui.label(name);
                r.labelled_by(l.id);
                if chummer_core::expr::eval(&numbers(&text), &|_| None).is_none() {
                    ui.label(RichText::new("This is not a formula").color(p.danger));
                }
            });
        }
        ui.label(
            RichText::new("{CHAUnaug} is Charisma without ware or magic, {CHA} is all of it.")
                .small()
                .color(p.dim),
        );
    });
    card(ui, p, "Grades of ware that new characters cannot have", |ui| {
        let banned = e.child("bannedwaregrades");
        let mut used: Vec<String> =
            banned.into_iter().flat_map(|b| b.named("grade")).map(|g| g.own_text().to_string()).collect();
        let before = used.clone();
        let odd: [&str; 3] = ["None", "(", "Burnout's Way"];
        let ware = catalog.list("cyberware", "grades").chain(catalog.list("bioware", "grades"));
        let mut grades: Vec<&str> =
            ware.map(|g| g.text("name")).filter(|g| !odd.iter().any(|o| g.contains(o))).collect();
        grades.sort();
        grades.dedup();
        ui.horizontal_wrapped(|ui| {
            for g in grades {
                let mut on = used.iter().any(|u| u == g);
                if ui.checkbox(&mut on, g).changed() {
                    used.retain(|u| u != g);
                    if on {
                        used.push(g.into());
                    }
                }
            }
        });
        if used != before {
            let list = e.child_or_add("bannedwaregrades");
            list.nodes.clear();
            used.iter().for_each(|u| list.push(Element::with_text("grade", u.as_str())));
        }
    });
}

/// A formula with 1 for everything it asks for.
fn numbers(formula: &str) -> String {
    let mut out = String::new();
    let mut rest = formula;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((name, after)) = after.split_once('}') else { return "?".into() };
        out.push_str(if name.chars().all(char::is_alphanumeric) { "1" } else { "?" });
        rest = after;
    }
    out + rest
}

fn house(ui: &mut Ui, p: &Palette, e: &mut Element, catalog: &Catalog) {
    card(ui, p, "Numbers", |ui| {
        let limb = |x: &Element| (x.text("limbcount").to_string(), x.text("exclude").to_string());
        let now = (e.text("limbcount").to_string(), e.text("excludelimbslot").to_string());
        let all: Vec<&Element> = catalog.list("options", "limbcounts").collect();
        let shown = all.iter().find(|x| limb(x) == now).map_or("Other", |x| x.text("name"));
        choose(ui, "Limbs that count when some are cyberware", shown, |ui| {
            for x in &all {
                if ui.selectable_label(limb(x) == now, x.text("name")).clicked() {
                    e.set("limbcount", x.text("limbcount"));
                    e.set("excludelimbslot", x.text("exclude"));
                }
            }
        });
        let decimals = |e: &Element| e.text("essenceformat").split_once('.').map_or(2, |(_, t)| t.len());
        let mut d = decimals(e);
        ui.horizontal(|ui| {
            let r = ui.add(egui::DragValue::new(&mut d).range(2..=10).clamp_existing_to_range(false));
            ui.label("Decimals of Essence").labelled_by(r.id);
            if r.changed() && d != decimals(e) {
                e.set("essenceformat", format!("#,0.{}", "0".repeat(d)));
            }
        });
        columns(ui, 420.0, &PLAY, |ui, n| number(ui, e, *n));
    });
    ui.columns(2, |cols| {
        for (i, (title, all)) in SWITCHES.iter().enumerate() {
            card(&mut cols[i % 2], p, title, |ui| {
                for s in *all {
                    switch(ui, e, *s);
                }
            });
        }
    });
    let on: Vec<&str> = NOT_YET.iter().filter(|(k, _)| e.flag(k)).map(|(_, n)| *n).collect();
    let more: Vec<&str> = NOT_YET.iter().map(|(_, n)| *n).collect();
    card(ui, p, "Not in this app yet", |ui| {
        ui.label(RichText::new(format!("{}.", more.join(". "))).color(p.dim));
        if !on.is_empty() {
            let text = format!("These rules use some of them, which has no effect here: {}.", on.join(", "));
            ui.label(RichText::new(text).color(p.warm));
        }
    });
}

fn karma(ui: &mut Ui, p: &Palette, e: &mut Element) {
    card(ui, p, "Karma costs", |ui| {
        let mut list = e.child("karmacost").cloned().unwrap_or_else(|| Element::new("karmacost"));
        columns(ui, 390.0, &KARMA, |ui, (key, name, or)| number(ui, &mut list, (key, name, 0, 1000, *or)));
        if !list.nodes.is_empty() {
            *e.child_or_add("karmacost") = list;
        }
    });
}

/// Returns whether the files should be read again.
fn custom(ui: &mut Ui, p: &Palette, e: &mut Element, library: &Library, own: bool) -> bool {
    let mut again = false;
    let before = packs(e);
    let mut all = before.clone();
    let on: Vec<&str> = before.iter().filter(|x| x.1).map(|x| x.0.as_str()).collect();
    let mut wrong = library.complaints(&on);
    wrong.extend(library.problems.iter().cloned());
    if !wrong.is_empty() {
        card(ui, p, "Check these", |ui| {
            for w in wrong {
                ui.label(RichText::new(w).color(p.danger));
            }
        });
    }
    let about = |ui: &mut Ui, key: &str| {
        let Some(k) = library.pack(key) else {
            ui.label(RichText::new("This is not on this computer.").color(p.danger));
            return;
        };
        let mut facts = vec![format!("Changes {}", k.changes().join(", "))];
        if !k.release.is_empty() {
            facts.insert(0, format!("Version {}", k.release));
        }
        if !k.authors.is_empty() {
            facts.push(format!("By {}", k.authors.join(", ")));
        }
        ui.label(RichText::new(k.about.as_str()).color(p.text));
        ui.label(RichText::new(facts.join(". ")).small().color(p.dim));
    };
    let name_of = |key: &str| library.pack(key).map_or(key.to_string(), |k| k.name.clone());
    card(ui, p, "Used by these rules, from first to last", |ui| {
        if all.is_empty() {
            nothing(ui, p, "None.");
        }
        let (mut swap, mut gone) = (None, None);
        let last = all.len().saturating_sub(1);
        for (i, (key, on)) in all.iter_mut().enumerate() {
            let name = name_of(key);
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(own, |ui| {
                        ui.checkbox(on, "");
                        if ui.add_enabled(i > 0, egui::Button::new("Up").small()).clicked() {
                            swap = Some((i - 1, i));
                        }
                        if ui.add_enabled(i < last, egui::Button::new("Down").small()).clicked() {
                            swap = Some((i, i + 1));
                        }
                        if ui.add(egui::Button::new("Remove").small()).clicked() {
                            gone = Some(i);
                        }
                    });
                    egui::CollapsingHeader::new(RichText::new(name).font(strong(16.0)))
                        .show(ui, |ui| about(ui, key));
                });
            });
        }
        if let Some((a, b)) = swap {
            all.swap(a, b);
        }
        if let Some(i) = gone {
            all.remove(i);
        }
    });
    card(ui, p, "There is also", |ui| {
        ui.horizontal(|ui| {
            again = ui
                .button("Look again")
                .on_hover_text("After files were changed or put into a folder")
                .clicked();
            if !own {
                ui.label(RichText::new("Make your own copy to use these.").color(p.dim));
            }
        });
        for k in library.packs() {
            let used = all.iter().any(|(key, _)| library.pack(key).is_some_and(|q| q.path == k.path));
            if used {
                continue;
            }
            let key = library.key_of(k);
            ui.push_id(&k.path, |ui| {
                ui.horizontal(|ui| {
                    let b = ui.add_enabled(own, egui::Button::new("Add").small());
                    let name = format!("Add {}", k.name);
                    b.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, own, &name));
                    if b.clicked() {
                        all.push((key.clone(), true));
                    }
                    egui::CollapsingHeader::new(k.name.as_str()).show(ui, |ui| about(ui, &key));
                });
            });
        }
    });
    if all != before {
        set_packs(e, &all);
    }
    again
}

#[cfg(test)]
mod tests {
    use super::*;
    use chummer_core::settings::Settings;

    /// Everything that can be changed is something the rules look at.
    #[test]
    fn everything_here_has_an_effect() {
        let base = Settings::from_element(&Element::new("setting"));
        let changes = |key: &str, value: String, more: &[(&str, &str)]| {
            let mut e = Element::new("setting");
            more.iter().for_each(|(k, v)| e.set(k, v));
            let before = Settings::from_element(&e);
            e.set(key, value);
            Settings::from_element(&e) != before
        };
        for (key, _, on) in SWITCHES.iter().flat_map(|s| s.1) {
            let more: &[(&str, &str)] = match *key {
                "multiplyrestrictedcost" => &[("restrictedcostmultiplier", "3")],
                "multiplyforbiddencost" => &[("forbiddencostmultiplier", "3")],
                _ => &[],
            };
            assert!(changes(key, write(!on).into(), more), "{key}");
            assert!(!changes(key, write(*on).into(), more), "{key} is not {on} by default");
        }
        for (key, _, _, _, or) in MAKING.iter().chain(&PLAY) {
            let more = [
                ("multiplyrestrictedcost", "True"),
                ("multiplyforbiddencost", "True"),
                ("dronearmormultiplierenabled", "True"),
            ];
            assert!(changes(key, (or + 1).to_string(), &more), "{key}");
            assert!(!changes(key, or.to_string(), &more), "{key} is not {or} by default");
        }
        for (key, _, or) in FORMULAS {
            assert!(changes(key, "1".into(), &[]) && !changes(key, or.into(), &[]), "{key}");
            assert!(chummer_core::expr::eval(&numbers(or), &|_| None).is_some(), "{or}");
        }
        for (key, _, or) in KARMA {
            assert_eq!(base.karma.get(key), Some(&or), "{key}");
        }
        assert_eq!(base.karma.len(), KARMA.len());
        for (key, _) in NOT_YET {
            assert!(!changes(key, "True".into(), &[]), "{key} has an effect by now");
        }
    }
}
