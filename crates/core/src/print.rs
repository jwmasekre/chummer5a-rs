//! What a character looks like to other programs: the numbers worked out,
//! in the form Chummer prints and exports.
//!
//! [`character`] makes the same XML that Chummer gives to its character
//! sheets, and [`to_json`] turns it into the JSON of Chummer's export the way
//! Newtonsoft does. Names that come twice there (`attributes`) come twice
//! here, because other programs count on it.

use std::collections::HashMap;
use std::fmt::Write;

use rust_decimal::Decimal;

use crate::bonus::Context;
use crate::catalog::Catalog;
use crate::character::{Character, Currency, Track};
use crate::dom::{Element, Node};
use crate::engine::{By, Engine, Initiative, Sheet, Skill, Weapon};
use crate::essence;
use crate::expr;
use crate::improvement::Improvement;
use crate::items::{self, Kind, Prices};
use crate::num::round_away;
use crate::settings::Settings;
use crate::traits;
use crate::vehicles::{self, mount_name, pair};

/// What else to include.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub notes: bool,
    pub expenses: bool,
    /// Also the skills without a rating.
    pub all_skills: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { notes: true, expenses: true, all_skills: true }
    }
}

/// Puts characters into one document.
pub fn document(characters: Vec<Element>) -> Element {
    let mut e = Element::new("characters");
    characters.into_iter().for_each(|c| e.push(c));
    e
}

/// `1,234,567.5`
pub fn grouped(d: Decimal) -> String {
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

/// Formatted text as Chummer keeps it (RTF), without the formatting. Other
/// text stays as it is.
pub fn plain(text: &str) -> String {
    if !text.trim_start().starts_with("{\\rtf") {
        return text.to_string();
    }
    // Groups that hold no text of the document.
    const HIDDEN: [&str; 8] =
        ["fonttbl", "colortbl", "stylesheet", "info", "pict", "generator", "listtable", "object"];
    let mut out = String::new();
    // For every open group: whether it is hidden, and how many plain
    // characters follow a Unicode one for old programs.
    let mut groups = vec![(false, 1usize)];
    let mut skip = 0usize;
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        let (hidden, fallback) = *groups.last().unwrap_or(&(false, 1));
        let mut say = |s: &str, skip: &mut usize| {
            if *skip > 0 {
                *skip -= 1;
            } else if !hidden {
                out.push_str(s);
            }
        };
        match c {
            '{' => groups.push((hidden, fallback)),
            '}' => {
                skip = 0;
                if groups.len() > 1 {
                    groups.pop();
                }
            }
            '\r' | '\n' => {}
            '\\' => match it.next() {
                Some('\'') => {
                    let hex: String = it.by_ref().take(2).collect();
                    let byte = u8::from_str_radix(&hex, 16).unwrap_or(b'?');
                    say(&windows_1252(byte).to_string(), &mut skip);
                }
                Some('*') => groups.last_mut().expect("never empty").0 = true,
                Some('~') => say("\u{a0}", &mut skip),
                Some(c) if c.is_ascii_alphabetic() => {
                    let mut word = String::from(c);
                    while let Some(c) = it.next_if(char::is_ascii_alphabetic) {
                        word.push(c);
                    }
                    let mut number = String::new();
                    while let Some(c) = it.next_if(|c| c.is_ascii_digit() || *c == '-' && number.is_empty()) {
                        number.push(c);
                    }
                    it.next_if_eq(&' ');
                    match word.as_str() {
                        "par" | "line" | "row" => say("\n", &mut skip),
                        "tab" | "cell" => say("\t", &mut skip),
                        "emdash" => say("\u{2014}", &mut skip),
                        "endash" => say("\u{2013}", &mut skip),
                        "bullet" => say("\u{2022}", &mut skip),
                        "lquote" => say("\u{2018}", &mut skip),
                        "rquote" => say("\u{2019}", &mut skip),
                        "ldblquote" => say("\u{201c}", &mut skip),
                        "rdblquote" => say("\u{201d}", &mut skip),
                        "uc" => groups.last_mut().expect("never empty").1 = number.parse().unwrap_or(1),
                        "u" => {
                            let n: i32 = number.parse().unwrap_or(63);
                            let c = char::from_u32((n & 0xffff) as u32).unwrap_or('?');
                            say(&c.to_string(), &mut skip);
                            skip = fallback;
                        }
                        w if HIDDEN.contains(&w) => groups.last_mut().expect("never empty").0 = true,
                        _ => {}
                    }
                }
                Some(c @ ('\\' | '{' | '}')) => say(&c.to_string(), &mut skip),
                _ => {}
            },
            c => say(&c.to_string(), &mut skip),
        }
    }
    out.trim().to_string()
}

fn windows_1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '?', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '?', 'Ž', '?', '?', '‘', '’', '“',
        '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '?', 'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9f => HIGH[usize::from(b - 0x80)],
        b => char::from(b),
    }
}

/// Text of a kind that can be written as Chummer does.
trait Put {
    fn text(self) -> String;
}
impl Put for &str {
    fn text(self) -> String {
        self.to_string()
    }
}
impl Put for String {
    fn text(self) -> String {
        self
    }
}
impl Put for i32 {
    fn text(self) -> String {
        self.to_string()
    }
}
impl Put for Decimal {
    fn text(self) -> String {
        grouped(self)
    }
}
impl Put for bool {
    fn text(self) -> String {
        if self { "True" } else { "False" }.into()
    }
}

fn put(e: &mut Element, name: &str, value: impl Put) {
    e.push(Element::with_text(name, value.text()));
}

/// The same text in the language of the user and in English. Here both are
/// English.
fn both(e: &mut Element, name: &str, value: &str) {
    put(e, name, value);
    put(e, &format!("{name}_english"), value);
}

fn list<'e>(e: &'e Element, name: &str) -> impl Iterator<Item = &'e Element> {
    e.child(name).into_iter().flat_map(Element::children)
}

/// Some versions of Chummer write the fields of vehicles once more between
/// the vehicles.
fn whole(e: &&Element) -> bool {
    e.children().next().is_some()
}

fn signed(n: i32) -> String {
    if n > 0 {
        format!("+{n}")
    } else {
        n.to_string()
    }
}

struct Printer<'a> {
    ch: &'a Character,
    sheet: &'a Sheet,
    set: &'a Settings,
    cat: &'a Catalog,
    engine: Engine<'a>,
    names: HashMap<String, String>,
    how: Options,
}

/// Everything about a character, worked out: a `<character>` as Chummer
/// prints it.
pub fn character(
    ch: &Character,
    settings: &Settings,
    catalog: &Catalog,
    sheet: &Sheet,
    how: Options,
) -> Element {
    let engine = Engine::new(ch, settings, catalog);
    Printer { ch, sheet, set: settings, cat: catalog, engine, names: ch.names_by_guid(), how }.character()
}

impl Printer<'_> {
    fn ctx(&self) -> Context<'_> {
        Context { ch: self.ch, sheet: self.sheet, catalog: self.cat }
    }

    fn prices(&self) -> Prices<'_> {
        Prices { ctx: self.ctx(), geneware: self.sheet.geneware_cost }
    }

    fn character(&self) -> Element {
        let (r, s) = (&self.ch.root, self.sheet);
        let mut out = Element::new("character");
        let o = &mut out;
        put(o, "settings", r.text("settings"));
        put(o, "buildmethod", r.text("buildmethod"));
        let pictures: Vec<String> =
            list(r, "mugshots").map(|m| m.own_text().split_whitespace().collect()).collect();
        let main = usize::try_from(r.int("mainmugshotindex")).ok().and_then(|i| pictures.get(i));
        put(o, "imageformat", main.and_then(|m| picture_kind(m)).unwrap_or("jpeg"));
        both(o, "metatype", r.text("metatype"));
        put(o, "metatype_guid", r.text("metatypeid"));
        let variant = r.text("metavariant");
        both(o, "metavariant", if variant == "None" { "" } else { variant });
        put(o, "metavariant_guid", r.text("metavariantid"));
        let (mut ways, mut all) = ([const { String::new() }; 3], String::new());
        if let Some((walk, run, sprint)) = s.movement {
            let n = |d: Decimal| d.round_dp(1).normalize().to_string();
            ways = [n(walk), n(run), n(sprint)];
            all = format!("{}/{}, {}m/hit", ways[0], ways[1], ways[2]);
        }
        put(o, "movement", all.as_str());
        for (name, v) in ["walk", "run", "sprint"].iter().zip(&ways) {
            put(o, name, v.as_str());
        }
        put(o, "movementwalk", all);
        for (name, field) in [
            ("prioritymetatype", "prioritymetatype"),
            ("priorityattributes", "priorityattributes"),
            ("priorityspecial", "priorityspecial"),
            ("priorityskills", "priorityskills"),
            ("priorityresources", "priorityresources"),
        ] {
            put(o, name, r.text(field));
        }
        let mut skills = Element::new("priorityskills");
        list(r, "priorityskills").for_each(|k| put(&mut skills, "priorityskill", k.own_text()));
        o.push(skills);
        put(o, "primaryarm", if r.text("primaryarm") == "Left" { "Left" } else { "Right" });
        let name = r.text("name");
        put(o, "name", if name.is_empty() { "Unnamed Character" } else { name });
        if !pictures.is_empty() {
            if let Some(m) = main {
                put(o, "mainmugshotbase64", m.as_str());
            }
            put(o, "hasothermugshots", main.is_none() || pictures.len() > 1);
            let mut others = Element::new("othermugshots");
            for p in pictures.iter().filter(|p| !main.is_some_and(|m| std::ptr::eq(m, *p))) {
                let mut m = Element::new("mugshot");
                put(&mut m, "stringbase64", p.as_str());
                others.push(m);
            }
            o.push(others);
        }
        put(o, "gender", if r.text("gender").is_empty() { r.text("sex") } else { r.text("gender") });
        for f in ["age", "eyes", "height", "weight", "skin", "hair"] {
            put(o, f, r.text(f));
        }
        for f in ["description", "background", "concept"] {
            put(o, f, plain(r.text(f)));
        }
        if self.how.notes {
            put(o, "notes", plain(r.text("notes")));
        }
        put(o, "alias", r.text("alias"));
        put(o, "playername", r.text("playername"));
        if self.how.notes {
            put(o, "gamenotes", plain(r.text("gamenotes")));
        }
        for (name, v) in [
            ("limitphysical", s.limit_physical.value),
            ("limitmental", s.limit_mental.value),
            ("limitsocial", s.limit_social.value),
            ("limitastral", s.limit_astral),
        ] {
            put(o, name, v);
        }
        for f in ["contactpoints", "contactpointsused", "cfplimit", "ainormalprogramlimit"] {
            put(o, f, r.int(f));
        }
        put(o, "aiadvancedprogramlimit", r.int("aiadvancedprogramlimit"));
        put(o, "spelllimit", r.int("spelllimit"));
        let (karma, nuyen) = match &s.budget {
            Some(b) => (b.karma.into(), b.nuyen),
            None => (self.ch.balance(Currency::Karma), self.ch.balance(Currency::Nuyen)),
        };
        put(o, "karma", karma.normalize().to_string());
        put(o, "totalkarma", self.ch.earned(Currency::Karma).normalize().to_string());
        for f in ["special", "totalspecial", "attributes", "totalattributes"] {
            put(o, f, r.int(f));
        }
        put(o, "edgeused", self.ch.edge_used());
        put(o, "edgeremaining", s.total("EDG") - self.ch.edge_used());
        for (f, total) in [
            ("streetcred", s.street_cred),
            ("notoriety", s.notoriety),
            ("publicawareness", s.public_awareness),
        ] {
            put(o, f, r.int(f));
            put(o, &format!("calculated{f}"), total - r.int(f));
            put(o, &format!("total{f}"), total);
            if f == "streetcred" {
                put(o, "burntstreetcred", r.int("burntstreetcred"));
            }
        }
        for f in ["astralreputation", "wildreputation"] {
            put(o, f, r.int(f));
            put(o, &format!("total{f}"), r.int(f));
        }
        put(o, "created", self.ch.created());
        put(o, "nuyen", nuyen);
        for f in ["adept", "magician", "technomancer", "ai", "cyberwaredisabled", "critter"] {
            put(o, f, r.flag(f));
        }
        put(o, "totaless", format!("{:.2}", s.essence));
        if let Some(t) = r.child("tradition").filter(|t| !t.text("name").is_empty()) {
            o.push(self.tradition(t));
        }
        o.push(self.attributes());
        self.numbers(o);
        o.push(self.skills());
        o.push(self.each("contacts", |e| self.contact(e)));
        for (name, limit) in [
            ("limitmodifiersphys", "Physical"),
            ("limitmodifiersment", "Mental"),
            ("limitmodifierssoc", "Social"),
        ] {
            o.push(self.limit_modifiers(name, limit));
        }
        o.push(self.each("mentorspirits", |e| self.mentor(e)));
        o.push(self.each("spells", |e| self.spell(e)));
        o.push(self.each("powers", |e| self.power(e)));
        o.push(self.each("spirits", |e| self.spirit(e)));
        let form = |e: &Element| self.simple(e, "complexform", &["duration", "fv", "target"], &[]);
        o.push(self.each("complexforms", form));
        o.push(self.each("aiprograms", |e| self.simple(e, "aiprogram", &["requiresprogram"], &[])));
        o.push(self.each("martialarts", |e| {
            let mut a = self.simple(e, "martialart", &[], &["cost"]);
            let mut techniques = Element::new("martialarttechniques");
            for t in list(e, "martialarttechniques") {
                techniques.push(self.simple(t, "martialarttechnique", &[], &[]));
            }
            a.push(techniques);
            a
        }));
        o.push(self.each("armors", |e| self.armor(e)));
        o.push(self.each("weapons", |e| self.weapon(e)));
        o.push(self.each("cyberwares", |e| self.ware(e, None)));
        o.push(self.qualities());
        o.push(self.each("lifestyles", |e| self.lifestyle(e)));
        o.push(self.each("gears", |e| self.gear(e, &[])));
        o.push(self.each("drugs", |e| self.simple(e, "drug", &["category"], &["grade", "qty"])));
        o.push(self.each("vehicles", |e| self.vehicle(e)));
        o.push(self.grades());
        for (section, item) in [("metamagics", "metamagic"), ("arts", "art"), ("enhancements", "enhancement")]
        {
            o.push(self.each(section, |e| self.simple(e, item, &[], &["grade", "improvementsource"])));
        }
        o.push(self.each("critterpowers", |e| {
            let both = ["extra", "category", "type", "action", "range", "duration"];
            self.simple(e, "critterpower", &both, &["karma"])
        }));
        o.push(self.each("sustainedobjects", |e| {
            let id = e.text("linkedobject");
            let mut x = Element::new("sustainedobject");
            let name = self.names.get(id).map_or(e.text("name"), String::as_str);
            both(&mut x, "name", name);
            both(&mut x, "fullname", name);
            for f in ["force", "nethits"] {
                put(&mut x, f, e.int(f));
            }
            put(&mut x, "self", e.flag("self"));
            x
        }));
        o.push(self.each("calendar", |e| {
            let mut w = Element::new("week");
            for f in ["guid", "year", "week"] {
                put(&mut w, f, e.text(f));
            }
            self.notes(&mut w, e);
            w
        }));
        if self.how.expenses {
            let mut all: Vec<&Element> = list(r, "expenses").filter(|e| !e.dec("amount").is_zero()).collect();
            all.sort_by(|a, b| b.text("date").cmp(a.text("date")));
            let mut out = Element::new("expenses");
            for e in all {
                let mut x = Element::new("expense");
                for f in ["guid", "date"] {
                    put(&mut x, f, e.text(f));
                }
                put(&mut x, "amount", e.dec("amount"));
                for f in ["reason", "type"] {
                    put(&mut x, f, e.text(f));
                }
                put(&mut x, "refund", e.flag("refund"));
                out.push(x);
            }
            o.push(out);
        }
        out
    }

    /// A section with everything in it printed by `f`.
    fn each(&self, section: &str, f: impl Fn(&Element) -> Element) -> Element {
        let mut out = Element::new(section);
        list(&self.ch.root, section).filter(whole).for_each(|e| out.push(f(e)));
        out
    }

    fn notes(&self, o: &mut Element, e: &Element) {
        if self.how.notes {
            put(o, "notes", plain(e.text("notes")));
        }
    }

    /// The start of an entry: guids and names.
    fn begin(&self, name: &str, e: &Element, full: &str) -> Element {
        let mut o = Element::new(name);
        put(&mut o, "guid", e.text("guid"));
        put(
            &mut o,
            "sourceid",
            if e.text("sourceid").is_empty() { e.text("id") } else { e.text("sourceid") },
        );
        both(&mut o, "name", e.text("name"));
        both(&mut o, "fullname", full);
        o
    }

    fn book(&self, o: &mut Element, e: &Element) {
        put(o, "source", e.text("source"));
        put(o, "page", e.text("page"));
    }

    fn simple(&self, e: &Element, name: &str, english: &[&str], once: &[&str]) -> Element {
        let mut o = self.begin(name, e, &titled(e));
        english.iter().for_each(|f| both(&mut o, f, e.text(f)));
        once.iter().for_each(|f| put(&mut o, f, e.text(f)));
        self.book(&mut o, e);
        self.notes(&mut o, e);
        o
    }

    fn attributes(&self) -> Element {
        let mut out = Element::new("attributes");
        put(&mut out, "attributecategory_english", "Standard");
        let on = |f: &str| self.ch.root.flag(f);
        for a in &self.sheet.attributes {
            let shown = match a.abbrev.as_str() {
                "MAG" => on("magenabled"),
                "RES" => on("resenabled"),
                "DEP" => on("depenabled"),
                "MAGAdept" => {
                    self.set.mystic_adept_second_magic && on("magenabled") && on("adept") && on("magician")
                }
                "INI" => false,
                _ => true,
            };
            if !shown {
                continue;
            }
            let mut o = Element::new("attribute");
            put(&mut o, "name_english", a.abbrev.as_str());
            put(&mut o, "name", a.abbrev.as_str());
            for (f, v) in [
                ("base", a.natural),
                ("total", a.total),
                ("min", a.min),
                ("max", a.max),
                ("aug", a.augmented_max),
                ("bp", a.karma),
            ] {
                put(&mut o, f, v);
            }
            put(&mut o, "metatypecategory", "Standard");
            out.push(o);
        }
        out
    }

    /// Armor, monitors, initiative and what is resisted with what.
    fn numbers(&self, o: &mut Element) {
        let (s, r) = (self.sheet, &self.ch.root);
        let v = |kind: &str| self.engine.value(kind, "");
        let t = |a: &str| s.total(a);
        put(o, "dodge", s.dodge.value);
        put(o, "armor", s.armor.value);
        let special = ["Fire", "Cold", "Electricity", "Acid", "Falling"];
        let extra = |k: &str| s.armor.value + v(&format!("{k}Armor"));
        for k in special {
            put(o, &format!("{}armor", k.to_lowercase()), extra(k));
        }
        let soak = s.damage_resistance.value - s.armor.value;
        for kind in ["stun", "physical"] {
            put(o, &format!("armordice{kind}"), s.damage_resistance.value);
            for k in special {
                put(o, &format!("{}armordice{kind}", k.to_lowercase()), extra(k) + soak);
            }
        }
        put(o, "physicalcm", s.physical_cm.value);
        put(o, "physicalcmiscorecm", s.is_ai);
        put(o, "stuncm", s.stun_cm.value);
        put(o, "stuncmismatrixcm", s.is_ai);
        put(o, "physicalcmfilled", self.ch.filled(Track::Physical));
        put(o, "stuncmfilled", self.ch.filled(Track::Stun));
        put(o, "cmthreshold", s.cm_threshold);
        put(o, "physicalcmthresholdoffset", v("PhysicalCMThresholdOffset").min(s.physical_cm.value));
        put(o, "stuncmthresholdoffset", v("StunCMThresholdOffset").min(s.stun_cm.value));
        put(o, "cmoverflow", s.cm_overflow);
        put(o, "psyche", r.flag("psyche"));

        let mut initiative = |name: &str, i: &Initiative| {
            put(o, name, format!("{} + {}d6", i.value, i.dice));
            put(o, &format!("{name}dice"), i.dice);
            put(o, &format!("{name}value"), i.value);
        };
        initiative("init", &s.initiative);
        if let Some(i) = &s.astral_initiative {
            initiative("astralinit", i);
        }
        let limit = |n: i32| n.min(self.set.max_initiative_dice);
        let (mut augmented, mut cold, mut hot);
        if s.is_ai {
            let value = t("INT") + s.wound_modifier + self.home_node();
            let dice = limit(4 + v("MatrixInitiativeDice") + v("MatrixInitiativeDiceAdd"));
            augmented = Initiative { value, dice };
            cold = Initiative { value, dice };
            hot = Initiative { value, dice };
        } else {
            let value = t("INT") + self.data_processing() + s.wound_modifier + v("MatrixInitiative");
            let more = v("MatrixInitiativeDice");
            augmented = Initiative {
                value: s.initiative.value,
                dice: limit(s.initiative.dice + v("MatrixInitiativeDiceAdd")),
            };
            cold = Initiative { value, dice: (3 + more).min(5) };
            hot = Initiative { value, dice: (4 + more).min(5) };
        }
        for i in [&mut augmented, &mut cold, &mut hot] {
            i.value = i.value.max(0);
        }
        initiative("matrixarinit", &augmented);
        initiative("matrixcoldinit", &cold);
        initiative("matrixhotinit", &hot);
        put(o, "riggerinit", format!("{} + {}d6", s.initiative.value, s.initiative.dice));
        put(o, "initbonus", v("Initiative").max(0));

        put(o, "magenabled", r.flag("magenabled"));
        put(o, "initiategrade", r.int("initiategrade"));
        put(o, "resenabled", r.flag("resenabled"));
        put(o, "submersiongrade", r.int("submersiongrade"));
        put(o, "depenabled", r.flag("depenabled"));
        put(o, "groupmember", r.flag("groupmember"));
        put(o, "groupname", r.text("groupname"));
        put(o, "groupnotes", plain(r.text("groupnotes")));
        put(o, "surprise", s.surprise.value);
        put(o, "composure", s.composure.value);
        put(o, "judgeintentions", s.judge_intentions.value);
        let judged = t("CHA") + t("WIL") + v("JudgeIntentions") + v("JudgeIntentionsDefense");
        put(o, "judgeintentionsresist", judged);
        put(o, "liftandcarry", s.lift_carry.value);
        put(o, "memory", s.memory.value);
        put(o, "liftweight", t("STR") * 15);
        put(o, "carryweight", t("STR") * 10);
        let body = t("BOD") + t("WIL");
        put(o, "fatigueresist", body + v("FatigueResist"));
        put(o, "radiationresist", body + v("RadiationResist"));
        put(o, "sonicresist", t("WIL") + v("SonicResist"));
        for kind in ["Toxin", "Pathogen"] {
            for way in ["Contact", "Ingestion", "Inhalation", "Injection"] {
                let name = format!("{}{}resist", kind.to_lowercase(), way.to_lowercase());
                if s.is_ai || self.engine.has(&format!("{kind}{way}Immune"), "") {
                    put(o, &name, "Immune");
                } else {
                    put(o, &name, body + v(&format!("{kind}{way}Resist")));
                }
            }
        }
        for (kind, dice) in [("Physiological", body), ("Psychological", t("LOG") + t("WIL"))] {
            for when in ["FirstTime", "AlreadyAddicted"] {
                let name = format!("{}addictionresist{}", kind.to_lowercase(), when.to_lowercase());
                put(o, &name, dice + v(&format!("{kind}Addiction{when}")));
            }
        }
        put(o, "physicalcmnaturalrecovery", s.physical_recovery);
        put(o, "stuncmnaturalrecovery", s.stun_recovery);
        let spells = |kind: &str| self.engine.used(kind, "", By::Value).0;
        let resist = |dice: i32, kind: &str| dice + round_away(spells("SpellResistance") + spells(kind));
        put(o, "indirectdefenseresist", s.dodge.value);
        for (name, dice, kind) in [
            ("directmanaresist", t("WIL"), "DirectManaSpellResist"),
            ("directphysicalresist", t("BOD"), "DirectPhysicalSpellResist"),
            ("detectionspellresist", t("LOG") + t("WIL"), "DetectionSpellResist"),
        ] {
            put(o, name, resist(dice, kind));
        }
        for a in ["BOD", "AGI", "REA", "STR", "CHA", "INT", "LOG", "WIL"] {
            let dice = resist(t(a) + t("WIL"), &format!("Decrease{a}Resist"));
            put(o, &format!("decrease{}resist", a.to_lowercase()), dice);
        }
        for (name, dice, kind) in [
            ("illusionmanaresist", t("LOG") + t("WIL"), "ManaIllusionResist"),
            ("illusionphysicalresist", t("LOG") + t("INT"), "PhysicalIllusionResist"),
            ("manipulationmentalresist", t("LOG") + t("WIL"), "MentalManipulationResist"),
            ("manipulationphysicalresist", t("BOD") + t("STR"), "PhysicalManipulationResist"),
        ] {
            put(o, name, resist(dice, kind));
        }
    }

    /// The device that is flagged as `flag`, wherever it is.
    fn device(&self, flag: &str) -> Option<&Element> {
        fn find<'e>(e: &'e Element, flag: &str) -> Option<&'e Element> {
            if Kind::of(e).is_some() && e.flag(flag) {
                return Some(e);
            }
            e.children().find_map(|c| find(c, flag))
        }
        find(&self.ch.root, flag)
    }

    fn data_processing(&self) -> i32 {
        self.device("active").map_or(0, |d| self.matrix(d, "dataprocessing"))
    }

    fn home_node(&self) -> i32 {
        self.device("homenode").map_or(0, |d| {
            let pilot = if d.name == "vehicle" { self.numbers_of(d).pilot } else { 0 };
            self.matrix(d, "dataprocessing").max(pilot)
        })
    }

    /// A matrix attribute of a device, with what the things in it add.
    fn matrix(&self, e: &Element, name: &str) -> i32 {
        let commlink = commlink(e);
        let own = match (e.text(name), name) {
            ("", "devicerating") if commlink => "2",
            ("", "programlimit") if commlink && e.text("devicerating").is_empty() => "2",
            ("", "programlimit") if !commlink => "",
            ("", "dataprocessing" | "firewall" | "programlimit") => e.text("devicerating"),
            (v, _) => v,
        };
        let mut formula = own.to_string();
        if e.text("name") == "Living Persona" {
            let kind = match name {
                "attack" => "LivingPersonaAttack",
                "sleaze" => "LivingPersonaSleaze",
                "dataprocessing" => "LivingPersonaDataProcessing",
                "firewall" => "LivingPersonaFirewall",
                "devicerating" => "LivingPersonaDeviceRating",
                _ => "LivingPersonaProgramLimit",
            };
            for i in self.engine.used(kind, "", By::Value).1 {
                formula.push_str(&i.improved);
            }
        }
        let value = |f: &str, e: &Element| {
            if f.is_empty() {
                return 0;
            }
            self.ctx().value(f, e.int("rating"), &[]).map_or(0, round_away)
        };
        let inside: i32 = list(e, "children")
            .filter(|c| c.flag("equipped"))
            .map(|c| value(c.text(&format!("mod{name}")), c))
            .sum();
        let clocked = e.text("overclocked").to_lowercase().replace(' ', "") == name;
        value(&formula, e) + inside + i32::from(clocked)
    }

    fn matrix_fields(&self, o: &mut Element, e: &Element) {
        for f in ["attack", "sleaze", "dataprocessing", "firewall", "devicerating", "programlimit"] {
            put(o, f, self.matrix(e, f));
        }
        put(o, "iscommlink", commlink(e));
        put(o, "isprogram", e.text("category").ends_with("Programs") || e.text("category") == "Software");
        put(o, "active", e.flag("active"));
        put(o, "homenode", e.flag("homenode"));
        let boxes = 8 + (self.matrix(e, "devicerating") + 1) / 2 + e.int("matrixcmbonus");
        put(o, "conditionmonitor", boxes);
        put(o, "matrixcmfilled", e.int("matrixcmfilled"));
    }

    fn skills(&self) -> Element {
        let mut out = Element::new("skills");
        let shown = |k: &&Skill| k.enabled && (self.how.all_skills || k.rating > 0 || k.knowledge);
        for k in self.sheet.skills.iter().filter(|k| !k.knowledge).filter(shown) {
            out.push(self.skill(k));
        }
        for g in self.sheet.skill_groups.iter().filter(|g| g.rating > 0) {
            let mut o = Element::new("skillgroup");
            put(&mut o, "guid", g.guid.as_str());
            both(&mut o, "name", &g.name);
            put(&mut o, "rating", g.rating);
            put(&mut o, "isbroken", g.broken);
            out.push(o);
        }
        for k in self.sheet.skills.iter().filter(|k| k.knowledge).filter(shown) {
            out.push(self.skill(k));
        }
        out
    }

    fn skill(&self, k: &Skill) -> Element {
        let mut o = Element::new("skill");
        let o_ = &mut o;
        let section = self.ch.root.child("newskills");
        let saved = ["skills", "knoskills"]
            .iter()
            .flat_map(|l| section.into_iter().flat_map(|s| list(s, l)))
            .find(|e| e.text("guid") == k.guid);
        let empty = Element::new("skill");
        let saved = saved.unwrap_or(&empty);
        put(o_, "guid", k.guid.as_str());
        put(o_, "suid", saved.text("suid"));
        both(o_, "name", &k.name);
        both(o_, "skillgroup", if k.group.is_empty() { "None" } else { &k.group });
        both(o_, "skillcategory", &k.category);
        let groups = &self.sheet.skill_groups;
        put(o_, "grouped", groups.iter().any(|g| g.name == k.group && g.rating > 0 && !g.broken));
        put(o_, "default", k.can_default);
        put(o_, "rating", k.rating);
        put(o_, "ratingmax", k.max);
        let best = k.specializations.iter().map(|s| s.1).max().unwrap_or(0);
        put(o_, "specializedrating", if k.pool.value > 0 { k.pool.value + best } else { 0 });
        put(o_, "total", k.pool.value);
        put(o_, "knowledge", k.knowledge);
        let entry = self.cat.by_name("skills", "skills", &k.name);
        put(o_, "exotic", entry.is_some_and(|d| d.flag("exotic")) || k.name.starts_with("Exotic "));
        put(o_, "buywithkarma", saved.flag("buywithkarma"));
        put(o_, "base", saved.int("base"));
        put(o_, "karma", saved.int("karma"));
        let names: Vec<&str> = k.specializations.iter().map(|s| s.0.as_str()).collect();
        put(o_, "spec", names.join(", "));
        put(o_, "attribute", k.attribute.as_str());
        put(o_, "displayattribute", k.attribute.as_str());
        self.notes(o_, saved);
        match entry {
            Some(d) => self.book(o_, d),
            None => self.book(o_, &empty),
        }
        let attribute = self.sheet.total(&k.attribute);
        put(o_, "attributemod", attribute);
        let more = if k.pool.value > 0 { k.pool.value - attribute - k.rating } else { 0 };
        put(o_, "ratingmod", more);
        put(o_, "poolmod", more);
        put(o_, "islanguage", k.category == "Language");
        put(o_, "isnativelanguage", k.native_language);
        put(o_, "bp", 0);
        let mut specs = Element::new("skillspecializations");
        for (name, bonus) in &k.specializations {
            let mut x = Element::new("skillspecialization");
            let there = list(saved, "specs").find(|s| s.text("name") == name);
            put(&mut x, "guid", there.map_or("", |s| s.text("guid")));
            put(&mut x, "name", name.as_str());
            put(&mut x, "free", there.is_some_and(|s| s.flag("free")));
            put(&mut x, "expertise", there.is_some_and(|s| s.flag("expertise")));
            put(&mut x, "specbonus", *bonus);
            specs.push(x);
        }
        o.push(specs);
        o
    }

    fn contact(&self, e: &Element) -> Element {
        let mut o = Element::new("contact");
        for f in ["guid", "name", "role", "location"] {
            put(&mut o, f, e.text(f));
        }
        let n = e.int("connection");
        put(&mut o, "connection", if e.flag("group") { format!("Group({n})") } else { n.to_string() });
        put(&mut o, "loyalty", e.int("loyalty"));
        put(&mut o, "metatype", e.text("metatype"));
        put(&mut o, "gender", if e.text("gender").is_empty() { e.text("sex") } else { e.text("gender") });
        for f in ["age", "contacttype", "preferredpayment", "hobbiesvice", "personallife", "type"] {
            put(&mut o, f, e.text(f));
        }
        put(&mut o, "forcedloyalty", e.int("forcedloyalty"));
        put(&mut o, "blackmail", e.flag("blackmail"));
        put(&mut o, "family", e.flag("family"));
        self.notes(&mut o, e);
        o
    }

    fn limit_modifiers(&self, name: &str, limit: &str) -> Element {
        let mut out = Element::new(name);
        for e in list(&self.ch.root, "limitmodifiers").filter(|e| e.text("limit") == limit) {
            let bonus = signed(e.int("bonus"));
            let mut full = format!("{}: {bonus}", e.text("name"));
            if !e.text("condition").is_empty() {
                let _ = write!(full, ", {}", self.cat.phrase(e.text("condition")));
            }
            let mut o = Element::new("limitmodifier");
            put(&mut o, "guid", e.text("guid"));
            both(&mut o, "fullname", &full);
            both(&mut o, "name", e.text("name"));
            put(&mut o, "bonus", e.int("bonus"));
            put(&mut o, "limit", limit);
            both(&mut o, "condition", self.cat.phrase(e.text("condition")));
            self.notes(&mut o, e);
            out.push(o);
        }
        // Most improvements stand for one of the entries above.
        let listed = |i: &Improvement| {
            list(&self.ch.root, "limitmodifiers").any(|e| {
                let when = |s: &str| s.trim_end_matches('.').to_string();
                e.text("guid") == i.improved || when(e.text("condition")) == when(&i.condition)
            })
        };
        let all = self.engine.imps.iter().filter(|i| i.kind == "LimitModifier" && !i.value.is_zero());
        for i in all.filter(|i| self.engine.limit_of(i) == Some(limit) && !listed(i)) {
            let mut text = format!("{}: {}", self.engine.source(i), signed(round_away(i.value)));
            if !i.condition.is_empty() {
                let _ = write!(text, ", {}", self.cat.phrase(&i.condition));
            }
            let mut o = Element::new("limitmodifier");
            put(&mut o, "name", text);
            out.push(o);
        }
        out
    }

    fn tradition(&self, e: &Element) -> Element {
        let mut o = self.begin("tradition", e, &titled(e));
        let resonance = e.text("traditiontype") == "RES" || self.ch.root.flag("resenabled");
        put(&mut o, "istechnomancertradition", resonance);
        both(&mut o, "extra", e.text("extra"));
        if !resonance {
            for f in crate::background::SPIRITS.iter().chain(&["spiritform"]) {
                both(&mut o, f, e.text(f));
            }
        }
        let drain = e.text("drain").replace(['{', '}'], "");
        both(&mut o, "drainattributes", &drain);
        let kind = if resonance { "FadingResistance" } else { "DrainResistance" };
        let dice = if drain.is_empty() {
            Decimal::ZERO
        } else {
            self.ctx().value(e.text("drain"), 0, &[]).unwrap_or_default()
        };
        put(&mut o, "drainvalue", round_away(dice + self.engine.used(kind, "", By::Value).0));
        self.book(&mut o, e);
        o
    }

    fn mentor(&self, e: &Element) -> Element {
        let mut o = self.begin("mentorspirit", e, &titled(e));
        put(&mut o, "mentortype", e.text("mentortype"));
        for f in ["advantage", "disadvantage", "extra", "extrachoice1", "extrachoice2"] {
            both(&mut o, f, e.text(f));
        }
        self.book(&mut o, e);
        put(&mut o, "mentormask", e.flag("mentormask"));
        self.notes(&mut o, e);
        o
    }

    fn spell(&self, e: &Element) -> Element {
        let mut full = e.text("name").to_string();
        for (flag, word) in [("limited", "Limited"), ("alchemical", "Alchemical")] {
            if e.flag(flag) {
                let _ = write!(full, " ({word})");
            }
        }
        if !e.text("extra").is_empty() {
            let _ = write!(full, " ({})", e.text("extra"));
        }
        let mut o = self.begin("spell", e, &full);
        for f in ["descriptors", "category", "type", "range", "damage"] {
            both(&mut o, f, e.text(f));
        }
        both(&mut o, "duration", e.text("duration"));
        both(&mut o, "dv", &self.drain(e));
        put(&mut o, "alchemy", e.flag("alchemical"));
        put(&mut o, "limited", e.flag("limited"));
        put(&mut o, "barehandedadept", bare_handed(e));
        put(&mut o, "dicepool", self.spell_pool(e));
        self.book(&mut o, e);
        put(&mut o, "extra", e.text("extra"));
        self.notes(&mut o, e);
        o
    }

    /// The drain of a spell with everything that changes it.
    fn drain(&self, e: &Element) -> String {
        let text = e.text("dv");
        let force = text.starts_with('F');
        let Some(mut v) = (match text.trim_start_matches('F').trim_start_matches('+') {
            "" => Some(Decimal::ZERO),
            t => expr::eval(t, &|_| None),
        }) else {
            return text.to_string();
        };
        let descriptors: Vec<&str> = e.text("descriptors").split(',').map(str::trim).collect();
        for i in &self.engine.imps {
            let counts = match i.kind.as_str() {
                "DrainValue" => i.improved.is_empty() || i.improved == e.text("name"),
                "SpellCategoryDrain" => i.improved == e.text("category"),
                "SpellDescriptorDrain" => {
                    let mut allow = false;
                    for d in i.improved.split(',').filter(|d| !d.is_empty()) {
                        match d.strip_prefix("NOT") {
                            Some(n) if descriptors.contains(&n.trim_matches(['(', ')'])) => {
                                allow = false;
                                break;
                            }
                            Some(_) => {}
                            None => allow = descriptors.contains(&d),
                        }
                    }
                    allow
                }
                _ => false,
            };
            if counts {
                v += i.value;
            }
        }
        if e.flag("limited") {
            v -= Decimal::TWO;
        }
        if e.flag("customextended") {
            v += Decimal::TWO;
        }
        let v = round_away(v);
        match (force, bare_handed(e)) {
            (true, false) if v == 0 => "F".into(),
            (true, false) => format!("F{v:+}"),
            (true, true) if v == 0 => "2 * (F)".into(),
            (true, true) => format!("2 * (F{v:+})"),
            (false, bare) => (if bare { v * 2 } else { v }).max(2).to_string(),
        }
    }

    /// The dice to cast a spell with.
    fn spell_pool(&self, e: &Element) -> i32 {
        let category = e.text("category");
        let data = self.cat.list("spells", "categories").find(|c| c.own_text() == category);
        let attr = |n: &str| data.and_then(|c| c.attr(n));
        let of_it = |i: &Improvement| {
            i.improved == e.text("name") || i.improved == e.text("sourceid") || i.improved == e.text("id")
        };
        let other = self.engine.imps.iter().find(|i| {
            i.kind == "ReplaceSkillSpell" && (i.improved.is_empty() || of_it(i)) && !i.target.is_empty()
        });
        let special = match (e.flag("alchemical"), bare_handed(e)) {
            (true, _) => attr("alchemicalskill"),
            (_, true) => attr("barehandedadeptskill"),
            _ => None,
        };
        let own = Some(e.text("useskill")).filter(|s| !s.is_empty());
        let Some(name) = own.or(special).or(other.map(|i| i.target.as_str())).or(attr("useskill")) else {
            return 0;
        };
        let Some(k) = self.sheet.skills.iter().find(|k| k.name == name && !k.knowledge) else { return 0 };
        let mut pool = k.pool.value;
        if bare_handed(e) && pool > 0 {
            pool += self.sheet.total("MAG") - self.sheet.total(&k.attribute);
        }
        pool += k.specializations.iter().filter(|s| s.0 == category).map(|s| s.1).max().unwrap_or(0);

        // Only one focus may add to a test, and a power focus is in Magic
        // already.
        let focus = self.engine.imps.iter().filter(|i| {
            i.source == "Gear"
                && i.unique == "precedence0"
                && i.improved.contains("MAG")
                && i.kind == "Attribute"
        });
        let power =
            focus.map(|i| Decimal::from(i.rating) * (i.value + i.augmented)).max().unwrap_or_default();
        let mut bonus = Decimal::ZERO;
        let mut best: Vec<(&str, Decimal)> = Vec::new();
        for i in &self.engine.imps {
            let v = match i.source.as_str() {
                "Gear" => (i.value - power).max(Decimal::ZERO),
                _ => i.value,
            };
            match i.kind.as_str() {
                "SpellDicePool" if of_it(i) => bonus += i.value,
                "SpellCategory" if i.improved == category && i.unconditional(self.ch.created()) => {
                    match best.iter_mut().find(|b| b.0 == i.unique && !i.unique.is_empty()) {
                        Some(b) => b.1 = b.1.max(v),
                        None => best.push((&i.unique, v)),
                    }
                }
                _ => {}
            }
        }
        pool + round_away(bonus + best.iter().map(|b| b.1).sum::<Decimal>())
    }

    fn power(&self, e: &Element) -> Element {
        let mut o = self.begin("power", e, &titled(e));
        both(&mut o, "extra", e.text("extra"));
        let each = traits::points_each(e);
        put(&mut o, "pointsperlevel", each.normalize().to_string());
        put(&mut o, "adeptway", e.dec("adeptway").normalize().to_string());
        let l = traits::power_levels(self.ch, self.sheet, self.set, e);
        put(&mut o, "rating", if e.flag("levels") { l.total() } else { 0 });
        let points = self.engine.power_cost(e);
        put(&mut o, "totalpoints", points.normalize().to_string());
        both(&mut o, "action", e.text("action"));
        self.book(&mut o, e);
        self.notes(&mut o, e);
        let mut more = Element::new("enhancements");
        for x in list(e, "enhancements") {
            more.push(self.simple(x, "enhancement", &[], &["improvementsource"]));
        }
        o.push(more);
        o
    }

    fn spirit(&self, e: &Element) -> Element {
        let mut o = Element::new("spirit");
        put(&mut o, "guid", e.text("guid"));
        both(&mut o, "name", e.text("name"));
        put(&mut o, "crittername", e.text("crittername"));
        put(&mut o, "fettered", e.flag("fettered"));
        put(&mut o, "bound", e.flag("bound"));
        put(&mut o, "services", e.int("services"));
        put(&mut o, "force", e.int("force"));
        put(&mut o, "ratinglabel", if e.text("type") == "Sprite" { "Level" } else { "Force" });
        let data = self.cat.by_name("traditions", "spirits", e.text("name"));
        if let Some(d) = data.or_else(|| self.cat.by_name("streams", "spirits", e.text("name"))) {
            let force = Decimal::from(e.int("force"));
            let mut a = Element::new("spiritattributes");
            for f in ["bod", "agi", "rea", "str", "cha", "int", "log", "wil", "ini"] {
                if !d.text(f).is_empty() {
                    let v = expr::eval(&d.text(f).replace('F', &force.to_string()), &|_| None);
                    put(&mut a, f, round_away(v.unwrap_or(force)).max(1));
                }
            }
            o.push(a);
            for (section, item) in [("powers", "critterpower"), ("optionalpowers", "critterpower")] {
                let mut l = Element::new(section);
                for p in list(d, section) {
                    let mut x = Element::new(item);
                    both(&mut x, "name", p.own_text());
                    l.push(x);
                }
                o.push(l);
            }
        }
        self.notes(&mut o, e);
        o
    }

    // ---- items ----

    fn cost(&self, o: &mut Element, e: &Element, parents: &[&Element]) {
        let (n, suffix) = self.availability(e);
        both(o, "avail", &format!("{n}{suffix}"));
        let cost = grouped(self.prices().total(e, parents));
        put(o, "cost", cost.as_str());
        put(o, "owncost", cost);
    }

    fn availability(&self, e: &Element) -> (i32, &'static str) {
        let kind = Kind::of(e).filter(|k| k.is_ware());
        let one = |e: &Element| {
            let min = e.dec("minrating").max(Decimal::ONE);
            self.prices().availability(
                e.text("avail"),
                (e.int("rating"), min),
                kind.map(|k| (k, e.text("grade"))),
            )
        };
        let (mut n, mut suffix) = one(e);
        // Parts that make the whole harder to get.
        for c in items::inside(e).filter(|c| c.text("avail").starts_with('+') && !c.flag("included")) {
            let (more, s) = one(c);
            n += more;
            suffix = if suffix == "F" || s == "F" { "F" } else { suffix.max(s) };
        }
        (n, suffix)
    }

    fn place(&self, e: &Element) -> String {
        // Older files have the name, newer ones the guid of the place.
        let at = e.text("location");
        self.names.get(at).cloned().unwrap_or_else(|| {
            let guid = at.len() == 36 && at.matches('-').count() == 4;
            if guid {
                String::new()
            } else {
                at.to_string()
            }
        })
    }

    fn gear(&self, e: &Element, parents: &[&Element]) -> Element {
        let whole = item_name(e);
        let count = e.dec("qty").normalize();
        let full = if count == Decimal::ONE { whole.clone() } else { format!("{count} {whole}") };
        let mut o = self.begin("gear", e, &full);
        both(&mut o, "fullname_noqty", &whole);
        both(&mut o, "category", e.text("category"));
        put(&mut o, "ispersona", e.text("name") == "Living Persona");
        put(&mut o, "isammo", e.text("category") == "Ammunition" || !e.text("ammoforweapontype").is_empty());
        let sin = ["Fake SIN", "Credstick, Fake (2050)"].contains(&e.text("name"));
        put(&mut o, "issin", sin);
        for f in ["capacity", "armorcapacity", "maxrating"] {
            put(&mut o, f, e.text(f));
        }
        put(&mut o, "rating", e.int("rating"));
        put(&mut o, "qty", count.to_string());
        put(&mut o, "qty_text", count.to_string());
        self.cost(&mut o, e, parents);
        put(&mut o, "extra", e.text("extra"));
        for f in ["bonded", "equipped", "wirelesson"] {
            put(&mut o, f, e.flag(f));
        }
        put(&mut o, "location", self.place(e));
        put(&mut o, "gearname", e.text("gearname"));
        self.book(&mut o, e);
        self.matrix_fields(&mut o, e);
        o.push(self.gears(e, "children", parents));
        if let Some(b) = e.child("weaponbonus").filter(|b| b.children().next().is_some()) {
            for f in ["damage", "ap"] {
                both(&mut o, &format!("weaponbonus{f}"), b.text(f));
            }
            for f in ["accuracy", "rangebonus", "pool", "smartlinkpool"] {
                let name = f.replace("accuracy", "acc").replace("rangebonus", "range");
                put(&mut o, &format!("weaponbonus{name}"), b.text(f));
            }
        }
        self.notes(&mut o, e);
        o
    }

    /// The gear in a list of an item.
    fn gears(&self, e: &Element, section: &str, parents: &[&Element]) -> Element {
        let mut out = Element::new(section);
        let mut chain = vec![e];
        chain.extend(parents);
        list(e, section).filter(|g| g.name == "gear").for_each(|g| out.push(self.gear(g, &chain)));
        out
    }

    fn armor(&self, e: &Element) -> Element {
        let mut o = self.begin("armor", e, &item_name(e));
        both(&mut o, "category", e.text("category"));
        let value = |t: &str, e: &Element| self.ctx().value(t, e.int("rating"), &[]).map_or(0, round_away);
        let total = self.engine.armor_total(e, "armor", false);
        let shown = match e.text("armor").starts_with(['+', '-']) {
            true => signed(total),
            false => total.to_string(),
        };
        let over = e.text("armoroverride");
        put(&mut o, "armor", if over.is_empty() { shown } else { format!("{shown}/{over}") });
        let (holds, used) = self.prices().capacity(e).unwrap_or_default();
        put(&mut o, "totalarmorcapacity", holds.normalize().to_string());
        put(&mut o, "calculatedcapacity", holds.normalize().to_string());
        put(&mut o, "capacityremaining", (holds - used).normalize().to_string());
        self.cost(&mut o, e, &[]);
        self.book(&mut o, e);
        put(&mut o, "armorname", e.text("armorname"));
        put(&mut o, "equipped", e.flag("equipped"));
        put(&mut o, "wirelesson", e.flag("wirelesson"));
        let mut out = Element::new("armormods");
        for m in list(e, "armormods") {
            let mut x = self.begin("armormod", m, &item_name(m));
            both(&mut x, "category", m.text("category"));
            put(&mut x, "armor", value(m.text("armor"), m));
            put(&mut x, "maxrating", m.text("maxrating"));
            put(&mut x, "rating", m.int("rating"));
            self.cost(&mut x, m, &[e]);
            self.book(&mut x, m);
            for f in ["included", "equipped", "wirelesson"] {
                put(&mut x, f, m.flag(f));
            }
            x.push(self.gears(m, "gears", &[e]));
            put(&mut x, "extra", m.text("extra"));
            self.notes(&mut x, m);
            out.push(x);
        }
        o.push(out);
        o.push(self.gears(e, "gears", &[]));
        put(&mut o, "extra", e.text("extra"));
        put(&mut o, "location", self.place(e));
        self.matrix_fields(&mut o, e);
        self.notes(&mut o, e);
        o
    }

    fn ware(&self, e: &Element, parent: Option<&Element>) -> Element {
        let mut o = self.begin("cyberware", e, &item_name(e));
        both(&mut o, "category", e.text("category"));
        let own = parent.is_none() || e.flag("addtoparentess");
        let essence = if own { essence::of_ware(self.ch, self.set, self.cat, e) } else { Decimal::ZERO };
        put(&mut o, "ess", format!("{essence:.2}"));
        put(&mut o, "capacity", e.text("capacity"));
        let parents: Vec<&Element> = parent.into_iter().collect();
        self.cost(&mut o, e, &parents);
        self.book(&mut o, e);
        put(&mut o, "rating", e.int("rating"));
        put(&mut o, "minrating", e.text("minrating"));
        put(&mut o, "maxrating", e.text("maxrating"));
        put(&mut o, "allowsubsystems", e.text("subsystems"));
        put(&mut o, "wirelesson", e.flag("wirelesson"));
        put(&mut o, "grade", e.text("grade"));
        put(&mut o, "location", e.text("location"));
        put(&mut o, "extra", e.text("extra"));
        put(&mut o, "improvementsource", e.text("improvementsource"));
        self.matrix_fields(&mut o, e);
        let mut inside = Element::new("children");
        list(e, "children").for_each(|c| inside.push(self.ware(c, Some(e))));
        o.push(inside);
        o.push(self.gears(e, "gears", &[]));
        self.notes(&mut o, e);
        o
    }

    fn weapon(&self, e: &Element) -> Element {
        let mut o = self.begin("weapon", e, &item_name(e));
        both(&mut o, "category", e.text("category"));
        put(&mut o, "type", e.text("type"));
        let raw = |f: &str| e.text(f).to_string();
        // Weapons in vehicles and under barrels are on the sheet too.
        let w = self.sheet.weapons.iter().find(|w| w.guid == e.text("guid"));
        let shown = |f: &str, get: fn(&Weapon) -> &str| w.map_or(raw(f), |w| get(w).to_string());
        put(&mut o, "reach", shown("reach", |w| &w.reach.text));
        put(&mut o, "rawreach", raw("reach"));
        for (f, v) in [
            ("accuracy", shown("accuracy", |w| &w.accuracy.text)),
            ("damage", shown("damage", |w| &w.damage.text)),
            ("ap", shown("ap", |w| &w.ap.text)),
            ("mode", shown("mode", |w| &w.mode.text)),
            ("rc", shown("rc", |w| &w.rc.text)),
        ] {
            both(&mut o, f, &v);
            if f != "mode" {
                put(&mut o, &format!("raw{f}"), raw(f));
            }
        }
        both(&mut o, "ammo", &shown("ammo", |w| &w.ammo.text));
        put(&mut o, "maxammo", raw("ammo"));
        put(&mut o, "conceal", shown("conceal", |w| &w.conceal.text));
        put(&mut o, "rawconceal", raw("conceal"));
        self.cost(&mut o, e, &[]);
        self.book(&mut o, e);
        put(&mut o, "weaponname", raw("weaponname"));
        put(&mut o, "location", self.place(e));
        self.matrix_fields(&mut o, e);
        if list(e, "accessories").next().is_some() {
            let mut out = Element::new("accessories");
            for a in list(e, "accessories") {
                let mut x = self.begin("accessory", a, &item_name(a));
                for f in ["mount", "extramount", "addmount", "damage", "rc", "ap", "conceal"] {
                    put(&mut x, f, a.text(f));
                }
                self.cost(&mut x, a, &[e]);
                put(&mut x, "included", a.flag("included"));
                self.book(&mut x, a);
                put(&mut x, "accuracy", a.text("accuracy"));
                if list(a, "gears").next().is_some() {
                    x.push(self.gears(a, "gears", &[]));
                }
                self.notes(&mut x, a);
                out.push(x);
            }
            o.push(out);
        }
        for (i, name) in ["ranges", "alternateranges"].iter().enumerate() {
            let mut out = Element::new(name);
            let r = w.and_then(|w| w.ranges.get(i));
            both(&mut out, "name", r.map_or("", |r| &r.name));
            for (k, f) in ["short", "medium", "long", "extreme"].iter().enumerate() {
                put(&mut out, f, r.map_or("", |r| &r.bands[k]));
            }
            o.push(out);
        }
        for u in list(e, "underbarrel").filter(|u| u.name == "weapon") {
            let mut out = Element::new("underbarrel");
            out.push(self.weapon(u));
            o.push(out);
        }
        let loaded = w.and_then(|w| w.loaded.as_ref());
        put(
            &mut o,
            "availableammo",
            w.map_or(0, |w| crate::weapons::ammo_for(self.ch, self.cat, &w.guid).len() as i32),
        );
        both(&mut o, "currentammo", loaded.map_or("", |l| &l.name));
        let mut clips = Element::new("clips");
        if let Some(l) = loaded {
            let mut c = Element::new("clip");
            put(&mut c, "name", l.name.as_str());
            put(&mut c, "english_name", l.name.as_str());
            put(&mut c, "count", l.shots);
            put(&mut c, "location", "loaded");
            put(&mut c, "id", l.guid.as_str());
            clips.push(c);
        }
        o.push(clips);
        put(&mut o, "dicepool", w.and_then(|w| w.pool.as_ref()).map_or(0, |p| p.value));
        put(&mut o, "skill", w.map_or("", |w| w.skill.as_str()));
        put(&mut o, "equipped", e.text("equipped") != "False");
        put(&mut o, "wirelesson", w.and_then(|w| w.wireless).unwrap_or(false));
        self.notes(&mut o, e);
        o
    }

    fn numbers_of(&self, v: &Element) -> vehicles::Numbers {
        vehicles::numbers(v, self.sheet.vehicle_rules, "")
    }

    fn vehicle(&self, e: &Element) -> Element {
        let mut o = self.begin("vehicle", e, &item_name(e));
        both(&mut o, "category", e.text("category"));
        put(&mut o, "isdrone", vehicles::is_drone(e));
        let n = self.numbers_of(e);
        put(&mut o, "handling", pair(n.handling));
        put(&mut o, "accel", pair(n.accel));
        put(&mut o, "speed", pair(n.speed));
        for (f, v) in [
            ("pilot", n.pilot),
            ("body", n.body),
            ("armor", n.armor),
            ("seats", n.seats),
            ("sensor", n.sensor),
        ] {
            put(&mut o, f, v);
        }
        self.cost(&mut o, e, &[]);
        self.book(&mut o, e);
        put(&mut o, "physicalcm", n.physical_cm);
        put(&mut o, "physicalcmfilled", e.int("physicalcmfilled"));
        put(&mut o, "vehiclename", e.text("vehiclename"));
        put(&mut o, "location", self.place(e));
        put(&mut o, "devicerating", n.device_rating);
        put(&mut o, "active", e.flag("active"));
        put(&mut o, "homenode", e.flag("homenode"));
        put(&mut o, "matrixcm", n.matrix_cm);
        put(&mut o, "matrixcmfilled", e.int("matrixcmfilled"));
        let mut mods = Element::new("mods");
        for m in list(e, "mods").chain(list(e, "weaponmounts")) {
            let mount = m.name == "weaponmount";
            let name = if mount { mount_name(m) } else { item_name(m) };
            let mut x = self.begin("mod", m, &name);
            both(&mut x, "category", m.text("category"));
            put(&mut x, "limit", m.text("limit"));
            put(&mut x, "slots", vehicles::slots_of(self.ctx(), m, e));
            if !mount {
                put(&mut x, "rating", m.int("rating"));
            }
            self.cost(&mut x, m, &[e]);
            self.book(&mut x, m);
            put(&mut x, "included", m.flag("included"));
            let mut weapons = Element::new("weapons");
            list(m, "weapons").for_each(|w| weapons.push(self.weapon(w)));
            x.push(weapons);
            if mount {
                let mut more = Element::new("mods");
                for y in list(m, "mods") {
                    let mut z = self.begin("mod", y, &item_name(y));
                    self.book(&mut z, y);
                    more.push(z);
                }
                x.push(more);
            } else {
                let mut wares = Element::new("cyberwares");
                list(m, "cyberwares").for_each(|w| wares.push(self.ware(w, None)));
                x.push(wares);
            }
            self.notes(&mut x, m);
            mods.push(x);
        }
        o.push(mods);
        o.push(self.gears(e, "gears", &[]));
        let mut weapons = Element::new("weapons");
        list(e, "weapons").for_each(|w| weapons.push(self.weapon(w)));
        o.push(weapons);
        self.notes(&mut o, e);
        o
    }

    // ---- the person ----

    fn qualities(&self) -> Element {
        let mut out = Element::new("qualities");
        let mut seen: Vec<&Element> = Vec::new();
        for q in list(&self.ch.root, "qualities").filter(|q| q.text("print") != "False") {
            // Levels are the same quality more than once.
            let same = |x: &&Element| {
                ["name", "extra", "sourcename", "qualitytype"].iter().all(|f| x.text(f) == q.text(f))
            };
            if seen.iter().any(same) {
                continue;
            }
            seen.push(q);
            let levels = traits::quality_levels(self.ch, q);
            let mut extra = q.text("extra").to_string();
            if levels > 1 {
                let _ = write!(extra, " {levels}");
            }
            let from = q.text("sourcename");
            let guid = from.len() == 36 && from.matches('-').count() == 4;
            let from = match self.names.get(from) {
                Some(n) => n.clone(),
                None if guid => String::new(),
                None => from.to_string(),
            };
            if !from.is_empty() {
                let _ = write!(extra, " ({from})");
            }
            let mut full = titled(q);
            if levels > 1 {
                let _ = write!(full, " {levels}");
            }
            let mut o = self.begin("quality", q, &full);
            both(&mut o, "extra", extra.trim());
            put(&mut o, "bp", q.int("bp"));
            both(&mut o, "qualitytype", q.text("qualitytype"));
            put(&mut o, "qualitysource", q.text("qualitysource"));
            put(&mut o, "metagenic", q.flag("metagenic") || q.flag("metagenetic"));
            self.book(&mut o, q);
            self.notes(&mut o, q);
            out.push(o);
        }
        out
    }

    fn lifestyle(&self, e: &Element) -> Element {
        let mut o = Element::new("lifestyle");
        put(&mut o, "guid", e.text("guid"));
        put(&mut o, "sourceid", e.text("sourceid"));
        for f in ["name", "city", "district", "borough"] {
            put(&mut o, f, e.text(f));
        }
        put(&mut o, "cost", e.dec("cost"));
        let month = self.engine.lifestyle_month(e, self.sheet, true);
        put(&mut o, "totalmonthlycost", month);
        put(&mut o, "totalcost", month * Decimal::from(e.int("months")));
        for f in ["dice", "multiplier", "months"] {
            put(&mut o, f, e.text(f));
        }
        put(&mut o, "purchased", e.int("months") >= 100);
        put(&mut o, "type", e.text("type"));
        put(&mut o, "increment", if e.text("increment").is_empty() { "Month" } else { e.text("increment") });
        put(&mut o, "bonuslp", e.int("bonuslp"));
        both(&mut o, "baselifestyle", e.text("baselifestyle"));
        put(&mut o, "trustfund", e.flag("trustfund"));
        self.book(&mut o, e);
        let mut out = Element::new("qualities");
        for q in list(e, "lifestylequalities").filter(|q| q.text("print") != "False") {
            let mut x = self.begin("quality", q, &titled(q));
            both(&mut x, "formattedname", &titled(q));
            put(&mut x, "extra", q.text("extra"));
            put(&mut x, "lp", q.int("lp"));
            put(&mut x, "cost", q.text("cost"));
            both(&mut x, "lifestylequalitytype", q.text("lifestylequalitytype"));
            self.book(&mut x, q);
            self.notes(&mut x, q);
            out.push(x);
        }
        o.push(out);
        self.notes(&mut o, e);
        o
    }

    fn grades(&self) -> Element {
        let mut out = Element::new("initiationgrade");
        for g in list(&self.ch.root, "initiationgrades") {
            let mut o = Element::new("initiationgrade");
            put(&mut o, "guid", g.text("guid"));
            put(&mut o, "grade", g.int("grade"));
            for f in ["group", "ordeal", "schooling"] {
                put(&mut o, f, g.flag(f));
            }
            put(&mut o, "technomancer", g.flag("res"));
            self.notes(&mut o, g);
            out.push(o);
        }
        out
    }
}

fn bare_handed(e: &Element) -> bool {
    e.flag("barehandedadept") || e.flag("usesunarmed")
}

fn commlink(e: &Element) -> bool {
    e.text("canformpersona").contains("Self")
        || list(e, "children").any(|c| c.text("canformpersona").contains("Parent"))
}

/// A name with the choice that was made for it: "Allergy (Gold)".
fn titled(e: &Element) -> String {
    match e.text("extra") {
        "" => e.text("name").to_string(),
        extra => format!("{} ({extra})", e.text("name")),
    }
}

/// The name of an item with its rating and the name the player gave it.
fn item_name(e: &Element) -> String {
    let mut s = e.text("name").to_string();
    if e.int("rating") > 0 {
        let _ = write!(s, " (Rating {})", e.int("rating"));
    }
    if !e.text("extra").is_empty() {
        let _ = write!(s, " ({})", e.text("extra"));
    }
    for own in ["gearname", "armorname", "weaponname", "vehiclename"] {
        if !e.text(own).is_empty() {
            let _ = write!(s, " (\"{}\")", e.text(own));
        }
    }
    if e.flag("bonded") {
        s.push_str(" (Bonded)");
    }
    s
}

/// What kind of picture some base64 is, by how it starts. `None` if it is
/// not one, or has anything in it that is not base64.
pub fn picture_kind(base64: &str) -> Option<&'static str> {
    let clean = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=');
    if !base64.bytes().all(clean) {
        return None;
    }
    let kinds = [("iVBOR", "png"), ("/9j/", "jpeg"), ("R0lG", "gif"), ("Qk", "bmp"), ("UklG", "webp")];
    kinds.iter().find(|k| base64.starts_with(k.0)).map(|k| k.1)
}

// ---- JSON ----

/// The document as JSON, the way Chummer's export writes it: elements of the
/// same name become a list, everything else is text, and what is empty is
/// null.
pub fn to_json(root: &Element) -> String {
    let mut out =
        String::from("{\n  \"?xml\": {\n    \"@version\": \"1.0\",\n    \"@encoding\": \"utf-8\"\n  },\n  ");
    quote(&root.name, &mut out);
    out.push_str(": ");
    value(root, 1, &mut out);
    out.push_str("\n}\n");
    out
}

fn value(e: &Element, depth: usize, out: &mut String) {
    let children: Vec<&Element> = e.children().collect();
    if children.is_empty() && e.attrs.is_empty() {
        match e.nodes.is_empty() {
            true => out.push_str("null"),
            false => quote(e.own_text(), out),
        }
        return;
    }
    let pad = |n: usize| "  ".repeat(n);
    out.push('{');
    let mut first = true;
    let mut key = |name: &str, out: &mut String| {
        out.push_str(if first { "\n" } else { ",\n" });
        first = false;
        out.push_str(&pad(depth + 1));
        quote(name, out);
        out.push_str(": ");
    };
    for (k, v) in &e.attrs {
        key(&format!("@{k}"), out);
        quote(v, out);
    }
    let mut done: Vec<&str> = Vec::new();
    for c in &children {
        if done.contains(&c.name.as_str()) {
            continue;
        }
        done.push(&c.name);
        key(&c.name, out);
        let same: Vec<&&Element> = children.iter().filter(|x| x.name == c.name).collect();
        if same.len() == 1 {
            value(c, depth + 1, out);
            continue;
        }
        out.push('[');
        for (i, x) in same.iter().enumerate() {
            out.push_str(if i == 0 { "\n" } else { ",\n" });
            out.push_str(&pad(depth + 2));
            value(x, depth + 2, out);
        }
        let _ = write!(out, "\n{}]", pad(depth + 1));
    }
    let text = e.nodes.iter().any(|n| matches!(n, Node::Text(t) if !t.trim().is_empty()));
    if text {
        key("#text", out);
        quote(e.own_text(), out);
    }
    let _ = write!(out, "\n{}}}", pad(depth));
}

fn quote(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_like_newtonsoft() {
        let e = Element::parse("<a><b>1</b><c/><b><d>x \"y\"\\</d></b><e k=\"v\">t</e><f><g>2</g></f></a>")
            .unwrap();
        let packed: String = to_json(&e).split('\n').map(str::trim).collect();
        let xml = "\"?xml\": {\"@version\": \"1.0\",\"@encoding\": \"utf-8\"}";
        let rest = "\"a\": {\"b\": [\"1\",{\"d\": \"x \\\"y\\\"\\\\\"}],\"c\": null,\
                    \"e\": {\"@k\": \"v\",\"#text\": \"t\"},\"f\": {\"g\": \"2\"}}";
        assert_eq!(packed, format!("{{{xml},{rest}}}"));
    }

    #[test]
    fn rtf_becomes_text() {
        let rtf = "{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0 Segoe UI;}}{\\*\\generator Riched20;}\\uc1\r\n\
                   \\pard\\b Bold\\b0  and caf\\'e9\\par \\u8364?5 \\{x\\}\\par}";
        assert_eq!(plain(rtf), "Bold and café\n€5 {x}");
        assert_eq!(plain("just {text}"), "just {text}");
        // Broken files do not matter.
        for bad in ["{\\rtf", "{\\rtf1}}}} \\", "{\\rtf1 \\'", "{\\rtf1\\u99999999999 x"] {
            plain(bad);
        }
    }

    #[test]
    fn pictures() {
        assert_eq!(picture_kind("iVBORw0KGgo="), Some("png"));
        assert_eq!(picture_kind("/9j/4AAQ"), Some("jpeg"));
        assert_eq!(picture_kind("iVBOR\" onload=\"x"), None);
        assert_eq!(picture_kind("PHN2Zz4="), None);
    }
}
