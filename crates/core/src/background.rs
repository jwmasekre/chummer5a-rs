//! Who a character knows, where they live, what they believe and how they
//! fight: contacts, lifestyles, traditions and martial arts.

use rust_decimal::Decimal;

use crate::bonus::{create, Made, Source};
use crate::character::{Character, Currency, Undo};
use crate::dom::Element;
use crate::engine::{compute, Engine, Sheet};
use crate::shop::{forget, Rules};
use crate::traits::{contact, drop_from, new, NO_ID};

/// The words of a contact, and the switches.
pub const CONTACT_WORDS: [&str; 10] = [
    "name",
    "role",
    "location",
    "metatype",
    "gender",
    "age",
    "preferredpayment",
    "hobbiesvice",
    "personallife",
    "notes",
];
const CONTACT_FLAGS: [&str; 4] = ["group", "family", "blackmail", "free"];

const LIFESTYLE: &str = "sourceid<id guid! name! cost dice lp=0 baselifestyle<name multiplier months!1 roommates!0 \
    percentage!100 area!0 comforts!0 security!0 basearea!0 basecomforts!0 basesecurity!0 maxarea!0 maxcomforts!0 \
    maxsecurity!0 costforearea=0 costforcomforts=0 costforsecurity=0 allowbonuslp=False bonuslp!0 source page \
    trustfund!False splitcostwithroommates!False type!Standard increment! city! district! borough! \
    @lifestylequalities notes! notesColor!Chocolate sortorder!0";

const TRADITION: &str =
    "sourceid<id guid! traditiontype! name extra! spiritform=Materialization drain source page";

const MARTIAL_ART: &str =
    "name sourceid<id guid! source page cost=7 isquality!False @martialarttechniques notes! \
    notesColor!Chocolate";

const TECHNIQUE: &str = "sourceid<id guid! name notes! notesColor!Chocolate source page";

/// The spirits of a tradition, by what they are good for.
pub const SPIRITS: [&str; 5] =
    ["spiritcombat", "spiritdetection", "spirithealth", "spiritillusion", "spiritmanipulation"];

fn item_mut<'c>(ch: &'c mut Character, list: &str, guid: &str) -> Result<&'c mut Element, String> {
    let all = ch.root.child_mut(list).into_iter().flat_map(Element::children_mut);
    all.into_iter().find(|e| e.text("guid") == guid).ok_or_else(|| "it is gone already".to_string())
}

impl Rules<'_> {
    // ---- contacts ----

    /// Adds a contact and returns its guid.
    pub fn add_contact(&self, ch: &mut Character) -> String {
        let mut e = contact();
        e.set("connection", 1);
        e.set("loyalty", 1);
        e.set("type", "Contact");
        let guid = e.text("guid").to_string();
        ch.root.child_or_add("contacts").push(e);
        guid
    }

    /// Changes one field of a contact.
    pub fn set_contact(
        &self,
        ch: &mut Character,
        guid: &str,
        field: &str,
        value: &str,
    ) -> Result<(), String> {
        let (created, friends) =
            (ch.created(), Engine::new(ch, self.settings, self.catalog).has("FriendsInHighPlaces", ""));
        let e = item_mut(ch, "contacts", guid)?;
        match field {
            f if CONTACT_WORDS.contains(&f) => e.set(field, value),
            f if CONTACT_FLAGS.contains(&f) => e.set(field, if value == "True" { "True" } else { "False" }),
            "connection" | "loyalty" => {
                let max = match field {
                    "loyalty" => 6,
                    _ if created || friends => 12,
                    _ => 6,
                };
                let n: i32 = value.parse().map_err(|_| "this has to be a number")?;
                if !(1..=max).contains(&n) && !self.lenient {
                    return Err(format!("{field} goes from 1 to {max}"));
                }
                e.set(field, n);
            }
            _ => return Err(format!("contacts have no {field}")),
        }
        Ok(())
    }

    pub fn drop_contact(&self, ch: &mut Character, guid: &str) -> Result<(), String> {
        let all = ch.items("improvements", "improvement");
        if all
            .into_iter()
            .any(|i| i.text("improvementttype") == "AddContact" && i.text("improvedname") == guid)
        {
            return Err("this contact comes with something else and goes with it".into());
        }
        drop_from(ch, "contacts", guid);
        Ok(())
    }

    // ---- lifestyles ----

    /// Moves in somewhere. In play the months are paid one by one with
    /// [`Rules::pay_rent`].
    pub fn add_lifestyle(&self, ch: &mut Character, data: &Element) -> String {
        let mut e = new("lifestyle", data, LIFESTYLE);
        let name = data.text("name");
        for (list, field) in [("neighborhoods", "area"), ("comforts", "comforts"), ("securities", "security")]
        {
            if let Some(d) = self.catalog.by_name("lifestyles", list, name) {
                e.set(&format!("base{field}"), d.int("minimum"));
                e.set(&format!("max{field}"), d.int("limit"));
            }
        }
        let every = match data.text("increment") {
            "day" => "Day",
            "week" => "Week",
            _ => "Month",
        };
        e.set("increment", every);
        if ch.created() {
            e.set("months", 0);
        }
        let guid = e.text("guid").to_string();
        ch.root.child_or_add("lifestyles").push(e);
        guid
    }

    /// The price of one more month (or week, or day).
    pub fn rent(&self, ch: &Character, sheet: &Sheet, guid: &str) -> Decimal {
        let l = ch.items("lifestyles", "lifestyle").find(|l| l.text("guid") == guid);
        let e = Engine::new(ch, self.settings, self.catalog);
        l.map_or(Decimal::ZERO, |l| e.lifestyle_month(l, sheet, true)).round_dp(2).normalize()
    }

    /// Pays for one more month.
    pub fn pay_rent(&self, ch: &mut Character, guid: &str, date: &str) -> Result<Decimal, String> {
        let cost = self.rent(ch, &compute(ch, self.settings, self.catalog), guid);
        let mut new = ch.clone();
        let e = item_mut(&mut new, "lifestyles", guid)?;
        e.set("months", e.int("months") + 1);
        let name =
            [e.text("name"), e.text("baselifestyle")].into_iter().find(|n| !n.is_empty()).unwrap_or("");
        let what = format!("Paid for Lifestyle {name}");
        if !cost.is_zero() {
            let undo = Undo::new("IncreaseLifestyle", guid);
            new.charge(Currency::Nuyen, -cost, &what, date, undo)
                .map_err(|_| format!("this costs {cost}¥, which is more than there is"))?;
        }
        *ch = new;
        Ok(cost)
    }

    /// One month is over, or was not paid for after all.
    pub fn use_month(&self, ch: &mut Character, guid: &str) -> Result<(), String> {
        let e = item_mut(ch, "lifestyles", guid)?;
        let months = e.int("months");
        if months < 1 {
            return Err("nothing is paid for".into());
        }
        e.set("months", months - 1);
        Ok(())
    }

    pub fn name_lifestyle(&self, ch: &mut Character, guid: &str, name: &str) -> Result<(), String> {
        item_mut(ch, "lifestyles", guid).map(|e| e.set("name", name))
    }

    pub fn drop_lifestyle(&self, ch: &mut Character, guid: &str) {
        drop_from(ch, "lifestyles", guid);
    }

    // ---- traditions ----

    /// Chooses a tradition, or a stream for technomancers.
    pub fn set_tradition(
        &self,
        ch: &mut Character,
        data: &Element,
        resonance: bool,
    ) -> Result<Vec<String>, String> {
        let flag = if resonance { "resenabled" } else { "magenabled" };
        if !ch.root.flag(flag) {
            let who = if resonance { "technomancers have a stream" } else { "the awakened have a tradition" };
            return Err(format!("only {who}"));
        }
        let problems = self.problems(ch, data, None, "");
        if !problems.is_empty() && !self.lenient {
            return Err(problems.join(". "));
        }
        let mut e = new("tradition", data, TRADITION);
        e.set("traditiontype", if resonance { "RES" } else { "MAG" });
        let spirits = data.child("spirits");
        for s in SPIRITS {
            e.set(s, spirits.map_or("", |l| l.text(s)));
        }
        let to = e.child_or_add("spirits");
        spirits.into_iter().flat_map(|l| l.named("spirit")).for_each(|s| to.push(s.clone()));
        match data.child("bonus") {
            Some(b) => e.push(b.clone()),
            None => e.set("bonus", ""),
        }
        let mut new = ch.clone();
        let old = ch.root.child("tradition").map_or("", |t| t.text("guid")).to_string();
        if !old.is_empty() && old != NO_ID {
            forget(&mut new, &old, "");
        }
        let mut missing = Vec::new();
        if let Some(b) = data.child("bonus") {
            let sheet = compute(&new, self.settings, self.catalog);
            let from = Source {
                kind: "Tradition",
                name: e.text("guid"),
                label: data.text("name"),
                rating: 1,
                choice: "",
            };
            let mut made = create(self.context(&new, &sheet), b, &from);
            missing = std::mem::take(&mut made.missing);
            made.apply(&mut new);
        }
        // Chummer writes it right after the attributes.
        match new.root.child_mut("tradition") {
            Some(t) => *t = e,
            None => {
                let at =
                    new.root.nodes.iter().position(
                        |n| matches!(n, crate::dom::Node::Element(e) if e.name == "physicalcmfilled"),
                    );
                let at = at.unwrap_or(new.root.nodes.len());
                new.root.nodes.insert(at, crate::dom::Node::Element(e));
            }
        }
        *ch = new;
        Ok(missing)
    }

    /// Changes a tradition of one's own: `name`, `drain` or a spirit.
    pub fn shape_tradition(&self, ch: &mut Character, field: &str, value: &str) -> Result<(), String> {
        let t = ch.root.child_mut("tradition").ok_or("choose a tradition first")?;
        if field != "name" && field != "drain" && !SPIRITS.contains(&field) {
            return Err(format!("a tradition has no {field}"));
        }
        t.set(field, value);
        Ok(())
    }

    // ---- martial arts ----

    /// The karma for a style, or for one more technique of one.
    pub fn martial_art_cost(&self, ch: &Character, data: &Element, into: &str) -> i32 {
        if data.name == "martialart" {
            return if data.text("cost").is_empty() { 7 } else { data.int("cost") };
        }
        let art = ch.items("martialarts", "martialart").find(|a| a.text("guid") == into);
        let known = art.and_then(|a| a.child("martialarttechniques")).map_or(0, |t| t.children().count());
        if known > 0 {
            self.settings.karma("karmatechnique")
        } else {
            0
        }
    }

    /// Learns a style.
    pub fn add_martial_art(
        &self,
        ch: &mut Character,
        data: &Element,
        date: &str,
    ) -> Result<Vec<String>, String> {
        let name = data.text("name");
        let mut problems = self.problems(ch, data, None, "");
        if ch.items("martialarts", "martialart").any(|a| a.text("name") == name) {
            problems.push(format!("{name} is there already"));
        }
        if data.child("isquality").is_some() {
            problems.push(format!("{name} comes with a quality"));
        }
        if !problems.is_empty() && !self.lenient {
            return Err(problems.join(". "));
        }
        let e = new("martialart", data, MARTIAL_ART);
        self.practice(ch, data, e, "MartialArt", None, ("AddMartialArt", "Learned Martial Art"), date)
    }

    /// The techniques a style has that are not known yet.
    pub fn techniques(&self, ch: &Character, art: &Element) -> Vec<&Element> {
        let data = self.catalog.by_id("martialarts", "martialarts", art.text("sourceid"));
        let data = data.or_else(|| self.catalog.by_name("martialarts", "martialarts", art.text("name")));
        let Some(data) = data else { return Vec::new() };
        let all = data.child("alltechniques").is_some();
        let offered = |t: &&Element| {
            all || data
                .child("techniques")
                .is_some_and(|l| l.children().any(|o| o.text("name") == t.text("name")))
        };
        let known = |t: &&Element| {
            let there = art.child("martialarttechniques");
            there.is_some_and(|l| l.children().any(|k| k.text("name") == t.text("name")))
        };
        let list = self.catalog.list("martialarts", "techniques");
        list.filter(|t| offered(t) && !known(t) && self.problems(ch, t, None, "").is_empty()).collect()
    }

    /// Learns a technique of a style that is known.
    pub fn add_technique(
        &self,
        ch: &mut Character,
        art: &str,
        data: &Element,
        date: &str,
    ) -> Result<Vec<String>, String> {
        let there = ch.items("martialarts", "martialart").find(|a| a.text("guid") == art);
        let there = there.ok_or("it is gone already")?;
        let name = data.text("name");
        if !self.techniques(ch, there).iter().any(|t| t.text("name") == name) && !self.lenient {
            return Err(format!("{} does not teach {name}", there.text("name")));
        }
        let e = new("martialarttechnique", data, TECHNIQUE);
        let how = ("AddMartialArtTechnique", "Learned Technique");
        self.practice(ch, data, e, "MartialArtTechnique", Some(art), how, date)
    }

    #[allow(clippy::too_many_arguments)]
    fn practice(
        &self,
        ch: &mut Character,
        data: &Element,
        e: Element,
        kind: &str,
        into: Option<&str>,
        (undo, what): (&'static str, &str),
        date: &str,
    ) -> Result<Vec<String>, String> {
        let cost = self.martial_art_cost(ch, data, into.unwrap_or(""));
        let guid = e.text("guid").to_string();
        let mut new = ch.clone();
        let mut made = Made::default();
        if let Some(b) = data.child("bonus") {
            let sheet = compute(ch, self.settings, self.catalog);
            let from = Source { kind, name: &guid, label: data.text("name"), rating: 1, choice: "" };
            made = create(self.context(ch, &sheet), b, &from);
        }
        match into {
            None => new.root.child_or_add("martialarts").push(e),
            Some(art) => {
                item_mut(&mut new, "martialarts", art)?.child_or_add("martialarttechniques").push(e);
            }
        }
        let missing = std::mem::take(&mut made.missing);
        made.apply(&mut new);
        if cost > 0 {
            let there = ch.balance(Currency::Karma);
            let reason = format!("{what} {}", data.text("name"));
            new.charge(Currency::Karma, -Decimal::from(cost), &reason, date, Undo::new(undo, &guid))
                .map_err(|_| format!("this costs {cost} karma, and there are {}", there.normalize()))?;
        }
        *ch = new;
        Ok(missing)
    }

    /// Forgets a style with its techniques, or one technique.
    pub fn drop_martial_art(&self, ch: &mut Character, guid: &str) -> Result<(), String> {
        let all = ch.items("martialarts", "martialart");
        let mut inner = Vec::new();
        let mut art = None;
        for a in all {
            let known = a.child("martialarttechniques").into_iter().flat_map(Element::children);
            if a.text("guid") == guid {
                if a.flag("isquality") {
                    return Err(format!("{} comes with a quality and goes with it", a.text("name")));
                }
                inner.extend(known.map(|t| t.text("guid").to_string()));
            } else if known.into_iter().any(|t| t.text("guid") == guid) {
                art = Some(a.text("guid").to_string());
            }
        }
        inner.iter().for_each(|g| forget(ch, g, ""));
        forget(ch, guid, "");
        match art {
            Some(a) => {
                let list = item_mut(ch, "martialarts", &a)?.child_or_add("martialarttechniques");
                list.nodes.retain(|n| !matches!(n, crate::dom::Node::Element(e) if e.text("guid") == guid));
            }
            None => drop_from(ch, "martialarts", guid),
        }
        Ok(())
    }

    /// Takes back what an entry in the ledger paid for.
    pub(crate) fn take_back_background(
        &self,
        ch: &mut Character,
        kind: &str,
        object: &str,
    ) -> Option<Result<(), String>> {
        Some(match kind {
            "AddMartialArt" | "AddMartialArtTechnique" => self.drop_martial_art(ch, object),
            "IncreaseLifestyle" => self.use_month(ch, object),
            _ => return None,
        })
    }
}
