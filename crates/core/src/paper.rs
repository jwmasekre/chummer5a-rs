//! Character sheets to print: a web page any browser can print or save as
//! PDF, or plain text. Both are made from what [`crate::print`] returns.

use std::fmt::Write;

use crate::dom::Element;
use crate::print::picture_kind;

/// How much of a character to put on paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parts {
    /// Only what a gamemaster needs of a character, in a few lines. The
    /// others below do not matter then.
    pub summary: bool,
    pub portrait: bool,
    pub skills: bool,
    pub combat: bool,
    pub magic: bool,
    pub gear: bool,
    pub vehicles: bool,
    pub contacts: bool,
    pub story: bool,
    pub ledger: bool,
    /// Damage and spent Edge as they are now, instead of empty boxes to fill
    /// in with a pencil.
    pub damage: bool,
}

impl Parts {
    pub const FULL: Parts = Parts {
        summary: false,
        portrait: true,
        skills: true,
        combat: true,
        magic: true,
        gear: true,
        vehicles: true,
        contacts: true,
        story: true,
        ledger: false,
        damage: false,
    };
    /// What is needed at the table.
    pub const PLAY: Parts = Parts { portrait: false, contacts: false, story: false, ..Parts::FULL };
    pub const SUMMARY: Parts = Parts { summary: true, portrait: false, damage: true, ..Parts::FULL };
}

/// A piece of text with a smaller one below it.
#[derive(Default)]
struct Cell {
    text: String,
    more: String,
}

enum Block {
    /// Names and values, shown as tiles.
    Stats(Vec<(String, String)>),
    /// The same, one below the other.
    Pairs(Vec<(String, String)>),
    Table(Vec<&'static str>, Vec<Vec<Cell>>),
    /// Lines, and how far each is indented.
    Lines(Vec<(usize, Cell)>),
    Text(String),
    /// A condition monitor: its name, boxes, overflow, filled boxes and how
    /// many boxes there are to each wound modifier.
    Boxes(String, [i32; 4]),
}

struct Section {
    title: String,
    wide: bool,
    blocks: Vec<Block>,
}

struct Page {
    name: String,
    line: String,
    picture: Option<(&'static str, String)>,
    sections: Vec<Section>,
}

fn list<'e>(e: &'e Element, name: &str) -> impl Iterator<Item = &'e Element> {
    e.child(name).into_iter().flat_map(Element::children)
}

fn cell(text: impl Into<String>) -> Cell {
    Cell { text: text.into(), more: String::new() }
}

/// The name of an entry, with the notes on it.
fn named(e: &Element) -> Cell {
    Cell { text: e.text("fullname").to_string(), more: e.text("notes").trim().to_string() }
}

fn book(e: &Element) -> Cell {
    cell(format!("{} {}", e.text("source"), e.text("page")).trim())
}

fn add(out: &mut Vec<Section>, title: &str, wide: bool, blocks: Vec<Block>) {
    let blocks: Vec<Block> = blocks
        .into_iter()
        .filter(|b| match b {
            Block::Stats(v) | Block::Pairs(v) => !v.is_empty(),
            Block::Table(_, rows) => !rows.is_empty(),
            Block::Lines(l) => !l.is_empty(),
            Block::Text(t) => !t.trim().is_empty(),
            Block::Boxes(_, n) => n[0] > 0,
        })
        .collect();
    if !blocks.is_empty() {
        out.push(Section { title: title.into(), wide, blocks });
    }
}

/// Takes fields of a character under other names.
fn pick(c: &Element, fields: &[(&str, &str)]) -> Vec<(String, String)> {
    fields
        .iter()
        .map(|(name, f)| (name.to_string(), c.text(f).to_string()))
        .filter(|(_, v)| !v.is_empty())
        .collect()
}

fn calling(c: &Element) -> &'static str {
    let on = |n: &str| c.text(n) == "True";
    match (on("magician"), on("adept"), on("technomancer"), on("ai")) {
        (true, true, ..) => "Mystic adept",
        (true, ..) => "Magician",
        (_, true, ..) => "Adept",
        (_, _, true, _) => "Technomancer",
        (_, _, _, true) => "A.I.",
        _ => "",
    }
}

fn attributes(c: &Element) -> Vec<(String, String)> {
    // The first element of that name holds only a number.
    let all = c.named("attributes").flat_map(Element::children).filter(|a| a.name == "attribute");
    let mut out: Vec<(String, String)> = all
        .filter(|a| a.text("name") != "ESS")
        .map(|a| {
            let (base, total) = (a.text("base"), a.text("total"));
            let v = if base == total { total.to_string() } else { format!("{base} ({total})") };
            (a.text("name").to_string(), v)
        })
        .collect();
    out.push(("ESS".into(), c.text("totaless").into()));
    out
}

fn initiative(c: &Element) -> Vec<(String, String)> {
    let mut out = pick(c, &[("Initiative", "init"), ("Astral", "astralinit")]);
    if c.text("ai") == "True" || c.int("matrixcoldinitvalue") != 0 {
        out.extend(pick(c, &[("Matrix, cold", "matrixcoldinit"), ("Matrix, hot", "matrixhotinit")]));
    }
    out
}

fn skill_rows(c: &Element, knowledge: &str) -> Vec<Vec<Cell>> {
    let mut all: Vec<&Element> = list(c, "skills")
        .filter(|k| k.name == "skill" && k.text("knowledge") == knowledge)
        // What cannot be rolled at all only takes up space.
        .filter(|k| knowledge == "True" || k.int("total") > 0 || k.int("rating") > 0)
        .collect();
    all.sort_by_key(|k| (k.text("skillcategory").to_string(), k.text("name").to_string()));
    all.into_iter()
        .map(|k| {
            let native = k.text("isnativelanguage") == "True";
            let pool = |f: &str| if k.int(f) > 0 { k.text(f).to_string() } else { "-".into() };
            let mut name = Cell { text: k.text("name").into(), more: k.text("notes").trim().into() };
            let specs: Vec<String> = list(k, "skillspecializations")
                .map(|s| format!("{} (+{})", s.text("name"), s.text("specbonus")))
                .collect();
            if !specs.is_empty() {
                name.more = [specs.join(", "), name.more].join("\n").trim().to_string();
            }
            let last = if native { "native".into() } else { pool("total") };
            vec![name, cell(k.text("attribute")), cell(k.text("rating")), cell(last)]
        })
        .collect()
}

fn weapons_of(c: &Element) -> Vec<(&Element, String)> {
    fn under<'e>(w: &'e Element, on: &str, out: &mut Vec<(&'e Element, String)>) {
        out.push((w, on.to_string()));
        for u in w.named("underbarrel").flat_map(Element::children) {
            under(u, w.text("name"), out);
        }
    }
    let mut out = Vec::new();
    list(c, "weapons").for_each(|w| under(w, "", &mut out));
    for v in list(c, "vehicles") {
        let mounted = list(v, "mods").flat_map(|m| list(m, "weapons"));
        list(v, "weapons").chain(mounted).for_each(|w| under(w, v.text("name"), &mut out));
    }
    out
}

fn weapon_rows(c: &Element) -> Vec<Vec<Cell>> {
    let row = |(w, on): (&Element, String)| {
        let mut more = Vec::new();
        if !on.is_empty() {
            more.push(format!("on {on}"));
        }
        let parts: Vec<&str> = list(w, "accessories").map(|a| a.text("fullname")).collect();
        if !parts.is_empty() {
            more.push(parts.join(", "));
        }
        for ranges in ["ranges", "alternateranges"] {
            let Some(r) = w.child(ranges).filter(|r| !r.text("short").is_empty()) else { continue };
            let bands = ["short", "medium", "long", "extreme"].map(|b| r.text(b));
            let bands: Vec<&str> = bands.into_iter().filter(|b| !b.is_empty()).collect();
            more.push(format!("{} m", bands.join(" / ")));
        }
        if !w.text("notes").trim().is_empty() {
            more.push(w.text("notes").trim().to_string());
        }
        let mut row = vec![
            Cell { text: w.text("fullname").into(), more: more.join("\n") },
            cell(if w.int("dicepool") > 0 { w.text("dicepool") } else { "-" }),
        ];
        row.extend(["accuracy", "damage", "ap", "mode", "rc"].map(|f| cell(w.text(f))));
        row.push(Cell { text: w.text("ammo").into(), more: w.text("currentammo").into() });
        row
    };
    weapons_of(c).into_iter().map(row).collect()
}

/// An item and everything in it.
fn item(e: &Element, depth: usize, out: &mut Vec<(usize, Cell)>) {
    let mut c = named(e);
    if e.text("equipped") == "False" {
        c.text.push_str(", not worn or ready");
    }
    if !matches!(e.text("grade"), "" | "None" | "Standard") {
        let _ = write!(c.text, ", {}", e.text("grade"));
    }
    if e.name == "cyberware" && depth == 0 {
        let _ = write!(c.text, ", {} essence", e.text("ess"));
    }
    if e.name == "armor" {
        let _ = write!(c.text, ", armor {}", e.text("armor"));
    }
    if e.text("iscommlink") == "True" || e.int("attack") + e.int("sleaze") > 0 {
        let _ = write!(
            c.text,
            ", device {}, A {} / S {} / D {} / F {}",
            e.text("devicerating"),
            e.text("attack"),
            e.text("sleaze"),
            e.text("dataprocessing"),
            e.text("firewall")
        );
    }
    out.push((depth, c));
    for l in ["armormods", "accessories", "mods", "cyberwares", "weapons", "children", "gears"] {
        list(e, l).for_each(|x| item(x, depth + 1, out));
    }
}

fn items(c: &Element, section: &str) -> Block {
    let mut out = Vec::new();
    list(c, section).for_each(|e| item(e, 0, &mut out));
    Block::Lines(out)
}

fn rows(c: &Element, section: &str, fields: &[&str]) -> Vec<Vec<Cell>> {
    let row = |e: &Element| {
        let mut r = vec![named(e)];
        r.extend(fields.iter().map(|f| cell(e.text(f))));
        r.push(book(e));
        r
    };
    list(c, section).map(row).collect()
}

fn monitors(c: &Element, parts: &Parts) -> Vec<Block> {
    let filled = |f: &str| if parts.damage { c.int(f) } else { 0 };
    let core = if c.text("physicalcmiscorecm") == "True" { "Core" } else { "Physical" };
    let threshold = c.int("cmthreshold");
    vec![
        Block::Boxes(
            core.into(),
            [c.int("physicalcm"), c.int("cmoverflow"), filled("physicalcmfilled"), threshold],
        ),
        Block::Boxes("Stun".into(), [c.int("stuncm"), 0, filled("stuncmfilled"), threshold]),
    ]
}

fn magic(c: &Element, out: &mut Vec<Section>) {
    let mut lines = Vec::new();
    let mut line = |text: String, more: String| lines.push((0, Cell { text, more }));
    if let Some(t) = c.child("tradition") {
        let (what, resist) = match t.text("istechnomancertradition") {
            "True" => ("Stream", "fading"),
            _ => ("Tradition", "drain"),
        };
        let dice = format!("{} ({})", t.text("drainvalue"), t.text("drainattributes"));
        line(format!("{what}: {}, resists {resist} with {dice}", t.text("fullname")), String::new());
    }
    for (f, name) in [("initiategrade", "Initiate"), ("submersiongrade", "Submersion")] {
        if c.int(f) > 0 {
            line(format!("{name} grade {}", c.text(f)), String::new());
        }
    }
    for m in list(c, "mentorspirits") {
        let more =
            [m.text("advantage"), m.text("extrachoice1"), m.text("extrachoice2"), m.text("disadvantage")];
        let more: Vec<&str> = more.into_iter().filter(|t| !t.is_empty()).collect();
        line(format!("Mentor: {}", m.text("fullname")), more.join("\n"));
    }
    for s in ["metamagics", "arts", "enhancements"] {
        list(c, s).for_each(|m| line(m.text("fullname").into(), m.text("notes").trim().into()));
    }
    for s in list(c, "sustainedobjects") {
        line(format!("Sustains {}, force {}", s.text("name"), s.text("force")), String::new());
    }
    let title = if calling(c).is_empty() { "Magic and Resonance" } else { calling(c) };
    add(out, title, false, vec![Block::Lines(lines)]);
    let points = |p: &Element| {
        let level = if p.int("rating") > 0 { p.text("rating") } else { "" };
        vec![named(p), cell(level), cell(p.text("totalpoints")), cell(p.text("action")), book(p)]
    };
    let powers = list(c, "powers").map(points).collect();
    let head = vec!["Power", "Level", "Points", "Action", "Book"];
    add(out, "Adept powers", false, vec![Block::Table(head, powers)]);
    let head = vec!["Spell", "Category", "Type", "Range", "Damage", "Duration", "Drain", "Dice", "Book"];
    let fields = ["category", "type", "range", "damage", "duration", "dv", "dicepool"];
    add(out, "Spells", true, vec![Block::Table(head, rows(c, "spells", &fields))]);
    let head = vec!["Form", "Target", "Duration", "Fading", "Book"];
    let forms = rows(c, "complexforms", &["target", "duration", "fv"]);
    add(out, "Complex forms", false, vec![Block::Table(head, forms)]);
    let programs = rows(c, "aiprograms", &["requiresprogram"]);
    add(out, "Programs", false, vec![Block::Table(vec!["Program", "Requires", "Book"], programs)]);
    let spirit = |s: &Element| {
        let mut name = s.text("name").to_string();
        if !s.text("crittername").is_empty() {
            let _ = write!(name, " (\"{}\")", s.text("crittername"));
        }
        let bound = if s.text("bound") == "True" { "yes" } else { "" };
        let name = Cell { text: name, more: s.text("notes").trim().into() };
        vec![name, cell(s.text("force")), cell(s.text("services")), cell(bound)]
    };
    let spirits = list(c, "spirits").map(spirit).collect();
    let head = vec!["Name", "Force", "Services", "Bound"];
    add(out, "Spirits and sprites", false, vec![Block::Table(head, spirits)]);
    let head = vec!["Power", "Type", "Action", "Range", "Duration", "Book"];
    let powers = rows(c, "critterpowers", &["type", "action", "range", "duration"]);
    add(out, "Critter powers", true, vec![Block::Table(head, powers)]);
}

fn vehicles(c: &Element, parts: &Parts, out: &mut Vec<Section>) {
    for v in list(c, "vehicles") {
        let stats = [
            ("Handling", "handling"),
            ("Speed", "speed"),
            ("Accel", "accel"),
            ("Body", "body"),
            ("Armor", "armor"),
            ("Pilot", "pilot"),
            ("Sensor", "sensor"),
            ("Seats", "seats"),
            ("Device", "devicerating"),
        ];
        let filled = |f: &str| if parts.damage { v.int(f) } else { 0 };
        let mut inside = Vec::new();
        for l in ["mods", "weapons", "gears"] {
            list(v, l).for_each(|x| item(x, 0, &mut inside));
        }
        let blocks = vec![
            Block::Stats(pick(v, &stats)),
            Block::Boxes("Physical".into(), [v.int("physicalcm"), 0, filled("physicalcmfilled"), 3]),
            Block::Boxes("Matrix".into(), [v.int("matrixcm"), 0, filled("matrixcmfilled"), 3]),
            Block::Lines(inside),
            Block::Text(v.text("notes").into()),
        ];
        add(out, v.text("fullname"), false, blocks);
    }
}

fn contacts(c: &Element, out: &mut Vec<Section>) {
    let row = |x: &Element| {
        let fields = ["location", "metatype", "age", "contacttype", "preferredpayment", "hobbiesvice"];
        let about: Vec<&str> = fields.iter().map(|f| x.text(f)).filter(|t| !t.is_empty()).collect();
        let mut more = vec![about.join(", "), x.text("notes").trim().to_string()];
        more.retain(|m| !m.is_empty());
        let name = Cell { text: x.text("name").into(), more: more.join("\n") };
        vec![name, cell(x.text("role")), cell(x.text("connection")), cell(x.text("loyalty"))]
    };
    let all = list(c, "contacts").map(row).collect();
    add(out, "Contacts", false, vec![Block::Table(vec!["Name", "Role", "Connection", "Loyalty"], all)]);
    let row = |l: &Element| {
        let mut name = Cell { text: l.text("name").into(), more: l.text("notes").trim().into() };
        let base = l.text("baselifestyle");
        if name.text.is_empty() {
            name.text = base.into();
        }
        let paid = format!("{} x {}", l.text("months"), l.text("increment").to_lowercase());
        vec![name, cell(base), cell(format!("{}¥", l.text("totalmonthlycost"))), cell(paid)]
    };
    let all = list(c, "lifestyles").map(row).collect();
    add(out, "Lifestyles", false, vec![Block::Table(vec!["Name", "Level", "Cost", "Paid"], all)]);
}

fn full(c: &Element, situations: &[String], parts: &Parts) -> Vec<Section> {
    let mut out = Vec::new();
    let o = &mut out;
    add(o, "Attributes", true, vec![Block::Stats(attributes(c))]);
    let mut condition = monitors(c, parts);
    let edge = attributes(c).into_iter().find(|a| a.0 == "EDG").map(|a| a.1).unwrap_or_default();
    let edge = if parts.damage { format!("{} of {edge}", c.text("edgeremaining")) } else { edge };
    condition.push(Block::Pairs(vec![("Edge left".into(), edge)]));
    add(o, "Condition", false, condition);
    let mut numbers = initiative(c);
    let steps = ["walk", "run"].map(|f| c.text(f));
    if !steps[0].is_empty() {
        numbers.push(("Walk / run".into(), format!("{} / {} m", steps[0], steps[1])));
        numbers.push(("Sprint".into(), format!("+{} m a hit", c.text("sprint"))));
    }
    numbers.extend(pick(
        c,
        &[
            ("Physical limit", "limitphysical"),
            ("Mental limit", "limitmental"),
            ("Social limit", "limitsocial"),
        ],
    ));
    if c.text("magenabled") == "True" {
        numbers.extend(pick(c, &[("Astral limit", "limitastral")]));
    }
    add(o, "Initiative, movement and limits", false, vec![Block::Pairs(numbers)]);
    let tests = [
        ("Dodge", "dodge"),
        ("Armor", "armor"),
        ("Soak", "armordicephysical"),
        ("Surprise", "surprise"),
        ("Composure", "composure"),
        ("Judge intentions", "judgeintentions"),
        ("Memory", "memory"),
        ("Lift and carry", "liftandcarry"),
        ("Physical recovery", "physicalcmnaturalrecovery"),
        ("Stun recovery", "stuncmnaturalrecovery"),
        ("Resist fatigue", "fatigueresist"),
        ("Resist toxins", "toxincontactresist"),
        ("Resist mana spells", "directmanaresist"),
        ("Resist physical spells", "directphysicalresist"),
    ];
    add(o, "Tests", false, vec![Block::Pairs(pick(c, &tests))]);
    let quality = |kind: &'static str| {
        list(c, "qualities").filter(move |q| q.text("qualitytype") == kind).map(|q| (0, named(q)))
    };
    add(o, "Positive qualities", false, vec![Block::Lines(quality("Positive").collect())]);
    add(o, "Negative qualities", false, vec![Block::Lines(quality("Negative").collect())]);
    let lines = situations.iter().map(|s| (0, cell(s.as_str()))).collect();
    add(o, "Situational modifiers", false, vec![Block::Lines(lines)]);
    if parts.skills {
        let groups = list(c, "skills").filter(|g| g.name == "skillgroup" && g.text("isbroken") != "True");
        let groups = groups.map(|g| (g.text("name").to_string(), g.text("rating").to_string())).collect();
        add(o, "Skill groups", false, vec![Block::Pairs(groups)]);
        let head = || vec!["Skill", "Attribute", "Rating", "Dice"];
        add(o, "Active skills", false, vec![Block::Table(head(), skill_rows(c, "False"))]);
        add(o, "Knowledge and languages", false, vec![Block::Table(head(), skill_rows(c, "True"))]);
    }
    if parts.combat {
        let head = vec!["Weapon", "Dice", "Acc", "Damage", "AP", "Mode", "RC", "Ammo"];
        add(o, "Weapons", true, vec![Block::Table(head, weapon_rows(c))]);
        add(o, "Armor", false, vec![items(c, "armors")]);
        let art = |a: &Element| {
            let all: Vec<&str> = list(a, "martialarttechniques").map(|t| t.text("name")).collect();
            (0, Cell { text: a.text("fullname").into(), more: all.join(", ") })
        };
        let arts = list(c, "martialarts").map(art).collect();
        add(o, "Martial arts", false, vec![Block::Lines(arts)]);
    }
    if parts.magic {
        magic(c, o);
    }
    if parts.gear {
        add(o, "Cyberware and bioware", false, vec![items(c, "cyberwares")]);
        add(o, "Gear", false, vec![items(c, "gears")]);
        add(o, "Drugs", false, vec![items(c, "drugs")]);
    }
    if parts.vehicles {
        vehicles(c, parts, o);
    }
    if parts.contacts {
        contacts(c, o);
    }
    if parts.story {
        let vitals = [
            ("Name", "name"),
            ("Player", "playername"),
            ("Gender", "gender"),
            ("Age", "age"),
            ("Height", "height"),
            ("Weight", "weight"),
            ("Hair", "hair"),
            ("Eyes", "eyes"),
            ("Skin", "skin"),
        ];
        add(o, "Vitals", false, vec![Block::Pairs(pick(c, &vitals))]);
        for (title, f) in [
            ("Concept", "concept"),
            ("Description", "description"),
            ("Background", "background"),
            ("Notes", "notes"),
            ("Game notes", "gamenotes"),
        ] {
            add(o, title, true, vec![Block::Text(c.text(f).into())]);
        }
    }
    if parts.ledger {
        for kind in ["Karma", "Nuyen"] {
            let row = |e: &Element| {
                let date = e.text("date").get(..10).unwrap_or("");
                vec![cell(e.text("reason")), cell(date), cell(e.text("amount"))]
            };
            let all = list(c, "expenses").filter(|e| e.text("type") == kind).map(row).collect();
            add(o, kind, false, vec![Block::Table(vec!["What for", "Date", "Amount"], all)]);
        }
    }
    out
}

fn summary(c: &Element, situations: &[String], parts: &Parts) -> Vec<Section> {
    let mut stats = attributes(c);
    stats.extend(initiative(c));
    stats.extend(pick(
        c,
        &[
            ("Dodge", "dodge"),
            ("Armor", "armor"),
            ("Soak", "armordicephysical"),
            ("Composure", "composure"),
            ("Judge", "judgeintentions"),
            ("Memory", "memory"),
            ("Surprise", "surprise"),
        ],
    ));
    let limits = ["limitphysical", "limitmental", "limitsocial"].map(|f| c.text(f)).join(" / ");
    stats.push(("Limits P / M / S".into(), limits));
    let mut out = Vec::new();
    add(&mut out, "Numbers", true, vec![Block::Stats(stats)]);
    add(&mut out, "Condition", false, monitors(c, parts));
    let line = |title: &str, all: Vec<String>| (0, Cell { text: title.into(), more: all.join(", ") });
    let mut known: Vec<&Element> =
        list(c, "skills").filter(|k| k.name == "skill" && k.int("rating") > 0).collect();
    known.sort_by_key(|k| std::cmp::Reverse(k.int("total")));
    let skills = |knowledge: &str| -> Vec<String> {
        let all = known.iter().filter(|k| k.text("knowledge") == knowledge);
        all.map(|k| format!("{} {}", k.text("name"), k.text("total"))).collect()
    };
    let names =
        |section: &str| -> Vec<String> { list(c, section).map(|e| e.text("fullname").to_string()).collect() };
    let mut lines = vec![
        line("Skills", skills("False")),
        line("Knowledge", skills("True")),
        line("Qualities", names("qualities")),
        line("Adept powers", names("powers")),
        line("Spells", names("spells")),
        line("Complex forms", names("complexforms")),
        line("Ware", names("cyberwares")),
        line("Situational", situations.to_vec()),
    ];
    lines.retain(|l| !l.1.more.is_empty());
    add(&mut out, "In short", false, vec![Block::Lines(lines)]);
    let head = vec!["Weapon", "Dice", "Acc", "Damage", "AP", "Mode", "RC", "Ammo"];
    let mut weapons = weapon_rows(c);
    weapons.iter_mut().flatten().for_each(|c| c.more.clear());
    add(&mut out, "Weapons", true, vec![Block::Table(head, weapons)]);
    out
}

/// A printed character and its situational modifiers.
pub type Runner = (Element, Vec<String>);

fn page((c, situations): &Runner, parts: &Parts) -> Page {
    let name = [c.text("alias"), c.text("name")].into_iter().find(|n| !n.trim().is_empty());
    let variant = c.text("metavariant");
    let kind = match variant {
        "" => c.text("metatype").to_string(),
        v => format!("{} ({v})", c.text("metatype")),
    };
    let player = match c.text("playername") {
        "" => String::new(),
        p => format!("played by {p}"),
    };
    let mut line = vec![
        kind,
        calling(c).to_string(),
        player,
        format!("{} karma, {} earned", c.text("karma"), c.text("totalkarma")),
        format!("{}¥", c.text("nuyen")),
        format!("street cred {}", c.text("totalstreetcred")),
        format!("notoriety {}", c.text("totalnotoriety")),
    ];
    line.retain(|l| !l.is_empty());
    let picture = c.text("mainmugshotbase64");
    Page {
        name: name.unwrap_or("Unnamed").to_string(),
        line: line.join(" · "),
        picture: picture_kind(picture).filter(|_| parts.portrait).map(|k| (k, picture.to_string())),
        sections: if parts.summary { summary(c, situations, parts) } else { full(c, situations, parts) },
    }
}

// ---- as a web page ----

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Escaped, with the line breaks kept.
fn lines(s: &str) -> String {
    escape(s.trim()).replace('\n', "<br>")
}

fn cell_html(c: &Cell) -> String {
    match c.more.is_empty() {
        true => lines(&c.text),
        false => format!("{}<small>{}</small>", lines(&c.text), lines(&c.more)),
    }
}

/// One web page with every character on pages of their own. It is dark on a
/// screen and black on white on paper.
pub fn html(title: &str, runners: &[Runner], parts: &Parts) -> String {
    let mut o = String::from("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\n");
    // Nothing in a character may load or run anything.
    o.push_str(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; \
         style-src 'unsafe-inline'; script-src 'unsafe-hashes' \
         'sha256-MguIPR6qNR8D3B+eAlK+bIRTZe8t3wkOY4B/56Me9FU='\">\n",
    );
    let _ = writeln!(
        o,
        "<meta name=\"viewport\" content=\"width=device-width\">\n<title>{}</title>",
        escape(title)
    );
    let _ = writeln!(o, "<style>{}</style></head><body>", include_str!("paper.css"));
    o.push_str("<nav><button onclick=\"window.print()\">Print or save as PDF</button> It prints black on white.</nav>\n");
    for r in runners {
        let p = page(r, parts);
        let class = if parts.summary { "short" } else { "whole" };
        let _ = writeln!(o, "<article class=\"{class}\"><header>");
        if let Some((kind, data)) = &p.picture {
            let _ = writeln!(o, "<img alt=\"Portrait\" src=\"data:image/{kind};base64,{data}\">");
        }
        let _ = writeln!(o, "<div><h1>{}</h1><p>{}</p></div></header>", escape(&p.name), escape(&p.line));
        // Narrow sections share two columns until a wide one comes.
        let mut open = false;
        for s in &p.sections {
            if s.wide == open {
                o.push_str(if open { "</div>\n" } else { "<div class=\"columns\">\n" });
                open = !open;
            }
            let _ = writeln!(o, "<section><h2>{}</h2>", escape(&s.title));
            s.blocks.iter().for_each(|b| block_html(b, &mut o));
            o.push_str("</section>\n");
        }
        o.push_str(if open { "</div></article>\n" } else { "</article>\n" });
    }
    o.push_str("</body></html>\n");
    o
}

fn block_html(b: &Block, o: &mut String) {
    match b {
        Block::Stats(v) | Block::Pairs(v) => {
            let class = if matches!(b, Block::Stats(_)) { "stats" } else { "pairs" };
            let _ = write!(o, "<dl class=\"{class}\">");
            for (name, v) in v {
                let _ = write!(o, "<div><dt>{}</dt><dd>{}</dd></div>", escape(name), escape(v));
            }
            o.push_str("</dl>\n");
        }
        Block::Table(head, rows) => {
            o.push_str("<table><thead><tr>");
            head.iter().for_each(|h| {
                let _ = write!(o, "<th>{h}</th>");
            });
            o.push_str("</tr></thead><tbody>\n");
            for r in rows {
                // What there is to say about a row goes below all of it.
                let more = r.first().map_or("", |c| c.more.as_str());
                o.push_str(if more.is_empty() { "<tr>" } else { "<tr class=\"has\">" });
                for (i, c) in r.iter().enumerate() {
                    let (text, small) = (lines(&c.text), if i > 0 { lines(&c.more) } else { String::new() });
                    let class = if i > 0 && c.text.chars().count() <= 12 { " class=\"tight\"" } else { "" };
                    let small = if small.is_empty() { small } else { format!("<small>{small}</small>") };
                    let _ = write!(o, "<td{class}>{text}{small}</td>");
                }
                o.push_str("</tr>\n");
                if !more.is_empty() {
                    let (n, more) = (head.len(), lines(more));
                    let _ =
                        writeln!(o, "<tr class=\"more\"><td colspan=\"{n}\"><small>{more}</small></td></tr>");
                }
            }
            o.push_str("</tbody></table>\n");
        }
        Block::Lines(all) => {
            o.push_str("<ul>\n");
            for (depth, c) in all {
                let _ = writeln!(o, "<li class=\"in{}\">{}</li>", depth.min(&4), cell_html(c));
            }
            o.push_str("</ul>\n");
        }
        Block::Text(t) => {
            let _ = writeln!(o, "<p class=\"text\">{}</p>", lines(t));
        }
        Block::Boxes(name, [boxes, over, filled, threshold]) => {
            let _ = write!(o, "<div class=\"monitor\"><b>{}</b><div>", escape(name));
            for i in 1..=boxes + over {
                let mut class = String::from(if i > *boxes { "over" } else { "" });
                if i <= *filled {
                    class.push_str(" full");
                }
                let wound = i <= *boxes && *threshold > 0 && i % threshold == 0;
                let text = if wound { format!("-{}", i / threshold) } else { String::new() };
                let _ = write!(o, "<i class=\"{}\">{text}</i>", class.trim());
            }
            o.push_str("</div></div>\n");
        }
    }
}

// ---- as text ----

/// The same as plain text.
pub fn text(runners: &[Runner], parts: &Parts) -> String {
    let mut o = String::new();
    for (i, r) in runners.iter().enumerate() {
        let p = page(r, parts);
        if i > 0 {
            o.push_str("\n\n");
        }
        let _ = writeln!(o, "{}\n{}\n{}", p.name.to_uppercase(), "=".repeat(p.name.chars().count()), p.line);
        for s in &p.sections {
            let _ = writeln!(o, "\n{}\n{}", s.title, "-".repeat(s.title.chars().count()));
            s.blocks.iter().for_each(|b| block_text(b, &mut o));
        }
    }
    o
}

fn indented(text: &str, by: usize, o: &mut String) {
    for l in text.lines().map(str::trim_end).filter(|l| !l.is_empty()) {
        let _ = writeln!(o, "{}{l}", " ".repeat(by));
    }
}

fn block_text(b: &Block, o: &mut String) {
    let width = |s: &str| s.chars().count();
    match b {
        Block::Stats(v) => {
            let all: Vec<String> = v.iter().map(|(n, v)| format!("{n} {v}")).collect();
            all.chunks(6).for_each(|l| {
                let _ = writeln!(o, "{}", l.join("   "));
            });
        }
        Block::Pairs(v) => {
            let w = v.iter().map(|p| width(&p.0)).max().unwrap_or(0);
            v.iter().for_each(|(n, v)| {
                let _ = writeln!(o, "{n:w$}  {v}");
            });
        }
        Block::Table(head, rows) => {
            let widest = |i: usize| rows.iter().map(|r| width(&r[i].text)).max().unwrap_or(0);
            let ws: Vec<usize> = head.iter().enumerate().map(|(i, h)| width(h).max(widest(i))).collect();
            let line = |cells: Vec<&str>| {
                let cells: Vec<String> = cells.iter().zip(&ws).map(|(c, &w)| format!("{c:w$}")).collect();
                cells.join("  ").trim_end().to_string()
            };
            let _ = writeln!(o, "{}", line(head.clone()));
            for r in rows {
                let _ = writeln!(o, "{}", line(r.iter().map(|c| c.text.as_str()).collect()));
                r.iter().for_each(|c| indented(&c.more, 4, o));
            }
        }
        Block::Lines(all) => {
            for (depth, c) in all {
                indented(&c.text, depth * 2, o);
                indented(&c.more, depth * 2 + 4, o);
            }
        }
        Block::Text(t) => {
            let _ = writeln!(o, "{}", t.trim());
        }
        Block::Boxes(name, [boxes, over, filled, _]) => {
            let _ = write!(o, "{name}: {filled} of {boxes} boxes filled");
            if *over > 0 {
                let _ = write!(o, ", {over} more to die");
            }
            o.push('\n');
        }
    }
}
