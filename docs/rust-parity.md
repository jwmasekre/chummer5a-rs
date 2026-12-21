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

Chummer does not store skill pools, limits, armor, condition monitors,
initiative or movement. Those are ported from the C# code and have no recorded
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
| Gear, ware, vehicles, magic, contacts, dossier | View only |
| Weapons | Base values only: no accessories, ammunition, smartlink or bonuses |
| Improvements from new items (about 320 kinds) | To do, needed for everything below |
| Buying, adding and removing items | To do |
| Career advancement | To do |
| Character creation (Priority, Sum to Ten, Karma, Life Modules) | To do |
| Custom data (`override_`, `custom_`, `amend_`) | To do |
| Settings editor, player-made settings | To do, the standard rules are used and the sheet says so |
| Printing and export | To do |
| Translations | To do |
| Critter and spirit creation, GM dashboard, initiative tracker | To do |

Smaller things that are not ported: A.I. home node values, reflex recorder
optimization, drug attribute modifiers, shapeshifter alternate attributes,
cyberleg movement and carried weight encumbrance.

## Suggested order

1. Improvements, then buying and advancing: characters can be played and grown.
2. Custom data and settings.
3. Weapon, vehicle and matrix numbers.
4. Character creation.
5. Printing and export.
6. Hosting and campaign management.
