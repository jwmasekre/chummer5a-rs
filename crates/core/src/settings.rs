//! The options of a game (Chummer's "character settings").

use std::collections::BTreeMap;

use crate::dom::Element;
use crate::vehicles::VehicleRules;

/// The karma costs used so far, in the standard rules.
const KARMA: [(&str, i32); 34] = [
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
];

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
        }
    }
}
