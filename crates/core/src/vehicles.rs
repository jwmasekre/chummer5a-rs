//! Vehicles and drones: what one can do with its modifications, how many
//! modification slots it has, and making one with everything it comes with.

use rust_decimal::Decimal;

use crate::bonus::Context;
use crate::catalog::Catalog;
use crate::character::Character;
use crate::dom::{parse_dec, Element};
use crate::expr;
use crate::items::{Builder, Kind, Make};
use crate::num::{div_away, round_away};

/// The options of a game that concern vehicles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VehicleRules {
    /// Rigger 5.0 is in use: slots come in six categories.
    pub rigger5: bool,
    /// The drone modification rules of Rigger 5.0 are in use.
    pub drone_mods: bool,
    /// What the armor of a drone may be multiplied by, if it is limited so.
    pub drone_armor: Option<i32>,
    pub drone_pilot_limit: bool,
    /// No limits at all.
    pub no_limits: bool,
}

impl Default for VehicleRules {
    fn default() -> Self {
        VehicleRules {
            rigger5: false,
            drone_mods: false,
            drone_armor: None,
            drone_pilot_limit: false,
            no_limits: false,
        }
    }
}

/// Where modification slots go in Rigger 5.0.
pub const SLOTS: [&str; 6] = ["Powertrain", "Protection", "Weapons", "Body", "Electromagnetic", "Cosmetic"];

/// The final numbers of a vehicle. Pairs are on road and off road.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Numbers {
    pub body: i32,
    pub armor: i32,
    pub handling: (i32, i32),
    pub accel: (i32, i32),
    pub speed: (i32, i32),
    pub pilot: i32,
    pub sensor: i32,
    pub seats: i32,
    pub device_rating: i32,
    pub physical_cm: i32,
    pub matrix_cm: i32,
}

/// `4/3` or `4`.
pub fn pair(p: (i32, i32)) -> String {
    if p.0 == p.1 {
        p.0.to_string()
    } else {
        format!("{}/{}", p.0, p.1)
    }
}

pub fn is_drone(v: &Element) -> bool {
    v.text("category").contains("Drone")
}

fn list<'a>(e: &'a Element, name: &str) -> impl Iterator<Item = &'a Element> {
    e.child(name).into_iter().flat_map(Element::children)
}

/// The modifications that change a vehicle: what it came with is in its
/// numbers already.
fn mods<'a>(v: &'a Element, without: &'a str) -> impl Iterator<Item = &'a Element> {
    let counts = |m: &&Element| !m.flag("included") && m.text("equipped") != "False";
    list(v, "mods").filter(counts).filter(move |m| without.is_empty() || m.text("guid") != without)
}

fn max_armor(v: &Element, rules: VehicleRules) -> i32 {
    let (body, armor) = (v.int("body"), v.int("armor"));
    if rules.no_limits || is_drone(v) && rules.drone_mods {
        return i32::MAX;
    }
    match rules.drone_armor.filter(|_| is_drone(v)) {
        Some(times) => round_away(
            (Decimal::from(body).max(Decimal::new(5, 1)) + Decimal::from(armor)) * Decimal::from(times),
        ),
        None => (body + armor).max(1),
    }
}

/// The numbers of a vehicle, leaving out one modification (by guid, or "").
pub fn numbers(v: &Element, rules: VehicleRules, without: &str) -> Numbers {
    // A bonus is either a new value (the best one counts) or, with a sign,
    // something to add.
    let one = |m: &Element, text: &str, name: &str, base: i32, adds: bool| -> i32 {
        let rating = m.int("rating");
        let text = expr::fixed_value(text, rating);
        if text.is_empty() || text.starts_with(['+', '-']) != adds {
            return 0;
        }
        let text = text.trim_start_matches('+').replace(name, &format!("({base})"));
        expr::eval_rating(&text, rating).map_or(0, round_away)
    };
    let total = |field: &str, name: &str, base: i32| -> i32 {
        let texts = |m: &'_ Element| -> Vec<String> {
            let on = m.flag("wirelesson").then(|| m.child("wirelessbonus")).flatten();
            let of = m.child("bonus").into_iter().chain(on);
            of.map(|b| b.text(field).to_string()).filter(|t| !t.is_empty()).collect()
        };
        let all: Vec<(&Element, String)> =
            mods(v, without).flat_map(|m| texts(m).into_iter().map(move |t| (m, t))).collect();
        let best = all.iter().map(|(m, t)| one(m, t, name, base, false)).fold(base, i32::max);
        best + all.iter().map(|(m, t)| one(m, t, name, best, true)).sum::<i32>()
    };
    let own = |field: &str| v.int(field);
    let body = total("body", "Body", own("body"));
    let cap = max_armor(v, rules);
    let armor = total("armor", "Armor", own("armor")).min(cap);
    // Too much armor makes it slow.
    let heavy = if is_drone(v) && rules.drone_mods { armor } else { own("armor").min(cap) };
    let over = (heavy - body * 3).max(0);
    let both = |field: &str, name: &str, penalty: i32| {
        let off = format!("offroad{field}");
        let base = if v.text(&off).is_empty() { own(field) } else { own(&off) };
        (total(field, name, own(field)) - penalty, total(&off, &format!("Offroad{name}"), base) - penalty)
    };
    let pilot = total("pilot", "Pilot", own("pilot"));
    let on = list(v, "mods").filter(|m| m.text("equipped") != "False");
    let extra: i32 = on.filter_map(|m| m.child("bonus")).map(|b| b.int("devicerating")).sum();
    let device_rating = if v.text("devicerating").is_empty() { pilot } else { own("devicerating") } + extra;
    let boxes = match v.text("category") {
        "Drones: Anthro" => 8,
        _ if is_drone(v) => 6,
        _ => 12,
    };
    Numbers {
        body,
        armor,
        handling: both("handling", "Handling", over / 3),
        accel: both("accel", "Accel", over / 6),
        speed: both("speed", "Speed", over / 3),
        pilot,
        sensor: total("sensor", "Sensor", own("sensor")),
        seats: total("seats", "Seats", own("seats")),
        device_rating,
        physical_cm: boxes
            + div_away(body, 2)
            + list(v, "mods").map(|m| m.int("conditionmonitor")).sum::<i32>(),
        matrix_cm: 8 + div_away(device_rating, 2),
    }
}

/// The names formulas use for the numbers of a vehicle. The bare names of
/// some mean the vehicle without modifications, as in Chummer.
pub fn names(v: &Element, rules: VehicleRules, without: &str) -> Vec<(&'static str, Decimal)> {
    let n = numbers(v, rules, without);
    let body = if n.body == 0 { Decimal::new(5, 1) } else { n.body.into() };
    let mut out = vec![("Vehicle Cost", own_cost(v)), ("Body", body)];
    let base = |f: &str| v.int(f);
    let all = [
        ("OffroadHandling", n.handling.1),
        ("Handling", base("handling")),
        ("OffroadSpeed", n.speed.1),
        ("Speed", base("speed")),
        ("OffroadAcceleration", n.accel.1),
        ("Acceleration", base("accel")),
        ("Sensor", base("sensor")),
        ("Armor", base("armor")),
        ("Pilot", n.pilot),
        ("Seats", n.seats),
    ];
    out.extend(all.map(|(name, v)| (name, v.into())));
    out
}

/// What the vehicle alone costs.
pub fn own_cost(v: &Element) -> Decimal {
    let mut cost = parse_dec(v.text("cost"));
    for less in ["discountedcost", "dealerconnection"] {
        if v.flag(less) {
            cost *= Decimal::new(9, 1);
        }
    }
    cost
}

/// The highest rating a modification can have, by the text in the data.
pub(crate) fn max_rating(ctx: Context, data: &Element, v: &Element, without: &str) -> i32 {
    let rules = ctx.sheet.vehicle_rules;
    let n = || numbers(v, rules, without);
    let max = match data.text("rating").to_ascii_lowercase().as_str() {
        "qty" => 50,
        "seats" => n().seats,
        "body" => n().body,
        t => ctx.value(t, 0, &[]).map_or(0, round_away),
    };
    let twice = |field: &str| {
        if is_drone(v) && !rules.no_limits {
            (v.int(field) * 2).max(1)
        } else {
            i32::MAX
        }
    };
    let pilot = data.text("category") == "Pilot" || data.text("name").starts_with("Pilot Program");
    max.min(match data.text("category") {
        _ if data.text("name").starts_with("Armor") => max_armor(v, rules),
        "Handling" => twice("handling"),
        "Speed" => twice("speed"),
        "Acceleration" => twice("accel"),
        "Sensor" => twice("sensor"),
        _ if pilot && rules.drone_pilot_limit => twice("pilot"),
        _ => i32::MAX,
    })
}

/// How many slots a modification or weapon mount takes.
pub fn slots_of(ctx: Context, m: &Element, v: &Element) -> i32 {
    if m.name == "weaponmount" {
        let options: i32 = list(m, "weaponmountoptions").map(|o| o.int("slots")).sum();
        let mods = list(m, "mods").filter(|x| !x.flag("included")).map(|x| x.int("slots")).sum::<i32>();
        return m.int("slots") + options + mods;
    }
    let vars = names(v, ctx.sheet.vehicle_rules, m.text("guid"));
    ctx.value(m.text("slots"), m.int("rating"), &vars).map_or(0, round_away)
}

/// The slots of a vehicle: what they are for, how many are used, and how many
/// there are.
pub fn slots(ctx: Context, v: &Element) -> Vec<(&'static str, i32, i32)> {
    let rules = ctx.sheet.vehicle_rules;
    let counts = |m: &&Element| !m.flag("included") && m.text("equipped") != "False";
    let mounts: i32 = list(v, "weaponmounts").filter(counts).map(|m| slots_of(ctx, m, v)).sum();
    let all: Vec<(&Element, i32)> = mods(v, "").map(|m| (m, slots_of(ctx, m, v))).collect();
    if is_drone(v) && rules.drone_mods {
        let (mut total, mut used, mut downgraded) = (v.int("modslots"), mounts, false);
        for (m, n) in all {
            let data = ctx.catalog.by_id("vehicles", "mods", m.text("sourceid"));
            if data.is_some_and(|d| d.child("downgrade").is_some()) {
                // Only the first downgrade gives anything back.
                total += if downgraded { 0 } else { (-n).max(0) };
                downgraded = true;
            } else {
                total += (-n).max(0);
                used += n;
            }
        }
        return vec![("Modifications", used, total)];
    }
    if !rules.rigger5 {
        let total = numbers(v, rules, "").body.max(4) + v.int("addslots");
        return vec![("Modifications", mounts + all.iter().map(|m| m.1).sum::<i32>(), total)];
    }
    SLOTS
        .into_iter()
        .map(|category| {
            let used: i32 = all.iter().filter(|m| m.0.text("category") == category).map(|m| m.1).sum();
            let used = used + if category == "Weapons" { mounts } else { 0 };
            let more = format!("{}modslots", category.to_lowercase());
            (category, used, v.int("body") + v.int(&more.replace("weapons", "weapon")))
        })
        .collect()
}

/// The kinds of weapons a mount (or a mod such as a drone arm) is made for;
/// empty if any will do.
pub fn weapon_categories(mount: &Element) -> Vec<String> {
    let all = mount.text("weaponmountcategories").split(',').map(|c| c.trim().to_string());
    all.filter(|c| !c.is_empty()).collect()
}

/// Whether a modification can hold weapons.
pub fn holds_weapons(m: &Element) -> bool {
    let name = m.text("name");
    !m.text("weaponmountcategories").is_empty()
        || ["Mechanical Arm", "Drone Arm", "Weapon Mount"].iter().any(|n| name.contains(n))
            && !is_mount_mod(m)
}

/// Things that go on a weapon mount are saved like those for the vehicle.
pub(crate) fn is_mount_mod(m: &Element) -> bool {
    let name = m.text("name");
    name.contains("Weapon Mount Add-on") || name == "Ammo Bin"
}

/// `Heavy (Turret, Remote, Internal)`.
pub fn mount_name(m: &Element) -> String {
    let options: Vec<&str> =
        list(m, "weaponmountoptions").map(|o| o.text("name")).filter(|n| *n != "None").collect();
    if options.is_empty() {
        m.text("name").to_string()
    } else {
        format!("{} ({})", m.text("name"), options.join(", "))
    }
}

pub const VISIBILITY: &str = "Visibility";
pub const FLEXIBILITY: &str = "Flexibility";
pub const CONTROL: &str = "Control";

fn option_of<'a>(cat: &'a Catalog, category: &str, name: &str) -> Option<&'a Element> {
    let mut all = cat.list("vehicles", "weaponmounts").filter(|m| m.text("category") == category);
    all.find(|m| m.text("name") == name || m.text("id") == name)
}

/// The ways a mount of this size can be built: for each of visibility,
/// flexibility and control the entries that go with it on this vehicle.
pub fn mount_options<'a>(
    cat: &'a Catalog,
    size: &Element,
    v: &Element,
) -> [(&'static str, Vec<&'a Element>); 3] {
    // `weapondetails` lists what is needed (one of each) or not allowed.
    let of = |rule: &str, kind: &str| -> Vec<String> {
        let details = size.named(rule).filter_map(|r| r.child("weaponmountdetails"));
        details
            .flat_map(|d| d.named(kind).map(|o| o.own_text().trim().to_string()).collect::<Vec<_>>())
            .collect()
    };
    let fits = |o: &Element| {
        let ask = |rule: &str| {
            let mut all = o.named(rule).filter_map(|r| r.child("vehicledetails"));
            all.all(|d| crate::requirements::fits(Some(v), d, false) == (rule == "required"))
        };
        ask("required") && ask("forbidden")
    };
    [VISIBILITY, FLEXIBILITY, CONTROL].map(|category| {
        let kind = category.to_lowercase();
        let (need, not) = (of("required", &kind), of("forbidden", &kind));
        let all = cat.list("vehicles", "weaponmounts").filter(|o| o.text("category") == category);
        let all = all.filter(|o| {
            let name = o.text("name");
            let named = |l: &[String]| l.iter().any(|n| n == name);
            (need.is_empty() || named(&need)) && !named(&not) && o.child("hide").is_none() && fits(o)
        });
        (category, all.collect())
    })
}

/// Whether this changes how good the sensors of a vehicle are.
pub(crate) fn changes_sensors(m: &Element) -> bool {
    m.name == "mod" && m.child("bonus").is_some_and(|b| b.child("sensor").is_some())
}

/// Its own sensors are as good as the vehicle's Sensor says.
pub(crate) fn keep_sensors(ch: &mut Character, rules: VehicleRules, guid: &str) {
    let mut all = ch.root.child_mut("vehicles").into_iter().flat_map(Element::children_mut);
    let Some(v) = all.find(|v| v.text("guid") == guid) else { return };
    let sensor = numbers(v, rules, "").sensor;
    let gears = v.child_mut("gears").into_iter().flat_map(Element::children_mut);
    for g in gears.filter(|g| g.text("name") == "Sensor Array" && g.text("parentid") == guid) {
        g.set("rating", sensor);
    }
}

impl<'a> Builder<'a> {
    pub(crate) fn vehicle_fields(&mut self, e: &mut Element, data: &Element) {
        for field in ["handling", "accel", "speed"] {
            let (on, off) = data.text(field).split_once('/').unwrap_or((data.text(field), data.text(field)));
            let n = |s: &str| s.trim().parse::<i32>().unwrap_or(0);
            e.set(field, n(on));
            e.set(&format!("offroad{field}"), n(off));
        }
        if data.text("modslots").is_empty() {
            e.set("modslots", data.int("body"));
        }
        let more = data.child("mods").map_or(0, |m| m.int("addslots"));
        e.set("addslots", more);
    }

    pub(crate) fn mount_fields(&mut self, e: &mut Element, data: &Element, options: &[&str]) {
        let cat = self.ctx.catalog;
        let any = data.child("optionaldrone").is_some();
        for (i, category) in [VISIBILITY, FLEXIBILITY, CONTROL].into_iter().enumerate() {
            // Drone mounts have none of these, and say so.
            let wanted = options.get(i).copied().unwrap_or(if any { "None" } else { "" });
            if wanted.is_empty() {
                continue;
            }
            match option_of(cat, category, wanted) {
                Some(o) => {
                    let mut x = Element::new("weaponmountoption");
                    x.set("sourceid", o.text("id"));
                    x.set("guid", uuid::Uuid::new_v4());
                    for f in ["name", "category", "slots", "avail", "cost"] {
                        x.set(f, o.text(f));
                    }
                    x.set("includedinparent", if e.flag("included") { "True" } else { "False" });
                    e.child_or_add("weaponmountoptions").push(x);
                }
                None => self.missing(format!("{wanted} is not in the game data")),
            }
        }
    }

    /// Everything a vehicle comes with.
    pub(crate) fn vehicle_parts(&mut self, e: &mut Element, data: &Element, guid: &str) {
        for m in data.child("mods").into_iter().flat_map(Element::children) {
            let named = m.child("name");
            let (name, rating) = match &*m.name {
                "name" => (m.own_text(), m.attr("rating").unwrap_or("")),
                "mod" => (m.text("name"), m.text("rating")),
                _ => continue,
            };
            let choice = named.unwrap_or(m).attr("select").unwrap_or("");
            let Some(d) = self.find(Kind::VehicleMod, name.trim()) else { continue };
            let make = Make { rating: rating.parse().unwrap_or(0), choice, from: guid, ..Make::default() };
            let mut part = self.build(Kind::VehicleMod, d, &make, Some(e));
            for s in m.child("subsystems").into_iter().flat_map(|l| l.named("cyberware")) {
                let Some(d) = self.find(Kind::Cyberware, s.text("name")) else { continue };
                let make = Make {
                    rating: s.int("rating"),
                    choice: s.text("forced"),
                    from: guid,
                    improve: false,
                    ..Make::default()
                };
                let ware = self.build(Kind::Cyberware, d, &make, None);
                part.child_or_add("cyberwares").push(ware);
            }
            e.child_or_add("mods").push(part);
        }
        for m in data.child("weaponmounts").into_iter().flat_map(|l| l.named("weaponmount")) {
            let sizes = option_of(self.ctx.catalog, "Size", m.text("size"));
            let Some(d) = sizes else { continue };
            let options = [m.text("visibility"), m.text("flexibility"), m.text("control")];
            let make = Make { from: guid, options: &options, ..Make::default() };
            let mut mount = self.build(Kind::WeaponMount, d, &make, Some(e));
            for n in m.child("mods").into_iter().flat_map(|l| l.named("mod")) {
                let Some(d) = self.find(Kind::MountMod, n.own_text().trim()) else { continue };
                let part =
                    self.build(Kind::MountMod, d, &Make { from: guid, ..Make::default() }, Some(&mount));
                mount.child_or_add("mods").push(part);
            }
            e.child_or_add("weaponmounts").push(mount);
        }
        for g in data.child("gears").into_iter().flat_map(|l| l.named("gear")) {
            if let Some(g) = self.vehicle_gear(g, guid) {
                e.child_or_add("gears").push(g);
            }
        }
        // Weapons go into the first mount with room that they fit.
        let allowed: Vec<&str> = data
            .child("weaponmounts")
            .into_iter()
            .flat_map(|l| l.named("weaponmount"))
            .map(|m| m.text("allowedweapons"))
            .collect();
        for w in data.child("weapons").into_iter().flat_map(|l| l.named("weapon")) {
            let Some(d) = self.find(Kind::Weapon, w.text("name")) else { continue };
            let weapon = self.build(Kind::Weapon, d, &Make { from: guid, ..Make::default() }, None);
            let size = [weapon.text("sizecategory"), weapon.text("category")];
            let size = size.into_iter().find(|s| !s.is_empty()).unwrap_or("").to_string();
            let name = weapon.text("name").to_string();
            let free = |m: &Element| list(m, "weapons").next().is_none();
            let fits = |m: &Element| m.text("weaponmountcategories").contains(&size);
            let mounts = e.child_mut("weaponmounts").into_iter().flat_map(Element::children_mut);
            let mount = mounts.enumerate().find(|(i, m)| {
                let named = allowed.get(*i).is_some_and(|a| a.contains(&name));
                free(m) && (fits(m) || named || m.text("weaponmountcategories").is_empty())
            });
            if let Some((_, m)) = mount {
                m.child_or_add("weapons").push(weapon);
                continue;
            }
            let arm = list(e, "mods").position(|m| {
                m.text("name").contains("Weapon Mount")
                    || !m.text("weaponmountcategories").is_empty() && fits(m) && free(m)
            });
            let place = match arm {
                Some(i) => e.child_or_add("mods").children_mut().nth(i).expect("just found"),
                None => &mut *e,
            };
            place.child_or_add("weapons").push(weapon);
        }
    }

    /// A `<gear>` of a vehicle: a name with attributes, or an element of its
    /// own with more gear in it.
    fn vehicle_gear(&mut self, g: &Element, from: &str) -> Option<Element> {
        let name = if g.text("name").is_empty() { g.own_text().trim() } else { g.text("name") };
        let data = self.find(Kind::Gear, name)?;
        let rating = g.attr("rating").unwrap_or(g.text("rating"));
        let make = Make {
            rating: rating.parse().unwrap_or(0),
            qty: g.attr("qty").map_or(Decimal::ONE, parse_dec),
            choice: g.attr("select").unwrap_or(""),
            from,
            improve: false,
            ..Make::default()
        };
        let mut e = self.build(Kind::Gear, data, &make, None);
        if g.attr("consumecapacity") != Some("True") {
            for field in ["capacity", "armorcapacity"] {
                let text = match e.text(field).split_once("/[") {
                    Some((holds, _)) => format!("{holds}/[0]"),
                    None => "[0]".into(),
                };
                e.set(field, text);
            }
        }
        let guid = e.text("guid").to_string();
        for inner in g.child("gears").into_iter().flat_map(|l| l.named("gear")) {
            if let Some(i) = self.vehicle_gear(inner, &guid) {
                e.child_or_add("children").push(i);
            }
        }
        Some(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn car(mods: &str) -> Element {
        let s = format!(
            "<vehicle><category>Cars</category><handling>4</handling><offroadhandling>3</offroadhandling>\
             <accel>2</accel><offroadaccel>2</offroadaccel><speed>5</speed><offroadspeed>5</offroadspeed>\
             <body>10</body><armor>6</armor><pilot>1</pilot><sensor>2</sensor><seats>4</seats>\
             <cost>1000</cost><mods>{mods}</mods></vehicle>"
        );
        Element::parse(&s).unwrap()
    }

    fn part(rating: i32, bonus: &str) -> String {
        format!("<mod><guid>m</guid><rating>{rating}</rating><bonus>{bonus}</bonus></mod>")
    }

    #[test]
    fn mods_replace_or_add() {
        let rules = VehicleRules::default();
        let n = |m: &str| numbers(&car(m), rules, "");
        assert_eq!(n("").handling, (4, 3));
        assert_eq!(n("").physical_cm, 17);
        let better = n(&part(5, "<handling>Rating</handling><offroadhandling>Rating</offroadhandling>"));
        assert_eq!(better.handling, (5, 5));
        assert_eq!(n(&part(2, "<pilot>Rating</pilot>")).pilot, 2);
        assert_eq!(n(&part(1, "<seats>+Seats * 0.5</seats>")).seats, 6);
        let gecko = part(0, "<speed>-1</speed><offroadspeed>-1</offroadspeed>");
        assert_eq!(n(&(gecko.clone() + &gecko)).speed, (3, 3));
        // Armor stops at Body + Armor.
        assert_eq!(n(&part(12, "<armor>+Rating</armor>")).armor, 16);
        assert_eq!(numbers(&car(&gecko), rules, "m").speed, (5, 5));
    }

    #[test]
    fn what_comes_with_it_is_in_the_numbers() {
        let m = part(2, "<pilot>Rating</pilot>").replace("<mod>", "<mod><included>True</included>");
        assert_eq!(numbers(&car(&m), VehicleRules::default(), "").pilot, 1);
    }
}
