//! Making a new character: metatype and priorities, points and karma, and
//! the step into play.
//!
//! What it costs is worked out by [`crate::budget`]; whether the result is
//! allowed by [`crate::validity`].

use rust_decimal::Decimal;

use crate::advance::{groups, skills};
use crate::bonus::{create, improvement, Answers, Choice, Context, Made, New, Source};
use crate::budget::by_priority;
use crate::catalog::Catalog;
use crate::character::{Character, Currency, Undo};
use crate::dom::{Element, Node};
use crate::engine::{compute, Skill};
use crate::grants::SPECIAL;
use crate::items::{Builder, Kind, Make};
use crate::shop::{forget, forget_where, Rules};
use crate::traits::{self, NO_ID};

/// The version of Chummer whose files these are.
const VERSION: &str = "5.226.0";

/// One letter for each part of a character, `A` to `E`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Priorities {
    pub heritage: char,
    pub talent: char,
    pub attributes: char,
    pub skills: char,
    pub resources: char,
}

impl Default for Priorities {
    fn default() -> Self {
        Priorities { heritage: 'C', talent: 'E', attributes: 'A', skills: 'B', resources: 'D' }
    }
}

impl Priorities {
    pub fn all(self) -> [char; 5] {
        [self.heritage, self.talent, self.attributes, self.skills, self.resources]
    }
}

/// Makes something for a character; `Made` gets what it does.
type Gift<'g> = &'g dyn Fn(Context, &mut Made) -> Vec<(&'static str, Element)>;

/// Where a character starts from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Origin {
    /// Ids in the game data. No metavariant: "".
    pub metatype: String,
    pub metavariant: String,
    /// The rest is for build methods with priorities.
    pub priorities: Priorities,
    /// Such as `Magician` or `Mundane`.
    pub talent: String,
    /// The skills, or the skill group, the talent gives.
    pub skills: Vec<String>,
    /// What else its qualities ask, one answer to a line.
    pub answers: String,
}

/// A metatype or metavariant to choose.
#[derive(Debug, Clone)]
pub struct Ancestry<'a> {
    pub metatype: &'a Element,
    pub metavariant: Option<&'a Element>,
    pub karma: i32,
    /// Special attribute points, by priority.
    pub special: Option<i32>,
}

impl<'a> Ancestry<'a> {
    /// The entry with its attributes. Shapeshifters keep those of their
    /// animal form.
    pub fn body(&self) -> &'a Element {
        match self.metavariant {
            Some(v) if self.metatype.text("category") != "Shapeshifter" => v,
            _ => self.metatype,
        }
    }

    /// The entry with its qualities, bonus and source.
    pub fn traits(&self) -> &'a Element {
        self.metavariant.unwrap_or(self.metatype)
    }

    pub fn name(&self) -> String {
        match self.metavariant {
            Some(v) => format!("{} ({})", self.metatype.text("name"), v.text("name")),
            None => self.metatype.text("name").to_string(),
        }
    }
}

/// The skills that come with a talent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TalentSkills {
    /// How many to choose, and their rating.
    pub count: usize,
    pub rating: i32,
    /// Whole skill groups.
    pub groups: bool,
    pub options: Vec<String>,
}

/// Something points and karma go into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// By the short name.
    Attribute(String),
    /// By guid.
    Skill(String),
    SkillGroup(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum With {
    Points,
    Karma,
}

impl With {
    fn field(self) -> &'static str {
        match self {
            With::Points => "base",
            With::Karma => "karma",
        }
    }
}

/// The rule sets a character can be made with.
pub fn presets(catalog: &Catalog) -> impl Iterator<Item = &Element> {
    catalog.list("settings", "settings")
}

/// Notes in a character which rules it follows.
pub fn follow(ch: &mut Character, preset: &Element) {
    ch.root.set("settings", preset.text("id"));
    // The rules say which custom data there is from now on.
    ch.root.remove("customdatadirectorynames");
    let to = ch.root.child_or_add("sources");
    to.nodes.clear();
    let books = preset.child("books").into_iter().flat_map(|b| b.named("book"));
    books.for_each(|b| to.push(Element::with_text("source", b.own_text())));
}

/// A character of the standard build with nothing chosen yet.
pub fn new_character(catalog: &Catalog, preset: &str) -> Result<Character, String> {
    let set = catalog.by_id("settings", "settings", preset).ok_or("there are no such rules")?;
    let mut root = Element::new("character");
    let mut put = |fields: &str| {
        for f in fields.split_whitespace() {
            let (name, value) = f.split_once('=').unwrap_or((f, ""));
            root.push(Element::with_text(name, value));
        }
    };
    put(&format!(
        "createdversion={VERSION} minimumappversion=5.214.1 appversion={VERSION} gameedition=SR5 settings \
         buildmethod={} sources metatype metatypeid={NO_ID} metatypebp=0 metavariant metavariantid={NO_ID} \
         metatypecategory movement walk run sprint walkalt runalt sprintalt initiativedice=1 prioritymetatype \
         priorityattributes priorityspecial priorityskills priorityresources prioritytalent",
        set.text("buildmethod")
    ));
    // Chummer has a list of the same name as the letter before.
    put("priorityskills essenceatspecialstart=0 name mainmugshotindex=-1 mugshots gender age eyes height weight \
         skin hair description background concept notes alias playername gamenotes primaryarm=Right karma=0 special=0 \
         totalspecial=0 totalattributes=0 edgeused=0 contactpoints=0 spelllimit=0 cfplimit=0 \
         ainormalprogramlimit=0 aiadvancedprogramlimit=0 currentcounterspellingdice=0 currentliftcarryhits=0 \
         streetcred=0 notoriety=0 publicawareness=0 burntstreetcred=0 baseastralreputation=0 basewildreputation=0 \
         created=False nuyen=0 startingnuyen=0 nuyenbp=0 adept=False magician=False technomancer=False ai=False \
         cyberwaredisabled=False initiationdisabled=False critter=False prototypetranshuman=0 attributes \
         magenabled=False initiategrade=0 resenabled=False submersiongrade=0 depenabled=False groupmember=False \
         groupname groupnotes totaless=6 magsplitadept=0 magsplitmagician=0 physicalcmfilled=0 stuncmfilled=0 \
         psyche=False newskills contacts spells foci stackedfoci powers spirits complexforms aiprograms \
         martialarts limitmodifiers armors weapons cyberwares qualities lifestyles gears vehicles metamagics arts \
         enhancements critterpowers initiationgrades improvements sustainedobjects drugs mentorspirits expenses \
         gearlocations armorlocations vehiclelocations weaponlocations improvementgroups calendar");
    let s = root.child_or_add("newskills");
    s.set("skillptsmax", 0);
    s.set("skillgrpsmax", 0);
    let common = |s: &&Element| {
        s.text("exotic") != "True" && !["Magical Active", "Resonance Active"].contains(&s.text("category"))
    };
    let list = s.child_or_add("skills");
    catalog.list("skills", "skills").filter(common).for_each(|d| list.push(traits::active_skill(d)));
    s.child_or_add("knoskills");
    s.child_or_add("skilljackknowledgeskills");
    let list = s.child_or_add("groups");
    for g in catalog.list("skills", "skillgroups") {
        let mut e = Element::new("group");
        e.set("karma", 0);
        e.set("base", 0);
        e.set("isbroken", "False");
        e.set("id", uuid::Uuid::new_v4());
        e.set("name", g.own_text());
        list.push(e);
    }
    let mut ch = Character { root };
    follow(&mut ch, set);
    Ok(ch)
}

const ATTRIBUTES: [&str; 14] =
    ["BOD", "AGI", "REA", "STR", "CHA", "INT", "LOG", "WIL", "EDG", "MAG", "MAGAdept", "RES", "ESS", "DEP"];

/// The attribute limits of a metatype. What was spent stays as far as it fits.
fn limits(ch: &mut Character, body: &Element) {
    let old = ch.root.child("attributes").cloned().unwrap_or_else(|| Element::new("attributes"));
    let list = ch.root.child_or_add("attributes");
    list.nodes.clear();
    for name in ATTRIBUTES {
        let key = if name == "MAGAdept" { "mag" } else { &name.to_lowercase() };
        let of = |what: &str| body.int(&format!("{key}{what}"));
        let (min, max) = (of("min"), of("max"));
        let there = old.children().find(|a| a.text("name") == name);
        // What is too much now goes in the end: qualities can raise limits.
        let spent = |field: &str| if max > 0 { there.map_or(0, |a| a.int(field)) } else { 0 };
        let (points, karma) = (spent("base"), spent("karma"));
        let mut e = Element::new("attribute");
        e.set("name", name);
        e.set("metatypemin", min);
        e.set("metatypemax", max);
        e.set("metatypeaugmax", of("aug"));
        e.set("base", points);
        e.set("karma", karma);
        let special = matches!(name, "EDG" | "MAG" | "MAGAdept" | "RES" | "DEP");
        e.set("metatypecategory", if special { "Special" } else { "Standard" });
        e.set("totalvalue", min + points + karma);
        list.push(e);
    }
}

impl<'a> Rules<'a> {
    fn priority(&self, category: &str, letter: char) -> Option<&'a Element> {
        let all = self.catalog.list("priorities", "priorities");
        let table = &self.settings.creation.table;
        let mut all = all.filter(|p| p.text("category") == category && p.text("value").starts_with(letter));
        all.find(|p| ["", table.as_str()].contains(&p.text("prioritytable")))
    }

    /// What a letter gives, in words: `A - 24 (12) Attributes`.
    pub fn priority_name(&self, category: &str, letter: char) -> &'a str {
        let name = self.priority(category, letter).map_or("", |p| p.text("name"));
        name.split_once(" - ").map_or(name, |(_, n)| n)
    }

    fn worth(&self, letter: char) -> i32 {
        let all = self.catalog.list("priorities", "priortysumtotenvalues");
        all.filter(|v| v.name.starts_with(letter)).map(|v| v.own_text().trim().parse().unwrap_or(0)).sum()
    }

    /// What Sum to Ten counts these priorities as.
    pub fn priority_sum(&self, p: Priorities) -> i32 {
        p.all().into_iter().map(|l| self.worth(l)).sum()
    }

    /// Why these priorities cannot go together.
    pub fn priority_problem(&self, method: &str, p: Priorities) -> Option<String> {
        let c = &self.settings.creation;
        if method == "SumtoTen" {
            let sum = self.priority_sum(p);
            return (sum != c.sum_to_ten)
                .then(|| format!("The priorities add up to {sum}, not {}", c.sum_to_ten));
        }
        let sorted = |mut v: Vec<char>| {
            v.sort_unstable();
            v
        };
        let given = sorted(c.priorities.chars().collect());
        (sorted(p.all().to_vec()) != given).then(|| {
            let given: Vec<String> = given.iter().map(char::to_string).collect();
            format!("Each of these can be used once: {}", given.join(", "))
        })
    }

    /// Every metatype and metavariant, or those a priority has.
    pub fn ancestries(&self, heritage: Option<char>) -> Vec<Ancestry<'a>> {
        let mut out = Vec::new();
        let c = &self.settings.creation;
        for m in self.catalog.list("metatypes", "metatypes") {
            if !self.settings.offers(m) {
                continue;
            }
            let shifter = m.text("category") == "Shapeshifter";
            let given = match heritage {
                None => None,
                Some(l) => {
                    let list = self.priority("Heritage", l).and_then(|p| p.child("metatypes"));
                    match list.and_then(|t| t.named("metatype").find(|x| x.text("name") == m.text("name"))) {
                        Some(x) => Some(x),
                        None => continue,
                    }
                }
            };
            let karma =
                |e: &Element| if c.metatype_costs_karma { e.int("karma") * c.metatype_multiplier } else { 0 };
            if !shifter {
                out.push(Ancestry {
                    metatype: m,
                    metavariant: None,
                    karma: given.map_or_else(|| karma(m), |g| g.int("karma")),
                    special: given.map(|g| g.int("value")),
                });
            }
            let variants = m.child("metavariants").into_iter().flat_map(Element::children);
            for v in variants.filter(|v| self.settings.offers(v)) {
                let of = given.map(|g| {
                    let all = g.child("metavariants").into_iter().flat_map(Element::children);
                    all.into_iter().find(|x| x.text("name") == v.text("name"))
                });
                let (karma, special) = match of {
                    None => (karma(v), None),
                    Some(Some(g)) => (g.int("karma"), Some(g.int("value"))),
                    Some(None) => continue,
                };
                out.push(Ancestry { metatype: m, metavariant: Some(v), karma, special });
            }
        }
        out
    }

    /// The talents of a priority that go with a metatype.
    pub fn talents(&self, letter: char, who: &Ancestry) -> Vec<&'a Element> {
        let list = self.priority("Talent", letter).and_then(|p| p.child("talents"));
        let is = |c: &Element| match &*c.name {
            "metatype" => c.own_text() == who.metatype.text("name"),
            "metatypecategory" => c.own_text() == who.metatype.text("category"),
            "metavariant" => who.metavariant.is_some_and(|v| v.text("name") == c.own_text()),
            _ => false,
        };
        let any = |t: &Element, what: &str| {
            let all = t.child(what).map(|r| r.children().flat_map(Element::children).any(is));
            all
        };
        let has_quality = |t: &Element| {
            let all = t.child("qualities").into_iter().flat_map(Element::children);
            let known = |q: &Element| {
                let data = self.catalog.by_name("qualities", "qualities", q.own_text());
                data.is_some_and(|d| self.settings.has_book_of(d))
            };
            all.into_iter().all(known)
        };
        let list = list.into_iter().flat_map(|l| l.named("talent"));
        list.filter(|t| any(t, "forbidden") != Some(true) && any(t, "required") != Some(false))
            .filter(|t| has_quality(t))
            .collect()
    }

    pub fn talent_skills(&self, talent: &Element) -> TalentSkills {
        let groups = !talent.text("skillgroupqty").is_empty();
        let (count, rating) = match groups {
            true => (talent.int("skillgroupqty"), talent.int("skillgroupval")),
            false => (talent.int("skillqty"), talent.int("skillval")),
        };
        let own = |list: &str| -> Vec<String> {
            let all = talent.child(list).into_iter().flat_map(Element::children);
            all.map(|s| s.own_text().to_string()).collect()
        };
        let matrix = |s: &&Element| ["Cracking", "Electronics"].contains(&s.text("skillgroup"));
        let magic = |s: &&Element| s.text("category").ends_with("Magical Active");
        let resonance = |s: &&Element| s.text("category") == "Resonance Active";
        let named = |f: &dyn Fn(&&Element) -> bool| -> Vec<String> {
            let all = self.catalog.list("skills", "skills").filter(|s| f(s));
            let all = all.filter(|s| s.text("exotic") != "True");
            all.map(|s| s.text("name").to_string()).collect()
        };
        let options = match (groups, talent.text("skilltype")) {
            (true, _) => own("skillgroupchoices"),
            (_, "magic") => named(&magic),
            (_, "resonance") => named(&|s| resonance(s) || matrix(s)),
            (_, "matrix") => named(&matrix),
            (_, "specific") => own("skillchoices"),
            // An adept: anything but magic that comes in a group.
            (_, "xpath") => named(&|s| {
                !["RES", "DEP"].contains(&s.text("attribute"))
                    && (!magic(s) || s.text("skillgroup").is_empty())
            }),
            _ => Vec::new(),
        };
        TalentSkills { count: count.max(0) as usize, rating, groups, options }
    }

    /// The qualities of a metatype whose choices are left to the player.
    fn open_qualities(&self, who: &Ancestry<'a>) -> Vec<&'a Element> {
        let lists = who.traits().child("qualities").into_iter().flat_map(Element::children);
        let free = lists.flat_map(Element::children).filter(|q| q.attr("select").unwrap_or("").is_empty());
        free.filter_map(|q| self.catalog.by_name("qualities", "qualities", q.own_text())).collect()
    }

    /// What the qualities of a metatype and of a talent ask, beyond the
    /// skills of the talent.
    pub fn origin_questions(
        &self,
        ch: &Character,
        who: &Ancestry<'a>,
        talent: Option<&Element>,
        skills: &[String],
    ) -> Vec<Choice> {
        let mut out: Vec<Choice> =
            self.open_qualities(who).into_iter().flat_map(|d| self.questions(ch, d, "Quality", "")).collect();
        let all = talent.and_then(|t| t.child("qualities")).into_iter().flat_map(Element::children);
        let data = all.filter_map(|q| self.catalog.by_name("qualities", "qualities", q.own_text()));
        let asks = data.flat_map(|d| self.questions(ch, d, "Quality", ""));
        out.extend(asks.filter(|c| !skills.iter().any(|s| c.options.contains(s))));
        out
    }

    /// What a character was made from, as far as the file says: the answers
    /// are not in it. `None` if nothing was chosen yet.
    pub fn origin(&self, ch: &Character) -> Option<Origin> {
        let r = &ch.root;
        let metatype = self.catalog.by_name("metatypes", "metatypes", r.text("metatype"))?;
        let mut variants = metatype.child("metavariants").into_iter().flat_map(Element::children);
        let variant = variants.find(|v| v.text("name") == r.text("metavariant"));
        // The letter and the list have the same name; the letter is first.
        let list = r.named("priorityskills").nth(1).into_iter().flat_map(Element::children);
        let mut o = Origin {
            metatype: metatype.text("id").into(),
            metavariant: variant.map_or("", |v| v.text("id")).into(),
            talent: r.text("prioritytalent").into(),
            skills: list.map(|s| s.own_text().to_string()).collect(),
            ..Origin::default()
        };
        if by_priority(ch) {
            let letter = |f: &str| r.text(f).chars().next();
            o.priorities = Priorities {
                heritage: letter("prioritymetatype")?,
                talent: letter("priorityspecial")?,
                attributes: letter("priorityattributes")?,
                skills: letter("priorityskills")?,
                resources: letter("priorityresources")?,
            };
        }
        Some(o)
    }

    /// Makes the character what `o` says, and gives it the points for that.
    /// What does not go with it any more is taken away. Returns effects
    /// that are not applied.
    pub fn choose_origin(&self, ch: &mut Character, o: &Origin) -> Result<Vec<String>, String> {
        if ch.created() {
            return Err("this character is in play already".into());
        }
        let priority = by_priority(ch);
        let p = o.priorities;
        if let Some(problem) = self.priority_problem(ch.root.text("buildmethod"), p).filter(|_| priority) {
            return Err(problem);
        }
        let all = self.ancestries(priority.then_some(p.heritage));
        let id = |e: Option<&Element>| e.map_or("", |e| e.text("id")).to_string();
        let who = all
            .iter()
            .find(|a| id(Some(a.metatype)) == o.metatype && id(a.metavariant) == o.metavariant)
            .ok_or("this metatype cannot be had with that priority")?;
        let talent = match priority {
            true => {
                let all = self.talents(p.talent, who);
                Some(*all.iter().find(|t| t.text("value") == o.talent).ok_or("choose a talent")?)
            }
            false => None,
        };
        let gift = talent.map(|t| self.talent_skills(t)).unwrap_or_default();
        let mut picked = o.skills.clone();
        picked.retain(|s| gift.options.contains(s));
        picked.dedup();
        if picked.len() != gift.count {
            let what = if gift.groups { "skill groups" } else { "skills" };
            return Err(format!("{} gives {} {what} to choose", o.talent, gift.count));
        }

        let mut new = ch.clone();
        let mut missing = Vec::new();
        let open: usize =
            self.open_qualities(who).iter().map(|d| self.questions(ch, d, "Quality", "").len()).sum();
        let lines: Vec<&str> = o.answers.split('\n').chain(std::iter::repeat("")).take(open).collect();
        if let Some(q) = lines.iter().position(|l| l.is_empty()) {
            return Err(format!("choose: {}", self.origin_questions(ch, who, None, &[])[q].question));
        }
        self.set_metatype(&mut new, who, &lines, &mut missing)?;
        let root = &mut new.root;
        if priority {
            for (field, letter) in [
                ("prioritymetatype", p.heritage),
                ("priorityattributes", p.attributes),
                ("priorityspecial", p.talent),
                ("priorityresources", p.resources),
            ] {
                root.set(field, format!("{letter},{}", self.worth(letter)));
            }
            // The letter and the list have the same name; the letter is first.
            for (i, e) in root.children_mut().filter(|e| e.name == "priorityskills").enumerate() {
                if i == 0 {
                    e.set_own_text(format!("{},{}", p.skills, self.worth(p.skills)));
                } else {
                    e.nodes.clear();
                    picked.iter().for_each(|s| e.push(Element::with_text("priorityskill", s)));
                }
            }
            root.set("prioritytalent", &o.talent);
            let of = |category: &str, letter: char, field: &str| {
                self.priority(category, letter).map_or(0, |x| x.int(field))
            };
            let mut attributes = of("Attributes", p.attributes, "attributes");
            if who.body().child("halveattributepoints").is_some() {
                attributes /= 2;
            }
            let special = who.special.unwrap_or(0) + talent.map_or(0, |t| t.int("specialattribpoints"));
            root.set("special", special);
            root.set("totalspecial", special);
            root.set("totalattributes", attributes);
            root.set("metatypebp", who.karma);
            let money = self.priority("Resources", p.resources).map_or("0", |x| x.text("resources"));
            root.set("nuyen", money);
            root.set("startingnuyen", money);
            let s = root.child_or_add("newskills");
            s.set("skillptsmax", of("Skills", p.skills, "skills"));
            s.set("skillgrpsmax", of("Skills", p.skills, "skillgroups"));
        }
        self.set_talent(&mut new, who, talent, &gift, &picked, &o.answers, &mut missing)?;
        self.keep_tradition(&mut new);
        self.keep_powers(ch, &mut new, &mut missing);
        self.trim(&mut new);
        self.note_budget(&mut new);
        *ch = new;
        Ok(missing)
    }

    fn set_metatype(
        &self,
        ch: &mut Character,
        who: &Ancestry<'a>,
        lines: &[&str],
        missing: &mut Vec<String>,
    ) -> Result<(), String> {
        let (body, own) = (who.body(), who.traits());
        // What the last one gave.
        forget_where(ch, |i| {
            matches!(i.text("improvementsource"), "Metatype" | "Metavariant")
                || i.text("improvementsource") == "Heritage"
        });
        let of_metatype = |q: &Element| q.text("qualitysource").starts_with("Metatype");
        self.drop_qualities(ch, of_metatype);

        limits(ch, body);
        let root = &mut ch.root;
        let id = who.metatype.text("id");
        root.set("metatype", who.metatype.text("name"));
        root.set("metatypeid", id);
        root.set("metatypebp", own.int("karma"));
        root.set("metavariant", who.metavariant.map_or("", |v| v.text("name")));
        root.set("metavariantid", who.metavariant.map_or(NO_ID, |v| v.text("id")));
        root.set("metatypecategory", who.metatype.text("category"));
        root.set("movement", who.metatype.text("movement"));
        // A metavariant without speeds of its own moves like its kind.
        for speed in ["walk", "run", "sprint"] {
            let own = [body.text(speed), who.metatype.text(speed)];
            let v = own.into_iter().find(|s| !s.is_empty()).unwrap_or("");
            root.set(speed, v);
            root.set(&format!("{speed}alt"), v);
        }
        root.set("initiativedice", own.int("initiativedice").max(self.settings.min_initiative_dice));

        if !ch.items("weapons", "weapon").any(|w| w.text("name") == "Unarmed Attack") {
            let sheet = compute(ch, self.settings, self.catalog);
            let mut b = Builder::new(self.context(ch, &sheet));
            // From nothing that exists, so that it stays.
            let from = uuid::Uuid::new_v4().to_string();
            let fists = b
                .find(Kind::Weapon, "Unarmed Attack")
                .map(|d| b.build(Kind::Weapon, d, &Make { from: &from, ..Make::default() }, None));
            if let Some(w) = fists {
                ch.root.child_or_add("weapons").push(w);
            }
        }

        let from =
            Source { kind: "Metatype", name: id, label: who.metatype.text("name"), rating: 1, choice: "" };
        let mut give = |ch: &mut Character, f: Gift| {
            let sheet = compute(ch, self.settings, self.catalog);
            let mut made = Made::default();
            let extra = f(self.context(ch, &sheet), &mut made);
            missing.append(&mut made.missing);
            for (list, e) in extra {
                ch.root.child_or_add(list).push(e);
            }
            made.apply(ch);
        };
        if let Some(b) = own.child("bonus") {
            give(ch, &|ctx, made| {
                made.add(create(ctx, b, &from));
                Vec::new()
            });
        }
        let lists = own.child("qualities").into_iter().flat_map(Element::children);
        let mut at = 0;
        for q in lists.flat_map(Element::children) {
            let Some(data) = self.catalog.by_name("qualities", "qualities", q.own_text()) else { continue };
            let removable = q.attr("removable").is_some_and(|r| r.eq_ignore_ascii_case("true"));
            let source = if removable { "MetatypeRemovable" } else { "Metatype" };
            let given = q.attr("select").unwrap_or("");
            let count = if given.is_empty() { self.questions(ch, data, "Quality", "").len() } else { 0 };
            let said = lines[at..at + count].join("\n");
            at += count;
            give(ch, &|ctx, made| {
                let mut answers = if count > 0 { Answers::new(&said) } else { Answers::fixed(given) };
                let mut e = traits::quality(ctx, data, source, true, made, &mut answers);
                e.set("contributetolimit", "False");
                vec![("qualities", e)]
            });
        }
        for p in own.child("powers").into_iter().flat_map(Element::children) {
            let Some(data) = self.catalog.by_name("critterpowers", "powers", p.own_text()) else { continue };
            give(ch, &|ctx, made| {
                let mut answers = Answers::fixed(p.attr("select").unwrap_or(""));
                let mut e = traits::critter_power(ctx, data, 0, made, &mut answers);
                e.set("counttowardslimit", "False");
                let from = Source { name: "", ..from };
                let n = New { improved: e.text("guid"), kind: "CritterPower", ..New::default() };
                made.improvements.push(improvement(&from, n));
                vec![("critterpowers", e)]
            });
        }

        // Qualities that need another metatype.
        let names: Vec<(String, String)> = ch
            .items("qualities", "quality")
            .filter(|q| q.text("qualitysource") == "Selected")
            .map(|q| (q.text("guid").to_string(), q.text("sourceid").to_string()))
            .collect();
        for (guid, id) in names {
            let Some(data) = self.catalog.by_id("qualities", "qualities", &id) else { continue };
            let about = |what: &str| {
                let all =
                    data.child(what).into_iter().flat_map(Element::children).flat_map(Element::children);
                all.into_iter().any(|c| matches!(&*c.name, "metatype" | "metavariant" | "metatypecategory"))
            };
            if about("required") || about("forbidden") {
                let mut without = ch.clone();
                self.drop_qualities(&mut without, |q| q.text("guid") == guid);
                if !self.unmet(&without, data, None, "").is_empty() {
                    *ch = without;
                }
            }
        }
        Ok(())
    }

    fn drop_qualities(&self, ch: &mut Character, which: impl Fn(&Element) -> bool) {
        let all: Vec<String> = ch
            .items("qualities", "quality")
            .filter(|q| which(q))
            .map(|q| q.text("guid").to_string())
            .collect();
        all.iter().for_each(|g| self.drop_quality(ch, g));
    }

    #[allow(clippy::too_many_arguments)]
    fn set_talent(
        &self,
        ch: &mut Character,
        who: &Ancestry,
        talent: Option<&Element>,
        gift: &TalentSkills,
        picked: &[String],
        answers: &str,
        missing: &mut Vec<String>,
    ) -> Result<(), String> {
        let names: Vec<&str> = talent
            .and_then(|t| t.child("qualities"))
            .into_iter()
            .flat_map(Element::children)
            .map(|q| q.own_text())
            .collect();
        // Those that stay keep what depends on them.
        let wanted = |q: &Element| {
            let chosen = q.text("extra");
            names.contains(&q.text("name")) && (chosen.is_empty() || picked.iter().any(|p| p == chosen))
        };
        let kept: Vec<String> = ch
            .items("qualities", "quality")
            .filter(|q| q.text("qualitysource") == "Heritage" && wanted(q))
            .filter(|_| gift.count == 0 || !gift.groups)
            .map(|q| q.text("name").to_string())
            .collect();
        self.drop_qualities(ch, |q| {
            q.text("qualitysource") == "Heritage" && !kept.iter().any(|k| k == q.text("name"))
        });
        if talent.is_some() {
            self.drop_qualities(ch, |q| {
                q.text("qualitysource") == "Selected"
                    && self
                        .catalog
                        .by_id("qualities", "qualities", q.text("sourceid"))
                        .is_some_and(|d| d.child("onlyprioritygiven").is_some())
            });
        }
        for name in names.iter().filter(|n| !kept.iter().any(|k| k == *n)) {
            let Some(data) = self.catalog.by_name("qualities", "qualities", name) else { continue };
            // One of the skills chosen may be what the quality asks for.
            let asked = self.questions(ch, data, "Quality", "");
            let choice: Vec<&str> = asked
                .iter()
                .map(|q| {
                    let mine = picked.iter().find(|p| q.options.contains(p)).map(|s| s.as_str());
                    let typed = answers.lines().find(|a| q.options.iter().any(|o| o == a));
                    mine.or(typed).unwrap_or("")
                })
                .collect();
            if let Some((q, _)) = asked.iter().zip(&choice).find(|x| x.1.is_empty()) {
                return Err(format!("choose: {}", q.question));
            }
            let sheet = compute(ch, self.settings, self.catalog);
            let mut made = Made::default();
            let choice = choice.join("\n");
            let ctx = self.context(ch, &sheet);
            let e = traits::quality(ctx, data, "Heritage", true, &mut made, &mut Answers::new(&choice));
            missing.append(&mut made.missing);
            ch.root.child_or_add("qualities").push(e);
            made.apply(ch);
        }
        let Some(talent) = talent else { return Ok(()) };

        for (name, field, most) in [
            ("MAG", "magic", "maxmagic"),
            ("MAGAdept", "magic", "maxmagic"),
            ("RES", "resonance", "maxresonance"),
            ("DEP", "depth", "maxdepth"),
        ] {
            let min = if talent.text(field).is_empty() { 1 } else { talent.int(field) };
            let key = if name == "MAGAdept" { "mag" } else { &name.to_lowercase() };
            let max = match talent.text(most) {
                "" => who.body().int(&format!("{key}max")).max(min),
                _ => talent.int(most),
            };
            let list = ch.root.child_or_add("attributes");
            let Some(a) = list.children_mut().find(|a| a.text("name") == name) else { continue };
            a.set("metatypemin", min);
            a.set("metatypemax", max);
            a.set("metatypeaugmax", max);
            a.set("totalvalue", min + a.int("base") + a.int("karma"));
        }
        for (to, from) in [
            ("spelllimit", "spells"),
            ("cfplimit", "cfp"),
            ("ainormalprogramlimit", "ainormalprogramlimit"),
            ("aiadvancedprogramlimit", "aiadvancedprogramlimit"),
        ] {
            ch.root.set(to, talent.int(from));
        }
        if gift.rating > 0 {
            let from = Source { kind: "Heritage", name: "", label: "", rating: 1, choice: "" };
            let kind = if gift.groups { "SkillGroupBase" } else { "SkillBase" };
            let list = ch.root.child_or_add("improvements");
            for s in picked {
                let n = New { improved: s, kind, value: gift.rating.into(), ..New::default() };
                list.push(improvement(&from, n));
            }
        }
        Ok(())
    }

    /// There is only one stream; and no tradition without magic.
    fn keep_tradition(&self, ch: &mut Character) {
        let kind = ch.root.child("tradition").map_or("", |t| t.text("traditiontype")).to_string();
        let (magic, resonance) = (ch.root.flag("magenabled"), ch.root.flag("resenabled"));
        if resonance && kind != "RES" {
            if let Some(d) = self.catalog.by_name("streams", "traditions", "Default") {
                // Asks nothing and needs nothing but Resonance.
                let _ = self.set_tradition(ch, d, true);
            }
        } else if !resonance && (kind == "RES" || !magic) {
            if let Some(t) = ch.root.child("tradition").map(|t| t.text("guid").to_string()) {
                forget(ch, &t, "");
                ch.root.remove("tradition");
            }
        }
    }

    /// Takes back points and karma that no longer fit under the limits.
    fn trim(&self, ch: &mut Character) {
        let enabled: Vec<&str> = SPECIAL.iter().map(|s| s.1).filter(|f| ch.root.flag(f)).collect();
        fn less(e: &mut Element, mut by: i32) {
            for field in ["karma", "base"] {
                let part = e.int(field).min(by);
                e.set(field, e.int(field) - part);
                by -= part;
            }
        }
        let sheet = compute(ch, self.settings, self.catalog);
        for a in ch.root.child_mut("attributes").into_iter().flat_map(Element::children_mut) {
            let max = match SPECIAL.iter().find(|s| a.text("name").starts_with(s.0)) {
                // It may come back with another talent, but not for nothing.
                Some(s) if !enabled.contains(&s.1) => a.int("metatypemin"),
                // Qualities raise the limit; what essence took is no reason.
                _ => sheet.attribute(a.text("name")).map_or(0, |x| x.max).max(a.int("metatypemax")),
            };
            let over = a.int("metatypemin") + a.int("base") + a.int("karma") - max;
            less(a, over.max(0));
        }
        let over: Vec<(String, i32)> = sheet
            .skills
            .iter()
            .filter(|s| s.build.points + s.build.karma > 0)
            .map(|s| {
                let points = s.build.points + s.build.free.0 + s.build.group.0;
                (s.guid.clone(), points + s.build.karma + s.build.free.1 + s.build.group.1 - s.max)
            })
            .filter(|x| x.1 > 0)
            .collect();
        for (guid, by) in over {
            if let Some(e) = skills(ch).find(|e| e.text("guid") == guid) {
                less(e, by);
            }
        }
    }

    /// Writes what is left into the fields where other programs look for it.
    pub fn note_budget(&self, ch: &mut Character) {
        if let Some(b) = compute(ch, self.settings, self.catalog).budget {
            ch.set_balance(Currency::Karma, b.karma.into());
            ch.set_balance(Currency::Nuyen, b.nuyen);
            ch.root.set("contactpoints", b.contacts.max);
        }
    }

    // ---- points and karma ----

    /// Puts one more point (or karma level) into something, or takes one out.
    /// There may be more spent than there is; the budget shows it.
    pub fn invest(&self, ch: &mut Character, part: &Part, with: With, more: bool) -> Result<(), String> {
        if ch.created() {
            return Err("this character is in play already".into());
        }
        let (now, other) = invested(ch, part).ok_or("it is gone")?;
        let (now, _) = if with == With::Points { (now, other) } else { (other, now) };
        if !more {
            if now == 0 {
                return Err("nothing was spent on it".into());
            }
        } else {
            self.room(ch, part, with)?;
        }
        let e = part_mut(ch, part).ok_or("it is gone")?;
        e.set(with.field(), now + if more { 1 } else { -1 });
        Ok(())
    }

    fn room(&self, ch: &Character, part: &Part, with: With) -> Result<(), String> {
        let sheet = compute(ch, self.settings, self.catalog);
        let full = |name: &str, max: i32| format!("{name} cannot be higher than {max} now");
        let priority = by_priority(ch);
        let only_karma =
            || Err("this way of making a character has no points for that, only karma".to_string());
        match part {
            Part::Attribute(n) => {
                if n == "ESS" {
                    return Err("essence is not bought".into());
                }
                let special = SPECIAL.iter().find(|s| n.starts_with(s.0));
                if special.is_some_and(|s| !ch.root.flag(s.1)) {
                    return Err(format!("this character has no {n}"));
                }
                let a = sheet.attribute(n).ok_or("this character does not have it")?;
                if with == With::Points && !priority {
                    return only_karma();
                }
                if a.floor.max(a.min) + a.karma >= a.max {
                    return Err(full(n, a.max));
                }
            }
            Part::Skill(g) => {
                let s = sheet.skills.iter().find(|s| s.guid == *g).ok_or("there is no such skill")?;
                if with == With::Points && !priority && !s.knowledge {
                    return only_karma();
                }
                if s.native_language {
                    return Err(format!("{} is a native language", s.name));
                }
                if !s.enabled {
                    return Err(format!("this character cannot use {}", s.name));
                }
                if with == With::Points && s.build.group.0 > 0 && !self.settings.points_on_broken_groups {
                    return Err(format!(
                        "the group {} has points already, so only karma works here",
                        s.group
                    ));
                }
                if s.learned >= s.max {
                    return Err(full(&s.name, s.max));
                }
            }
            Part::SkillGroup(g) => {
                let g =
                    sheet.skill_groups.iter().find(|x| x.guid == *g).ok_or("there is no such skill group")?;
                let max = self.settings.max_skill_create;
                let mates: Vec<&Skill> =
                    sheet.skills.iter().filter(|s| !s.knowledge && s.group == g.name).collect();
                if with == With::Points {
                    if !priority {
                        return only_karma();
                    }
                    let own = |s: &&&Skill| s.build.points + s.build.free.0 > 0;
                    if let Some(s) = mates.iter().find(own).filter(|_| !self.settings.points_on_broken_groups)
                    {
                        return Err(format!("{} has points of its own", s.name));
                    }
                } else {
                    // Every skill has to keep up with the best one's points.
                    let points = |s: &Skill| s.build.points + s.build.free.0;
                    let all = |s: &Skill| points(s) + s.build.karma + s.build.free.1;
                    let high = mates.iter().map(|s| points(s)).max().unwrap_or(0);
                    if mates.iter().any(|s| all(s) < high) {
                        return Err(format!("{} is broken up", g.name));
                    }
                }
                if g.rating >= max || mates.iter().any(|s| s.learned >= max) {
                    return Err(full(&g.name, max));
                }
            }
        }
        Ok(())
    }

    /// Makes a language the native one, or no longer.
    pub fn set_native(&self, ch: &mut Character, guid: &str, on: bool) -> Result<(), String> {
        let e = skills(ch).find(|e| e.text("guid") == guid).ok_or("it is gone")?;
        if e.text("type") != "Language" {
            return Err("only languages can be native".into());
        }
        e.set("isnativelanguage", if on { "True" } else { "False" });
        if on {
            e.set("base", 0);
            e.set("karma", 0);
        }
        Ok(())
    }

    /// Whether a specialization is paid with karma instead of a point.
    pub fn specialize_with_karma(&self, ch: &mut Character, guid: &str, on: bool) {
        if let Some(e) = skills(ch).find(|e| e.text("guid") == guid) {
            e.set("buywithkarma", if on { "True" } else { "False" });
        }
    }

    /// Takes away a specialization that was not a gift.
    pub fn unspecialize(&self, ch: &mut Character, guid: &str, name: &str) -> Result<(), String> {
        let e = skills(ch).find(|e| e.text("guid") == guid).ok_or("it is gone")?;
        let list = e.child_mut("specs").ok_or("it is gone")?;
        let at = list
            .nodes
            .iter()
            .position(|n| matches!(n, Node::Element(s) if s.text("name") == name && !s.flag("free")))
            .ok_or("this specialization comes with something else")?;
        list.nodes.remove(at);
        Ok(())
    }

    /// Forgets a knowledge skill.
    pub fn drop_knowledge(&self, ch: &mut Character, guid: &str) {
        if let Some(l) = ch.root.child_mut("newskills").and_then(|s| s.child_mut("knoskills")) {
            l.nodes.retain(|n| !matches!(n, Node::Element(e) if e.text("guid") == guid));
        }
    }

    /// The most karma that can become nuyen. `None`: no limit.
    pub fn set_nuyen_karma(&self, ch: &mut Character, karma: i32) {
        let sheet = compute(ch, self.settings, self.catalog);
        let max = sheet.budget.map_or(Decimal::ZERO, |b| b.nuyen_karma_max);
        let karma = Decimal::from(karma.max(0));
        let karma = if self.settings.creation.unlimited_nuyen { karma } else { karma.min(max) };
        ch.root.set("nuyenbp", karma.normalize());
    }

    // ---- life modules ----

    /// The stages of a life, in order.
    pub fn stages(&self) -> Vec<&'a str> {
        self.catalog.list("lifemodules", "stages").map(|s| s.own_text().trim()).collect()
    }

    /// The modules of a stage; those with versions once for each.
    pub fn modules(&self, stage: &str) -> Vec<Element> {
        let mut out = Vec::new();
        let all = self.catalog.list("lifemodules", "modules");
        for m in all.filter(|m| m.text("stage") == stage && self.settings.offers(m)) {
            let versions: Vec<&Element> =
                m.child("versions").into_iter().flat_map(Element::children).collect();
            if versions.is_empty() {
                out.push(m.clone());
            }
            for v in versions {
                let mut e = v.clone();
                for part in m.children().filter(|c| c.name != "versions") {
                    if part.name == "bonus" {
                        let to = e.child_or_add("bonus");
                        part.children().cloned().for_each(|c| to.push(c));
                    } else if e.child(&part.name).is_none() {
                        e.push(part.clone());
                    }
                }
                if v.child("name").is_some() {
                    e.set("name", format!("{}: {}", m.text("name"), v.text("name")));
                }
                out.push(e);
            }
        }
        out
    }

    /// The stage that comes next: the first without a module.
    pub fn next_stage(&self, ch: &Character) -> &'a str {
        let lived = |s: &str| ch.items("qualities", "quality").any(|q| q.text("stage") == s);
        let all = self.stages();
        all.iter().find(|s| !lived(s)).or(all.last()).copied().unwrap_or("")
    }

    /// Lives through a module.
    pub fn add_module(
        &self,
        ch: &mut Character,
        module: &Element,
        choice: &str,
    ) -> Result<Vec<String>, String> {
        if ch.root.text("buildmethod") != "LifeModule" || ch.created() {
            return Err("life modules are only for characters made with them".into());
        }
        let problems = self.problems(ch, module, None, "");
        if !problems.is_empty() && !self.lenient {
            return Err(problems.join(". "));
        }
        let asked = self.questions(ch, module, "Quality", choice);
        if let Some((q, _)) =
            asked.iter().zip(choice.split('\n').chain(std::iter::repeat(""))).find(|x| x.1.is_empty())
        {
            return Err(format!("choose: {}", q.question));
        }
        let sheet = compute(ch, self.settings, self.catalog);
        let mut made = Made::default();
        let ctx = self.context(ch, &sheet);
        let mut e = traits::quality(ctx, module, "LifeModule", true, &mut made, &mut Answers::new(choice));
        e.set("stage", module.text("stage"));
        let mut missing = std::mem::take(&mut made.missing);
        let mut new = ch.clone();
        new.root.child_or_add("qualities").push(e);
        made.apply(&mut new);
        self.keep_levels(&mut new);
        self.keep_powers(ch, &mut new, &mut missing);
        *ch = new;
        Ok(missing)
    }

    /// Qualities that come in levels, such as SINner: the highest level any
    /// module gives counts.
    pub(crate) fn keep_levels(&self, ch: &mut Character) {
        for g in self.catalog.list("qualitylevels", "qualitygroups") {
            let group = g.text("name");
            let levels = ch.items("improvements", "improvement");
            let best = levels
                .filter(|i| i.text("improvementttype") == "QualityLevel" && i.text("improvedname") == group)
                .max_by_key(|i| i.int("val"));
            let name = best.and_then(|i| {
                let mut all = g.child("levels").into_iter().flat_map(Element::children);
                all.find(|l| l.attr("value") == Some(i.text("val"))).map(|l| l.own_text().to_string())
            });
            let from = best.map(|i| i.text("sourcename").to_string());
            let ours = |q: &Element| {
                q.text("qualitysource") == "QualityLevelImprovement" && q.text("name").starts_with(group)
            };
            let there: Vec<String> = ch
                .items("qualities", "quality")
                .filter(|q| ours(q))
                .map(|q| q.text("name").to_string())
                .collect();
            if there.len() == name.iter().count() && there.first() == name.as_ref() {
                continue;
            }
            self.drop_qualities(ch, ours);
            let Some(data) = name.and_then(|n| self.catalog.by_name("qualities", "qualities", &n)) else {
                continue;
            };
            let module = ch.items("qualities", "quality").find(|q| Some(q.text("guid")) == from.as_deref());
            let said = module.and_then(|m| m.child("bonus")).map_or("", |b| b.text("pushtext")).to_string();
            let said = match (&*said, module) {
                ("", Some(m)) => m.text("name").split(':').next().unwrap_or("").to_string(),
                _ => said,
            };
            let sheet = compute(ch, self.settings, self.catalog);
            let mut made = Made::default();
            let ctx = self.context(ch, &sheet);
            let mut answers = Answers::fixed(&said);
            let e = traits::quality(ctx, data, "QualityLevelImprovement", true, &mut made, &mut answers);
            ch.root.child_or_add("qualities").push(e);
            made.apply(ch);
        }
    }

    // ---- into play ----

    /// The lifestyle with the most starting money: its guid, how many dice
    /// to roll and what each pip is worth.
    pub fn starting_lifestyle(&self, ch: &Character) -> Option<(String, i32, i32)> {
        let all = ch.items("lifestyles", "lifestyle");
        let best = all.max_by_key(|l| l.int("dice") * 7 * l.int("multiplier"));
        match best {
            Some(l) => Some((l.text("guid").to_string(), l.int("dice"), l.int("multiplier"))),
            None => {
                let street = self.catalog.by_name("lifestyles", "lifestyles", "Street")?;
                Some((String::new(), street.int("dice"), street.int("multiplier")))
            }
        }
    }

    /// Ends the creation. `rolled` are the pips for starting money. Asks
    /// nothing: see [`Rules::flaws`].
    pub fn start_career(&self, ch: &mut Character, rolled: i32, date: &str) -> Result<(), String> {
        let budget =
            compute(ch, self.settings, self.catalog).budget.ok_or("this character is in play already")?;
        let c = &self.settings.creation;
        let mut new = ch.clone();
        if new.items("lifestyles", "lifestyle").next().is_none() {
            let street = self.catalog.by_name("lifestyles", "lifestyles", "Street");
            self.add_lifestyle(&mut new, street.ok_or("the game data has no lifestyles")?);
        }
        let (_, dice, each) = self.starting_lifestyle(&new).ok_or("there is no lifestyle")?;
        let money = Decimal::from(rolled.clamp(dice, dice * 6) * each);
        let karma = budget.karma.min(self.settings.karma("karmacarryover"));
        let nuyen = budget.nuyen.min(c.nuyen_kept) + money;
        new.root.set("created", "True");
        new.root.set("karma", 0);
        new.root.set("nuyen", 0);
        if karma != 0 {
            let undo = Undo::new("ManualAdd", "");
            // A gamemaster may let a character start in debt.
            if new.record(Currency::Karma, karma.into(), "Starting Karma", date, undo.clone()).is_err() {
                new.record(Currency::Karma, (-karma).into(), "Starting Karma", date, undo)?;
                let last = new.root.child_mut("expenses").and_then(|l| l.children_mut().last());
                last.expect("just added").set("amount", karma);
                new.set_balance(Currency::Karma, karma.into());
            }
        }
        if nuyen > Decimal::ZERO {
            new.record(Currency::Nuyen, nuyen, "Starting Nuyen", date, Undo::new("ManualAdd", ""))?;
        } else {
            new.set_balance(Currency::Nuyen, nuyen);
        }
        self.second_form(&mut new);
        *ch = new;
        Ok(())
    }

    /// In play, a shapeshifter has attributes for the metahuman form too.
    fn second_form(&self, ch: &mut Character) {
        if ch.root.text("metatypecategory") != "Shapeshifter" {
            return;
        }
        let kind = self.catalog.by_id("metatypes", "metatypes", ch.root.text("metatypeid"));
        let id = ch.root.text("metavariantid");
        let forms = kind.and_then(|k| k.child("metavariants")).into_iter().flat_map(Element::children);
        let Some(form) = forms.into_iter().find(|v| v.text("id") == id) else { return };
        let list = ch.root.child_or_add("attributes");
        let mut more: Vec<Element> =
            list.children().filter(|a| a.text("metatypecategory") == "Standard").cloned().collect();
        for a in &mut more {
            let key = a.text("name").to_lowercase();
            for (field, what) in [("metatypemin", "min"), ("metatypemax", "max"), ("metatypeaugmax", "aug")] {
                a.set(field, form.int(&format!("{key}{what}")));
            }
            a.set("metatypecategory", "Shapeshifter");
        }
        more.into_iter().for_each(|a| list.push(a));
    }
}

fn part_mut<'c>(ch: &'c mut Character, part: &Part) -> Option<&'c mut Element> {
    match part {
        Part::Attribute(n) => {
            let list = ch.root.child_mut("attributes")?;
            list.children_mut().find(|e| e.text("name") == n)
        }
        Part::Skill(g) => skills(ch).find(|e| e.text("guid") == g),
        Part::SkillGroup(g) => groups(ch).find(|e| e.text("id") == g),
    }
}

/// The points and the karma levels in something.
pub fn invested(ch: &Character, part: &Part) -> Option<(i32, i32)> {
    let lists = |names: &'static [&'static str]| {
        let all = ch.root.child("newskills").into_iter().flat_map(Element::children);
        all.filter(|l| names.contains(&&*l.name)).flat_map(Element::children)
    };
    let e = match part {
        Part::Attribute(n) => ch.items("attributes", "attribute").find(|e| e.text("name") == n),
        Part::Skill(g) => lists(&["skills", "knoskills"]).find(|e| e.text("guid") == g),
        Part::SkillGroup(g) => lists(&["groups"]).find(|e| e.text("id") == g),
    }?;
    Some((e.int("base"), e.int("karma")))
}

/// What the settings say about how characters are made.
pub fn method_name(method: &str) -> &'static str {
    match method {
        "Priority" => "Priority",
        "SumtoTen" => "Sum to Ten",
        "LifeModule" => "Life Modules",
        _ => "Point Buy",
    }
}
