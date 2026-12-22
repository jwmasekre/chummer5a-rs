//! Buying, selling, wearing and taking back.

use rust_decimal::Decimal;

use crate::bonus::{self, Context, Made, Source};
use crate::catalog::Catalog;
use crate::character::{Character, Currency, Undo};
use crate::dom::{Element, Node};
use crate::engine::{compute, Sheet};
use crate::essence;
use crate::items::{self, inside, Builder, Kind, Make, Prices};
use crate::num::round_away;
use crate::requirements::Asker;
use crate::settings::Settings;
use crate::vehicles;

/// The rules a change to a character follows.
#[derive(Clone, Copy)]
pub struct Rules<'a> {
    pub settings: &'a Settings,
    pub catalog: &'a Catalog,
    /// The gamemaster allows what the books do not: requirements that are
    /// not met become warnings.
    pub lenient: bool,
}

/// What to buy.
#[derive(Debug, Clone)]
pub struct Order<'a> {
    pub kind: Kind,
    /// The entry in the game data.
    pub data: &'a Element,
    pub make: Make<'a>,
    /// The guid of the item it goes into, or "".
    pub into: &'a str,
    /// Percent on top of the list price (or off it).
    pub markup: Decimal,
    /// Black market pipeline: 10% off.
    pub discount: bool,
    /// Costs nothing: found, given or stolen.
    pub free: bool,
    /// Add to a pile of the same thing, if there is one.
    pub stack: bool,
}

/// What a purchase did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Receipt {
    pub guid: String,
    pub cost: Decimal,
    /// Effects this program does not apply.
    pub missing: Vec<String>,
    /// Things that are against the rules but were done anyway.
    pub warnings: Vec<String>,
}

type Fail = String;

impl<'a> Rules<'a> {
    pub fn new(settings: &'a Settings, catalog: &'a Catalog) -> Rules<'a> {
        Rules { settings, catalog, lenient: false }
    }

    /// Why this character may not have something: empty if it may. `into` is
    /// the item it goes into.
    pub fn problems(
        &self,
        ch: &Character,
        data: &Element,
        into: Option<&Element>,
        side: &str,
    ) -> Vec<String> {
        let mut out = self.unmet(ch, data, into, side);
        if !self.settings.has_book_of(data) && !ch.root.flag("ignorerules") {
            let code = data.text("source");
            let book = self.catalog.list("books", "books").find(|b| b.text("code") == code);
            let book = book.map_or(code, |b| b.text("name"));
            out.push(format!("It is from {book}, which these rules do not use"));
        }
        out
    }

    /// The same, whatever book it is from.
    pub(crate) fn unmet(
        &self,
        ch: &Character,
        data: &Element,
        into: Option<&Element>,
        side: &str,
    ) -> Vec<String> {
        let sided = data.child("selectside").is_some();
        let side = match into.map_or("", |i| i.text("location")) {
            _ if !sided => "",
            "" => side,
            s => s,
        };
        let path = into.and_then(|i| items::find(ch, i.text("guid")));
        let around = path.and_then(|p| items::chain(ch, &p).first().copied()).filter(|t| t.name == "vehicle");
        Asker { ch, settings: self.settings, catalog: self.catalog, into, around, side }.problems(data)
    }

    fn sheet(&self, ch: &Character) -> Sheet {
        compute(ch, self.settings, self.catalog)
    }

    /// The price of an item with everything in it.
    pub fn price(&self, ch: &Character, sheet: &Sheet, guid: &str) -> Option<Decimal> {
        let path = items::find(ch, guid)?;
        let mut chain = items::chain(ch, &path);
        let item = chain.pop()?;
        chain.reverse();
        let ctx = Context { ch, sheet, catalog: self.catalog };
        Some(Prices { ctx, geneware: sheet.geneware_cost }.total(item, &chain))
    }

    /// The price of the outermost item around this one.
    fn whole_price(&self, ch: &Character, sheet: &Sheet, guid: &str) -> Option<Decimal> {
        let path = items::find(ch, guid)?;
        let top = items::chain(ch, &path).first()?.text("guid").to_string();
        self.price(ch, sheet, &top)
    }

    /// Buys something. On failure the character stays as it was.
    pub fn buy(&self, ch: &mut Character, order: &Order, date: &str) -> Result<Receipt, Fail> {
        let mut new = ch.clone();
        let sheet = self.sheet(ch);
        let (kind, name) = (order.kind, order.data.text("name"));
        let into = match order.into {
            "" => None,
            guid => Some(items::find(ch, guid).ok_or("what it should go into is gone")?),
        };
        let chain = into.as_ref().map(|p| items::chain(ch, p)).unwrap_or_default();
        let parent = chain.last().copied();
        let list = match parent {
            None => kind.section().ok_or("this has to go into something")?,
            Some(p) => {
                inner_list(p, kind).ok_or_else(|| format!("{name} does not go into {}", p.text("name")))?
            }
        };

        let vehicle = chain.first().copied().filter(|v| v.name == "vehicle");
        let mut problems = self.problems(ch, order.data, parent, order.make.side);
        if let Some(p) = parent.filter(|p| kind == Kind::Weapon && p.name != "weapon") {
            problems.extend(mount_problem(p, order.data));
        }
        if !problems.is_empty() && !self.lenient {
            return Err(problems.join(". "));
        }

        let ctx = Context { ch, sheet: &sheet, catalog: self.catalog };
        let mut b = Builder::new(ctx);
        // What is in a vehicle does nothing for its owner.
        let worn = vehicle.is_none();
        let make = Make { improve: order.make.improve && worn, ..order.make.clone() };
        let mut item = b.build(kind, order.data, &make, parent);
        if kind.is_ware() && item.text("forcegrade") != "None" {
            let (add, times) = essence::discount_now(ch, self.settings, self.catalog, kind == Kind::Bioware);
            item.set("extraessadditivemultiplier", add.normalize());
            item.set("extraessmultiplicativemultiplier", times.normalize());
        }
        if order.discount {
            item.set("discountedcost", "True");
        }
        if order.free {
            // Worth nothing, so that it cannot be sold at full price either.
            item.set("cost", 0);
        }
        let mut receipt =
            Receipt { guid: item.text("guid").into(), warnings: problems, ..Receipt::default() };
        let essence_cost = (kind.is_ware() && worn && (parent.is_none() || item.flag("addtoparentess")))
            .then(|| essence::of_ware(ch, self.settings, self.catalog, &item));

        let before = match parent {
            Some(p) => self.whole_price(ch, &sheet, p.text("guid")).unwrap_or_default(),
            None => Decimal::ZERO,
        };
        let pile = (order.stack && kind == Kind::Gear && parent.is_none()).then(|| same(ch, &item)).flatten();
        let mut cost;
        if let Some(pile) = pile {
            // More of the same: its bonuses are there already.
            let old = self.price(ch, &sheet, &pile).unwrap_or_default();
            let path = items::find(&new, &pile).expect("just found");
            let e = items::at_mut(&mut new, &path).expect("just found");
            e.set("qty", (e.dec("qty") + order.make.qty).normalize());
            cost = self.price(&new, &sheet, &pile).unwrap_or_default() - old;
            receipt.guid = pile;
        } else {
            receipt.missing = std::mem::take(&mut b.made.missing);
            let (made, weapons) = (std::mem::take(&mut b.made), std::mem::take(&mut b.weapons));
            let vehicles = std::mem::take(&mut b.vehicles);
            drop(b);
            match &into {
                None => new.root.child_or_add(list).push(item),
                Some(path) => {
                    items::at_mut(&mut new, path).expect("just found").child_or_add(list).push(item)
                }
            }
            made.apply(&mut new);
            let owner = match &into {
                Some(path) if vehicle.is_some() => items::at_mut(&mut new, &path[..2]).expect("just found"),
                _ => &mut new.root,
            };
            weapons.into_iter().for_each(|w| owner.child_or_add("weapons").push(w));
            vehicles.into_iter().for_each(|v| new.root.child_or_add("vehicles").push(v));
            cost = self.whole_price(&new, &sheet, &receipt.guid).unwrap_or_default() - before;
            if parent.is_some() {
                self.check_capacity(ch, &new, &sheet, order.into, &mut receipt.warnings);
                self.check_slots(
                    ch,
                    &new,
                    &sheet,
                    vehicle.map_or("", |v| v.text("guid")),
                    &mut receipt.warnings,
                );
            }
        }
        if order.free {
            cost = Decimal::ZERO;
        }
        cost *= Decimal::ONE + order.markup / Decimal::ONE_HUNDRED;
        let ware = kind.is_ware().then_some((kind, order.make.grade));
        let prices =
            Prices { ctx: Context { ch, sheet: &sheet, catalog: self.catalog }, geneware: Decimal::ONE };
        // Only the letter matters here, not the number.
        match prices.availability(order.data.text("avail"), (order.make.rating, Decimal::ONE), ware).1 {
            "R" => cost *= Decimal::from(self.settings.restricted_cost),
            "F" => cost *= Decimal::from(self.settings.forbidden_cost),
            _ => {}
        }
        cost = cost.normalize();

        if !cost.is_zero() {
            let undo = Undo {
                qty: if kind == Kind::Gear { order.make.qty } else { Decimal::ZERO },
                ..Undo::new(undo_kind(kind, parent, vehicle.is_some()), &receipt.guid)
            };
            let what = match parent {
                _ if vehicle.is_some() => vehicle_noun(kind, parent),
                Some(p) if kind == Kind::Gear && p.name != "gear" => format!("{} Gear", noun(p)),
                _ => kind.label().to_string(),
            };
            new.charge(Currency::Nuyen, -cost, &format!("Purchased {what} {name}"), date, undo)
                .map_err(|_| format!("{name} costs {cost}¥, which is more than there is"))?;
        }
        receipt.cost = cost;

        if let Some(ess) = essence_cost {
            essence::change_hole(&mut new, -round_away(ess * Decimal::ONE_HUNDRED), || None);
        }
        // Switches the wireless bonus on for ware that starts that way.
        if kind.is_ware() && worn {
            for guid in guids(&new, &receipt.guid) {
                self.apply_wireless(&mut new, &guid, &mut receipt.missing);
            }
        }
        self.keep_sensors(&mut new, &receipt.guid);
        self.settle(&mut new, &receipt.guid, kind.is_ware() && worn);
        if kind.is_ware() && worn && self.sheet(&new).essence < Decimal::ZERO {
            return Err(format!("{name} costs more essence than there is left"));
        }
        self.keep_powers(ch, &mut new, &mut receipt.missing);
        *ch = new;
        Ok(receipt)
    }

    fn check_capacity(
        &self,
        old: &Character,
        new: &Character,
        sheet: &Sheet,
        guid: &str,
        warnings: &mut Vec<String>,
    ) {
        if !self.settings.enforce_capacity {
            return;
        }
        let at = |ch: &Character| {
            let path = items::find(ch, guid)?;
            let e = *items::chain(ch, &path).last()?;
            let ctx = Context { ch, sheet, catalog: self.catalog };
            let (holds, used) = Prices { ctx, geneware: Decimal::ONE }.capacity(e)?;
            Some((e.text("name").to_string(), holds, used))
        };
        if let Some((name, holds, used)) = at(new) {
            let more = at(old).is_none_or(|(_, _, before)| used > before);
            if used > holds && more {
                warnings.push(format!(
                    "{name} holds {}, and this would fill {}",
                    holds.normalize(),
                    used.normalize()
                ));
            }
        }
    }

    fn check_slots(
        &self,
        old: &Character,
        new: &Character,
        sheet: &Sheet,
        guid: &str,
        warnings: &mut Vec<String>,
    ) {
        let at = |ch: &Character| {
            let v = ch.items("vehicles", "vehicle").find(|v| v.text("guid") == guid && !guid.is_empty());
            v.map(|v| vehicles::slots(Context { ch, sheet, catalog: self.catalog }, v)).unwrap_or_default()
        };
        for (before, (what, used, there)) in at(old).into_iter().zip(at(new)) {
            if used > there && used > before.1 {
                warnings.push(format!("{what}: there are {there} slots, and this would take {used}"));
            }
        }
    }

    /// Takes an item away for good, with everything in it and everything
    /// that came with it.
    pub fn remove(&self, ch: &mut Character, guid: &str) -> Result<(), Fail> {
        let old = ch.clone();
        self.take_out(ch, guid, true)?;
        self.keep_powers(&old, ch, &mut Vec::new());
        Ok(())
    }

    /// Sells an item for a share (in percent) of what it is worth.
    pub fn sell(
        &self,
        ch: &mut Character,
        guid: &str,
        percent: Decimal,
        date: &str,
    ) -> Result<Decimal, Fail> {
        let mut new = ch.clone();
        let (what, worth) = self.take_out(&mut new, guid, true)?;
        let got = (worth * percent / Decimal::ONE_HUNDRED).normalize();
        if got > Decimal::ZERO && new.created() {
            let undo = Undo::new("ManualAdd", "");
            new.record(Currency::Nuyen, got, &format!("Sold {what}"), date, undo)?;
        }
        self.keep_powers(ch, &mut new, &mut Vec::new());
        *ch = new;
        Ok(got)
    }

    /// Removes an item; says what it was and what it was worth.
    fn take_out(&self, ch: &mut Character, guid: &str, leaves_hole: bool) -> Result<(String, Decimal), Fail> {
        let path = items::find(ch, guid).ok_or("it is gone already")?;
        let chain = items::chain(ch, &path);
        let item = *chain.last().expect("the item itself");
        let name = item.text("name").to_string();
        let parent = chain.len().checked_sub(2).map(|i| chain[i]);
        let built_in = !item.text("parentid").is_empty() && items::find(ch, item.text("parentid")).is_some();
        if built_in || item.flag("included") {
            return Err(format!("{name} is part of something else and cannot be removed on its own"));
        }
        if let Some(p) = parent.filter(|_| item.name == "cyberware" && item.text("capacity") == "[*]") {
            return Err(format!("{name} cannot be removed from {}", p.text("name")));
        }
        let kind = Kind::of(item).expect("found as an item");
        let in_vehicle = chain[0].name == "vehicle" && parent.is_some();
        let what = match parent {
            _ if in_vehicle => format!("{} {name}", vehicle_noun(kind, parent)),
            Some(p) if kind == Kind::Gear && p.name != "gear" => format!("{} Gear {name}", noun(p)),
            _ => format!("{} {name}", kind.label()),
        };
        let counts = kind.is_ware() && !in_vehicle && (parent.is_none() || item.flag("addtoparentess"));
        let ess =
            if counts { essence::of_ware(ch, self.settings, self.catalog, item) } else { Default::default() };
        let is_hole = [essence::HOLE, essence::ANTI_HOLE].contains(&item.text("sourceid"));
        let top = chain[0].text("guid").to_string();
        let sensors = vehicles::changes_sensors(item);
        let inner = parent.is_some();

        let sheet = self.sheet(ch);
        let mut worth = self.whole_price(ch, &sheet, guid).unwrap_or_default();

        // Ware on a modular mount is taken off first, not thrown away.
        let mut gone = guids(ch, guid);
        let mut loose = Vec::new();
        if kind.is_ware() {
            unmount(items::at_mut(ch, &path).expect("just found"), &mut loose);
            for l in &loose {
                worth -= self.price(ch, &sheet, l.text("guid")).unwrap_or_default();
                let kept = tree(l);
                gone.retain(|g| !kept.contains(g));
            }
        }
        let (last, way) = path.split_last().expect("never empty");
        items::at_mut(ch, way).expect("just found").nodes.remove(*last);
        if inner {
            worth -= self.price(ch, &sheet, &top).unwrap_or_default();
        }

        if sensors {
            vehicles::keep_sensors(ch, self.settings.vehicles, &top);
        }
        crate::weapons::clear_clips(ch, &gone);

        // Weapons and vehicles that came with it, and theirs in turn.
        loop {
            let came = |e: &Element| gone.iter().any(|g| g == e.text("parentid"));
            let more: Vec<Element> = ["weapons", "vehicles"]
                .iter()
                .filter_map(|l| ch.root.child(l))
                .flat_map(Element::children)
                .filter(|e| came(e))
                .cloned()
                .collect();
            if more.is_empty() {
                break;
            }
            for e in more {
                gone.extend(tree(&e));
                worth += self.price(ch, &sheet, e.text("guid")).unwrap_or_default();
                for l in ["weapons", "vehicles"] {
                    if let Some(l) = ch.root.child_mut(l) {
                        l.nodes
                            .retain(|n| !matches!(n, Node::Element(x) if x.text("guid") == e.text("guid")));
                    }
                }
            }
        }
        if let Some(l) = ch.root.child_mut("foci") {
            l.nodes.retain(|n| !matches!(n, Node::Element(f) if gone.iter().any(|g| g == f.text("gearid"))));
        }
        for g in &gone {
            forget(ch, g, "");
            forget(ch, g, "Wireless");
            forget(ch, g, "Pair");
            forget(ch, g, "WirelessPair");
        }
        for l in loose {
            let guid = l.text("guid").to_string();
            ch.root.child_or_add("cyberwares").push(l);
            sync(ch, &guid);
        }
        if leaves_hole && !is_hole && !in_vehicle && ch.created() {
            let hundredths = round_away(ess * Decimal::ONE_HUNDRED);
            essence::change_hole(ch, hundredths, || {
                let data = self.catalog.by_id("cyberware", "cyberwares", essence::HOLE)?;
                let empty = Character::parse("<character/>").expect("valid");
                let sheet = Sheet::default();
                let mut b = Builder::new(Context { ch: &empty, sheet: &sheet, catalog: self.catalog });
                Some(b.build(Kind::Cyberware, data, &Make { grade: "None", ..Make::default() }, None))
            });
        }
        self.settle(ch, "", kind.is_ware());
        Ok((what, worth))
    }

    /// Puts something on or takes it off. What is worn counts.
    pub fn set_equipped(&self, ch: &mut Character, guid: &str, on: bool) {
        let Some(path) = items::find(ch, guid) else {
            return;
        };
        let old = ch.clone();
        let e = items::at_mut(ch, &path).expect("just found");
        e.set("equipped", if on { "True" } else { "False" });
        self.keep_sensors(ch, guid);
        sync(ch, guid);
        self.settle(ch, guid, false);
        self.keep_powers(&old, ch, &mut Vec::new());
    }

    /// Brings the sensors of a vehicle in line after one of its mods changed.
    fn keep_sensors(&self, ch: &mut Character, changed: &str) {
        let Some(path) = items::find(ch, changed) else { return };
        let chain = items::chain(ch, &path);
        if chain.last().is_some_and(|m| vehicles::changes_sensors(m)) {
            let vehicle = chain[0].text("guid").to_string();
            vehicles::keep_sensors(ch, self.settings.vehicles, &vehicle);
        }
    }

    /// Turns the wireless bonus on or off. Returns what of it is not applied.
    pub fn set_wireless(&self, ch: &mut Character, guid: &str, on: bool) -> Vec<String> {
        let mut missing = Vec::new();
        let Some(path) = items::find(ch, guid) else {
            return missing;
        };
        let e = items::at_mut(ch, &path).expect("just found");
        e.set("wirelesson", if on { "True" } else { "False" });
        self.apply_wireless(ch, guid, &mut missing);
        self.settle(ch, guid, true);
        missing
    }

    fn apply_wireless(&self, ch: &mut Character, guid: &str, missing: &mut Vec<String>) {
        forget(ch, guid, "Wireless");
        let made = {
            let Some(path) = items::find(ch, guid) else {
                return;
            };
            let chain = items::chain(ch, &path);
            let e = *chain.last().expect("the item itself");
            if !e.flag("wirelesson") || chain[0].name == "vehicle" {
                return;
            }
            match e.child("wirelessbonus") {
                Some(b) => self.bonus(ch, e, b, "Wireless"),
                None => return,
            }
        };
        missing.extend(made.missing.iter().cloned());
        made.apply(ch);
        sync(ch, guid);
    }

    fn bonus(&self, ch: &Character, e: &Element, bonus: &Element, suffix: &str) -> Made {
        let sheet = self.sheet(ch);
        let kind = Kind::of(e).expect("an item").source();
        let name = format!("{}{suffix}", e.text("guid"));
        let from = Source {
            kind,
            name: &name,
            label: e.text("name"),
            rating: e.int("rating"),
            choice: e.text("extra"),
        };
        bonus::create(Context { ch, sheet: &sheet, catalog: self.catalog }, bonus, &from)
    }

    /// Works out again what depends on the whole character: bonuses for pairs
    /// of ware, and what lost essence does to Magic and Resonance.
    pub fn refresh(&self, ch: &mut Character) {
        self.settle(ch, "", true);
    }

    /// Brings everything that depends on the whole character in line.
    fn settle(&self, ch: &mut Character, guid: &str, ware: bool) {
        if !guid.is_empty() {
            sync(ch, guid);
        }
        if ware {
            self.pair_up(ch, "pairbonus", "pairinclude", "Pair");
            self.pair_up(ch, "wirelesspairbonus", "wirelesspairinclude", "WirelessPair");
        }
        essence::refresh(ch, self.settings, self.catalog);
    }

    /// Ware with a bonus for having two: every second one gives it.
    fn pair_up(&self, ch: &mut Character, bonus: &str, include: &str, suffix: &str) {
        fn ware<'c>(e: &'c Element, out: &mut Vec<&'c Element>, loose: bool) {
            if e.name == "cyberware" && !(loose && !e.text("plugsintomodularmount").is_empty()) {
                out.push(e);
            }
            inside(e).for_each(|c| ware(c, out, false));
        }
        let mut all = Vec::new();
        ch.items("cyberwares", "cyberware").for_each(|e| ware(e, &mut all, true));
        let names = |e: &Element| -> Vec<String> {
            let l = e.child(include).into_iter().flat_map(|l| l.named("name"));
            let l: Vec<String> = l.map(|n| n.own_text().to_string()).collect();
            if l.is_empty() {
                vec![e.text("name").to_string()]
            } else {
                l
            }
        };
        let has = |g: &str| {
            let name = format!("{g}{suffix}");
            ch.items("improvements", "improvement").any(|i| i.text("sourcename") == name)
        };
        let on = |e: &Element| suffix == "Pair" || e.flag("wirelesson");
        let filled = |e: &&&Element| e.child(bonus).is_some_and(|b| b.children().next().is_some());
        let mut done: Vec<&str> = Vec::new();
        let (mut add, mut drop) = (Vec::new(), Vec::new());
        for first in all.iter().filter(filled) {
            if done.contains(&first.text("guid")) {
                continue;
            }
            let with = names(first);
            let set: Vec<&&Element> = all
                .iter()
                .filter(|e| {
                    with.iter().any(|n| n == e.text("name"))
                        && e.text("extra") == first.text("extra")
                        && on(e)
                })
                .collect();
            done.extend(set.iter().map(|e| e.text("guid")));
            done.push(first.text("guid"));
            // Left goes with right.
            let alone = with.iter().all(|n| n == first.text("name"));
            let pairs = if alone && !first.text("location").is_empty() {
                let left = set.iter().filter(|e| e.text("location") == first.text("location")).count();
                left.min(set.len() - left)
            } else {
                set.len() / 2
            };
            let (with_it, without): (Vec<&&Element>, Vec<&&Element>) =
                set.iter().copied().filter(|e| filled(e)).partition(|e| has(e.text("guid")));
            drop.extend(with_it.iter().skip(pairs).map(|e| e.text("guid").to_string()));
            let short = pairs.saturating_sub(with_it.len());
            // The newest one completes the pair.
            add.extend(without.iter().rev().take(short).map(|e| (**e).clone()));
            if !on(first) && has(first.text("guid")) {
                drop.push(first.text("guid").to_string());
            }
        }
        drop.iter().for_each(|g| forget(ch, g, suffix));
        for e in add {
            let b = e.child(bonus).expect("filtered above");
            self.bonus(ch, &e, b, suffix).apply(ch);
        }
    }

    /// Takes back an entry of the log: what was bought goes, what was paid
    /// comes back.
    pub fn undo(&self, ch: &mut Character, expense: &str) -> Result<(), Fail> {
        let mut new = ch.clone();
        let entry = ch
            .items("expenses", "expense")
            .find(|e| e.text("guid") == expense)
            .ok_or("it is gone already")?;
        let c = if entry.text("type") == "Karma" { Currency::Karma } else { Currency::Nuyen };
        let (amount, undo) = (entry.dec("amount"), entry.child("undo"));
        let object = undo.map_or("", |u| u.text("objectid"));
        let gone = "what it paid for is gone, or has changed since";
        let kind = undo.map_or("", |u| u.text(if c == Currency::Karma { "karmatype" } else { "nuyentype" }));
        match (c, kind) {
            (_, "" | "ManualAdd" | "ManualSubtract") => {}
            (_, "AddMartialArt" | "AddMartialArtTechnique" | "IncreaseLifestyle") => {
                self.take_back_background(&mut new, kind, object).expect("one of these")?
            }
            (Currency::Karma, _) => match self.take_back(&mut new, kind, undo.expect("it has a kind")) {
                Some(done) => done?,
                None => crate::advance::take_back(&mut new, kind, object).map_err(|_| gone)?,
            },
            (Currency::Nuyen, "ImproveInitiateGrade") => {
                return Err("this paid for a grade: take back the karma for it, and this goes too".into())
            }
            (Currency::Nuyen, k) if k.starts_with("Add") && k.ends_with("Gear") => {
                let path = items::find(ch, object).ok_or(gone)?;
                let e = items::at_mut(&mut new, &path).expect("just found");
                let left = e.dec("qty") - undo.map_or(Decimal::ONE, |u| u.dec("qty").max(Decimal::ONE));
                e.set("qty", left.normalize());
                if left < Decimal::ZERO {
                    return Err(gone.into());
                }
                if left.is_zero() {
                    self.take_out(&mut new, object, false)?;
                }
            }
            (
                Currency::Nuyen,
                "AddArmor"
                | "AddArmorMod"
                | "AddWeapon"
                | "AddWeaponAccessory"
                | "AddCyberware"
                | "AddVehicle"
                | "AddVehicleMod"
                | "AddVehicleWeapon"
                | "AddVehicleWeaponAccessory"
                | "AddVehicleWeaponMount"
                | "AddVehicleWeaponMountMod"
                | "AddVehicleModCyberware",
            ) => {
                items::find(ch, object).ok_or(gone)?;
                self.take_out(&mut new, object, false)?;
            }
            _ => return Err("this kind of entry cannot be taken back here yet".into()),
        }
        let after = new.balance(c) - amount;
        if after < Decimal::ZERO {
            return Err("it has been spent already".into());
        }
        new.set_balance(c, after);
        if let Some(l) = new.root.child_mut("expenses") {
            l.nodes.retain(|n| !matches!(n, Node::Element(e) if e.text("guid") == expense));
        }
        // Magic may have been bought or lost.
        essence::refresh(&mut new, self.settings, self.catalog);
        self.keep_powers(ch, &mut new, &mut Vec::new());
        *ch = new;
        Ok(())
    }
}

/// Which list of `parent` something goes into.
fn inner_list(parent: &Element, kind: Kind) -> Option<&'static str> {
    Some(match (parent.name.as_str(), kind) {
        ("gear", Kind::Gear) => "children",
        ("armor" | "armormod" | "accessory" | "cyberware", Kind::Gear) => "gears",
        ("armor", Kind::ArmorMod) => "armormods",
        ("weapon", Kind::Accessory) => "accessories",
        ("weapon", Kind::Weapon) => "underbarrel",
        ("cyberware", Kind::Cyberware | Kind::Bioware) => "children",
        ("vehicle", Kind::Gear) => "gears",
        ("vehicle", Kind::VehicleMod) => "mods",
        ("vehicle", Kind::WeaponMount) => "weaponmounts",
        ("weaponmount", Kind::MountMod) => "mods",
        ("weaponmount", Kind::Weapon) => "weapons",
        ("mod", Kind::Weapon) if vehicles::holds_weapons(parent) => "weapons",
        ("mod", Kind::Cyberware) if !parent.text("subsystems").is_empty() => "cyberwares",
        _ => return None,
    })
}

fn noun(parent: &Element) -> &'static str {
    match parent.name.as_str() {
        "armor" | "armormod" => "Armor",
        "accessory" => "Weapon",
        _ => "Cyberware",
    }
}

/// What Chummer calls things in a vehicle.
fn vehicle_noun(kind: Kind, parent: Option<&Element>) -> String {
    match (kind, parent.map(|p| p.name.as_str())) {
        (Kind::Gear, Some("accessory")) => "Vehicle Weapon Accessory Gear".into(),
        (Kind::Cyberware | Kind::Bioware, _) => "Vehicle Cyberware Plugin".into(),
        (Kind::Gear | Kind::Weapon | Kind::Accessory, _) => format!("Vehicle {}", kind.label()),
        _ => kind.label().into(),
    }
}

/// Why a weapon does not go on a mount.
fn mount_problem(mount: &Element, weapon: &Element) -> Option<String> {
    let name = vehicles::mount_name(mount);
    let there = mount.child("weapons").map_or(0, |l| l.named("weapon").count()) as i32;
    if mount.name == "weaponmount" && there >= mount.int("weaponcapacity").max(1) {
        return Some(format!("{name} has a weapon already"));
    }
    let all = vehicles::weapon_categories(mount);
    let is = |field: &str| all.iter().any(|c| c == weapon.text(field));
    let fits = all.is_empty() || is("category") || is("sizecategory");
    (!fits).then(|| format!("{} is not made for {name}", weapon.text("name")))
}

fn undo_kind(kind: Kind, parent: Option<&Element>, in_vehicle: bool) -> &'static str {
    if in_vehicle {
        return match (kind, parent.map(|p| p.name.as_str())) {
            (Kind::Gear, _) => "AddVehicleGear",
            (Kind::Weapon, _) => "AddVehicleWeapon",
            (Kind::Accessory, _) => "AddVehicleWeaponAccessory",
            (Kind::WeaponMount, _) => "AddVehicleWeaponMount",
            (Kind::MountMod, _) => "AddVehicleWeaponMountMod",
            (Kind::Cyberware | Kind::Bioware, _) => "AddVehicleModCyberware",
            _ => "AddVehicleMod",
        };
    }
    match (kind, parent.map(|p| p.name.as_str())) {
        (Kind::Gear, Some("armor" | "armormod")) => "AddArmorGear",
        (Kind::Gear, Some("accessory")) => "AddWeaponGear",
        (Kind::Gear, Some("cyberware")) => "AddCyberwareGear",
        (Kind::Gear, _) => "AddGear",
        (Kind::Armor, _) => "AddArmor",
        (Kind::ArmorMod, _) => "AddArmorMod",
        (Kind::Weapon, _) => "AddWeapon",
        (Kind::Accessory, _) => "AddWeaponAccessory",
        (Kind::Cyberware | Kind::Bioware, _) => "AddCyberware",
        (Kind::Vehicle | Kind::VehicleMod | Kind::WeaponMount | Kind::MountMod, _) => "AddVehicle",
    }
}

/// A pile this could be added to.
pub(crate) fn same(ch: &Character, item: &Element) -> Option<String> {
    same_in(ch, ch.root.child("gears")?, item)
}

/// A pile in this list of gear.
pub(crate) fn same_in(ch: &Character, gears: &Element, item: &Element) -> Option<String> {
    // What is in a weapon is not a pile to add to.
    let loaded = crate::weapons::in_clips(ch);
    if inside(item).next().is_some() {
        return None;
    }
    let fits = |g: &&Element| {
        ["sourceid", "name", "category", "rating", "extra", "cost", "discountedcost"]
            .iter()
            .all(|f| g.text(f) == item.text(f))
            && inside(g).next().is_none()
            && g.text("gearname").is_empty()
            && g.text("parentid").is_empty()
            && !loaded.iter().any(|l| l == g.text("guid"))
    };
    gears.named("gear").find(fits).map(|g| g.text("guid").to_string())
}

/// The guids of an item and everything in it.
fn tree(e: &Element) -> Vec<String> {
    let mut out = vec![e.text("guid").to_string()];
    inside(e).for_each(|c| out.extend(tree(c)));
    out
}

fn guids(ch: &Character, guid: &str) -> Vec<String> {
    items::find(ch, guid).and_then(|p| items::chain(ch, &p).last().map(|e| tree(e))).unwrap_or_default()
}

/// Takes ware off its modular mounts.
fn unmount(e: &mut Element, loose: &mut Vec<Element>) {
    let Some(list) = e.child_mut("children") else {
        return;
    };
    let mut keep = Vec::new();
    for n in std::mem::take(&mut list.nodes) {
        match n {
            Node::Element(c) if !c.text("plugsintomodularmount").is_empty() => loose.push(c),
            Node::Element(mut c) => {
                unmount(&mut c, loose);
                keep.push(Node::Element(c));
            }
            text => keep.push(text),
        }
    }
    list.nodes = keep;
}

/// Removes the improvements an item made (`suffix` "" for its plain bonus).
pub(crate) fn forget(ch: &mut Character, guid: &str, suffix: &str) {
    let name = format!("{guid}{suffix}");
    let extra = format!("{name} ");
    forget_where(ch, |i| {
        let source = i.text("sourcename");
        source == name || source.starts_with(&extra)
    });
}

/// Removes improvements, and what exists because of them.
pub(crate) fn forget_where(ch: &mut Character, ours: impl Fn(&Element) -> bool) {
    let Some(list) = ch.root.child_mut("improvements") else {
        return;
    };
    let mut limits = Vec::new();
    let mut gone = Vec::new();
    list.nodes.retain(|n| {
        let Node::Element(i) = n else { return true };
        let ours = ours(i);
        if ours && i.text("improvementttype") == "LimitModifier" {
            limits.push(i.text("improvedname").to_string());
        } else if ours {
            gone.push(i.clone());
        }
        !ours
    });
    if let Some(l) = ch.root.child_mut("limitmodifiers").filter(|_| !limits.is_empty()) {
        l.nodes.retain(|n| !matches!(n, Node::Element(e) if limits.iter().any(|g| g == e.text("guid"))));
    }
    crate::traits::withdraw(ch, &gone);
}

/// Switches the improvements of an item and of everything in it on or off,
/// by whether all of it is worn.
pub(crate) fn sync(ch: &mut Character, guid: &str) {
    fn walk(e: &Element, on: bool, out: &mut Vec<(String, bool)>) {
        let worn = e.text("equipped").is_empty() || e.flag("equipped");
        let unbonded = crate::traits::is_focus(e) && !e.flag("bonded");
        let on = on && worn;
        let replaced = e.flag("wirelesson")
            && e.child("wirelessbonus")
                .is_some_and(|b| b.attr("mode") == Some("replace") && !b.nodes.is_empty());
        let guid = e.text("guid");
        out.push((guid.to_string(), on && !replaced && !unbonded));
        for s in ["Wireless", "Pair", "WirelessPair"] {
            out.push((format!("{guid}{s}"), on));
        }
        inside(e).for_each(|c| walk(c, on, out));
    }
    let Some(path) = items::find(ch, guid) else {
        return;
    };
    let chain = items::chain(ch, &path);
    let (item, around) = chain.split_last().expect("the item itself");
    // A loose modular limb does nothing until it is attached.
    let top = chain[0];
    let attached = top.name != "cyberware" || top.text("plugsintomodularmount").is_empty();
    let on = attached && around.iter().all(|e| e.text("equipped").is_empty() || e.flag("equipped"));
    let mut states = Vec::new();
    walk(item, on, &mut states);
    let states: std::collections::HashMap<String, bool> = states.into_iter().collect();
    for i in ch.root.child_mut("improvements").into_iter().flat_map(Element::children_mut) {
        let source = i.text("sourcename");
        if let Some(on) = states.get(source) {
            i.set("enabled", *on as i32);
        }
    }
}

/// What can go into an item: kinds, each with the categories that fit (none:
/// anything).
pub fn takes(ch: &Character, cat: &Catalog, guid: &str) -> Vec<(Kind, Vec<String>)> {
    let Some(path) = items::find(ch, guid) else {
        return Vec::new();
    };
    let e = *items::chain(ch, &path).last().expect("the item itself");
    let kind = Kind::of(e).expect("found as an item");
    let (doc, list) = kind.list();
    let id = e.text("sourceid");
    let id = if id.is_empty() { e.text("id") } else { id };
    let data = cat.by_id(doc, list, id).or_else(|| cat.by_name(doc, list, e.text("name")));
    let names = |d: Option<&Element>, l: &str, i: &str| -> Vec<String> {
        let from = d.and_then(|d| d.child(l)).into_iter().flat_map(|l| l.named(i));
        from.map(|c| c.own_text().to_string()).collect()
    };
    let mut out = Vec::new();
    match kind {
        Kind::Gear => {
            let c: Vec<String> = data
                .into_iter()
                .flat_map(|d| d.named("addoncategory"))
                .map(|c| c.own_text().to_string())
                .collect();
            if !c.is_empty() {
                out.push((Kind::Gear, c));
            }
        }
        Kind::Armor => {
            let mut c = vec!["General".to_string(), e.text("category").to_string()];
            c.extend(
                data.into_iter().flat_map(|d| d.named("addmodcategory")).map(|c| c.own_text().to_string()),
            );
            out.push((Kind::ArmorMod, c));
            out.push((Kind::Gear, Vec::new()));
        }
        Kind::ArmorMod => {
            let c: Vec<String> = data
                .into_iter()
                .flat_map(|d| d.named("addoncategory"))
                .map(|c| c.own_text().to_string())
                .collect();
            if !c.is_empty() {
                out.push((Kind::Gear, c));
            }
        }
        Kind::Weapon if e.text("allowaccessory") != "False" => out.push((Kind::Accessory, Vec::new())),
        Kind::Weapon => {}
        Kind::Accessory | Kind::Cyberware | Kind::Bioware => {
            if kind.is_ware() && !e.text("subsystems").is_empty() {
                let c: Vec<String> = e.text("subsystems").split(',').map(|s| s.trim().to_string()).collect();
                out.push((if kind == Kind::Bioware { Kind::Bioware } else { Kind::Cyberware }, c));
            }
            let c = names(data, "allowgear", "gearcategory");
            if !c.is_empty() {
                out.push((Kind::Gear, c));
            }
        }
        Kind::Vehicle => {
            out.push((Kind::VehicleMod, Vec::new()));
            out.push((Kind::WeaponMount, vec!["Size".into()]));
            out.push((Kind::Gear, Vec::new()));
        }
        Kind::WeaponMount => {
            if e.child("weapons").is_none_or(|l| l.children().next().is_none()) {
                out.push((Kind::Weapon, vehicles::weapon_categories(e)));
            }
            out.push((Kind::MountMod, Vec::new()));
        }
        Kind::VehicleMod => {
            if vehicles::holds_weapons(e) {
                out.push((Kind::Weapon, vehicles::weapon_categories(e)));
            }
            if !e.text("subsystems").is_empty() {
                let c = e.text("subsystems").split(',').map(|s| s.trim().to_string()).collect();
                out.push((Kind::Cyberware, c));
            }
        }
        Kind::MountMod => {}
    }
    out
}
