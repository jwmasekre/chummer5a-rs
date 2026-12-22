# Chummer RS: where it stands

Chummer RS is a rewrite of Chummer5a in Rust. The C# code stays in this
repository as the reference until the rewrite covers it.

## How it is built

| Crate | Job |
| --- | --- |
| `crates/core` | The rules. No files, no window. `compute(character, settings, catalog)` returns every derived number, each with the parts that add up to it. |
| `crates/data` | Finds and loads `Chummer/data/*.xml`, opens and saves `.chum5` files. |
| `crates/app` | The window (egui). |

Hosting will be a fourth crate, `crates/net`, as in the Fallout 2d20 app.

- **`.chum5` stays the file format.** A character is kept as the whole XML
  tree, so anything the rewrite does not know about is written back unchanged.
- **The game data is read from Chummer's own XML files**, so data updates from
  upstream keep working.

## What is checked against Chummer

`crates/data/tests/parity.rs` opens the 34 characters in
`Chummer.Tests/TestFiles` and compares the results with what Chummer itself
stored in them:

- 475 attribute totals
- 34 Essence values
- opening and saving each file loses nothing

Three of those characters need a house rule set by hand in the test, because
their files do not name it: Bastion and Blindfire only match with five limbs,
Fuzzy-chargen only with unrounded Essence. That is inferred from the numbers.

`crates/data/tests/items.rs` makes the items in those files again and compares:

- 402 item bonuses, vehicles included. They give the same improvements, except
  about ten that the test lists with the reason, for example a power chosen for
  a focus.
- The fields of 2096 items. 326 more are no longer in the game data. What
  still differs is limited to a list of fields in the test: player edits, new
  guids and later data changes.
- 41 logged purchase prices.

`crates/data/tests/shopping.rs` buys over 1500 catalogue items one at a time,
saves, and undoes each: nothing is left behind.

`crates/data/tests/requirements.rs` checks what those characters own against
the conditions in the game data. All but a few of 2056 things pass. The rest are
a pistol with its trigger removed and no smartgun, an adept with a quality for
magicians, and drone mods that need a house rule the file does not name.

`crates/data/tests/traits.rs` does the same for qualities and magic:

- 248 of 253 qualities and adept powers give the same improvements. The other 5
  are from older versions of Chummer or have an empty text.
- 275 of them are taken away and given back: the same is written.
- The karma for 4 qualities, one initiation and one submersion is what the log
  of those characters says.
- Over 1000 qualities, powers, metamagics, echoes, arts and enhancements are
  gained and taken back one at a time: nothing is left behind.

The cost of bonding a focus, of buying off a quality and of a second metamagic
follows the C# code. No test character has logged one, so check these.

Chummer does not store skill pools, weapon numbers, limits, armor, condition monitors,
initiative or movement. The same goes for capacity, availability, the numbers
and slots of vehicles, and the levels of adept powers. Those are
ported from the C# code and have no recorded
values to compare with yet. **Check them against Chummer before relying on
them.** For weapons, `shopping.rs` has a few cases worked out by hand: six kinds
of ammunition in an Ares Predator V, a smartlink, recoil of an Ares Alpha.

## Parity

| Area | State |
| --- | --- |
| Open and save `.chum5` | Done |
| Attributes, Essence | Done, checked |
| Skills, limits, armor, monitors, initiative, movement | Ported, not checked |
| Damage and Edge tracking, karma and nuyen log | Done |
| Dice: limits, glitches, Push the Limit, Second Chance | Done |
| Game data browser | Done, shows the raw fields |
| Buying, fitting, equipping, selling: gear, weapons, accessories, armor, armor mods, cyberware, bioware, vehicles, drones, vehicle mods, weapon mounts | Done for characters in career mode |
| Requirements (`required`, `forbidden`) | Done for items, spells, complex forms, qualities, adept powers and metamagics. What does not fit is hidden and refused, unless the gamemaster allows it |
| Karma: attributes, skills, skill groups, specializations, knowledge skills, spells, complex forms | Done for characters in career mode |
| Qualities: gaining, levels, buying off, mentor spirits and everything else they grant | Done for characters in career mode |
| Initiation and submersion, metamagics, echoes, arts, enhancements | Done for characters in career mode |
| Adept powers, power points, discounts of the ways | Done, not checked |
| Bonding foci | Done, except stacked foci |
| Karma: martial arts, joining a group, rituals and enchantments learned with a grade instead of a metamagic, qualities paid in stages | To do |
| Undo in the ledger | Done for everything above that can be bought, and for manual entries |
| Vehicles: numbers, slots, condition monitors | Ported, not checked against Chummer |
| Lifestyles, contacts, dossier | View only |
| Weapons: accessories, loaded ammunition, smartlink, recoil, ranges, specializations, bonuses | Ported, not checked against Chummer |
| Loading, firing and unloading | Done, saved the way Chummer does |
| Vehicle weapons | Done with Gunnery and with the Pilot and its autosofts, not checked |
| Improvements from new items | Done, except the kinds below |
| Character creation (Priority, Sum to Ten, Karma, Life Modules) | To do |
| Custom data (`override_`, `custom_`, `amend_`) | To do |
| Settings editor, player-made settings | To do, the standard rules are used and the sheet says so |
| Printing and export | To do |
| Translations | To do |
| Critter and spirit creation, GM dashboard, initiative tracker | To do |

The program says so when an item has an effect it does not apply. Those are:
`addparentweaponaccessory`, `choosegear`, `selectmodsfromcategory`, `skillsoft`,
`selectexpertise` (the quality Inspired) and `selectinherentaiprogram` (Inherent
Program). A quality that another one grants is given without checking whether the
character may have it.

One thing is different on purpose: Chummer adds a weapon's own damage, AP,
accuracy and range bonuses to its dice pool as well. That looks like a mistake,
so it is not copied.

Smaller things that are not ported: A.I. home node values, reflex recorder
optimization, drug attribute modifiers, shapeshifter alternate attributes,
cyberleg movement and carried weight encumbrance.

## Suggested order

1. Character creation.
2. Custom data and settings.
3. Printing and export.
4. Hosting and campaign management.
