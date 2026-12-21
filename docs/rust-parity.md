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

- 390 of 400 item bonuses give the same improvements. The other 10 are listed
  in the test with the reason, for example a power chosen for a focus.
- The fields of 1931 items. 250 more are no longer in the game data. What
  still differs is limited to a list of fields in the test: player edits, new
  guids and later data changes.
- 38 logged purchase prices.

`crates/data/tests/shopping.rs` buys over 1500 catalogue items one at a time,
saves, and undoes each: nothing is left behind.

Chummer does not store skill pools, limits, armor, condition monitors,
initiative or movement. The same goes for capacity and availability. Those are
ported from the C# code and have no recorded
values to compare with yet. **Check them against Chummer before relying on
them.**

## Parity

| Area | State |
| --- | --- |
| Open and save `.chum5` | Done |
| Attributes, Essence | Done, checked |
| Skills, limits, armor, monitors, initiative, movement | Ported, not checked |
| Damage and Edge tracking, karma and nuyen log | Done |
| Dice: limits, glitches, Push the Limit, Second Chance | Done |
| Game data browser | Done, shows the raw fields |
| Buying, fitting, equipping, selling: gear, weapons, accessories, armor, armor mods, cyberware, bioware | Done for characters in career mode |
| Requirements of items and spells (`required`, `forbidden`) | **Not checked.** The window shows them, the player decides |
| Karma: attributes, skills, skill groups, specializations, knowledge skills, spells, complex forms | Done for characters in career mode |
| Karma: qualities, initiation and submersion, adept powers, martial arts, bonding foci | To do |
| Undo in the ledger | Done for everything above that can be bought, and for manual entries |
| Vehicles, lifestyles, contacts, dossier | View only |
| Weapons | Base values only: no accessories, ammunition, smartlink or bonuses |
| Improvements from new items | Done, except the kinds below |
| Character creation (Priority, Sum to Ten, Karma, Life Modules) | To do |
| Custom data (`override_`, `custom_`, `amend_`) | To do |
| Settings editor, player-made settings | To do, the standard rules are used and the sheet says so |
| Printing and export | To do |
| Translations | To do |
| Critter and spirit creation, GM dashboard, initiative tracker | To do |

The program says so when an item has an effect it does not apply. Those are:
bonding foci, `addvehicle`, `addparentweaponaccessory`, `choosegear`,
`selectmodsfromcategory`, `selectpowers`, `skillsoft`, `addqualities` and
`addware`.

Smaller things that are not ported: A.I. home node values, reflex recorder
optimization, drug attribute modifiers, shapeshifter alternate attributes,
cyberleg movement and carried weight encumbrance.

## Suggested order

1. Weapon numbers with accessories and ammunition; item requirements.
2. Qualities, initiation, foci, adept powers and vehicles.
3. Character creation.
4. Custom data and settings.
5. Printing and export.
6. Hosting and campaign management.
