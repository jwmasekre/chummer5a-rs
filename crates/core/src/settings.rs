//! The options of a game (Chummer's "character settings").

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;

use crate::dom::Element;
use crate::vehicles::VehicleRules;

/// The karma costs used so far, in the standard rules.
const KARMA: [(&str, i32); 44] = [
    ("karmaattribute", 5),
    ("karmaspecialization", 7),
    ("karmaknospecialization", 7),
    ("karmanewknowledgeskill", 1),
    ("karmanewactiveskill", 2),
    ("karmanewskillgroup", 5),
    ("karmaimproveknowledgeskill", 1),
    ("karmaimproveactiveskill", 2),
    ("karmaimproveskillgroup", 5),
    ("karmaspell", 5),
    ("karmanewcomplexform", 4),
    ("karmainitiation", 3),
    ("karmainitiationflat", 10),
    ("karmaquality", 1),
    ("karmametamagic", 15),
    ("karmaenhancement", 2),
    ("karmamysadpp", 5),
    ("karmaalchemicalfocus", 3),
    ("karmabanishingfocus", 2),
    ("karmabindingfocus", 2),
    ("karmacenteringfocus", 3),
    ("karmacounterspellingfocus", 2),
    ("karmadisenchantingfocus", 3),
    ("karmaflexiblesignaturefocus", 3),
    ("karmamaskingfocus", 3),
    ("karmapowerfocus", 6),
    ("karmaqifocus", 2),
    ("karmaritualspellcastingfocus", 2),
    ("karmaspellcastingfocus", 2),
    ("karmaspellshapingfocus", 3),
    ("karmasummoningfocus", 2),
    ("karmasustainingfocus", 2),
    ("karmaweaponfocus", 3),
    ("karmacomplexformoption", 2),
    ("karmacontact", 1),
    ("karmaenemy", 1),
    ("karmacarryover", 7),
    ("karmaspirit", 1),
    ("karmaspiritfettering", 3),
    ("karmatechnique", 5),
    ("karmajoingroup", 5),
    ("karmanewaiprogram", 5),
    ("karmanewaiadvancedprogram", 8),
    ("karmaimprovecomplexform", 1),
];

/// The rules for making a character.
#[derive(Debug, Clone, PartialEq)]
pub struct Creation {
    /// Karma to spend.
    pub karma: i32,
    /// How much of it qualities can cost, and how much they can give.
    pub quality_limit: i32,
    /// Which priorities there are to hand out, such as `ABCDE`.
    pub priorities: String,
    /// Which table of resources: `Standard`, `Street Level`, ...
    pub table: String,
    pub sum_to_ten: i32,
    pub availability: i32,
    /// How much karma can be turned into nuyen.
    pub nuyen_karma: Decimal,
    pub banned_grades: Vec<String>,
    pub nuyen_kept: Decimal,
    pub contact_points: String,
    pub knowledge_points: String,
    pub nuyen: String,
    pub metatype_costs_karma: bool,
    pub metatype_multiplier: i32,
    pub attributes_at_maximum: i32,
    pub martial_arts: i32,
    pub techniques: i32,
    pub initiation: bool,
    pub exceed_positive: bool,
    pub exceed_positive_doubled: bool,
    pub exceed_negative: bool,
    pub exceed_negative_no_bonus: bool,
    pub enemies: bool,
    pub enemies_count_as_qualities: bool,
    /// Skills bought with karma can still have specializations from points.
    pub point_specializations: bool,
    pub unlimited_nuyen: bool,
    /// Free spells can be power points instead.
    pub spells_as_power_points: bool,
    pub ignore_complex_form_limit: bool,
}

impl Default for Creation {
    fn default() -> Self {
        Creation {
            karma: 25,
            quality_limit: 25,
            priorities: "ABCDE".into(),
            table: "Standard".into(),
            sum_to_ten: 10,
            availability: 12,
            nuyen_karma: Decimal::TEN,
            banned_grades: ["Betaware", "Deltaware", "Gammaware"].map(String::from).to_vec(),
            nuyen_kept: Decimal::from(5000),
            contact_points: "{CHAUnaug} * 3".into(),
            knowledge_points: "({INTUnaug} + {LOGUnaug}) * 2".into(),
            nuyen: "{Karma} * 2000 + {PriorityNuyen}".into(),
            metatype_costs_karma: true,
            metatype_multiplier: 1,
            attributes_at_maximum: 1,
            martial_arts: 1,
            techniques: 5,
            initiation: false,
            exceed_positive: false,
            exceed_positive_doubled: false,
            exceed_negative: false,
            exceed_negative_no_bonus: false,
            enemies: false,
            enemies_count_as_qualities: true,
            point_specializations: false,
            unlimited_nuyen: false,
            spells_as_power_points: false,
            ignore_complex_form_limit: false,
        }
    }
}

impl Creation {
    fn from_element(e: &Element) -> Creation {
        let d = Creation::default();
        let has = |n: &str| !e.text(n).is_empty();
        let int = |n: &str, or: i32| if has(n) { e.int(n) } else { or };
        let dec = |n: &str, or: Decimal| if has(n) { e.dec(n) } else { or };
        let flag = |n: &str, or: bool| if has(n) { e.flag(n) } else { or };
        let text = |n: &str, or: String| if has(n) { e.text(n).to_string() } else { or };
        Creation {
            karma: int("buildpoints", d.karma),
            quality_limit: int("qualitykarmalimit", d.quality_limit),
            priorities: text("priorityarray", d.priorities),
            table: text("prioritytable", d.table),
            sum_to_ten: int("sumtoten", d.sum_to_ten),
            availability: int("availability", d.availability),
            nuyen_karma: dec("nuyenmaxbp", d.nuyen_karma),
            banned_grades: match e.child("bannedwaregrades") {
                Some(b) => b.named("grade").map(|g| g.own_text().to_string()).collect(),
                None => d.banned_grades,
            },
            nuyen_kept: dec("nuyencarryover", d.nuyen_kept),
            contact_points: text("contactpointsexpression", d.contact_points),
            knowledge_points: text("knowledgepointsexpression", d.knowledge_points),
            nuyen: text("chargenkarmatonuyenexpression", d.nuyen),
            metatype_costs_karma: flag("metatypecostskarma", d.metatype_costs_karma),
            metatype_multiplier: int("metatypecostskarmamultiplier", d.metatype_multiplier),
            attributes_at_maximum: match e.flag("allow2ndmaxattribute") {
                true => int("maxnumbermaxattributescreate", 2),
                false => int("maxnumbermaxattributescreate", d.attributes_at_maximum),
            },
            martial_arts: int("maxmartialarts", d.martial_arts),
            techniques: int("maxmartialtechniques", d.techniques),
            initiation: flag("allowinitiationincreatemode", d.initiation),
            exceed_positive: flag("exceedpositivequalities", d.exceed_positive),
            exceed_positive_doubled: flag("exceedpositivequalitiescostdoubled", d.exceed_positive_doubled),
            exceed_negative: flag("exceednegativequalities", d.exceed_negative),
            exceed_negative_no_bonus: flag("exceednegativequalitiesnobonus", d.exceed_negative_no_bonus),
            enemies: flag("enableenemytracking", d.enemies),
            enemies_count_as_qualities: flag("enemykarmaqualitylimit", d.enemies_count_as_qualities),
            point_specializations: flag("allowpointbuyspecializationsonkarmaskills", d.point_specializations),
            unlimited_nuyen: flag("unrestrictednuyen", d.unlimited_nuyen),
            spells_as_power_points: flag("priorityspellsasadeptpowers", d.spells_as_power_points),
            ignore_complex_form_limit: flag("ignorecomplexformlimit", d.ignore_complex_form_limit),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub id: String,
    pub name: String,
    pub build_method: String,
    pub limb_count: i32,
    pub exclude_limb_slots: Vec<String>,
    pub redliner_exclusion: Vec<String>,
    pub cyberlimb_bonus_cap: i32,
    pub ignore_cyberlimbs: bool,
    pub no_armor_encumbrance: bool,
    pub uncapped_armor_accessories: bool,
    pub armor_degradation: bool,
    pub dont_round_essence: bool,
    pub essence_decimals: u32,
    pub points_on_broken_groups: bool,
    pub strict_skill_groups_in_create: bool,
    pub unclamp_attribute_minimum: bool,
    pub calculated_public_awareness: bool,
    pub max_skill: i32,
    pub max_skill_create: i32,
    pub max_knowledge: i32,
    pub max_knowledge_create: i32,
    pub min_initiative_dice: i32,
    pub max_initiative_dice: i32,
    pub min_astral_dice: i32,
    pub max_astral_dice: i32,
    pub sustaining_penalty: i32,
    /// The `<karmacost>` block: `karmaattribute` and so on.
    pub karma: BTreeMap<String, i32>,
    pub alternate_attribute_karma: bool,
    pub compensate_group_karma: bool,
    pub specializations_break_groups: bool,
    pub essence_loss_reduces_maximum_only: bool,
    pub essence_loss_is_a_penalty: bool,
    pub mystic_adept_second_magic: bool,
    /// What restricted and forbidden things cost more, if they do.
    pub restricted_cost: i32,
    pub forbidden_cost: i32,
    /// Only the best recoil compensation of each kind counts.
    pub restrict_recoil: bool,
    pub unarmed_improvements_apply_to_weapons: bool,
    pub more_lethal_gameplay: bool,
    /// Do not ask for the arts of Street Grimoire.
    pub ignore_art: bool,
    pub vehicles: VehicleRules,
    /// Qualities cost the same in play as at the start.
    pub qualities_at_list_price: bool,
    pub buy_off_at_list_price: bool,
    /// Mystic adepts can buy power points in play.
    pub mystic_adept_buys_points: bool,
    /// Improved Ability can add as much as half the skill again, not half.
    pub better_improved_ability: bool,
    /// What a group, an ordeal and schooling take off the cost of
    /// initiation, in percent; and of submersion.
    pub initiation_discounts: [i32; 3],
    pub submersion_discounts: [i32; 3],
    /// Items cannot hold more than they have room for.
    pub enforce_capacity: bool,
    /// Karma raises attributes first and points are put on top.
    pub karma_before_points: bool,
    /// The books in play. `None` for old characters, which do not say.
    pub books: Option<BTreeSet<String>>,
    pub creation: Creation,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            id: "223a11ff-80e0-428b-89a9-6ef1c243b8b6".into(),
            name: "Standard".into(),
            build_method: "Priority".into(),
            limb_count: 6,
            exclude_limb_slots: Vec::new(),
            redliner_exclusion: vec!["skull".into(), "torso".into()],
            cyberlimb_bonus_cap: 4,
            ignore_cyberlimbs: false,
            no_armor_encumbrance: false,
            uncapped_armor_accessories: false,
            armor_degradation: false,
            dont_round_essence: false,
            essence_decimals: 2,
            points_on_broken_groups: false,
            strict_skill_groups_in_create: false,
            unclamp_attribute_minimum: false,
            calculated_public_awareness: false,
            max_skill: 12,
            max_skill_create: 6,
            max_knowledge: 12,
            max_knowledge_create: 6,
            min_initiative_dice: 1,
            max_initiative_dice: 5,
            min_astral_dice: 3,
            max_astral_dice: 5,
            sustaining_penalty: 2,
            karma: KARMA.iter().map(|(n, v)| (n.to_string(), *v)).collect(),
            alternate_attribute_karma: false,
            compensate_group_karma: false,
            specializations_break_groups: true,
            essence_loss_reduces_maximum_only: false,
            essence_loss_is_a_penalty: false,
            mystic_adept_second_magic: false,
            restricted_cost: 1,
            forbidden_cost: 1,
            restrict_recoil: true,
            unarmed_improvements_apply_to_weapons: false,
            more_lethal_gameplay: false,
            ignore_art: false,
            vehicles: VehicleRules::default(),
            qualities_at_list_price: false,
            buy_off_at_list_price: false,
            mystic_adept_buys_points: false,
            better_improved_ability: false,
            initiation_discounts: [10, 10, 10],
            submersion_discounts: [10, 20, 10],
            enforce_capacity: true,
            karma_before_points: false,
            books: None,
            creation: Creation::default(),
        }
    }
}

fn multiplier(e: &Element, on: &str, by: &str) -> i32 {
    if e.flag(on) {
        e.int(by).max(1)
    } else {
        1
    }
}

impl Settings {
    /// A karma cost by its name in the settings file.
    pub fn karma(&self, name: &str) -> i32 {
        self.karma.get(name).copied().unwrap_or(0)
    }

    /// Whether something in the game data comes from a book that is in play.
    pub fn has_book_of(&self, e: &Element) -> bool {
        let source = e.text("source").trim();
        let Some(books) = &self.books else { return true };
        source.is_empty() || e.child("ignoresourcedisabled").is_some() || books.contains(source)
    }

    /// Whether to show something from the game data to choose at all.
    pub fn offers(&self, e: &Element) -> bool {
        e.child("hide").is_none() && self.has_book_of(e)
    }

    /// Reads a `<setting>` element. What it leaves out keeps the standard value.
    pub fn from_element(e: &Element) -> Settings {
        let d = Settings::default();
        let int = |n: &str, or: i32| if e.text(n).is_empty() { or } else { e.int(n) };
        let flag = |n: &str, or: bool| if e.text(n).is_empty() { or } else { e.flag(n) };
        let decimals = e.text("essenceformat").split_once('.').map(|(_, t)| t.len() as u32);
        Settings {
            id: e.text("id").to_string(),
            name: e.text("name").to_string(),
            build_method: e.text("buildmethod").to_string(),
            limb_count: int("limbcount", d.limb_count),
            exclude_limb_slots: e
                .text("excludelimbslot")
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect(),
            redliner_exclusion: match e.child("redlinerexclusion") {
                Some(r) => r.named("limb").map(|l| l.own_text().to_string()).collect(),
                None => d.redliner_exclusion,
            },
            cyberlimb_bonus_cap: int("cyberlimbattributebonuscap", d.cyberlimb_bonus_cap),
            ignore_cyberlimbs: flag("dontusecyberlimbcalculation", d.ignore_cyberlimbs),
            no_armor_encumbrance: flag("noarmorencumbrance", d.no_armor_encumbrance),
            uncapped_armor_accessories: flag("uncappedarmoraccessorybonuses", d.uncapped_armor_accessories),
            // spelled like this in the settings file
            armor_degradation: flag("armordegredation", d.armor_degradation),
            dont_round_essence: flag("donotroundessenceinternally", d.dont_round_essence),
            essence_decimals: decimals.unwrap_or(d.essence_decimals),
            points_on_broken_groups: flag("usepointsonbrokengroups", d.points_on_broken_groups),
            // Despite its name, Chummer writes the *strict* flag to this element.
            strict_skill_groups_in_create: flag(
                "breakskillgroupsincreatemode",
                d.strict_skill_groups_in_create,
            ),
            unclamp_attribute_minimum: flag("unclampattributeminimum", d.unclamp_attribute_minimum),
            calculated_public_awareness: flag("usecalculatedpublicawareness", d.calculated_public_awareness),
            max_skill: int("maxskillrating", d.max_skill),
            max_skill_create: int("maxskillratingcreate", d.max_skill_create),
            max_knowledge: int("maxknowledgeskillrating", d.max_knowledge),
            max_knowledge_create: int("maxknowledgeskillratingcreate", d.max_knowledge_create),
            min_initiative_dice: int("mininitiativedice", d.min_initiative_dice),
            max_initiative_dice: int("maxinitiativedice", d.max_initiative_dice),
            min_astral_dice: int("minastralinitiativedice", d.min_astral_dice),
            max_astral_dice: int("maxastralinitiativedice", d.max_astral_dice),
            sustaining_penalty: int("dicepenaltysustaining", d.sustaining_penalty),
            karma: {
                let mut all = d.karma;
                for c in e.child("karmacost").into_iter().flat_map(Element::children) {
                    if let Ok(v) = c.own_text().trim().parse() {
                        all.insert(c.name.clone(), v);
                    }
                }
                all
            },
            alternate_attribute_karma: flag("alternatemetatypeattributekarma", d.alternate_attribute_karma),
            compensate_group_karma: flag("compensateskillgroupkarmadifference", d.compensate_group_karma),
            specializations_break_groups: flag(
                "specializationsbreakskillgroups",
                d.specializations_break_groups,
            ),
            essence_loss_reduces_maximum_only: flag(
                "esslossreducesmaximumonly",
                d.essence_loss_reduces_maximum_only,
            ),
            essence_loss_is_a_penalty: flag("specialkarmacostbasedonshownvalue", d.essence_loss_is_a_penalty),
            mystic_adept_second_magic: flag("mysadeptsecondmagattribute", d.mystic_adept_second_magic),
            restricted_cost: multiplier(e, "multiplyrestrictedcost", "restrictedcostmultiplier"),
            forbidden_cost: multiplier(e, "multiplyforbiddencost", "forbiddencostmultiplier"),
            restrict_recoil: flag("restrictrecoil", d.restrict_recoil),
            unarmed_improvements_apply_to_weapons: flag("unarmedimprovementsapplytoweapons", false),
            more_lethal_gameplay: flag("morelethalgameplay", false),
            ignore_art: flag("ignoreart", false),
            vehicles: VehicleRules {
                rigger5: e.child("books").is_some_and(|b| b.named("book").any(|b| b.own_text() == "R5")),
                drone_mods: flag("dronemods", false),
                drone_armor: flag("dronearmormultiplierenabled", false)
                    .then(|| int("dronearmorflatnumber", 2)),
                drone_pilot_limit: flag("dronemodsmaximumpilot", false),
                no_limits: false,
            },
            qualities_at_list_price: flag("dontdoublequalities", false),
            buy_off_at_list_price: flag("dontdoublequalityrefunds", false),
            mystic_adept_buys_points: flag("mysaddppcareer", false),
            better_improved_ability: flag("increasedimprovedabilitymodifier", false),
            initiation_discounts: d.initiation_discounts,
            submersion_discounts: d.submersion_discounts,
            enforce_capacity: flag("enforcecapacity", d.enforce_capacity),
            karma_before_points: flag("reverseattributepriorityorder", d.karma_before_points),
            books: e.child("books").map(|b| b.named("book").map(|b| b.own_text().trim().into()).collect()),
            creation: Creation::from_element(e),
        }
    }
}

/// The custom data packs some rules name, in the order they are applied, and
/// whether each is switched on.
pub fn packs(setting: &Element) -> Vec<(String, bool)> {
    let all = setting.child("customdatadirectorynames").into_iter().flat_map(Element::children);
    let mut all: Vec<(i32, String, bool)> = all
        .map(|p| match p.child("directoryname") {
            Some(n) => (p.int("order"), n.own_text().to_string(), p.flag("enabled")),
            // As old versions wrote it.
            None => (0, p.own_text().to_string(), true),
        })
        .filter(|p| !p.1.is_empty())
        .collect();
    all.sort_by_key(|p| p.0);
    all.into_iter().map(|(_, name, on)| (name, on)).collect()
}

pub fn set_packs(setting: &mut Element, packs: &[(String, bool)]) {
    let list = setting.child_or_add("customdatadirectorynames");
    list.nodes.clear();
    for (i, (name, on)) in packs.iter().enumerate() {
        let mut e = Element::new("customdatadirectoryname");
        e.set("directoryname", name);
        e.set("order", i);
        e.set("enabled", if *on { "True" } else { "False" });
        list.push(e);
    }
}
