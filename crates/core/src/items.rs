//! Items: making one from the game data, and what one costs.
//!
//! An item is written with the fields, and in the order, of Chummer's own
//! `Save()` methods, so that Chummer can open the file again. [`Builder`]
//! makes an item together with everything that comes with it: built-in parts,
//! weapons it adds, and the improvements its bonuses turn into.

use rust_decimal::Decimal;
use uuid::Uuid;

use crate::bonus::{self, Context, Made, Source};
use crate::character::Character;
use crate::dom::{parse_dec, Element, Node};
use crate::num::round_away;
use crate::vehicles;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Gear,
    Armor,
    ArmorMod,
    Weapon,
    Accessory,
    Cyberware,
    Bioware,
    Vehicle,
    VehicleMod,
    WeaponMount,
    /// Something for a weapon mount.
    MountMod,
}

impl Kind {
    pub const ALL: [Kind; 11] = [
        Kind::Gear,
        Kind::Armor,
        Kind::ArmorMod,
        Kind::Weapon,
        Kind::Accessory,
        Kind::Cyberware,
        Kind::Bioware,
        Kind::Vehicle,
        Kind::VehicleMod,
        Kind::WeaponMount,
        Kind::MountMod,
    ];

    /// The data file and the list in it.
    pub fn list(self) -> (&'static str, &'static str) {
        match self {
            Kind::Gear => ("gear", "gears"),
            Kind::Armor => ("armor", "armors"),
            Kind::ArmorMod => ("armor", "mods"),
            Kind::Weapon => ("weapons", "weapons"),
            Kind::Accessory => ("weapons", "accessories"),
            Kind::Cyberware => ("cyberware", "cyberwares"),
            Kind::Bioware => ("bioware", "biowares"),
            Kind::Vehicle => ("vehicles", "vehicles"),
            Kind::VehicleMod => ("vehicles", "mods"),
            Kind::WeaponMount => ("vehicles", "weaponmounts"),
            Kind::MountMod => ("vehicles", "weaponmountmods"),
        }
    }

    /// Where the character keeps them, if they can be on their own.
    pub fn section(self) -> Option<&'static str> {
        match self {
            Kind::Gear => Some("gears"),
            Kind::Armor => Some("armors"),
            Kind::Weapon => Some("weapons"),
            Kind::Cyberware | Kind::Bioware => Some("cyberwares"),
            Kind::Vehicle => Some("vehicles"),
            Kind::ArmorMod | Kind::Accessory | Kind::VehicleMod | Kind::WeaponMount | Kind::MountMod => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Gear => "Gear",
            Kind::Armor => "Armor",
            Kind::ArmorMod => "Armor Mod",
            Kind::Weapon => "Weapon",
            Kind::Accessory => "Weapon Accessory",
            Kind::Cyberware => "Cyberware",
            Kind::Bioware => "Bioware",
            Kind::Vehicle => "Vehicle",
            Kind::VehicleMod => "Vehicle Mod",
            Kind::WeaponMount => "Vehicle Weapon Mount",
            Kind::MountMod => "Vehicle Weapon Mod",
        }
    }

    /// What the improvements of such an item say they come from.
    pub fn source(self) -> &'static str {
        match self {
            Kind::ArmorMod => "ArmorMod",
            Kind::Accessory => "WeaponAccessory",
            Kind::VehicleMod | Kind::MountMod => "VehicleMod",
            _ => self.label(),
        }
    }

    pub fn is_ware(self) -> bool {
        matches!(self, Kind::Cyberware | Kind::Bioware)
    }

    /// What a saved item is.
    pub fn of(e: &Element) -> Option<Kind> {
        Some(match e.name.as_str() {
            "gear" => Kind::Gear,
            "armor" => Kind::Armor,
            "armormod" => Kind::ArmorMod,
            "weapon" => Kind::Weapon,
            "accessory" => Kind::Accessory,
            "cyberware" if e.text("improvementsource") == "Bioware" => Kind::Bioware,
            "cyberware" => Kind::Cyberware,
            "vehicle" => Kind::Vehicle,
            "weaponmount" => Kind::WeaponMount,
            "mod" if vehicles::is_mount_mod(e) => Kind::MountMod,
            "mod" => Kind::VehicleMod,
            _ => return None,
        })
    }
}

/// The lists inside an item that hold other items.
pub const INSIDE: [&str; 9] = [
    "children",
    "gears",
    "armormods",
    "accessories",
    "underbarrel",
    "mods",
    "weaponmounts",
    "weapons",
    "cyberwares",
];

/// The items directly inside an item.
pub fn inside(e: &Element) -> impl Iterator<Item = &Element> {
    INSIDE.iter().filter_map(|l| e.child(l)).flat_map(Element::children).filter(|c| Kind::of(c).is_some())
}

// ---- making items ----

/// How an item should be made.
#[derive(Debug, Clone)]
pub struct Make<'a> {
    pub rating: i32,
    pub qty: Decimal,
    pub grade: &'a str,
    /// The answer to what its bonus asks.
    pub choice: &'a str,
    /// `Left` or `Right`, for ware that has one.
    pub side: &'a str,
    /// For things whose price is up to the player and the gamemaster.
    pub price: Option<Decimal>,
    pub mount: &'a str,
    pub extra_mount: &'a str,
    /// The item this one came with, if it did.
    pub from: &'a str,
    /// Whether its bonus counts.
    pub improve: bool,
    /// How a weapon mount is built: visibility, flexibility and control.
    pub options: &'a [&'a str],
}

impl Default for Make<'_> {
    fn default() -> Self {
        Make {
            rating: 0,
            qty: Decimal::ONE,
            grade: "Standard",
            choice: "",
            side: "",
            price: None,
            mount: "",
            extra_mount: "",
            from: "",
            improve: true,
            options: &[],
        }
    }
}

/// Fields as Chummer writes them. `out<in=default` reads another field of the
/// data; `out!text` is always that text; `?out` is left out when there is
/// nothing to say; `+out` copies a whole element; `~out` is a list to be
/// filled, left out if it stays empty (`@out`: kept).
pub(crate) fn fill(e: &mut Element, data: &Element, fields: &str) {
    for f in fields.split_whitespace() {
        if let Some(name) = f.strip_prefix('+') {
            e.push(match data.child(name) {
                Some(n) if n.children().next().is_some() || !n.own_text().trim().is_empty() => n.clone(),
                _ => Element::new(name),
            });
            continue;
        }
        if let Some(name) = f.strip_prefix(['~', '@']) {
            e.push(Element::new(name));
            continue;
        }
        if let Some((name, text)) = f.split_once('!') {
            e.push(Element::with_text(name, text));
            continue;
        }
        let (f, optional) = f.strip_prefix('?').map_or((f, false), |f| (f, true));
        let (names, default) = f.split_once('=').unwrap_or((f, ""));
        let (out, source) = names.split_once('<').unwrap_or((names, names));
        let text = match data.text(source) {
            "" => default,
            t => t,
        };
        if !(optional && text.is_empty()) {
            e.push(Element::with_text(out, text));
        }
    }
}

/// Removes the lists and optional fields (`~`) that stayed empty.
pub(crate) fn drop_empty(e: &mut Element, fields: &str) {
    for name in fields.split_whitespace().filter_map(|f| f.strip_prefix('~')) {
        if e.child(name).is_some_and(|c| c.nodes.is_empty()) {
            e.remove(name);
        }
    }
}

const MATRIX: &str = "attack sleaze dataprocessing firewall attributearray modattack modsleaze \
    moddataprocessing modfirewall modattributearray";

const GEAR: &str = "sourceid<id guid name category capacity armorcapacity minrating maxrating<rating rating! qty \
    avail ?costfor cost weight extra! bonded!False equipped!True wirelesson!False stolen!False ~weaponguid +bonus \
    +wirelessbonus +weaponbonus +flechetteweaponbonus source page isflechetteammo=False ammoforweapontype \
    canformpersona devicerating gearname! forcedvalue! matrixcmfilled!0 matrixcmbonus=0 parentid! \
    allowrename=False ?childcostmultiplier ?childavailmodifier @children location! notes notesColor!Chocolate \
    discountedcost!False programlimit<programs overclocked!None {MATRIX} canswapattributes!False active!False \
    homenode!False sortorder!0";

const ARMOR: &str = "sourceid<id guid name category armor armoroverride armorcapacity avail cost weight source page \
    armorname! equipped!True active!False homenode!False devicerating programlimit<programs overclocked!None \
    {MATRIX} canswapattributes!False matrixcmfilled!0 matrixcmbonus=0 wirelesson!False canformpersona extra! \
    damage!0 rating!0 maxrating<rating ratinglabel=String_Rating stolen!False encumbrance=True @armormods ~gears \
    +bonus +wirelessbonus location! notes notesColor!Chocolate discountedcost!False ~weaponguid sortorder!0";

const ARMOR_MOD: &str =
    "guid sourceid<id name category armor=0 armorcapacity gearcapacity maxrating rating!0 \
    ratinglabel=String_Rating avail cost weight ~gears +bonus +wirelessbonus wirelesson!False source page \
    included!False equipped!True extra! encumbrance=True stolen!False ~weaponguid notes notesColor!Chocolate \
    discountedcost!False sortorder!0";

const ACCESSORY: &str = "sourceid<id guid name mount! extramount! addmount rc maxrating<rating rating!0 \
    ratinglabel=String_Rating rcgroup=0 rcdeployable=False specialmodification=False conceal ?dicepool avail cost \
    weight included!False equipped!True +allowgear source page accuracy ~gears ammoreplace ammoslots=0 \
    modifyammocapacity damagetype damage reach damagereplace firemode firemodereplace ap apreplace notes \
    notesColor!Chocolate discountedcost!False singleshot=0 shortburst=0 longburst=0 fullburst=0 suppressive=0 \
    replacerange rangebonus rangemodifier extra! ammobonus wirelesson!False +wirelessbonus +wirelessweaponbonus \
    stolen!False sortorder!0 parentid!";

const WEAPON: &str = "sourceid<id guid name category type spec spec2 reach damage ap mode rc ammo cyberware=False \
    ammocategory ammoslots=1 sizecategory firingmode!DogBrain minrating maxrating rating!0 accuracy \
    activeammoslot!1 conceal avail cost weight useskill useskillspec range alternaterange rangemultiply!1 \
    singleshot=1 shortburst=3 longburst=6 fullburst=10 suppressive=20 allowsingleshot=True allowshortburst=True \
    allowlongburst=True allowfullburst=True allowsuppressive=True source page parentid! allowaccessory=True \
    weaponname! included!False equipped!True requireammo=True mount stolen!False extramount ~accessories \
    ~underbarrel location! notes notesColor!Chocolate discountedcost!False weaponslots! doubledcostweaponslots! \
    active!False homenode!False devicerating programlimit<programs overclocked!None {MATRIX} \
    canswapattributes!False matrixcmfilled!0 +wirelessbonus +wirelessweaponbonus wirelesson!False sortorder!0 \
    weapontype";

const WARE: &str = "guid sourceid<id name category limbslot limbslotcount=1 inheritattributes!False ess capacity \
    avail cost weight source page parentid! hasmodularmount<modularmount plugsintomodularmount<mountsto \
    blocksmounts forced! rating!0 minagility=3 minstrength=3 minrating maxrating<rating ratinglabel=String_Rating \
    subsystems! wirelesson!False grade! location! extra! suite!False stolen!False essdiscount!0 \
    extraessadditivemultiplier!0 extraessmultiplicativemultiplier!1 forcegrade matrixcmfilled!0 matrixcmbonus=0 \
    prototypetranshuman!False +bonus +pairbonus +wirelessbonus +wirelesspairbonus ~allowgear ~allowdrug \
    improvementsource! ~weaponguid ~vehicleguid @pairinclude @wirelesspairinclude ~children ~gears notes notesColor!Chocolate \
    discountedcost!False addtoparentess!False addtoparentcapacity!False isgeneware!False active!False \
    homenode!False devicerating programlimit<programs overclocked!None canformpersona {MATRIX} \
    canswapattributes!False sortorder!0";

const VEHICLE: &str = "sourceid<id guid name category handling! offroadhandling! accel! offroadaccel! speed! \
    offroadspeed! pilot body seats=0 armor sensor avail cost addslots!0 modslots powertrainmodslots=0 \
    protectionmodslots=0 weaponmodslots=0 bodymodslots=0 electromagneticmodslots=0 cosmeticmodslots=0 source page \
    parentid! sortorder!0 stolen!False physicalcmfilled!0 matrixcmfilled!0 vehiclename! @mods @weaponmounts @gears \
    @weapons location! notes notesColor!Chocolate discountedcost!False dealerconnection!False active!False \
    homenode!False devicerating programlimit<programs overclocked!None {MATRIX} canswapattributes!False";

const VEHICLE_MOD: &str = "sourceid<id guid name category limit slots capacity rating!0 maxrating!0 \
    ratinglabel=String_Rating conditionmonitor=0 avail cost extra! source page included!False equipped!True \
    wirelesson!False subsystems! weaponmountcategories ammobonus=0 ammobonuspercent=0 ammoreplace @weapons \
    ~cyberwares ~bonus ~wirelessbonus notes notesColor!Chocolate discountedcost!False \
    useownattributesforweapon!False sortorder!0 stolen!False";

const WEAPON_MOUNT: &str = "sourceid<id guid name category limit slots avail cost freecost!False extra! source page \
    included!False equipped!True weaponmountcategories<weaponcategories weaponfilter weaponcapacity=1 @weapons \
    @weaponmountoptions @mods notes notesColor!Chocolate discountedcost!False sortorder!0 stolen!False";

fn fields(kind: Kind) -> String {
    let f = match kind {
        Kind::Gear => GEAR,
        Kind::Armor => ARMOR,
        Kind::ArmorMod => ARMOR_MOD,
        Kind::Weapon => WEAPON,
        Kind::Accessory => ACCESSORY,
        Kind::Cyberware | Kind::Bioware => WARE,
        Kind::Vehicle => VEHICLE,
        Kind::VehicleMod | Kind::MountMod => VEHICLE_MOD,
        Kind::WeaponMount => WEAPON_MOUNT,
    };
    f.replace("{MATRIX}", MATRIX)
}

/// A cyberlimb starts at a Strength and Agility of its own, a drone's limb at
/// the drone's Body and Pilot.
fn limb_minimum(parent: Option<&Element>, vehicle: Option<&Element>) -> Vec<(&'static str, Decimal)> {
    let Some(limb) = parent.filter(|p| p.text("category") == "Cyberlimb") else {
        let of = |v: &Element, field: &str| v.dec(field).max(Decimal::ONE);
        return vehicle
            .map_or_else(Vec::new, |v| vec![("STRMinimum", of(v, "body")), ("AGIMinimum", of(v, "pilot"))]);
    };
    let of = |field: &str| if limb.text(field).is_empty() { Decimal::from(3) } else { limb.dec(field) };
    vec![("STRMinimum", of("minstrength")), ("AGIMinimum", of("minagility"))]
}

/// The lowest and highest rating of something in the data, `None` if it has
/// no rating. `parent` is the item it goes into.
pub fn ratings(ctx: Context, kind: Kind, data: &Element, parent: Option<&Element>) -> Option<(i32, i32)> {
    let field = if kind == Kind::ArmorMod { "maxrating" } else { "rating" };
    let mut vars = limb_minimum(parent, None);
    vars.push(("Parent Rating", Decimal::from(parent.map_or(0, |p| p.int("rating")))));
    let at = |s: &str| ctx.value(s, 0, &vars).map_or(0, round_away);
    let max = match parent.filter(|p| kind == Kind::VehicleMod && p.name == "vehicle") {
        Some(v) => vehicles::max_rating(ctx, data, v, ""),
        None => at(data.text(field)),
    };
    (max > 0).then(|| (at(data.text("minrating")).clamp(1, max), max))
}

/// The lowest and highest price of something whose price is up to the table.
pub fn price_range(data: &Element) -> Option<(Decimal, Decimal)> {
    let inner = data.text("cost").strip_prefix("Variable(")?.strip_suffix(')')?;
    let (min, max) = inner.split_once('-').unwrap_or((inner.trim_end_matches('+'), ""));
    let max = if max.is_empty() { Decimal::from(1_000_000) } else { parse_dec(max) };
    Some((parse_dec(min), max))
}

/// The mounts a weapon has, and those already taken.
pub fn mounts(weapon: &Element) -> (Vec<&str>, Vec<&str>) {
    let real = |m: &&str| !matches!(*m, "" | "None" | "Internal");
    let on = || weapon.child("accessories").into_iter().flat_map(Element::children);
    let slots = weapon.text("weaponslots").split('/').chain(on().map(|a| a.text("addmount"))).filter(real);
    let used = on().flat_map(|a| [a.text("mount"), a.text("extramount")]).chain(
        weapon
            .child("underbarrel")
            .into_iter()
            .flat_map(Element::children)
            .flat_map(|w| [w.text("mount"), w.text("extramount")]),
    );
    (slots.collect(), used.filter(real).collect())
}

/// Makes items and collects what comes with them.
pub struct Builder<'a> {
    pub ctx: Context<'a>,
    pub made: Made,
    /// Weapons that come with an item, such as the blade of a cyberspur.
    pub weapons: Vec<Element>,
    /// Drones that come with an item, such as one built into an eye.
    pub vehicles: Vec<Element>,
}

impl<'a> Builder<'a> {
    pub fn new(ctx: Context<'a>) -> Self {
        Builder { ctx, made: Made::default(), weapons: Vec::new(), vehicles: Vec::new() }
    }

    pub(crate) fn missing(&mut self, what: String) {
        self.made.missing.push(what);
    }

    pub(crate) fn find(&mut self, kind: Kind, name: &str) -> Option<&'a Element> {
        let (doc, list) = kind.list();
        let cat = self.ctx.catalog;
        let found = cat.by_name(doc, list, name).or_else(|| cat.by_id(doc, list, name));
        if found.is_none() {
            self.missing(format!("{name} is not in the game data"));
        }
        found
    }

    /// Makes an item. `parent` is what it goes into.
    pub fn build(&mut self, kind: Kind, data: &Element, m: &Make, parent: Option<&Element>) -> Element {
        let element = match kind {
            Kind::Gear => "gear",
            Kind::Armor => "armor",
            Kind::ArmorMod => "armormod",
            Kind::Weapon => "weapon",
            Kind::Accessory => "accessory",
            Kind::Cyberware | Kind::Bioware => "cyberware",
            Kind::Vehicle => "vehicle",
            Kind::VehicleMod | Kind::MountMod => "mod",
            Kind::WeaponMount => "weaponmount",
        };
        let fields = fields(kind);
        let mut e = Element::new(element);
        fill(&mut e, data, &fields);
        let guid = Uuid::new_v4().to_string();
        e.set("guid", &guid);
        let max = ratings(self.ctx, kind, data, parent);
        let rating = max.map_or(0, |(lo, hi)| m.rating.clamp(lo, hi));
        // The armor itself has one only in name; so do most weapons.
        let for_vehicle = matches!(kind, Kind::VehicleMod | Kind::MountMod | Kind::WeaponMount);
        if matches!(kind, Kind::VehicleMod | Kind::MountMod) {
            e.set("maxrating", max.map_or(0, |m| m.1));
        }
        if e.child("rating").is_some() {
            e.set("rating", rating);
        }
        if !for_vehicle && data.text("rating") == "0" && kind != Kind::ArmorMod && !kind.is_ware() {
            e.set("maxrating", "");
        }
        if !m.from.is_empty() {
            // Parts of a vehicle say what they would cost.
            if !for_vehicle {
                e.set("cost", 0);
            }
            if e.child("parentid").is_some() {
                e.set("parentid", m.from);
            }
            // Weapons that come with something else stand on their own.
            if e.child("included").is_some() && parent.is_some() {
                e.set("included", "True");
            }
        } else if let (Some((lo, hi)), Some(price)) = (price_range(data), m.price) {
            e.set("cost", price.clamp(lo, hi).normalize());
        } else if let Some((lo, _)) = price_range(data) {
            e.set("cost", lo.normalize());
        }
        if data.child("attributearray").is_some_and(|a| !a.own_text().is_empty()) {
            e.set("canswapattributes", "True");
            let parts: Vec<&str> = data.text("attributearray").split(',').collect();
            for (field, v) in ["attack", "sleaze", "dataprocessing", "firewall"].iter().zip(parts) {
                e.set(field, v);
            }
        }

        match kind {
            Kind::Gear => {
                e.set("qty", m.qty.normalize());
                if data.dec("costfor") <= Decimal::ONE {
                    e.remove("costfor");
                }
            }
            Kind::Weapon => self.weapon_fields(&mut e, data, m),
            Kind::Accessory => {
                let or = |a: &str, b: &str| {
                    if a.is_empty() {
                        b.to_string()
                    } else {
                        a.to_string()
                    }
                };
                e.set("mount", or(m.mount, "Internal"));
                e.set("extramount", or(m.extra_mount, "None"));
                for f in ["accuracy", "reach"] {
                    if e.text(f) == "0" {
                        e.set(f, "");
                    }
                }
            }
            Kind::Cyberware | Kind::Bioware => self.ware_fields(&mut e, data, kind, m, parent),
            Kind::Vehicle => self.vehicle_fields(&mut e, data),
            Kind::WeaponMount => self.mount_fields(&mut e, data, m.options),
            Kind::VehicleMod | Kind::MountMod => {
                e.set(
                    "ratinglabel",
                    match data.text("rating").to_ascii_lowercase().as_str() {
                        "qty" => "Label_Qty",
                        "seats" => "Label_Seats",
                        _ => e.text("ratinglabel"),
                    }
                    .to_string(),
                );
                let all = data.child("subsystems").into_iter().flat_map(|l| l.named("subsystem"));
                e.set("subsystems", all.map(|c| c.own_text()).collect::<Vec<_>>().join(","));
                for bonus in ["bonus", "wirelessbonus"] {
                    match data.child(bonus) {
                        Some(b) => *e.child_or_add(bonus) = b.clone(),
                        None => e.remove(bonus),
                    }
                }
                if data.child("useownattributesforweapon").is_some() {
                    e.set("useownattributesforweapon", "True");
                }
            }
            _ => {}
        }

        // A gear's bonus counts from the start, a focus only once bonded.
        let focus = data.text("category").ends_with("Foci");
        let bonus = data.child("bonus").filter(|_| m.improve && !for_vehicle);
        if let Some(b) = bonus.filter(|_| !focus || kind != Kind::Gear) {
            let label = data.text("name");
            let source = Source { kind: kind.source(), name: &guid, label, rating, choice: m.choice };
            let made = bonus::create(self.ctx, b, &source);
            e.set("extra", &made.chosen);
            self.made.add(made);
        } else if focus && kind == Kind::Gear && m.improve {
            self.missing(format!("{}: its bonus, until it is bonded on the Magic tab", data.text("name")));
        }
        if !m.choice.is_empty() && e.text("extra").is_empty() && e.child("extra").is_some() {
            e.set("extra", m.choice);
        }

        match kind {
            Kind::Vehicle => self.vehicle_parts(&mut e, data, &guid),
            _ if for_vehicle => {}
            _ => self.parts(&mut e, data, kind, &guid),
        }
        drop_empty(&mut e, &fields);
        e
    }

    fn weapon_fields(&mut self, e: &mut Element, data: &Element, m: &Make) {
        let slots = |list: &str| {
            let l = data.child(list).into_iter().flat_map(|l| l.named("mount"));
            l.map(|x| x.own_text()).collect::<Vec<_>>().join("/")
        };
        e.set("weaponslots", slots("accessorymounts"));
        e.set("doubledcostweaponslots", slots("doubledcostaccessorymounts"));
        if let Some(by) = data.child("range").and_then(|r| r.attr("multiply")) {
            e.set("rangemultiply", by);
        }
        if data.text("useskill") == "Throwing Weapons" && data.text("ammo") != "1" {
            e.set("ammo", "1");
        }
        if data.text("weapontype").is_empty() {
            let category = data.text("category");
            let cats = self.ctx.catalog.list("weapons", "categories");
            let kind = cats.filter(|c| c.own_text() == category).find_map(|c| c.attr("type"));
            e.set("weapontype", kind.map_or_else(|| category.to_lowercase(), String::from));
        }
        for (field, given) in [("mount", m.mount), ("extramount", m.extra_mount)] {
            if !given.is_empty() {
                e.set(field, given);
            }
        }
    }

    fn ware_fields(
        &mut self,
        e: &mut Element,
        data: &Element,
        kind: Kind,
        m: &Make,
        parent: Option<&Element>,
    ) {
        e.set("improvementsource", kind.source());
        let forced = data.text("forcegrade");
        e.set("grade", if forced.is_empty() { m.grade } else { forced });
        for flag in ["inheritattributes", "addtoparentess", "addtoparentcapacity", "isgeneware"] {
            let on = data.child(flag).is_some() && data.text(flag) != "False";
            e.set(flag, if on { "True" } else { "False" });
        }
        let allowed = data.child("allowsubsystems").into_iter().flat_map(|l| l.named("category"));
        e.set("subsystems", allowed.map(|c| c.own_text()).collect::<Vec<_>>().join(","));
        for list in ["allowgear", "allowdrug"] {
            if let (Some(from), Some(to)) = (data.child(list), e.child_mut(list)) {
                *to = from.clone();
            }
        }
        if data.child("selectside").is_some() {
            let side = parent.map_or("", |p| p.text("location"));
            e.set("location", if side.is_empty() { m.side } else { side });
        }
        for (list, bonus) in [("pairinclude", "pairbonus"), ("wirelesspairinclude", "wirelesspairbonus")] {
            let from = data.child(list);
            let mut names: Vec<String> =
                from.into_iter().flat_map(|l| l.named("name")).map(|n| n.own_text().to_string()).collect();
            if from.and_then(|l| l.attr("includeself")) != Some("False") {
                names.push(data.text("name").to_string());
            }
            if data.child(bonus).is_some() || from.is_some() {
                let to = e.child_or_add(list);
                names.into_iter().for_each(|n| to.push(Element::with_text("name", n)));
            }
        }
        if data.child("wirelessbonus").is_some() || data.child("wirelesspairbonus").is_some() {
            e.set("wirelesson", "True");
        }
        for v in data.named("addvehicle") {
            let Some(d) = self.find(Kind::Vehicle, v.own_text()) else { continue };
            let from = e.text("guid").to_string();
            let made = self.build(Kind::Vehicle, d, &Make { from: &from, ..Make::default() }, None);
            *e.child_or_add("vehicleguid") = Element::with_text("vehicleguid", made.text("guid"));
            self.vehicles.push(made);
        }
        if data.child("addparentweaponaccessory").is_some() {
            self.missing(format!("{}: the accessory it adds to the weapon", data.text("name")));
        }
    }

    /// Everything that comes with an item.
    fn parts(&mut self, e: &mut Element, data: &Element, kind: Kind, guid: &str) {
        let rating = e.int("rating");
        let gears = if kind == Kind::Gear { "children" } else { "gears" };
        for g in self.gears(data, guid, rating) {
            e.child_or_add(gears).push(g);
        }
        let name = data.text("name");
        if data.child("gears").is_some_and(|g| g.child("choosegear").is_some()) {
            self.missing(format!("{name}: the gear you may choose to come with it"));
        }
        if data.child("selectmodsfromcategory").is_some() {
            self.missing(format!("{name}: the mods you may choose to come with it"));
        }

        if kind == Kind::Armor {
            for n in data.child("mods").into_iter().flat_map(|l| l.named("name")) {
                let Some(d) = self.find(Kind::ArmorMod, n.own_text()) else {
                    continue;
                };
                let rating = n.attr("rating").map_or(0, |r| r.parse().unwrap_or(0));
                let choice = n.attr("select").unwrap_or("");
                let part = Make { rating, choice, from: guid, ..Make::default() };
                let mut p = self.build(Kind::ArmorMod, d, &part, Some(e));
                p.set("armorcapacity", "[0]");
                p.set("rating", rating);
                p.set("maxrating", rating);
                if !choice.is_empty() {
                    p.set("extra", choice);
                }
                e.child_or_add("armormods").push(p);
            }
        }
        if kind == Kind::Weapon {
            for a in data.child("accessories").into_iter().flat_map(|l| l.named("accessory")) {
                let Some(d) = self.find(Kind::Accessory, a.text("name")) else {
                    continue;
                };
                let part = Make {
                    rating: a.int("rating"),
                    mount: a.text("mount"),
                    extra_mount: a.text("extramount"),
                    from: guid,
                    ..Make::default()
                };
                let mut p = self.build(Kind::Accessory, d, &part, Some(e));
                for g in self.gears(a, p.text("guid"), 0) {
                    p.child_or_add("gears").push(g);
                }
                e.child_or_add("accessories").push(p);
            }
            for u in data.child("underbarrels").into_iter().flat_map(|l| l.named("underbarrel")) {
                let Some(d) = self.find(Kind::Weapon, u.own_text()) else {
                    continue;
                };
                let p = self.build(Kind::Weapon, d, &Make { from: guid, ..Make::default() }, Some(e));
                e.child_or_add("underbarrel").push(p);
            }
        }
        if kind.is_ware() {
            for s in data.child("subsystems").into_iter().flat_map(Element::children) {
                let part = self.subsystem(s, e, guid);
                part.into_iter().for_each(|p| e.child_or_add("children").push(p));
            }
        }

        for w in data.named("addweapon") {
            let Some(d) = self.find(Kind::Weapon, w.own_text()) else {
                continue;
            };
            let rating = w.attr("rating").and_then(|r| self.ctx.value(r, rating, &[])).map_or(0, round_away);
            let made = self.build(Kind::Weapon, d, &Make { rating, from: guid, ..Make::default() }, None);
            if kind != Kind::Weapon {
                e.child_or_add("weaponguid").set_own_text(made.text("guid"));
            }
            self.weapons.push(made);
        }
    }

    fn subsystem(&mut self, s: &Element, parent: &Element, from: &str) -> Option<Element> {
        let kind = if s.name == "bioware" { Kind::Bioware } else { Kind::Cyberware };
        let data = self.find(kind, s.text("name"))?;
        let part = Make {
            rating: s.int("rating"),
            grade: parent.text("grade"),
            choice: s.text("forced"),
            from,
            ..Make::default()
        };
        let mut e = self.build(kind, data, &part, Some(parent));
        let guid = e.text("guid").to_string();
        e.set("forced", s.text("forced"));
        for inner in s.child("subsystems").into_iter().flat_map(Element::children) {
            let made = self.subsystem(inner, &e, &guid);
            made.into_iter().for_each(|p| e.child_or_add("children").push(p));
        }
        Some(e)
    }

    /// The `<gears><usegear>` something comes with.
    fn gears(&mut self, data: &Element, from: &str, rating: i32) -> Vec<Element> {
        let mut out = Vec::new();
        for u in data.child("gears").into_iter().flat_map(|l| l.named("usegear")) {
            let Some(name) = u.child("name") else {
                continue;
            };
            let category = u.text("category");
            let mut all =
                self.ctx.catalog.list("gear", "gears").filter(|g| g.text("name") == name.own_text());
            let Some(d) = all.find(|g| category.is_empty() || g.text("category") == category) else {
                self.missing(format!("{} is not in the game data", name.own_text()));
                continue;
            };
            let make = Make {
                rating: self.ctx.value(u.text("rating"), rating, &[]).map_or(0, round_away),
                qty: name.attr("qty").map_or(Decimal::ONE, parse_dec),
                choice: name.attr("select").unwrap_or(""),
                from,
                improve: name.attr("addimprovements") != Some("False"),
                ..Make::default()
            };
            let mut plain = d.clone();
            if name.attr("createchildren") == Some("False") {
                plain.remove("gears");
            }
            let mut e = self.build(Kind::Gear, &plain, &make, None);
            for field in ["source", "page"] {
                if !u.text(field).is_empty() {
                    e.set(field, u.text(field));
                }
            }
            if !u.text("capacity").is_empty() {
                e.set("capacity", format!("[{}]", u.text("capacity")));
            }
            if !make.choice.is_empty() {
                e.set("extra", make.choice);
            }
            let guid = e.text("guid").to_string();
            for g in self.gears(u, &guid, make.rating) {
                e.child_or_add("children").push(g);
            }
            out.push(e);
        }
        out
    }
}

// ---- what items cost ----

const DISCOUNT: Decimal = Decimal::from_parts(9, 0, 0, false, 1);

/// Works out prices. Every price follows the item's current state, so that a
/// change in quantity, rating or parts can be charged by the difference.
pub struct Prices<'a> {
    pub ctx: Context<'a>,
    /// Extra percent on geneware, as a factor.
    pub geneware: Decimal,
}

fn discounted(e: &Element, cost: Decimal) -> Decimal {
    if e.flag("discountedcost") {
        cost * DISCOUNT
    } else {
        cost
    }
}

fn list<'e>(e: &'e Element, name: &str) -> impl Iterator<Item = &'e Element> {
    e.child(name).into_iter().flat_map(Element::children)
}

impl Prices<'_> {
    fn formula(&self, e: &Element, vars: &[(&str, Decimal)]) -> Decimal {
        self.ctx.value(e.text("cost"), e.int("rating"), vars).unwrap_or_default()
    }

    /// An item and everything in it. `parents` starts with the item it is in.
    pub fn total(&self, e: &Element, parents: &[&Element]) -> Decimal {
        match Kind::of(e) {
            Some(Kind::Gear) => self.gear(e, parents.first().copied().filter(|p| p.name == "gear")),
            Some(Kind::Armor) => {
                let mods: Decimal = list(e, "armormods").map(|m| self.total(m, &[e])).sum();
                self.own_armor(e) + mods + self.gears(e)
            }
            Some(Kind::ArmorMod) => {
                let armor = parents.first().map_or(Decimal::ZERO, |a| self.own_armor(a));
                let own = match e.flag("included") {
                    true => Decimal::ZERO,
                    false => discounted(e, self.formula(e, &[("Armor Cost", armor), ("Parent Cost", armor)])),
                };
                own + self.gears(e)
            }
            Some(Kind::Weapon) => {
                let parts = list(e, "accessories").chain(list(e, "underbarrel"));
                self.own_weapon(e) + parts.map(|p| self.total(p, &[e])).sum::<Decimal>()
            }
            Some(Kind::Accessory) => self.accessory(e, parents.first().copied()) + self.gears(e),
            Some(Kind::Vehicle) => {
                let parts = ["mods", "weaponmounts"].into_iter().flat_map(|l| list(e, l));
                vehicles::own_cost(e) + parts.map(|p| self.total(p, &[e])).sum::<Decimal>() + self.gears(e)
            }
            Some(Kind::VehicleMod | Kind::MountMod) => {
                let vehicle = parents.last().filter(|v| v.name == "vehicle");
                let rules = self.ctx.sheet.vehicle_rules;
                let mut vars = vehicle.map_or_else(Vec::new, |v| vehicles::names(v, rules, e.text("guid")));
                if let Some(m) = parents.first().filter(|p| p.name == "weaponmount") {
                    let slots: i32 =
                        m.int("slots") + list(m, "weaponmountoptions").map(|o| o.int("slots")).sum::<i32>();
                    vars.push(("Parent Slots", slots.into()));
                    vars.push(("Parent Cost", self.own_mount(m)));
                }
                let own =
                    if e.flag("included") { Decimal::ZERO } else { discounted(e, self.formula(e, &vars)) };
                let ware = list(e, "cyberwares").map(|w| self.total(w, &[]));
                own + ware.sum::<Decimal>() + self.weapons(e)
            }
            Some(Kind::WeaponMount) => {
                let own =
                    if e.flag("included") || e.flag("freecost") { Decimal::ZERO } else { self.own_mount(e) };
                let around: Vec<&Element> = std::iter::once(e).chain(parents.iter().copied()).collect();
                own + list(e, "mods").map(|m| self.total(m, &around)).sum::<Decimal>() + self.weapons(e)
            }
            Some(_) => {
                let vehicle = parents.last().copied().filter(|v| v.name == "vehicle");
                self.ware_in(e, e.text("grade"), parents.first().copied(), vehicle)
            }
            None => Decimal::ZERO,
        }
    }

    fn weapons(&self, e: &Element) -> Decimal {
        list(e, "weapons").map(|w| self.total(w, &[])).sum()
    }

    fn own_mount(&self, e: &Element) -> Decimal {
        let options: Decimal = list(e, "weaponmountoptions").map(|o| o.dec("cost")).sum();
        discounted(e, self.formula(e, &[]) + options)
    }

    fn gears(&self, e: &Element) -> Decimal {
        list(e, "gears").map(|g| self.gear(g, None)).sum()
    }

    /// One piece, without what is in it.
    fn own_gear(&self, e: &Element, parent: Option<&Element>) -> Decimal {
        let one = |p: &Element| self.own_gear(p, None);
        let bunch = |p: &Element| one(p) * p.dec("qty") / p.dec("costfor").max(Decimal::ONE);
        let children: Decimal = match e.text("cost").contains("Children Cost") {
            true => list(e, "children")
                .map(|c| self.own_gear(c, Some(e)) * c.dec("qty") / c.dec("costfor").max(Decimal::ONE))
                .sum(),
            false => Decimal::ZERO,
        };
        let vars = [
            ("Parent Rating", parent.map_or(0, |p| p.int("rating")).into()),
            ("Children Cost", children),
            ("Parent Cost", parent.map(one).unwrap_or_default()),
            ("Gear Cost", parent.map(bunch).unwrap_or_default()),
            ("MinRating", e.dec("minrating")),
        ];
        discounted(e, self.formula(e, &vars))
    }

    fn gear(&self, e: &Element, parent: Option<&Element>) -> Decimal {
        let qty = e.dec("qty");
        let times = parent
            .map(|p| p.text("childcostmultiplier"))
            .filter(|t| !t.is_empty())
            .map_or(Decimal::ONE, parse_dec);
        let own = self.own_gear(e, parent) * qty * times / e.dec("costfor").max(Decimal::ONE);
        own + list(e, "children").map(|c| self.gear(c, Some(e))).sum::<Decimal>() * qty
    }

    fn own_armor(&self, e: &Element) -> Decimal {
        discounted(e, self.formula(e, &[]))
    }

    fn own_weapon(&self, e: &Element) -> Decimal {
        if e.text("category") == "Gear" {
            return Decimal::ZERO;
        }
        discounted(e, self.formula(e, &[]))
    }

    fn accessory(&self, e: &Element, weapon: Option<&Element>) -> Decimal {
        if e.flag("included") {
            return Decimal::ZERO;
        }
        let own = weapon.map(|w| self.own_weapon(w)).unwrap_or_default();
        let total = match e.text("cost").contains("Weapon Total Cost") {
            true => {
                let others = weapon.into_iter().flat_map(|w| list(w, "accessories"));
                let others = others.filter(|a| a.text("guid") != e.text("guid"));
                own + others.map(|a| self.accessory(a, weapon)).sum::<Decimal>()
            }
            false => Decimal::ZERO,
        };
        let vars = [
            ("Weapon Total Cost", total),
            ("Weapon Rating", weapon.map_or(0, |w| w.int("rating")).into()),
            ("Weapon Cost", own),
        ];
        let mut cost = self.formula(e, &vars);
        if let Some(w) = weapon {
            // Some accessories make every other one dearer.
            let factor = |a: &Element| {
                let data = self.ctx.catalog.by_id("weapons", "accessories", a.text("sourceid"));
                data.map_or(0, |d| d.int("accessorycostmultiplier"))
            };
            let times: i32 =
                list(w, "accessories").filter(|a| a.flag("equipped")).map(factor).filter(|f| *f > 1).sum();
            cost *= Decimal::from(times.max(1));
            let doubled: Vec<&str> =
                w.text("doubledcostweaponslots").split('/').filter(|s| !s.is_empty()).collect();
            for m in [e.text("mount"), e.text("extramount")] {
                if doubled.contains(&m) {
                    cost *= Decimal::TWO;
                }
            }
        }
        discounted(e, cost)
    }

    fn grade(&self, e: &Element, grade: &str) -> Decimal {
        let doc = if e.text("improvementsource") == "Bioware" { "bioware" } else { "cyberware" };
        self.ctx.catalog.by_name(doc, "grades", grade).map_or(Decimal::ONE, |g| g.dec("cost"))
    }

    /// The lowest rating of a piece of ware. `parent` is what it is built into.
    pub(crate) fn min_rating(
        &self,
        e: &Element,
        parent: Option<&Element>,
        vehicle: Option<&Element>,
    ) -> Decimal {
        let mut formula = e.text("minrating");
        // Older files have a number here for what depends on attributes.
        if formula.parse::<i32>().is_ok() {
            let data = ["cyberware", "bioware"]
                .into_iter()
                .find_map(|d| self.ctx.catalog.by_name(d, &format!("{d}s"), e.text("name")));
            formula = data.map(|d| d.text("minrating")).filter(|f| f.contains('{')).unwrap_or(formula);
        }
        let formula = formula.replace("MinimumAGI", "{AGIMinimum}").replace("MinimumSTR", "{STRMinimum}");
        self.ctx.value(&formula, 0, &limb_minimum(parent, vehicle)).unwrap_or(Decimal::ONE)
    }

    fn ware(&self, e: &Element, grade: &str, parent: Option<&Element>) -> Decimal {
        self.ware_in(e, grade, parent, None)
    }

    fn ware_in(
        &self,
        e: &Element,
        grade: &str,
        parent: Option<&Element>,
        vehicle: Option<&Element>,
    ) -> Decimal {
        let raw = |p: &Element| self.ctx.value(p.text("cost"), p.int("rating"), &[]).unwrap_or_default();
        let gears = |p: Option<&Element>| p.map(|p| self.gears(p)).unwrap_or_default();
        let children: Decimal = match e.text("cost").contains("Children Cost") {
            true => list(e, "children").map(|c| self.ware(c, grade, Some(e))).sum(),
            false => Decimal::ZERO,
        };
        let vars = [
            ("Parent Gear Cost", gears(parent)),
            ("Children Cost", children),
            ("Parent Cost", parent.map(raw).unwrap_or_default()),
            ("Gear Cost", gears(Some(e))),
            ("MinRating", self.min_rating(e, parent, vehicle)),
        ];
        let base = self.formula(e, &vars);
        let mut cost = discounted(e, base * self.grade(e, grade));
        if e.flag("isgeneware") {
            cost *= self.geneware;
        }
        for c in list(e, "children").filter(|c| c.text("capacity") != "[*]") {
            cost += match c.text("cost").strip_prefix('*') {
                Some(times) => {
                    let times = self.ctx.value(times, c.int("rating"), &[]).unwrap_or(Decimal::ONE);
                    base * (times - Decimal::ONE)
                }
                None => self.ware(c, grade, Some(e)),
            };
        }
        cost += self.gears(e);
        if e.flag("suite") {
            cost * DISCOUNT
        } else {
            cost
        }
    }

    // ---- availability and capacity ----

    /// How hard it is to get: the number and `R`, `F` or nothing.
    /// `min` is the lowest rating it comes in.
    pub fn availability(
        &self,
        avail: &str,
        (rating, min): (i32, Decimal),
        ware: Option<(Kind, &str)>,
    ) -> (i32, &'static str) {
        let a = crate::expr::fixed_value(avail, rating).trim_end_matches(" or Gear");
        let (a, suffix) = match a.chars().last() {
            Some('R') => (&a[..a.len() - 1], "R"),
            Some('F') => (&a[..a.len() - 1], "F"),
            _ => (a, ""),
        };
        let mut n = self.ctx.value(a, rating, &[("MinRating", min)]).unwrap_or_default();
        if let Some((kind, grade)) = ware {
            let found = self.ctx.catalog.by_name(kind.list().0, "grades", grade);
            n += found.map_or(Decimal::ZERO, |g| parse_dec(g.text("avail").trim_start_matches('+')));
        }
        (round_away(n).max(0), suffix)
    }

    /// How much an item can hold, and how much of that is used. `None` for
    /// things that have no such number.
    pub fn capacity(&self, e: &Element) -> Option<(Decimal, Decimal)> {
        let number = |e: &Element, s: &str| {
            let s = crate::expr::fixed_value(s, e.int("rating"));
            self.ctx.value(s.trim_matches(['[', ']']), e.int("rating"), &[("MinRating", Decimal::ONE)])
        };
        let holds = |e: &Element, s: &str| {
            let first = s.split("/[").next().unwrap_or("");
            (!first.starts_with('[') && !first.starts_with("FixedValues(["))
                .then(|| number(e, first))
                .flatten()
        };
        // What a part takes up: the number in brackets.
        let takes = |c: &Element, field: &str| {
            if c.flag("included") || !c.text("parentid").is_empty() && c.text("parentid") == e.text("guid") {
                return Decimal::ZERO;
            }
            let s = c.text(field);
            let s = s.split_once("/[").map_or(s, |(_, b)| b);
            let plain = !c.text(field).contains('[');
            if plain {
                Decimal::ZERO
            } else {
                number(c, s).unwrap_or_default()
            }
        };
        match Kind::of(e)? {
            Kind::Gear => {
                let used: Decimal = list(e, "children").map(|c| takes(c, "capacity") * c.dec("qty")).sum();
                Some((holds(e, e.text("capacity"))?, used))
            }
            Kind::Armor => {
                let mods = list(e, "armormods").map(|m| takes(m, "armorcapacity").max(Decimal::ZERO));
                let gears = list(e, "gears").map(|g| takes(g, "armorcapacity") * g.dec("qty"));
                let own = holds(e, e.text("armorcapacity"))?;
                // Softweave makes room instead of taking it.
                let more = list(e, "armormods").filter_map(|m| {
                    let s = m.text("armorcapacity").trim_matches(['[', ']']).strip_prefix('-')?;
                    let v = self.ctx.value(s, m.int("rating"), &[("Capacity", own)]);
                    Some(v.unwrap_or_else(|| (own / Decimal::TWO).ceil()))
                });
                Some((own + more.sum::<Decimal>(), mods.chain(gears).sum()))
            }
            Kind::Cyberware | Kind::Bioware => {
                let parts = list(e, "children").chain(list(e, "gears"));
                Some((holds(e, e.text("capacity"))?, parts.map(|c| takes(c, "capacity")).sum()))
            }
            _ => None,
        }
        .filter(|(holds, used)| !holds.is_zero() || !used.is_zero())
    }
}

// ---- finding items ----

/// The way to an item: a section of the character, then positions among the
/// nodes of each element on the way.
pub type Path = Vec<usize>;

/// Finds an item by guid among everything the character owns.
pub fn find(ch: &Character, guid: &str) -> Option<Path> {
    fn walk(e: &Element, guid: &str, path: &mut Path) -> bool {
        for (i, n) in e.nodes.iter().enumerate() {
            let Node::Element(c) = n else { continue };
            path.push(i);
            let is_item = Kind::of(c).is_some();
            if is_item && c.text("guid") == guid {
                return true;
            }
            if (is_item || INSIDE.contains(&c.name.as_str())) && walk(c, guid, path) {
                return true;
            }
            path.pop();
        }
        false
    }
    if guid.is_empty() {
        return None;
    }
    ch.root.nodes.iter().enumerate().find_map(|(i, n)| {
        let Node::Element(s) = n else { return None };
        if !matches!(s.name.as_str(), "gears" | "armors" | "weapons" | "cyberwares" | "vehicles") {
            return None;
        }
        let mut path = vec![i];
        walk(s, guid, &mut path).then_some(path)
    })
}

/// The items on the way to an item, the outermost first and it itself last.
pub fn chain<'c>(ch: &'c Character, path: &[usize]) -> Vec<&'c Element> {
    let mut at = &ch.root;
    let mut out = Vec::new();
    for i in path {
        let Some(Node::Element(e)) = at.nodes.get(*i) else {
            break;
        };
        if Kind::of(e).is_some() {
            out.push(e);
        }
        at = e;
    }
    out
}

pub fn at_mut<'c>(ch: &'c mut Character, path: &[usize]) -> Option<&'c mut Element> {
    let mut at = &mut ch.root;
    for i in path {
        at = match at.nodes.get_mut(*i)? {
            Node::Element(e) => e,
            _ => return None,
        };
    }
    Some(at)
}
