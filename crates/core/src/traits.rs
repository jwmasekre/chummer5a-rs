//! What a character is and can do beyond skills: qualities, initiation and
//! submersion with what they teach, adept powers, bonded foci and mentors.

use rust_decimal::Decimal;

use crate::advance::EMPTY_GUID;
use crate::bonus::{
    create, create_with, improvement, questions, Answers, Choice, Context, Made, New, Source,
};
use crate::catalog::Catalog;
use crate::character::{Character, Currency, Undo};
use crate::dom::{Element, Node};
use crate::engine::{compute, Sheet};
use crate::expr;
use crate::grants::{SPECIAL, TABS};
use crate::items::{self, drop_empty, fill, Builder, Kind, Make};
use crate::num::{div_away, round_away};
use crate::settings::Settings;
use crate::shop::{forget, sync, Receipt, Rules};

pub(crate) const NO_ID: &str = EMPTY_GUID;

// ---- making them, as Chummer writes them ----

const QUALITY: &str = "sourceid<id guid! name extra! bp<karma=0 implemented=True contributetobp!True \
    contributetolimit=True stagedpurchase=False doublecareer=True canbuywithspellpoints=False metagenic=False \
    print=True qualitytype<category qualitysource!Selected mutant=False source page sourcename! +bonus \
    +firstlevelbonus +naturalweapons ~weaponguid ~costdiscount notes notesColor!Chocolate";

const POWER: &str = "sourceid<id guid! name extra! pointsperlevel<points=0 adeptway=0 action rating!0 \
    extrapointcost=0 levels=False maxlevels=0 discounted!False discountedgeas!False bonussource freepoints!0 \
    source page +bonus +adeptwayrequires @enhancements notes notesColor!Chocolate";

const CRITTER_POWER: &str =
    "sourceid<id guid! name extra! rating!0 category type action range duration grade!0 \
    source page karma=0 points!0 counttowardslimit!True +bonus notes notesColor!Chocolate sortorder!0";

const METAMAGIC: &str = "sourceid<id guid! name source paidwithkarma!False page grade!0 +bonus \
    improvementsource!Metamagic notes notesColor!Chocolate";

const ART: &str = "sourceid<id guid! name source page grade!0 +bonus improvementsource!Metamagic notes \
    notesColor!Chocolate";

const MENTOR: &str =
    "sourceid<id guid! name mentortype!MentorSpirit extra! extrachoice1! extrachoice2! source page \
    advantage disadvantage mentormask!False +bonus choice1! choice2! notesColor!Chocolate notes id";

const MARTIAL_ART: &str =
    "name sourceid<id guid! source page cost=7 isquality=False @martialarttechniques notes \
    notesColor!Chocolate";

const CONTACT: &str = "name role location connection!1 loyalty!1 metatype gender age contacttype preferredpayment \
    hobbiesvice personallife type!Contact file relative notes notesColor!Chocolate groupname colour!0 group!False \
    family!False blackmail!False free!False groupenabled!True guid! mainmugshotindex!-1 @mugshots";

const SKILL: &str = "guid! suid<id isknowledge!False skillcategory<category requiresgroundmovement=False \
    requiresswimmovement=False requiresflymovement=False karma!0 base!0 notes notesColor!Chocolate name";

pub(crate) fn new(name: &str, data: &Element, fields: &str) -> Element {
    let mut e = Element::new(name);
    fill(&mut e, data, fields);
    e.set("guid", uuid::Uuid::new_v4());
    e
}

/// Turns a bonus into improvements of `e`. Returns what was chosen.
fn improve(
    ctx: Context,
    e: &Element,
    bonus: Option<&Element>,
    kind: &str,
    rating: i32,
    made: &mut Made,
    answers: &mut Answers,
) -> String {
    let Some(b) = bonus else { return String::new() };
    let from = Source { kind, name: e.text("guid"), label: e.text("name"), rating, choice: "" };
    let own = create_with(ctx, b, &from, answers);
    let chosen = own.chosen.clone();
    made.add(own);
    chosen
}

/// Makes a quality; `made` gets what it does.
pub(crate) fn quality(
    ctx: Context,
    data: &Element,
    source: &str,
    pays: bool,
    made: &mut Made,
    answers: &mut Answers,
) -> Element {
    let mut e = new("quality", data, QUALITY);
    e.set("qualitysource", source);
    e.set("contributetobp", if pays { "True" } else { "False" });
    if let Some(d) = data.child("costdiscount") {
        *e.child_or_add("costdiscount") = d.clone();
    }
    let extra = improve(ctx, &e, data.child("bonus"), "Quality", 1, made, answers);
    let given = answers_left(answers);
    e.set("extra", if extra.is_empty() { &given } else { &extra });
    let first = !ctx.ch.items("qualities", "quality").any(|q| same_quality(q, data));
    if first {
        improve(ctx, &e, data.child("firstlevelbonus"), "Quality", 1, made, answers);
    }
    improve(ctx, &e, data.child("naturalweapons"), "Quality", 1, made, answers);
    let guid = e.text("guid").to_string();
    for w in data.named("addweapon") {
        let mut b = Builder::new(ctx);
        let weapon = b
            .find(Kind::Weapon, w.own_text())
            .map(|d| b.build(Kind::Weapon, d, &Make { from: &guid, ..Make::default() }, None));
        made.add(b.made);
        if let Some(w) = weapon {
            e.child_or_add("weaponguid").set_own_text(w.text("guid"));
            made.objects.push(("weapons", w));
        }
    }
    drop_empty(&mut e, QUALITY);
    e
}

/// What the game data gives for something that asks nothing, such as the kind
/// of an allergy.
fn answers_left(answers: &Answers) -> String {
    if answers.fixed && answers.asked.is_empty() {
        answers.first().to_string()
    } else {
        String::new()
    }
}

/// Makes an adept power without any levels. What it does depends on its
/// levels and comes with [`Rules::keep_powers`].
pub(crate) fn power(
    ctx: Context,
    data: &Element,
    instead: Option<&Element>,
    made: &mut Made,
    answers: &mut Answers,
) -> Element {
    let mut e = new("power", data, POWER);
    if data.text("maxlevels").is_empty() && !data.text("maxlevel").is_empty() {
        e.set("maxlevels", data.text("maxlevel"));
    }
    if let Some(b) = instead {
        let mut b = b.clone();
        b.name = "bonus".into();
        *e.child_or_add("bonus") = b;
    }
    let mut trial = Made::default();
    let bonus = e.child("bonus").cloned();
    let extra = improve(ctx, &e, bonus.as_ref(), "Power", 1, &mut trial, answers);
    made.missing.extend(trial.missing);
    e.set("extra", extra);
    e
}

pub(crate) fn critter_power(
    ctx: Context,
    data: &Element,
    rating: i32,
    made: &mut Made,
    answers: &mut Answers,
) -> Element {
    let mut e = new("critterpower", data, CRITTER_POWER);
    e.set("rating", rating);
    e.set("grade", -1);
    let extra = improve(ctx, &e, data.child("bonus"), "CritterPower", rating, made, answers);
    e.set("extra", if extra.is_empty() { answers_left(answers) } else { extra });
    e
}

/// A metamagic, or an echo (`kind`), learned at a grade.
pub(crate) fn metamagic(
    ctx: Context,
    data: &Element,
    kind: &str,
    grade: i32,
    paid: bool,
    made: &mut Made,
    answers: &mut Answers,
) -> Element {
    let mut e = new("metamagic", data, METAMAGIC);
    e.set("improvementsource", kind);
    e.set("grade", grade);
    e.set("paidwithkarma", if paid { "True" } else { "False" });
    let root = if kind == "Echo" { "submersiongrade" } else { "initiategrade" };
    let rating = ctx.ch.root.int(root).max(1);
    let extra = improve(ctx, &e, data.child("bonus"), kind, rating, made, answers);
    if !extra.is_empty() {
        e.set("name", format!("{} ({extra})", data.text("name")));
    }
    e
}

pub(crate) fn art(
    ctx: Context,
    data: &Element,
    grade: i32,
    made: &mut Made,
    answers: &mut Answers,
) -> Element {
    let mut e = new("art", data, ART);
    e.set("grade", grade);
    improve(ctx, &e, data.child("bonus"), "Metamagic", 1, made, answers);
    e
}

pub(crate) fn mentor(
    ctx: Context,
    data: &Element,
    kind: &str,
    made: &mut Made,
    answers: &mut Answers,
) -> Element {
    let mut e = new("mentorspirit", data, MENTOR);
    e.set("mentortype", kind);
    // Which of its gifts: some mentors have two sets to choose from.
    let choices = || data.child("choices").into_iter().flat_map(|c| c.named("choice"));
    let second = |c: &&Element| c.attr("set") == Some("2");
    let sets: [Vec<&Element>; 2] =
        [choices().filter(|c| !second(c)).collect(), choices().filter(second).collect()];
    let mut picked = Vec::new();
    for set in &sets {
        let names: Vec<String> = set.iter().map(|c| c.text("name").to_string()).collect();
        let name = match names.is_empty() {
            true => None,
            false => answers.ask("Gift", data.text("name"), names, false),
        };
        picked.push(name.and_then(|n| set.iter().find(|c| c.text("name") == n).copied()));
    }
    let extra = improve(ctx, &e, data.child("bonus"), "MentorSpirit", 1, made, answers);
    e.set("extra", extra);
    for (i, c) in picked.into_iter().enumerate() {
        let Some(c) = c else { continue };
        let extra = improve(ctx, &e, c.child("bonus"), "MentorSpirit", 1, made, answers);
        let extra = if extra.is_empty() { c.text("name").to_string() } else { extra };
        e.set(&format!("extrachoice{}", i + 1), extra);
        let to = e.child_or_add(&format!("choice{}", i + 1));
        to.nodes.clear();
        let inner = c.child("bonus").into_iter().flat_map(Element::children).cloned();
        inner.for_each(|n| to.push(n));
    }
    e
}

pub(crate) fn martial_art(data: &Element) -> Element {
    let mut e = new("martialart", data, MARTIAL_ART);
    e.set("isquality", "True");
    e
}

pub(crate) fn contact() -> Element {
    new("contact", &Element::new("contact"), CONTACT)
}

pub(crate) fn active_skill(data: &Element) -> Element {
    let mut e = new("skill", data, SKILL);
    e.child_or_add("specs");
    e
}

/// The skills only some characters have. `which` is Chummer's name for them.
pub(crate) fn special_skills<'a>(cat: &'a Catalog, which: &str, name: &str) -> Vec<&'a Element> {
    let all = cat.list("skills", "skills").filter(|s| s.text("exotic") != "True");
    let fits = |s: &&Element| {
        let (category, group) = (s.text("category"), s.text("skillgroup"));
        let magic = category == "Magical Active";
        match which {
            "Magician" => magic,
            "Sorcery" | "Conjuring" | "Enchanting" => magic && (group == which || group.is_empty()),
            "Adept" | "Aware" | "Explorer" => magic && group.is_empty(),
            "Spellcasting" => s.text("name") == which,
            "Technomancer" => category == "Resonance Active",
            "Name" => s.text("name") == name,
            _ => false,
        }
    };
    all.filter(fits).collect()
}

// ---- taking away what a bonus gave ----

/// Which list of the character an improvement's object is in.
fn object_list(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "CritterPower" => "critterpowers",
        "Weapon" => "weapons",
        "Gear" => "gears",
        "SpecificQuality" => "qualities",
        "Art" => "arts",
        "Metamagic" | "Echo" => "metamagics",
        "Spell" => "spells",
        "MentorSpirit" | "Paragon" => "mentorspirits",
        "AddContact" => "contacts",
        "MartialArt" => "martialarts",
        "FreeWare" => "cyberwares",
        _ => return None,
    })
}

pub(crate) fn drop_from(ch: &mut Character, list: &str, guid: &str) {
    if let Some(l) = ch.root.child_mut(list) {
        l.nodes.retain(|n| !matches!(n, Node::Element(e) if e.text("guid") == guid));
    }
}

fn within(e: &Element, out: &mut Vec<String>) {
    for c in items::inside(e) {
        out.push(c.text("guid").to_string());
        within(c, out);
    }
}

/// Cleans up after improvements that were just removed.
pub(crate) fn withdraw(ch: &mut Character, gone: &[Element]) {
    let left = |ch: &Character, kind: &str, improved: &str| {
        ch.items("improvements", "improvement")
            .any(|i| i.text("improvementttype") == kind && i.text("improvedname") == improved)
    };
    for i in gone {
        let (kind, improved) = (i.text("improvementttype"), i.text("improvedname"));
        if let Some(list) = object_list(kind) {
            let mut inner = Vec::new();
            let whole = ch.root.child(list).into_iter().flat_map(Element::children);
            for e in whole.filter(|e| e.text("guid") == improved) {
                within(e, &mut inner);
            }
            inner.iter().for_each(|g| forget(ch, g, ""));
            drop_from(ch, list, improved);
            for suffix in ["", "Wireless", "Pair", "WirelessPair"] {
                forget(ch, improved, suffix);
            }
            continue;
        }
        match kind {
            "SpecialTab" if !left(ch, kind, improved) => {
                if let Some(t) = TABS.iter().find(|t| t.1 == improved) {
                    ch.root.set(t.2, "False");
                }
            }
            "Attribute" if i.text("unique") == "enableattribute" => {
                let all = ch.items("improvements", "improvement");
                let more = all
                    .filter(|x| x.text("unique") == "enableattribute")
                    .any(|x| x.text("improvedname") == improved);
                if let Some(s) = SPECIAL.iter().find(|s| s.0 == improved).filter(|_| !more) {
                    ch.root.set(s.1, "False");
                }
            }
            "SkillSpecialization" => {
                for s in crate::advance::skills(ch).filter_map(|s| s.child_mut("specs")) {
                    s.nodes.retain(|n| !matches!(n, Node::Element(e) if e.text("guid") == i.text("unique")));
                }
            }
            "PrototypeTranshuman" => {
                let by = ch.root.dec("prototypetranshuman") - i.dec("improvedname");
                ch.root.set("prototypetranshuman", by.max(Decimal::ZERO).normalize());
            }
            "AdeptPowerFreeLevels" | "AdeptPowerFreePoints" => {
                let extra = i.text("unique");
                let free = ch.items("improvements", "improvement").any(|x| {
                    x.text("improvementttype").starts_with("AdeptPowerFree")
                        && x.text("improvedname") == improved
                        && x.text("unique") == extra
                });
                let lost = |p: &&Element| {
                    p.text("name") == improved && p.text("extra") == extra && p.int("rating") == 0
                };
                let power = ch.items("powers", "power").find(lost).map(|p| p.text("guid").to_string());
                if let Some(g) = power.filter(|_| !free) {
                    drop_from(ch, "powers", &g);
                    forget(ch, &g, "");
                }
            }
            _ => {}
        }
    }
}

// ---- reading them ----

/// What stands for a quality of the metatype that was given up: the same
/// karma the other way.
fn instead_of(q: &Element) -> Element {
    let mut e = q.clone();
    let positive = q.text("qualitytype") == "Positive";
    e.set("guid", uuid::Uuid::new_v4());
    e.set("qualitysource", "MetatypeRemovedAtChargen");
    e.set("qualitytype", if positive { "Negative" } else { "Positive" });
    e.set("bp", -q.int("bp"));
    let what = if positive { "Removed Positive Quality" } else { "Removed Negative Quality" };
    let extra = [q.text("extra"), what].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>();
    e.set("extra", extra.join(", "));
    e.set("contributetolimit", "False");
    e.set("print", "False");
    e.remove("weaponguid");
    for f in ["bonus", "firstlevelbonus", "naturalweapons"] {
        if let Some(b) = e.child_mut(f) {
            b.nodes.clear();
        }
    }
    e
}

fn same_quality(q: &Element, data: &Element) -> bool {
    q.text("sourceid").eq_ignore_ascii_case(data.text("id")) || q.text("name") == data.text("name")
}

/// The levels of an adept power.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Levels {
    /// Paid for with power points.
    pub bought: i32,
    /// From a mentor, a focus and so on.
    pub free: i32,
    pub max: i32,
}

impl Levels {
    pub fn total(self) -> i32 {
        (self.bought + self.free).min(self.max)
    }
}

pub fn power_levels(ch: &Character, sheet: &Sheet, settings: &Settings, p: &Element) -> Levels {
    let each = p.dec("pointsperlevel");
    let magic = |n: &str| sheet.attribute(n).map_or(0, |a| a.total);
    let mystic = settings.mystic_adept_second_magic && ch.root.flag("magician");
    let magic = magic(if mystic { "MAGAdept" } else { "MAG" });
    let sum = |kind: &str| -> i32 {
        ch.items("improvements", "improvement")
            .filter(|i| i.text("improvementttype") == kind && i.text("improvedname") == p.text("name"))
            .filter(|i| i.text("unique") == p.text("extra") && is_on(i))
            .map(|i| i.int("rating"))
            .sum()
    };
    let mut free = sum("AdeptPowerFreeLevels");
    if each > Decimal::ZERO {
        let points = Decimal::new(25, 2) * Decimal::from(sum("AdeptPowerFreePoints")) + p.dec("freepoints");
        free += i32::try_from((points / each).floor()).unwrap_or(0);
    }
    let max = if !p.flag("levels") {
        1
    } else {
        let own = p.int("maxlevels").max(p.int("maxlevel"));
        let mut max = if own > 0 { own.min(magic) } else { magic };
        if p.text("name") == "Improved Ability (skill)" {
            let skill = sheet.skills.iter().find(|s| s.name == p.text("extra"));
            let learned = skill.map_or(0, |s| s.learned);
            let most = if settings.better_improved_ability {
                div_away(learned * 3, 2)
            } else {
                div_away(learned, 2)
            };
            max = max.min(most);
        }
        max.max(0)
    };
    let free = if p.flag("levels") { free.min(magic.max(0)) } else { free.min(1) };
    Levels { bought: p.int("rating"), free, max }
}

fn is_on(i: &Element) -> bool {
    i.text("enabled").is_empty() || i.flag("enabled") || i.int("enabled") > 0
}

/// How many times the character has a quality: its levels.
pub fn quality_levels(ch: &Character, q: &Element) -> usize {
    let same =
        |x: &&Element| ["name", "extra", "sourcename", "qualitytype"].iter().all(|f| x.text(f) == q.text(f));
    ch.items("qualities", "quality").filter(same).count()
}

/// The entry in the game data of a focus' price, such as `karmaqifocus`.
fn focus_setting(gear: &Element) -> (String, i32) {
    let name = gear.text("name");
    let (name, less) = if let Some(n) = name.strip_suffix(", Individualized, Complete") {
        (n, -2)
    } else if let Some(n) = name.strip_suffix(", Individualized, Partial") {
        (n, -1)
    } else {
        (name, 0)
    };
    (name.split([',', '(']).next().unwrap_or("").trim().to_string(), less)
}

/// The karma a grade of initiation or submersion costs.
pub(crate) fn grade_price(s: &Settings, how: Path, grade: i32) -> i32 {
    let less = if how.submersion { s.submersion_discounts } else { s.initiation_discounts };
    let off: i32 =
        [how.group, how.ordeal, how.schooling].iter().zip(less).filter(|x| *x.0).map(|x| x.1).sum();
    let full = s.karma("karmainitiationflat") + grade * s.karma("karmainitiation");
    round_away(Decimal::from(full * (100 - off)) / Decimal::ONE_HUNDRED)
}

/// The karma to bond a focus.
pub(crate) fn binding_cost(ch: &Character, settings: &Settings, gear: &Element) -> i32 {
    let (base, less) = focus_setting(gear);
    let setting = format!("karma{}", base.to_lowercase().replace(' ', ""));
    let mut each = Decimal::from(settings.karma.get(&setting).copied().unwrap_or(1));
    let mut extra = Decimal::from(less);
    for i in ch.items("improvements", "improvement").filter(|i| is_on(i) && i.text("improvedname") == base) {
        if !i.text("target").is_empty() && !gear.text("extra").contains(i.text("target")) {
            continue;
        }
        match i.text("improvementttype") {
            "FocusBindingKarmaCost" => extra += i.dec("val"),
            "FocusBindingKarmaMultiplier" => each += i.dec("val"),
            _ => {}
        }
    }
    round_away(Decimal::from(gear.int("rating")) * each + extra).max(0)
}

pub fn is_focus(gear: &Element) -> bool {
    gear.name == "gear" && gear.text("category").ends_with("Foci")
}

fn mark(on: bool) -> &'static str {
    if on {
        "True"
    } else {
        "False"
    }
}

/// How a grade of initiation (or submersion) is reached.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Path {
    pub submersion: bool,
    pub group: bool,
    pub ordeal: bool,
    pub schooling: bool,
}

/// What can be learned at a grade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lesson {
    Metamagic,
    Echo,
    Art,
    Enhancement,
}

impl Lesson {
    /// The data file and the list in it.
    pub fn list(self) -> (&'static str, &'static str) {
        match self {
            Lesson::Metamagic => ("metamagic", "metamagics"),
            Lesson::Echo => ("echoes", "echoes"),
            Lesson::Art => ("metamagic", "arts"),
            Lesson::Enhancement => ("powers", "enhancements"),
        }
    }
}

/// What schooling costs in nuyen.
const SCHOOLING: i32 = 10_000;

impl Rules<'_> {
    pub(crate) fn context<'c>(&'c self, ch: &'c Character, sheet: &'c Sheet) -> Context<'c> {
        Context { ch, sheet, catalog: self.catalog }
    }

    /// Some games let new characters initiate, most do not.
    fn may_initiate(&self, ch: &Character) -> Result<(), String> {
        if ch.created() || self.settings.creation.initiation || self.lenient {
            Ok(())
        } else {
            Err("this game does not let new characters initiate or submerge".into())
        }
    }

    /// Everything having this would ask, given the answers so far.
    pub fn questions(&self, ch: &Character, data: &Element, kind: &str, choice: &str) -> Vec<Choice> {
        let sheet = compute(ch, self.settings, self.catalog);
        let ctx = self.context(ch, &sheet);
        let (mut made, mut answers) = (Made::default(), Answers::new(choice));
        match kind {
            "Quality" => {
                quality(ctx, data, "Selected", true, &mut made, &mut answers);
            }
            "Power" => {
                power(ctx, data, None, &mut made, &mut answers);
            }
            _ => {
                let label = data.text("name");
                let from = Source { kind, name: "", label, rating: data.int("rating").max(1), choice };
                return data.child("bonus").map(|b| questions(ctx, b, &from)).unwrap_or_default();
            }
        }
        answers.asked
    }

    // ---- qualities ----

    /// What a quality is worth in karma before it is doubled: positive if it
    /// costs, negative if it gives.
    fn quality_value(&self, ch: &Character, data: &Element) -> i32 {
        let worth = data.int("karma");
        let Some(d) = data.child("costdiscount") else { return worth };
        if !self.problems(ch, d, None, "").is_empty() {
            return worth;
        }
        let by = d.int("value");
        if data.text("category") == "Negative" {
            worth - by
        } else {
            worth + by
        }
    }

    /// The karma to gain a quality in play, where negative ones give nothing;
    /// for a new character what it is worth.
    pub fn quality_cost(&self, ch: &Character, data: &Element) -> i32 {
        if !ch.created() {
            return self.quality_value(ch, data) * self.settings.karma("karmaquality");
        }
        if data.text("category") == "Negative" || self.quality_is_free(ch, data) {
            return 0;
        }
        self.at_play_price(self.quality_value(ch, data), data, self.settings.qualities_at_list_price)
    }

    fn at_play_price(&self, worth: i32, data: &Element, list_price: bool) -> i32 {
        let double = !list_price && data.text("doublecareer") != "False";
        worth * self.settings.karma("karmaquality") * if double { 2 } else { 1 }
    }

    fn quality_is_free(&self, ch: &Character, data: &Element) -> bool {
        let metagenic = data.flag("metagenic") || data.text("metagenic") == "True";
        let limit = ch
            .items("improvements", "improvement")
            .filter(|i| i.text("improvementttype") == "MetageneticLimit" && is_on(i))
            .map(|i| i.int("val"))
            .sum::<i32>();
        let has = |n: &str| ch.items("qualities", "quality").any(|q| q.text("name") == n);
        metagenic && limit > 0
            || data.text("name") == "Mentor Spirit" && (has("The Beast's Way") || has("The Spiritual Way"))
    }

    /// Gives the character a quality for karma, or for nothing.
    pub fn add_quality(
        &self,
        ch: &mut Character,
        data: &Element,
        choice: &str,
        free: bool,
        date: &str,
    ) -> Result<Receipt, String> {
        let problems = self.problems(ch, data, None, "");
        if !problems.is_empty() && !self.lenient {
            return Err(problems.join(". "));
        }
        let cost = if free { 0 } else { self.quality_cost(ch, data) };
        let sheet = compute(ch, self.settings, self.catalog);
        let mut made = Made::default();
        let e =
            quality(self.context(ch, &sheet), data, "Selected", !free, &mut made, &mut Answers::new(choice));
        let mut out = Receipt {
            guid: e.text("guid").into(),
            cost: cost.into(),
            missing: std::mem::take(&mut made.missing),
            warnings: problems,
        };
        let mut new = ch.clone();
        new.root.child_or_add("qualities").push(e);
        made.apply(&mut new);
        let (name, negative) = (data.text("name"), data.text("category") == "Negative");
        if !free {
            let which = if negative { "Negative" } else { "Positive" };
            let undo = Undo::new("AddQuality", &out.guid);
            let staged = ch.created()
                && data.flag("stagedpurchase")
                && Decimal::from(cost) > ch.balance(Currency::Karma);
            if staged {
                return Err(format!("{name} is paid in stages, which this program cannot do yet"));
            }
            if negative || cost > 0 {
                let reason = format!("Gained {which} Quality {name}");
                self.pay(&mut new, cost, &reason, date, undo)?;
            }
        }
        self.keep_powers(ch, &mut new, &mut out.missing);
        self.refresh(&mut new);
        *ch = new;
        Ok(out)
    }

    fn pay(&self, ch: &mut Character, cost: i32, what: &str, date: &str, undo: Undo) -> Result<(), String> {
        let there = ch.balance(Currency::Karma);
        ch.charge(Currency::Karma, -Decimal::from(cost), what, date, undo)
            .map_err(|_| format!("this costs {cost} karma, and there are {}", there.normalize()))
    }

    /// What buying off a negative quality costs, or `None` if it cannot be
    /// removed; positive ones go for nothing and give nothing back.
    pub fn quality_removal(&self, ch: &Character, guid: &str) -> Result<i32, String> {
        let q =
            ch.items("qualities", "quality").find(|q| q.text("guid") == guid).ok_or("it is gone already")?;
        let name = q.text("name");
        match q.text("qualitysource") {
            "Metatype" | "Heritage" => return Err(format!("{name} comes with the metatype")),
            "Improvement" | "QualityLevelImprovement" => {
                return Err(format!("{name} comes with something else and goes with it"))
            }
            _ => {}
        }
        if q.text("qualitytype") != "Negative" || !ch.created() {
            return Ok(0);
        }
        Ok(self.at_play_price(-q.int("bp"), q, self.settings.buy_off_at_list_price).max(0))
    }

    /// Takes a quality away: a negative one is bought off with karma, unless
    /// it goes for free. The gamemaster decides whether that is allowed.
    pub fn remove_quality(
        &self,
        ch: &mut Character,
        guid: &str,
        free: bool,
        date: &str,
    ) -> Result<i32, String> {
        let cost = if free { 0 } else { self.quality_removal(ch, guid)? };
        self.quality_removal(ch, guid)?;
        let mut new = ch.clone();
        let q =
            ch.items("qualities", "quality").find(|q| q.text("guid") == guid).ok_or("it is gone already")?;
        self.drop_quality(&mut new, guid);
        match q.text("qualitysource") {
            "MetatypeRemovable" if !ch.created() => new.root.child_or_add("qualities").push(instead_of(q)),
            "MetatypeRemovedAtChargen" => self.give_back(&mut new, q)?,
            "LifeModule" => self.keep_levels(&mut new),
            _ => {}
        }
        if cost > 0 {
            let id = if q.text("sourceid").is_empty() { q.text("id") } else { q.text("sourceid") };
            let undo = Undo { extra: q.text("extra").into(), ..Undo::new("RemoveQuality", id) };
            self.pay(&mut new, cost, &format!("Removed Negative Quality {}", q.text("name")), date, undo)?;
        }
        self.keep_powers(ch, &mut new, &mut Vec::new());
        self.refresh(&mut new);
        *ch = new;
        Ok(cost)
    }

    /// The metatype's quality that was given up comes back.
    fn give_back(&self, ch: &mut Character, q: &Element) -> Result<(), String> {
        let data = self.catalog.by_id("qualities", "qualities", q.text("sourceid"));
        let data = data.ok_or("this quality is not in the game data")?;
        let said = q.text("extra").rsplit_once(", ").map_or("", |x| x.0).to_string();
        let sheet = compute(ch, self.settings, self.catalog);
        let mut made = Made::default();
        let ctx = self.context(ch, &sheet);
        let mut e = quality(ctx, data, "MetatypeRemovable", true, &mut made, &mut Answers::fixed(&said));
        e.set("contributetolimit", "False");
        ch.root.child_or_add("qualities").push(e);
        made.apply(ch);
        Ok(())
    }

    pub(crate) fn drop_quality(&self, ch: &mut Character, guid: &str) {
        drop_from(ch, "qualities", guid);
        forget(ch, guid, "");
        let mine: Vec<String> = ch
            .items("weapons", "weapon")
            .filter(|w| w.text("parentid") == guid)
            .map(|w| w.text("guid").to_string())
            .collect();
        for w in mine {
            drop_from(ch, "weapons", &w);
            forget(ch, &w, "");
        }
    }

    // ---- initiation and submersion ----

    /// What the next grade costs in karma, or why there is none.
    pub fn grade_cost(&self, ch: &Character, sheet: &Sheet, how: Path) -> Result<i32, String> {
        let (attribute, field, flag) = match how.submersion {
            true => ("RES", "submersiongrade", "resenabled"),
            false => ("MAG", "initiategrade", "magenabled"),
        };
        if !ch.root.flag(flag) {
            return Err(if how.submersion {
                "only technomancers submerge"
            } else {
                "only the awakened initiate"
            }
            .into());
        }
        let grade = ch.root.int(field);
        let limit = sheet.attribute(attribute).map_or(0, |a| a.total);
        if grade + 1 > limit {
            return Err(format!("the grade cannot be higher than {attribute} ({limit})"));
        }
        Ok(grade_price(self.settings, how, grade + 1))
    }

    /// Reaches the next grade. Schooling costs a magician nuyen as well.
    pub fn initiate(&self, ch: &mut Character, how: Path, date: &str) -> Result<i32, String> {
        self.may_initiate(ch)?;
        let sheet = compute(ch, self.settings, self.catalog);
        let cost = self.grade_cost(ch, &sheet, how)?;
        let field = if how.submersion { "submersiongrade" } else { "initiategrade" };
        let grade = ch.root.int(field) + 1;
        let mut e = Element::new("initiationgrade");
        let guid = uuid::Uuid::new_v4().to_string();
        e.set("guid", &guid);
        e.set("res", mark(how.submersion));
        e.set("grade", grade);
        for (f, on) in [("group", how.group), ("ordeal", how.ordeal), ("schooling", how.schooling)] {
            e.set(f, mark(on));
        }
        e.set("notes", "");
        e.set("notesColor", "Chocolate");
        let mut new = ch.clone();
        new.root.child_or_add("initiationgrades").push(e);
        self.set_grade(&mut new, how.submersion, grade);
        let what = if how.submersion { "Submersion" } else { "Initiate" };
        let reason = format!("{what} Grade {} -> {grade}", grade - 1);
        self.pay(&mut new, cost, &reason, date, Undo::new("ImproveInitiateGrade", &guid))?;
        if how.schooling && !how.submersion {
            let undo = Undo { qty: SCHOOLING.into(), ..Undo::new("ImproveInitiateGrade", &guid) };
            new.charge(Currency::Nuyen, -Decimal::from(SCHOOLING), &reason, date, undo)
                .map_err(|_| format!("schooling costs {SCHOOLING}¥, which is more than there is"))?;
        }
        self.keep_powers(ch, &mut new, &mut Vec::new());
        *ch = new;
        Ok(cost)
    }

    /// Writes a grade, what it does to Magic or Resonance, and what depends
    /// on it.
    fn set_grade(&self, ch: &mut Character, submersion: bool, grade: i32) {
        let (field, kind, all): (_, _, &[&str]) = match submersion {
            true => ("submersiongrade", "Submersion", &["RES"]),
            false => ("initiategrade", "Initiation", &["MAG", "MAGAdept"]),
        };
        ch.root.set(field, grade);
        let list = ch.root.child_or_add("improvements");
        list.nodes.retain(|n| {
            !matches!(n, Node::Element(i) if i.text("improvementsource") == kind
                && i.text("improvementttype") == "Attribute")
        });
        if grade > 0 {
            for improved in all {
                let from = Source { kind, name: "", label: "", rating: grade, choice: "" };
                let n = New { improved, kind: "Attribute", max: 1, rating: Some(grade), ..New::default() };
                list.push(improvement(&from, n));
            }
        }
        // Metamagics that get better with the grade.
        let (kind, doc, list) =
            if submersion { ("Echo", "echoes", "echoes") } else { ("Metamagic", "metamagic", "metamagics") };
        let mut again = Vec::new();
        for m in ch.items("metamagics", "metamagic").filter(|m| m.text("improvementsource") == kind) {
            let name = m.text("name");
            let data = self.catalog.by_id(doc, list, m.text("sourceid"));
            let data = data.or_else(|| self.catalog.by_name(doc, list, name));
            let Some(bonus) = data.and_then(|d| d.child("bonus")).filter(|b| b.to_xml().contains("Rating"))
            else {
                continue;
            };
            let own = data.map_or("", |d| d.text("name"));
            let extra = name.strip_prefix(own).unwrap_or("").trim().trim_matches(['(', ')']).to_string();
            again.push((m.clone(), bonus, extra));
        }
        for (m, bonus, extra) in again {
            forget(ch, m.text("guid"), "");
            let sheet = compute(ch, self.settings, self.catalog);
            let (guid, label) = (m.text("guid"), m.text("name"));
            let from = Source { kind, name: guid, label, rating: grade.max(1), choice: &extra };
            create(self.context(ch, &sheet), bonus, &from).apply(ch);
        }
    }

    /// The lowest grade that has taught nothing yet.
    pub fn open_grade(&self, ch: &Character, submersion: bool) -> Option<i32> {
        let grades = ch.root.int(if submersion { "submersiongrade" } else { "initiategrade" });
        let kind = if submersion { "Echo" } else { "Metamagic" };
        let taken = |g: i32| {
            let learned = ch.items("metamagics", "metamagic");
            learned.filter(|m| m.text("improvementsource") == kind).any(|m| m.int("grade") == g)
                || !submersion
                    && ch
                        .items("spells", "spell")
                        .any(|s| s.int("grade") == g && s.text("improvementsource") == "Initiation")
        };
        (1..=grades).find(|g| !taken(*g))
    }

    /// The karma for one more metamagic, echo, art or enhancement.
    pub fn lesson_cost(&self, ch: &Character, what: Lesson) -> i32 {
        match what {
            Lesson::Art => 0,
            Lesson::Enhancement => self.settings.karma("karmaenhancement"),
            _ if self.open_grade(ch, what == Lesson::Echo).is_some() => 0,
            _ => self.settings.karma("karmametamagic"),
        }
    }

    /// Learns something that initiation or submersion opens. The first
    /// metamagic or echo of every grade is free.
    pub fn learn(
        &self,
        ch: &mut Character,
        what: Lesson,
        data: &Element,
        choice: &str,
        date: &str,
    ) -> Result<Receipt, String> {
        self.may_initiate(ch)?;
        let submersion = what == Lesson::Echo;
        let grade = ch.root.int(if submersion { "submersiongrade" } else { "initiategrade" });
        if grade < 1 {
            return Err(if submersion {
                "this takes a submersion first"
            } else {
                "this takes an initiation first"
            }
            .into());
        }
        let mut problems = self.problems(ch, data, None, "");
        if what == Lesson::Metamagic {
            let can = |who: &str| ch.root.flag(who) && data.text(who) != "False";
            if !can("adept") && !can("magician") {
                problems
                    .push(format!("Only for {}", if data.flag("adept") { "adepts" } else { "magicians" }));
            }
        }
        if !problems.is_empty() && !self.lenient {
            return Err(problems.join(". "));
        }
        let cost = self.lesson_cost(ch, what);
        let grade =
            self.open_grade(ch, submersion).filter(|_| cost == 0 && what != Lesson::Art).unwrap_or(grade);
        let sheet = compute(ch, self.settings, self.catalog);
        let ctx = self.context(ch, &sheet);
        let (mut made, mut answers) = (Made::default(), Answers::new(choice));
        let mut new = ch.clone();
        let (e, name) = match what {
            Lesson::Metamagic | Lesson::Echo => {
                let kind = if submersion { "Echo" } else { "Metamagic" };
                (metamagic(ctx, data, kind, grade, cost > 0, &mut made, &mut answers), kind)
            }
            Lesson::Art => (art(ctx, data, grade, &mut made, &mut answers), "Art"),
            Lesson::Enhancement => {
                let mut e = self::new("enhancement", data, ART);
                e.set("improvementsource", "Initiation");
                e.set("grade", grade);
                improve(ctx, &e, data.child("bonus"), "Initiation", 1, &mut made, &mut answers);
                (e, "Enhancement")
            }
        };
        let mut out = Receipt {
            guid: e.text("guid").into(),
            cost: cost.into(),
            missing: std::mem::take(&mut made.missing),
            warnings: problems,
        };
        let shown = e.text("name").to_string();
        let to = match what {
            Lesson::Metamagic | Lesson::Echo => new.root.child_or_add("metamagics"),
            Lesson::Art => new.root.child_or_add("arts"),
            Lesson::Enhancement => {
                let of = data.text("power");
                let powers = ch.items("powers", "power");
                let at = powers.into_iter().position(|p| !of.is_empty() && p.text("name") == of);
                match at {
                    Some(i) => {
                        let all = new.root.child_or_add("powers").children_mut();
                        let mut all = all.filter(|p| p.name == "power");
                        all.nth(i).expect("just found").child_or_add("enhancements")
                    }
                    None => new.root.child_or_add("enhancements"),
                }
            }
        };
        to.push(e);
        made.apply(&mut new);
        if cost > 0 {
            self.pay(&mut new, cost, &format!("{name} {shown}"), date, Undo::new("AddMetamagic", &out.guid))?;
        }
        self.keep_powers(ch, &mut new, &mut out.missing);
        *ch = new;
        Ok(out)
    }

    /// Unlearns a metamagic, echo, art or enhancement; karma is not returned.
    pub fn unlearn(&self, ch: &mut Character, guid: &str) -> Result<(), String> {
        let mut new = ch.clone();
        if !drop_lesson(&mut new, guid) {
            return Err("it is gone already".into());
        }
        forget(&mut new, guid, "");
        self.keep_powers(ch, &mut new, &mut Vec::new());
        *ch = new;
        Ok(())
    }

    // ---- power points and adept powers ----

    /// What a mystic adept pays for a power point in play.
    pub fn power_point_cost(&self, ch: &Character, sheet: &Sheet) -> Result<i32, String> {
        if !(ch.root.flag("adept") && ch.root.flag("magician")) {
            return Err("only mystic adepts buy power points".into());
        }
        if ch.created() && !self.settings.mystic_adept_buys_points && !self.lenient {
            return Err("this game does not let mystic adepts buy power points in play".into());
        }
        let magic = sheet.attribute("MAG").map_or(0, |a| a.total);
        if ch.root.int("magsplitadept") >= magic && !self.lenient {
            return Err("there cannot be more power points than Magic".into());
        }
        Ok(self.settings.karma("karmamysadpp"))
    }

    pub fn buy_power_point(&self, ch: &mut Character, date: &str) -> Result<i32, String> {
        let sheet = compute(ch, self.settings, self.catalog);
        let cost = self.power_point_cost(ch, &sheet)?;
        let mut new = ch.clone();
        let there = new.root.int("magsplitadept");
        new.root.set("magsplitadept", there + 1);
        let reason = format!("Power Point {there} -> {}", there + 1);
        self.pay(&mut new, cost, &reason, date, Undo::new("AddPowerPoint", ""))?;
        *ch = new;
        Ok(cost)
    }

    /// Takes a power point back while the character is being created.
    pub fn return_power_point(&self, ch: &mut Character) -> Result<(), String> {
        let there = ch.root.int("magsplitadept");
        if ch.created() || there < 1 {
            return Err("there is no power point to take back".into());
        }
        ch.root.set("magsplitadept", there - 1);
        Ok(())
    }

    /// Takes the last grade back while the character is being created.
    pub fn return_grade(&self, ch: &mut Character, guid: &str) -> Result<(), String> {
        if ch.created() {
            return Err("take back what it cost in the ledger".into());
        }
        let mut new = ch.clone();
        self.take_grade_back(&mut new, guid)?;
        self.keep_powers(ch, &mut new, &mut Vec::new());
        *ch = new;
        Ok(())
    }

    /// Forgets a spell or complex form that is not a gift.
    pub fn forget_spell(&self, ch: &mut Character, guid: &str) -> Result<(), String> {
        let all = ch.items("spells", "spell").chain(ch.items("complexforms", "complexform"));
        let e = all.into_iter().find(|e| e.text("guid") == guid).ok_or("it is gone already")?;
        if e.int("grade") != 0 {
            return Err(format!("{} comes with something else and goes with it", e.text("name")));
        }
        drop_from(ch, "spells", guid);
        drop_from(ch, "complexforms", guid);
        forget(ch, guid, "");
        Ok(())
    }

    fn check_points(&self, old: &Character, new: &Character) -> Result<(), String> {
        let of = |ch: &Character| compute(ch, self.settings, self.catalog).power_points.unwrap_or_default();
        let ((before, _), (used, total)) = (of(old), of(new));
        // While creating, Magic may come later; the final check looks at it.
        if used > total && used > before && !self.lenient && new.created() {
            return Err(format!(
                "this would take {} power points, and there are {}",
                used.normalize(),
                total.normalize()
            ));
        }
        Ok(())
    }

    /// Adds an adept power for power points.
    pub fn add_power(
        &self,
        ch: &mut Character,
        data: &Element,
        choice: &str,
        rating: i32,
    ) -> Result<Receipt, String> {
        if !ch.root.flag("adept") {
            return Err("only adepts have such powers".into());
        }
        let problems = self.problems(ch, data, None, "");
        if !problems.is_empty() && !self.lenient {
            return Err(problems.join(". "));
        }
        let sheet = compute(ch, self.settings, self.catalog);
        let mut made = Made::default();
        let mut e = power(self.context(ch, &sheet), data, None, &mut made, &mut Answers::new(choice));
        let same = |p: &&Element| p.text("name") == e.text("name") && p.text("extra") == e.text("extra");
        if let Some(p) = ch.items("powers", "power").find(same) {
            return Err(format!("{} is there already: raise it instead", p.text("name")));
        }
        e.set("rating", rating.max(1));
        let max = power_levels(ch, &sheet, self.settings, &e).max;
        if rating > max && !self.lenient {
            return Err(format!("{} goes up to {max}", data.text("name")));
        }
        let mut out = Receipt {
            guid: e.text("guid").into(),
            cost: Decimal::ZERO,
            missing: made.missing,
            warnings: problems,
        };
        let mut new = ch.clone();
        new.root.child_or_add("powers").push(e);
        self.check_points(ch, &new)?;
        self.keep_powers(ch, &mut new, &mut out.missing);
        *ch = new;
        Ok(out)
    }

    /// Changes how many levels of a power are paid for. With 0 it goes,
    /// unless there are free levels.
    pub fn set_power(&self, ch: &mut Character, guid: &str, rating: i32) -> Result<(), String> {
        let sheet = compute(ch, self.settings, self.catalog);
        let mut new = ch.clone();
        let p = power_mut(&mut new, guid)?;
        let levels = power_levels(ch, &sheet, self.settings, p);
        if rating > levels.bought && rating + levels.free > levels.max && !self.lenient {
            return Err(format!("{} goes up to {}", p.text("name"), levels.max));
        }
        p.set("rating", rating.max(0));
        if rating <= 0 && levels.free <= 0 {
            drop_from(&mut new, "powers", guid);
            forget(&mut new, guid, "");
        }
        self.check_points(ch, &new)?;
        self.keep_powers(ch, &mut new, &mut Vec::new());
        *ch = new;
        Ok(())
    }

    /// Whether a way of the adept makes this power cheaper.
    pub fn can_discount(&self, ch: &Character, p: &Element) -> bool {
        if p.dec("adeptway").is_zero() {
            return false;
        }
        let any = |i: &Element| i.text("improvementttype") == "MagiciansWayDiscount" && is_on(i);
        if ch.items("improvements", "improvement").any(any) {
            return true;
        }
        let id = if p.text("sourceid").is_empty() { p.text("id") } else { p.text("sourceid") };
        let data = self.catalog.by_id("powers", "powers", id);
        let data = data.or_else(|| self.catalog.by_name("powers", "powers", p.text("name")));
        let needs = data.and_then(|d| d.child("adeptwayrequires"));
        needs.is_some_and(|r| r.children().next().is_some() && self.problems(ch, r, None, "").is_empty())
    }

    pub fn set_discount(&self, ch: &mut Character, guid: &str, on: bool) -> Result<(), String> {
        let mut new = ch.clone();
        let p = power_mut(&mut new, guid)?;
        if on && !self.can_discount(ch, p) && !self.lenient {
            return Err(format!("no way of the adept makes {} cheaper", p.text("name")));
        }
        p.set("discounted", mark(on));
        self.check_points(ch, &new)?;
        *ch = new;
        Ok(())
    }

    /// Skills only some have go with what opened them, unless something was
    /// learned.
    fn keep_skills(&self, old: &Character, new: &mut Character) {
        let open = |ch: &Character| -> Vec<String> {
            let all = ch
                .items("improvements", "improvement")
                .filter(|i| i.text("improvementttype") == "SpecialSkills");
            let skills = |i: &Element| special_skills(self.catalog, i.text("improvedname"), i.text("target"));
            all.flat_map(skills).map(|s| s.text("id").to_string()).collect()
        };
        let still = open(new);
        let closed: Vec<String> = open(old).into_iter().filter(|s| !still.contains(s)).collect();
        if closed.is_empty() {
            return;
        }
        let untouched = |s: &Element| {
            let specs = s.child("specs").is_some_and(|s| s.children().next().is_some());
            s.int("karma") == 0 && s.int("base") == 0 && !specs
        };
        if let Some(l) = new.root.child_mut("newskills").and_then(|s| s.child_mut("skills")) {
            l.nodes.retain(|n| {
                !matches!(n, Node::Element(s) if closed.iter().any(|c| c == s.text("suid")) && untouched(s))
            });
        }
    }

    /// Works out again what adept powers do whose level has changed.
    pub(crate) fn keep_powers(&self, old: &Character, new: &mut Character, missing: &mut Vec<String>) {
        self.keep_skills(old, new);
        if new.items("powers", "power").next().is_none() {
            return;
        }
        let levels = |ch: &Character| -> Vec<(String, i32)> {
            let sheet = compute(ch, self.settings, self.catalog);
            let of = |p: &Element| power_levels(ch, &sheet, self.settings, p).total();
            ch.items("powers", "power").map(|p| (p.text("guid").to_string(), of(p))).collect()
        };
        let before = levels(old);
        let now = levels(new);
        for (guid, level) in now.into_iter().filter(|p| !before.contains(p)) {
            if level == 0 && !before.iter().any(|b| b.0 == guid) {
                continue;
            }
            forget(new, &guid, "");
            if level < 1 {
                continue;
            }
            let sheet = compute(new, self.settings, self.catalog);
            let Some(p) = new.items("powers", "power").find(|p| p.text("guid") == guid) else { continue };
            let Some(bonus) = p.child("bonus") else { continue };
            let (label, choice) = (p.text("name"), p.text("extra"));
            let from = Source { kind: "Power", name: &guid, label, rating: level, choice };
            let made = create(self.context(new, &sheet), bonus, &from);
            missing.extend(made.missing.iter().filter(|m| !missing.contains(m)).cloned().collect::<Vec<_>>());
            made.apply(new);
        }
    }

    // ---- foci ----

    /// The karma to bond a focus, or why it cannot be bonded.
    pub fn bond_cost(&self, ch: &Character, sheet: &Sheet, gear: &Element) -> Result<i32, String> {
        let name = gear.text("name");
        if !is_focus(gear) {
            return Err(format!("{name} is not a focus"));
        }
        if gear.flag("bonded") {
            return Err(format!("{name} is bonded already"));
        }
        if !ch.root.flag("magenabled") && !self.lenient {
            return Err("only the awakened bond foci".into());
        }
        let cost = binding_cost(ch, self.settings, gear);
        let magic = sheet.attribute("MAG").map_or(0, |a| a.total);
        let bonded: Vec<i32> = bonded(ch).iter().map(|g| g.int("rating")).collect();
        if !self.lenient {
            if bonded.len() as i32 >= magic {
                return Err(format!("no more than Magic ({magic}) foci can be bonded"));
            }
            if bonded.iter().sum::<i32>() + gear.int("rating") > magic * 5 {
                return Err(format!("the force of all bonded foci cannot be over {}", magic * 5));
            }
        }
        Ok(cost)
    }

    /// Bonds a focus: from now on it works.
    pub fn bond(&self, ch: &mut Character, guid: &str, choice: &str, date: &str) -> Result<Receipt, String> {
        let path = items::find(ch, guid).ok_or("it is gone already")?;
        let sheet = compute(ch, self.settings, self.catalog);
        let gear = *items::chain(ch, &path).last().expect("just found");
        let choice = if choice.is_empty() { gear.text("extra") } else { choice };
        let mut out = Receipt { guid: guid.into(), ..Receipt::default() };
        let mut new = ch.clone();
        let mut chosen = gear.text("extra").to_string();
        if let Some(b) = gear.child("bonus") {
            let (label, rating) = (gear.text("name"), gear.int("rating"));
            let from = Source { kind: "Gear", name: guid, label, rating, choice };
            let mut made = create(self.context(ch, &sheet), b, &from);
            if !made.chosen.is_empty() {
                chosen = made.chosen.clone();
            }
            out.missing = std::mem::take(&mut made.missing);
            forget(&mut new, guid, "");
            made.apply(&mut new);
        }
        let mut then = gear.clone();
        then.set("extra", &chosen);
        let cost = self.bond_cost(ch, &sheet, &then)?;
        let e = items::at_mut(&mut new, &path).expect("just found");
        e.set("extra", chosen);
        e.set("bonded", "True");
        let mut f = Element::new("focus");
        let id = uuid::Uuid::new_v4().to_string();
        f.set("guid", &id);
        f.set("gearid", guid);
        new.root.child_or_add("foci").push(f);
        sync(&mut new, guid);
        self.pay(&mut new, cost, &format!("Bound {}", gear.text("name")), date, Undo::new("BindFocus", &id))?;
        self.keep_powers(ch, &mut new, &mut out.missing);
        out.cost = cost.into();
        *ch = new;
        Ok(out)
    }

    /// Ends the bond with a focus. The karma is lost.
    pub fn unbond(&self, ch: &mut Character, guid: &str) -> Result<(), String> {
        let path = items::find(ch, guid).ok_or("it is gone already")?;
        let mut new = ch.clone();
        items::at_mut(&mut new, &path).expect("just found").set("bonded", "False");
        if let Some(l) = new.root.child_mut("foci") {
            l.nodes.retain(|n| !matches!(n, Node::Element(e) if e.text("gearid") == guid));
        }
        forget(&mut new, guid, "");
        self.keep_powers(ch, &mut new, &mut Vec::new());
        *ch = new;
        Ok(())
    }

    // ---- taking back ----

    /// Undoes a karma expense for one of these; `None` if it is for
    /// something else.
    pub(crate) fn take_back(
        &self,
        ch: &mut Character,
        kind: &str,
        undo: &Element,
    ) -> Option<Result<(), String>> {
        let object = undo.text("objectid");
        let gone = || "what it paid for is gone, or has changed since".to_string();
        let old = ch.clone();
        let done = match kind {
            "AddQuality" => {
                if ch.items("qualities", "quality").any(|q| q.text("guid") == object) {
                    self.drop_quality(ch, object);
                    Ok(())
                } else {
                    Err(gone())
                }
            }
            "RemoveQuality" => match self.catalog.by_id("qualities", "qualities", object) {
                Some(data) => {
                    let sheet = compute(ch, self.settings, self.catalog);
                    let mut made = Made::default();
                    let extra = undo.text("extra").replace(", ", "\n");
                    let ctx = self.context(&old, &sheet);
                    let e = quality(ctx, data, "Selected", true, &mut made, &mut Answers::new(&extra));
                    ch.root.child_or_add("qualities").push(e);
                    made.apply(ch);
                    Ok(())
                }
                None => Err("this quality is no longer in the game data".into()),
            },
            "ImproveInitiateGrade" => self.take_grade_back(ch, object),
            "AddMetamagic" => {
                if drop_lesson(ch, object) {
                    forget(ch, object, "");
                    Ok(())
                } else {
                    Err(gone())
                }
            }
            "BindFocus" => {
                let focus = ch.items("foci", "focus").find(|f| f.text("guid") == object);
                match focus.map(|f| f.text("gearid").to_string()) {
                    Some(g) => self.unbond(ch, &g),
                    None => Err(gone()),
                }
            }
            "AddPowerPoint" => {
                let there = ch.root.int("magsplitadept");
                ch.root.set("magsplitadept", (there - 1).max(0));
                if there < 1 {
                    Err(gone())
                } else {
                    self.check_points(&old, ch).map_err(|_| "its power points are in use".into())
                }
            }
            _ => return None,
        };
        Some(done.map(|_| self.keep_powers(&old, ch, &mut Vec::new())))
    }

    fn take_grade_back(&self, ch: &mut Character, guid: &str) -> Result<(), String> {
        let g = ch.items("initiationgrades", "initiationgrade").find(|g| g.text("guid") == guid);
        let g = g.ok_or("this grade is gone already")?;
        let (submersion, grade) = (g.flag("res"), g.int("grade"));
        let now = ch.root.int(if submersion { "submersiongrade" } else { "initiategrade" });
        if grade != now {
            return Err(format!("grade {now} has to be taken back first"));
        }
        let kind = if submersion { "Echo" } else { "Metamagic" };
        let of = |e: &&Element| e.int("grade") == grade;
        let learned = ch
            .items("metamagics", "metamagic")
            .filter(of)
            .find(|m| m.text("improvementsource") == kind)
            .or_else(|| ch.items("arts", "art").filter(of).find(|_| !submersion))
            .or_else(|| {
                let mut all = ch.items("spells", "spell").filter(of);
                all.find(|s| !submersion && s.text("improvementsource") == "Initiation")
            });
        if let Some(l) = learned {
            return Err(format!("{} was learned at this grade: remove it first", l.text("name")));
        }
        let paid = g.flag("schooling") && !submersion;
        drop_from(ch, "initiationgrades", guid);
        self.set_grade(ch, submersion, grade - 1);
        // What the school was paid comes back with it.
        let fee = ch.items("expenses", "expense").find(|x| {
            x.text("type") == "Nuyen" && x.child("undo").is_some_and(|u| u.text("objectid") == guid)
        });
        if let Some((id, amount)) =
            fee.filter(|_| paid).map(|x| (x.text("guid").to_string(), x.dec("amount")))
        {
            let after = ch.balance(Currency::Nuyen) - amount;
            ch.set_balance(Currency::Nuyen, after);
            drop_from(ch, "expenses", &id);
        }
        Ok(())
    }
}

/// The foci a character has, wherever they are.
pub fn foci(ch: &Character) -> Vec<&Element> {
    fn walk<'a>(e: &'a Element, out: &mut Vec<&'a Element>) {
        if is_focus(e) {
            out.push(e);
        }
        items::inside(e).for_each(|c| walk(c, out));
    }
    let mut out = Vec::new();
    for (list, item) in
        [("gears", "gear"), ("armors", "armor"), ("weapons", "weapon"), ("cyberwares", "cyberware")]
    {
        ch.items(list, item).for_each(|e| walk(e, &mut out));
    }
    out
}

/// Those that are bonded.
pub fn bonded(ch: &Character) -> Vec<&Element> {
    foci(ch).into_iter().filter(|f| f.flag("bonded")).collect()
}

fn power_mut<'a>(ch: &'a mut Character, guid: &str) -> Result<&'a mut Element, String> {
    let all = ch.root.child_mut("powers").ok_or("it is gone already")?;
    all.children_mut().find(|p| p.text("guid") == guid).ok_or_else(|| "it is gone already".into())
}

fn drop_lesson(ch: &mut Character, guid: &str) -> bool {
    let count = |ch: &Character| {
        let powers = ch.items("powers", "power").filter_map(|p| p.child("enhancements"));
        let own = ["metamagics", "arts", "enhancements"].iter().filter_map(|l| ch.root.child(l));
        powers.chain(own).map(|l| l.children().count()).sum::<usize>()
    };
    let before = count(ch);
    for l in ["metamagics", "arts", "enhancements"] {
        drop_from(ch, l, guid);
    }
    for p in ch.root.child_mut("powers").into_iter().flat_map(Element::children_mut) {
        if let Some(l) = p.child_mut("enhancements") {
            l.nodes.retain(|n| !matches!(n, Node::Element(e) if e.text("guid") == guid));
        }
    }
    count(ch) < before
}

/// What a power costs in power points for each level.
pub fn points_each(p: &Element) -> Decimal {
    expr::eval(
        p.text(if p.child("points").is_some() && p.name == "power" && p.child("pointsperlevel").is_none() {
            "points"
        } else {
            "pointsperlevel"
        }),
        &|_| None,
    )
    .unwrap_or_default()
}
