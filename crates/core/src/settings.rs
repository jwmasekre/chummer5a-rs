//! The options of a game (Chummer's "character settings").

use crate::dom::Element;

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
    pub karma_attribute: i32,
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
            karma_attribute: 5,
        }
    }
}

impl Settings {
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
            strict_skill_groups_in_create: flag("breakskillgroupsincreatemode", d.strict_skill_groups_in_create),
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
            karma_attribute: e.child("karmacost").map(|k| k.int("karmaattribute")).unwrap_or(d.karma_attribute),
        }
    }
}
