//! Buys, sells, wears and undoes things with the real game data.

use std::path::Path;

use chummer_core::advance::Advance;
use chummer_core::catalog::Catalog;
use chummer_core::character::{Character, Currency};
use chummer_core::dom::Element;
use chummer_core::engine::{compute, Sheet};
use chummer_core::items::{find, Kind, Make};
use chummer_core::settings::Settings;
use chummer_core::shop::{Order, Receipt, Rules};
use chummer_data::*;
use rust_decimal::Decimal;

const FREE: Make<'static> = Make {
    options: &[],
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
};
const DAY: &str = "2080-05-01T20:00:00";

struct Table {
    catalog: Catalog,
    settings: Settings,
    ch: Character,
    lenient: bool,
}

impl Table {
    /// A created character of Chummer's with plenty to spend.
    fn new(file: &str) -> Table {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = load_catalog(&root.join("Chummer/data")).unwrap();
        let mut ch = load_character(&root.join("Chummer.Tests/TestFiles").join(file)).unwrap();
        ch.record_manual(Currency::Nuyen, 5_000_000.into(), "test", DAY).unwrap();
        ch.record_manual(Currency::Karma, 500.into(), "test", DAY).unwrap();
        Table { settings: Settings::default(), catalog, ch, lenient: false }
    }

    fn rules(&self) -> Rules<'_> {
        Rules { lenient: self.lenient, ..Rules::new(&self.settings, &self.catalog) }
    }

    fn sheet(&self) -> Sheet {
        compute(&self.ch, &self.settings, &self.catalog)
    }

    fn try_buy(&mut self, kind: Kind, name: &str, into: &str, make: Make) -> Result<Receipt, String> {
        let (doc, list) = kind.list();
        let data = self.catalog.by_name(doc, list, name).unwrap_or_else(|| panic!("no {name}"));
        let zero = Decimal::ZERO;
        let order = Order { kind, data, make, into, markup: zero, discount: false, free: false, stack: true };
        let mut ch = self.ch.clone();
        let r = self.rules().buy(&mut ch, &order, DAY);
        self.ch = ch;
        r
    }

    fn buy(&mut self, kind: Kind, name: &str, into: &str, make: Make) -> Receipt {
        self.try_buy(kind, name, into, make).unwrap()
    }

    fn undo_last(&mut self) {
        let last = self.ch.items("expenses", "expense").last().unwrap().text("guid").to_string();
        let mut ch = self.ch.clone();
        self.rules().undo(&mut ch, &last).unwrap();
        self.ch = ch;
    }

    fn item(&self, guid: &str) -> &Element {
        let path = find(&self.ch, guid).unwrap();
        chummer_core::items::chain(&self.ch, &path).last().unwrap()
    }

    fn change(&mut self, f: impl FnOnce(&Rules, &mut Character)) {
        let mut ch = self.ch.clone();
        f(&self.rules(), &mut ch);
        self.ch = ch;
    }
}

impl Table {
    fn weapon(&self, guid: &str) -> chummer_core::weapons::Weapon {
        self.sheet().weapons.into_iter().find(|w| w.guid == guid).unwrap()
    }

    /// Damage, armor piercing and accuracy.
    fn hits(&self, guid: &str) -> String {
        let w = self.weapon(guid);
        format!("{} {} {}", w.damage.text, w.ap.text, w.accuracy.text)
    }

    fn rounds(&mut self, name: &str, choice: &'static str, n: i32) -> String {
        self.buy(Kind::Gear, name, "", Make { qty: n.into(), choice, ..FREE }).guid
    }
}

fn rated(rating: i32) -> Make<'static> {
    Make { rating, ..Make::default() }
}

/// Everything in the shop can be bought by someone rich, survives a save,
/// and leaves nothing behind when it is taken back.
#[test]
fn everything_can_be_bought_and_taken_back() {
    let mut table = Table::new("Wesson.chum5");
    // Not everything goes with everything; that is another test.
    table.lenient = true;
    let mut start = table.ch.clone();
    start.root.set("nuyen", 900_000_000);
    table.rules().refresh(&mut start);
    let sheet = compute(&start, &table.settings, &table.catalog);
    let all: Vec<(Kind, &Element)> = Kind::ALL
        .into_iter()
        .filter(|k| k.section().is_some())
        .flat_map(|k| table.catalog.list(k.list().0, k.list().1).map(move |d| (k, d)))
        .filter(|(_, d)| d.child("hide").is_none() && d.child("requireparent").is_none())
        .filter(|(_, d)| !d.text("name").starts_with("Essence"))
        .collect();
    let part = |some: &[(Kind, &Element)]| -> Vec<Option<String>> {
        some.iter().filter_map(|(k, d)| there_and_back(&table, &start, &sheet, *k, d)).collect()
    };
    let part = &part;
    let results: Vec<Option<String>> = std::thread::scope(|scope| {
        let threads: Vec<_> = all.chunks(all.len() / 4 + 1).map(|c| scope.spawn(move || part(c))).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    let bought = results.len();
    let failed: Vec<String> = results.into_iter().flatten().collect();
    assert!(failed.is_empty(), "{} of {bought}:\n{}", failed.len(), failed.join("\n"));
    assert!(bought > 1500, "{bought}");
}

/// `None` if it cannot be bought, otherwise what went wrong, if anything.
fn there_and_back(
    t: &Table,
    start: &Character,
    sheet: &Sheet,
    kind: Kind,
    data: &Element,
) -> Option<Option<String>> {
    let name = data.text("name");
    let mut ch = start.clone();
    let make = Make { rating: 1, side: "Left", ..Make::default() };
    let zero = Decimal::ZERO;
    let order =
        Order { kind, data, make, into: "", markup: zero, discount: false, free: false, stack: false };
    let receipt = match t.rules().buy(&mut ch, &order, DAY) {
        Err(e) if e.contains("essence") => return None,
        Err(e) => return Some(Some(format!("{name}: {e}"))),
        Ok(r) => r,
    };
    if Character::parse(&ch.to_xml()).unwrap() != ch {
        return Some(Some(format!("{name}: does not survive a save")));
    }
    if receipt.cost.is_zero() {
        return Some(None);
    }
    let last = ch.items("expenses", "expense").last().unwrap().text("guid").to_string();
    if let Err(e) = t.rules().undo(&mut ch, &last) {
        return Some(Some(format!("{name}: undo: {e}")));
    }
    let lists = ["gears", "armors", "weapons", "cyberwares", "vehicles", "limitmodifiers"];
    let n = |c: &Character, l: &str| c.root.child(l).map_or(0, |l| l.children().count());
    let left: Vec<&str> = lists.into_iter().filter(|l| n(&ch, l) != n(start, l)).collect();
    let improvements = |c: &Character| {
        let l = c.items("improvements", "improvement");
        l.filter(|i| i.text("improvementsource") != "EssenceLoss").count()
    };
    let money = ch.balance(Currency::Nuyen) == start.balance(Currency::Nuyen);
    if !left.is_empty() || improvements(&ch) != improvements(start) || !money {
        return Some(Some(format!("{name}: leaves something behind: {left:?}")));
    }
    let magic = |s: &Sheet| s.attribute("MAG").map(|a| a.total);
    let after = compute(&ch, &t.settings, &t.catalog);
    let changed = !kind.is_ware() && magic(&after) != magic(sheet);
    Some(changed.then(|| format!("{name}: changed Magic")))
}

#[test]
fn armor_with_mods_is_worn_and_sold() {
    let mut t = Table::new("Wesson.chum5");
    let money = t.ch.balance(Currency::Nuyen);
    let armor = t.buy(Kind::Armor, "Armor Jacket", "", Make::default());
    assert_eq!(armor.cost, 1000.into());
    let fire = t.buy(Kind::ArmorMod, "Fire Resistance", &armor.guid, rated(3));
    assert_eq!(fire.cost, 750.into());
    assert!(fire.warnings.is_empty(), "{:?}", fire.warnings);
    let more = t.buy(Kind::ArmorMod, "Chemical Protection", &armor.guid, rated(6));
    assert!(more.warnings.is_empty());
    let much = t.buy(Kind::ArmorMod, "Insulation", &armor.guid, rated(6));
    assert_eq!(much.warnings.len(), 1, "12 is what a jacket holds");
    t.undo_last();

    let count = |t: &Table| {
        let on = |i: &&Element| i.text("sourcename") == fire.guid && i.int("enabled") == 1;
        t.ch.items("improvements", "improvement").filter(on).count()
    };
    assert_eq!(count(&t), 1);
    t.change(|r, ch| r.set_equipped(ch, &armor.guid, false));
    assert_eq!(count(&t), 0);
    t.change(|r, ch| r.set_equipped(ch, &armor.guid, true));
    assert_eq!(count(&t), 1);

    let spent = money - t.ch.balance(Currency::Nuyen);
    let mut got = Decimal::ZERO;
    t.change(|r, ch| got = r.sell(ch, &armor.guid, 50.into(), DAY).unwrap());
    assert_eq!(got * Decimal::TWO, spent);
    assert_eq!(count(&t), 0);
    assert!(find(&t.ch, &armor.guid).is_none());
}

#[test]
fn accessories_take_mounts_and_cost_by_the_weapon() {
    let mut t = Table::new("Wesson.chum5");
    let gun = t.buy(Kind::Weapon, "Ares Predator V", "", Make::default());
    assert_eq!(gun.cost, 725.into());
    let barrel = Make { mount: "Barrel", ..Make::default() };
    let silencer = t.buy(Kind::Accessory, "Silencer/Suppressor", &gun.guid, barrel);
    assert_eq!(silencer.cost, 500.into());
    let gun = t.item(&gun.guid);
    let (slots, used) = chummer_core::items::mounts(gun);
    assert!(slots.contains(&"Top"), "{slots:?}");
    assert_eq!(used, ["Barrel"]);
    // The built-in smartgun cannot be sold.
    let built_in = gun.child("accessories").unwrap().children().next().unwrap().text("guid").to_string();
    t.change(|r, ch| assert!(r.remove(ch, &built_in).is_err()));
}

#[test]
fn ware_costs_essence_and_money_by_its_grade() {
    let mut t = Table::new("Glessner.chum5");
    let before = t.sheet();
    let alpha = Make { rating: 1, grade: "Alphaware", ..Make::default() };
    let r = t.buy(Kind::Cyberware, "Wired Reflexes", "", alpha);
    assert_eq!(r.cost, 46_800.into(), "39,000 at 120%");
    let after = t.sheet();
    assert_eq!(before.essence - after.essence, Decimal::new(16, 1));
    assert_eq!(after.total("REA"), before.total("REA") + 1);
    assert_eq!(after.initiative.dice, before.initiative.dice + 1);
    // Two points of Magic are gone, and stay gone when the ware does.
    let magic = |s: &Sheet| s.attribute("MAG").map(|a| (a.total, a.max)).unwrap();
    assert_eq!(magic(&after), (magic(&before).0 - 2, magic(&before).1 - 2));
    t.change(|r2, ch| r2.remove(ch, &r.guid).unwrap());
    let removed = t.sheet();
    assert_eq!(removed.essence, after.essence, "removing ware leaves a hole");
    assert_eq!(removed.total("REA"), before.total("REA"));
    assert_eq!(magic(&removed), magic(&after));
    // New ware fills the hole first.
    let r = t.buy(Kind::Cyberware, "Datajack", "", Make::default());
    assert_eq!(t.sheet().essence, after.essence);
    assert!(r.missing.is_empty());
}

#[test]
fn a_pair_gives_its_bonus_once() {
    let mut t = Table::new("Wesson.chum5");
    // Three hands need a gamemaster's blessing.
    t.lenient = true;
    let pairs = |t: &Table| {
        let l = t.ch.items("improvements", "improvement");
        l.filter(|i| i.text("sourcename").ends_with("Pair")).count()
    };
    let side = |side| Make { side, ..Make::default() };
    let arm = "Synthetic Lower Arm";
    let a = t.buy(Kind::Cyberware, arm, "", side("Left"));
    assert_eq!(pairs(&t), 0);
    t.buy(Kind::Cyberware, arm, "", side("Right"));
    assert_eq!(pairs(&t), 1);
    t.buy(Kind::Cyberware, arm, "", side("Left"));
    assert_eq!(pairs(&t), 1);
    t.change(|r, ch| r.remove(ch, &a.guid).unwrap());
    assert_eq!(pairs(&t), 1);
    // Two left hands are no pair of hands.
    let claws = "Claws, Fixed (Hands)";
    t.buy(Kind::Bioware, claws, "", side("Left"));
    t.buy(Kind::Bioware, claws, "", side("Left"));
    assert_eq!(pairs(&t), 1);
    t.buy(Kind::Bioware, claws, "", side("Right"));
    assert_eq!(pairs(&t), 2);
}

/// The data files name conditions by a key; players should see words.
#[test]
fn conditions_are_in_words() {
    let mut t = Table::new("Wesson.chum5");
    t.buy(Kind::Gear, "Medkit", "", rated(6));
    let all = t.sheet().situational;
    assert!(all.iter().any(|s| s.contains("First Aid")), "{all:?}");
    assert!(!all.iter().any(|s| s.contains("LimitCondition")), "{all:?}");
}

#[test]
fn piles_grow_and_shrink() {
    let mut t = Table::new("Wesson.chum5");
    let ten = |n: i32| Make { qty: n.into(), choice: "Heavy Pistols", ..Make::default() };
    let a = t.buy(Kind::Gear, "Ammo: APDS", "", ten(10));
    assert_eq!(a.cost, 120.into());
    let b = t.buy(Kind::Gear, "Ammo: APDS", "", ten(30));
    assert_eq!((b.guid.as_str(), b.cost), (a.guid.as_str(), 360.into()));
    assert_eq!(t.item(&a.guid).int("qty"), 40);
    t.undo_last();
    assert_eq!(t.item(&a.guid).int("qty"), 10);
    t.undo_last();
    assert!(find(&t.ch, &a.guid).is_none());
}

#[test]
fn too_little_money_changes_nothing() {
    let mut t = Table::new("Wesson.chum5");
    t.ch.root.set("nuyen", 10);
    let before = t.ch.clone();
    let e = t.try_buy(Kind::Armor, "Armor Jacket", "", Make::default()).unwrap_err();
    assert!(e.contains("1000¥"), "{e}");
    assert_eq!(t.ch, before);
}

#[test]
fn karma_buys_and_can_be_had_back() {
    let mut t = Table::new("Wesson.chum5");
    let start = t.ch.clone();
    let sheet = t.sheet();
    let skill = |s: &Sheet, n: &str| s.skills.iter().find(|x| x.name == n).unwrap().clone();
    let first = sheet
        .skills
        .iter()
        .find(|s| !s.knowledge && s.learned == 0 && s.group.is_empty() && s.enabled)
        .unwrap();
    let known = sheet.skills.iter().find(|s| !s.knowledge && s.learned > 1 && s.raise.is_some()).unwrap();
    let body = sheet.attribute("BOD").unwrap();
    let spell = t.catalog.by_name("spells", "spells", "Manabolt").unwrap().text("id").to_string();

    let steps = [
        (Advance::Skill(first.guid.clone()), 2),
        (Advance::Skill(known.guid.clone()), (known.learned + 1) * 2),
        (Advance::Attribute("BOD".into()), (body.natural + 1) * 5),
        (Advance::Specialize(first.guid.clone(), "Testing".into()), 7),
        (Advance::NewKnowledge("Test Pubs".into(), "Street".into()), 1),
        (Advance::Spell(spell, String::new()), 5),
    ];
    for (what, cost) in &steps {
        t.change(|r, ch| assert_eq!(r.advance(ch, what, DAY), Ok(*cost), "{what:?}"));
    }
    let after = t.sheet();
    assert_eq!(skill(&after, &first.name).learned, 1);
    assert_eq!(skill(&after, &first.name).specializations, [("Testing".to_string(), 2)]);
    assert_eq!(skill(&after, &known.name).learned, known.learned + 1);
    assert_eq!(after.attribute("BOD").unwrap().natural, body.natural + 1);
    assert_eq!(skill(&after, "Test Pubs").learned, 1);
    assert!(t.ch.items("spells", "spell").any(|s| s.text("name") == "Manabolt"));
    t.change(|r, ch| assert!(r.advance(ch, &steps[3].0, DAY).is_err(), "the same specialization twice"));

    for _ in &steps {
        t.undo_last();
    }
    assert_eq!(t.ch.balance(Currency::Karma), start.balance(Currency::Karma));
    assert_eq!(compute(&start, &t.settings, &t.catalog).skills.len(), t.sheet().skills.len());
    assert_eq!(t.sheet().attribute("BOD").unwrap().natural, body.natural);
}

/// Values worked out by hand from the books: an Ares Predator V is 5 (7), 8P,
/// -1, and this character has +1 accuracy with pistols.
#[test]
fn ammunition_changes_what_a_gun_does() {
    let mut t = Table::new("Wesson.chum5");
    let gun = t.buy(Kind::Weapon, "Ares Predator V", "", FREE).guid;
    assert_eq!(t.hits(&gun), "8P -1 8");
    for (ammo, result) in [
        ("Ammo: APDS", "8P -5 8"),
        ("Ammo: EX-Explosive Rounds", "10P -2 8"),
        ("Ammo: Gel Rounds", "8S - 8"),
        ("Ammo: Stick-n-Shock", "6S(e) -5 8"),
        ("Ammo: Flechette Rounds", "10P(f) +4 8"),
        ("Ammo: Hollow Points", "9P +1 8"),
    ] {
        let id = t.rounds(ammo, "Heavy Pistols", 10);
        t.change(|r, ch| assert_eq!(r.load(ch, &gun, &id, 15), Ok(10)));
        assert_eq!(t.hits(&gun), result, "{ammo}");
    }
    // Rifle rounds stay out.
    let other = t.rounds("Ammo: APDS", "Assault Rifles", 10);
    t.change(|r, ch| assert!(r.load(ch, &gun, &other, 5).is_err()));
}

#[test]
fn a_smartlink_needs_wireless() {
    let mut t = Table::new("Wesson.chum5");
    let gun = t.buy(Kind::Weapon, "Ares Predator V", "", FREE).guid;
    let pool = |t: &Table| t.weapon(&gun).pool.unwrap().value;
    let before = pool(&t);
    assert_eq!(t.weapon(&gun).wireless, Some(false));
    t.change(|r, ch| assert!(r.set_weapon_wireless(ch, &gun, true).is_empty()));
    // This one is in the glasses: 1 die, not 2.
    assert_eq!(pool(&t), before + 1);
    t.change(|r, ch| assert!(r.set_weapon_wireless(ch, &gun, false).is_empty()));
    assert_eq!(pool(&t), before);
}

#[test]
fn shots_come_from_the_pile_and_go_back() {
    let mut t = Table::new("Wesson.chum5");
    let gun = t.buy(Kind::Weapon, "Ares Predator V", "", FREE).guid;
    let pile = t.rounds("Ammo: APDS", "Heavy Pistols", 40);
    let all = |t: &Table| -> Decimal {
        t.ch.items("gears", "gear").filter(|g| g.text("name") == "Ammo: APDS").map(|g| g.dec("qty")).sum()
    };
    assert_eq!(t.weapon(&gun).holds, [15]);
    t.change(|r, ch| assert_eq!(r.load(ch, &gun, &pile, 15), Ok(15)));
    assert_eq!((t.item(&pile).int("qty"), all(&t)), (25, 40.into()));
    t.change(|r, ch| assert_eq!(r.fire(ch, &gun, 6), Ok(9)));
    assert_eq!((t.weapon(&gun).loaded.unwrap().shots, all(&t)), (9, 34.into()));
    t.change(|r, ch| assert!(r.fire(ch, &gun, 10).is_err()));

    // What is loaded is kept in the file the way Chummer does.
    let clip = t.item(&gun).child("clips").unwrap().child("clip").unwrap().clone();
    assert_eq!((clip.int("count"), t.item(clip.text("id")).int("qty")), (9, 9));
    assert_eq!(Character::parse(&t.ch.to_xml()).unwrap(), t.ch);

    // More of the same goes to the pile, not into the gun.
    t.rounds("Ammo: APDS", "Heavy Pistols", 10);
    assert_eq!((t.item(&pile).int("qty"), t.weapon(&gun).loaded.unwrap().shots), (35, 9));

    // Topping up, unloading, and the last shot.
    t.change(|r, ch| assert_eq!(r.load(ch, &gun, &pile, 15), Ok(15)));
    assert_eq!(all(&t), 44.into());
    t.change(|r, ch| r.unload(ch, &gun).map(|_| ()).unwrap());
    assert_eq!((t.weapon(&gun).loaded, t.item(&pile).int("qty")), (None, 44));
    t.change(|r, ch| assert_eq!(r.load(ch, &gun, &pile, 1), Ok(1)));
    t.change(|r, ch| assert_eq!(r.fire(ch, &gun, 1), Ok(0)));
    assert_eq!((t.weapon(&gun).loaded, all(&t)), (None, 43.into()));

    // Selling the loaded rounds empties the gun.
    t.change(|r, ch| assert_eq!(r.load(ch, &gun, &pile, 5), Ok(5)));
    let loaded = t.weapon(&gun).loaded.unwrap().guid;
    t.change(|r, ch| r.remove(ch, &loaded).unwrap());
    assert_eq!(t.weapon(&gun).loaded, None);
}

/// Recoil: 2 of the Ares Alpha, the best of each kind of accessory, and a
/// third of Strength plus 1. Unfolded legs count apart.
#[test]
fn accessories_add_up() {
    let mut t = Table::new("Wesson.chum5");
    let gun = t.buy(Kind::Weapon, "Ares Alpha", "", FREE).guid;
    let number = |t: &Table| t.weapon(&gun).rc.text.clone();
    let strength = t.sheet().attribute("STR").unwrap().total;
    let base = 2 + (strength + 2) / 3 + 1;
    assert_eq!(number(&t), base.to_string());
    t.buy(Kind::Accessory, "Bipod", &gun, Make { mount: "Under", ..FREE });
    assert_eq!(number(&t), format!("{base} ({})", base + 2));
    t.buy(Kind::Accessory, "Gas-Vent 3 System", &gun, Make { mount: "Barrel", ..FREE });
    assert_eq!(number(&t), format!("{} ({})", base + 3, base + 5));
    assert_eq!(t.weapon(&gun).mode.text, "SA/BF/FA");
    // The grenade launcher under it is a weapon of its own.
    let all = t.sheet().weapons;
    let launcher = all.iter().find(|w| w.part_of == "Ares Alpha").unwrap();
    assert_eq!((&*launcher.skill, &*launcher.ammo.text), ("Heavy Weapons", "6(c)"));

    let gun = t.buy(Kind::Weapon, "Ares Predator V", "", FREE).guid;
    let range = &t.weapon(&gun).ranges[0];
    assert_eq!(range.bands, ["0-5", "6-20", "21-40", "41-60"]);
    assert_eq!(t.weapon(&gun).range_dice, [0, -1, -3, -6]);
}

#[test]
fn what_does_not_fit_is_refused() {
    let mut t = Table::new("Wesson.chum5");
    let gun = t.buy(Kind::Weapon, "Ares Predator V", "", FREE).guid;
    let no = |t: &mut Table, kind, name: &str, into: &str| t.try_buy(kind, name, into, FREE).unwrap_err();

    // Shock pads are for long arms.
    let e = no(&mut t, Kind::Accessory, "Shock Pad", &gun);
    assert!(e.starts_with("Only for: ") && e.contains("Shotguns"), "{e}");
    // Speed loaders are for revolvers.
    let e = no(&mut t, Kind::Accessory, "Speed Loader", &gun);
    assert!(e.contains("(cy)"), "{e}");
    // A second bone lacing, and one of the same.
    t.buy(Kind::Cyberware, "Bone Lacing (Plastic)", "", FREE);
    let e = no(&mut t, Kind::Cyberware, "Bone Lacing (Titanium)", "");
    assert_eq!(e, "Does not go with Bone Lacing (Plastic)");
    let e = no(&mut t, Kind::Cyberware, "Bone Lacing (Plastic)", "");
    assert_eq!(e, "Bone Lacing (Plastic) is there already");
    // One arm to a side.
    let arm = |side| Make { side, ..FREE };
    t.buy(Kind::Cyberware, "Obvious Lower Arm", "", arm("Left"));
    assert!(t.try_buy(Kind::Cyberware, "Obvious Lower Arm", "", arm("Left")).is_err());
    t.buy(Kind::Cyberware, "Obvious Lower Arm", "", arm("Right"));
    // A gamemaster may have it otherwise, and is told.
    t.lenient = true;
    let r = t.buy(Kind::Cyberware, "Bone Lacing (Titanium)", "", FREE);
    assert_eq!(r.warnings, ["Does not go with Bone Lacing (Plastic)"]);
}

#[test]
fn spells_ask_for_what_the_book_says() {
    let mut t = Table::new("Munin_Career.chum5");
    let id = |name: &str| t.catalog.by_name("spells", "spells", name).unwrap().text("id").to_string();
    let boil = Advance::Spell(id("Boil Blood"), String::new());
    let mut ch = t.ch.clone();
    let e = t.rules().advance(&mut ch, &boil, DAY).unwrap_err();
    assert_eq!(e, "Needs Sacrifice and Blood Magic");
    t.lenient = true;
    t.rules().advance(&mut ch, &boil, DAY).unwrap();
}

#[test]
fn drones_carry_and_change() {
    let mut t = Table::new("Wesson.chum5");
    t.settings.vehicles.rigger5 = true;
    let drone = t.buy(Kind::Vehicle, "MCT-Nissan Roto-drone (Medium)", "", FREE);
    assert_eq!(drone.cost, 5000.into());
    let of = |t: &Table| {
        let v = t.item(&drone.guid);
        chummer_core::vehicles::numbers(v, t.sheet().vehicle_rules, "")
    };
    let before = of(&t);
    // Parts that came with it stay in it.
    let sensors = t.item(&drone.guid).child("gears").unwrap().child("gear").unwrap();
    assert_eq!((sensors.text("name"), sensors.int("rating")), ("Sensor Array", before.sensor));
    let sensors = sensors.text("guid").to_string();
    t.change(|r, ch| assert!(r.remove(ch, &sensors).is_err()));

    let better = t.buy(Kind::VehicleMod, "Handling Enhancement", &drone.guid, rated(1));
    assert_eq!(of(&t).handling.0, before.handling.0 + 1);
    assert!(better.cost > Decimal::ZERO && better.warnings.is_empty(), "{better:?}");
    t.undo_last();
    assert_eq!(of(&t), before);
    let better = t.buy(Kind::VehicleMod, "Sensor Enhancement", &drone.guid, rated(5));
    assert_eq!((of(&t).sensor, t.item(&sensors).int("rating")), (5, 5));
    t.change(|r, ch| r.remove(ch, &better.guid).unwrap());
    assert_eq!(t.item(&sensors).int("rating"), before.sensor);

    // Heavy, in a turret, remote, concealed: 4000 + 5000 + 4000.
    let options = ["Concealed", "Turret", "Remote"];
    let mount = t.buy(Kind::WeaponMount, "Heavy", &drone.guid, Make { options: &options, ..FREE });
    assert_eq!(mount.cost, 13000.into());
    assert_eq!(chummer_core::vehicles::mount_name(t.item(&mount.guid)), "Heavy (Concealed, Turret, Remote)");
    assert_eq!(mount.warnings.len(), 1, "ten slots of seven: {:?}", mount.warnings);
    assert!(t.try_buy(Kind::Weapon, "Combat Knife", &mount.guid, FREE).is_err());
    let money = t.ch.balance(Currency::Nuyen);
    let gun = t.buy(Kind::Weapon, "Ares Alpha", &mount.guid, FREE);
    assert!(t.try_buy(Kind::Weapon, "Ares Alpha", &mount.guid, FREE).is_err(), "one weapon to a mount");
    let x = t.ch.items("expenses", "expense").last().unwrap();
    assert_eq!(x.text("reason"), "Purchased Vehicle Weapon Ares Alpha");
    let soft = Make { rating: 3, choice: "Ares Alpha", ..FREE };
    let soft = t.buy(Kind::Gear, "[Weapon] Targeting Autosoft", &drone.guid, soft);
    assert_eq!(t.item(&soft.guid).text("extra"), "Ares Alpha");

    let w = t.weapon(&gun.guid);
    assert_eq!(w.vehicle, "MCT-Nissan Roto-drone (Medium)");
    assert_eq!(w.pilot_pool.unwrap().value, of(&t).pilot + 3);
    // Its rounds are those the drone carries, not those in a pocket.
    let round = |into| Order {
        kind: Kind::Gear,
        data: t.catalog.by_name("gear", "gears", "Ammo: Regular Ammo").unwrap(),
        make: Make { qty: 50.into(), choice: "Assault Rifles", ..FREE },
        into,
        markup: Decimal::ZERO,
        discount: false,
        free: false,
        stack: true,
    };
    let mut ch = t.ch.clone();
    let mine = t.rules().buy(&mut ch, &round(""), DAY).unwrap().guid;
    let its = t.rules().buy(&mut ch, &round(&drone.guid), DAY).unwrap().guid;
    assert!(t.rules().load(&mut ch, &gun.guid, &mine, 42).is_err());
    assert_eq!(t.rules().load(&mut ch, &gun.guid, &its, 42), Ok(42));
    assert_eq!(t.rules().fire(&mut ch, &gun.guid, 10), Ok(32));
    let left = t.rules().unload(&mut ch, &gun.guid).unwrap();
    assert_eq!(left, its);
    let path = find(&ch, &its).unwrap();
    let chain = chummer_core::items::chain(&ch, &path);
    assert_eq!((&*chain[0].name, chain.last().unwrap().dec("qty")), ("vehicle", 40.into()));

    t.undo_last();
    t.undo_last();
    assert_eq!(t.ch.balance(Currency::Nuyen), money);
    t.change(|r, ch| r.remove(ch, &drone.guid).unwrap());
    assert!(find(&t.ch, &drone.guid).is_none());
}

/// Every modification fits some vehicle, does what it says it costs, and
/// leaves nothing behind.
#[test]
fn every_vehicle_mod_can_be_bought_and_taken_back() {
    let mut t = Table::new("Wesson.chum5");
    t.settings.vehicles.drone_mods = true;
    t.lenient = true;
    let car = t.buy(Kind::Vehicle, "Ford Americar (Sedan)", "", FREE).guid;
    let drone = t.buy(Kind::Vehicle, "MCT-Nissan Roto-drone (Medium)", "", FREE).guid;
    let start = t.ch.to_xml();
    for kind in [Kind::VehicleMod, Kind::WeaponMount] {
        let (doc, list) = kind.list();
        let names: Vec<(String, bool)> = t
            .catalog
            .list(doc, list)
            .filter(|d| kind == Kind::VehicleMod || d.text("category") == "Size")
            .map(|d| (d.text("name").to_string(), d.child("optionaldrone").is_some()))
            .collect();
        for (name, for_drones) in names {
            let into = if for_drones { &drone } else { &car };
            let make = Make { rating: 1, choice: "x", price: Some(100.into()), ..FREE };
            let r = t.buy(kind, &name, into, make);
            assert!(r.missing.iter().all(|m| !m.contains("not in the game data")), "{name}: {:?}", r.missing);
            if r.cost.is_zero() {
                t.change(|r2, ch| r2.remove(ch, &r.guid).unwrap());
            } else {
                t.undo_last();
            }
            let now = t.ch.to_xml();
            let other = now.lines().zip(start.lines()).find(|(a, b)| a != b);
            assert!(other.is_none() && now.len() == start.len(), "{name}: {other:?}");
        }
    }
}
