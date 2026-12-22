# Chummer RS: where it stands

Chummer RS is a rewrite of Chummer5a in Rust. The C# code stays in this
repository as the reference until the rewrite covers it.

## How it is built

| Crate | Job |
| --- | --- |
| `crates/core` | The rules. No files, no window. `compute(character, settings, catalog)` returns every derived number, each with the parts that add up to it. |
| `crates/data` | Finds and loads `Chummer/data/*.xml`, custom data and rules, opens and saves `.chum5` files. |
| `crates/books` | Finds the player's own rulebooks (PDF) and reads pages from them, in the background. |
| `crates/net` | Campaigns, fights, and hosting them for players on other computers. |
| `crates/app` | The window (egui). |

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

`crates/data/tests/creation.rs` is about new characters:

- The metatype, priorities and talent of 32 of the 34 characters are chosen again from
  nothing. Limits, points, spells, skills, qualities and what they do are the
  same. The two others were made with older data for a shapeshifter and a
  magician. Two of the 32 start with more money than their files explain.
- Choosing the same origin again changes nothing that was built on it, for the
  characters in creation. Six are left out, for the reasons above and because
  Cyclopean Eye and Glamour do more in the game data now.
- 845 combinations of metatype and talent, and 312 life modules, can be chosen.
- A magician by priority, a samurai by points and a life in modules are made
  step by step and compared with prices worked out by hand.

`crates/data/tests/custom.rs` applies all 57 packs that come with Chummer, one
at a time and together as Chummer's own rules use them, without an error. It
also checks a few of the results. One pack changes nothing, because it lists a
weapon among the accessories. The tests above use the packs that each character
names, where Chummer still has them. **ShadowNET Rules, which 15 of those
characters use, are not part of Chummer** and so are not applied.

## Custom data and rules files

The app reads `customdata` and `settings` folders in three places:

1. its own folder: `chummer-rs` in `~/.config`, `%APPDATA%` or
   `~/Library/Application Support`
2. every folder added on the Rules page, such as an installed Chummer
3. next to the game data

Rules are saved in the format of Chummer's `settings` folder, and characters
refer to them by the file name, as in Chummer. In a campaign the
gamemaster's app sends the players the rules file and the custom data it names.

## Campaigns

A campaign is a folder in `campaigns` in the app's own folder. It has
`campaign.json` and the runners as `.chum5` files, which are copies: the files
they came from stay as they were. A player's side is in `games`. Removing either
moves it to `removed`.

* **Connection.** The host listens on TCP port 47631, and on UDP port 47630 for
  players who look for games on the same network. Over the internet, players
  need a VPN, or the TCP port forwarded. **Nothing is encrypted.** The join code
  keeps strangers out, but whoever can read the traffic can read the code.
* **What players get.** Their own runners, the rules and custom data, the
  condition and combat numbers of the party, shared notes, rolls that are shared, and
  the fight without hidden opponents and without the opponents' numbers.
* **Changes at the same time.** If they concern different parts of the
  character, both count. If not, the gamemaster's does, and the player's version
  is kept in `set aside`.
* **Changes between sessions** wait until the gamemaster accepts them, except
  for characters still in creation.
* **Rules.** Everyone in a campaign follows its rules. Characters in creation
  can only join if the rules create characters the same way.

`crates/net/tests/table.rs` runs a host and players over real connections, and
`ui_tests.rs` does the same with two windows. It was not tried between two
computers, or on Windows or macOS.

## Descriptions

Chummer's data has names, numbers and page references, but no descriptions. The
app reads them from the player's own PDF rulebooks instead, as Chummer does.

- "Library" looks through a folder and knows each book by sentences that
  Chummer has for this (`matches` in `books.xml`), or by its file name. Books
  can also be chosen by hand, and the place of page 1 corrected.
- `passage.rs` in `crates/core` finds the heading on the page and what is under
  it, across columns and onto the next page. No text is stored.
- "Open the book" writes a small page, `open book.html`, that sends the browser
  to the PDF at the right page.
- `effects.rs` says in plain words what an entry's bonuses do, and says so when
  some of them have no words yet.

The tests use a made-up book. Real ones were not available, so expect some
layouts to be read badly. Scanned books without text cannot be read. In
`crates/books`, `cargo run --example look -- file.pdf 72 -4 Aptitude` shows what
is found: the page in the book, what to add to get the page in the file, and
the name.

"Display", "German-only sources" stops offering what is from the 18 books that
only came out in German. It changes what can be picked, not the rules: what a
character has of it stays.

## Printing and export

`print.rs` in `crates/core` builds the XML that Chummer gives to its character
sheets. `paper.rs` turns it into a web page, to print or save as PDF from the
browser, or into plain text. The JSON export is the same data in the form of
Chummer's export. Pages made by the "Print" button are in `print` in the app's
own folder.

`printing.rs` prints and exports every test character. By hand, six of
Chummer's own sheets (`Shadowrun 5`, `Text-Only`, `Game Master Summary`,
`Vehicles`, `Commlinks`, `Fancy Blocks`) were run on the XML of two characters,
with their Microsoft-only `node-set` replaced by the common one. All of them
worked. **There was no export made by Chummer itself to compare with, and
no import into a virtual tabletop was tried.** Pool and resistance numbers that
only the export has are ported from the C# code and not checked.

## Budget

`parity.rs` also compares the budget with what the unfinished characters say is
left. Karma is the same except for 2, points except for 3, and nuyen except
for 14. Those files are from version 5.202 or older, which worked out some
things differently. For four of the 14 the reason is not known.

**None of the test characters uses Point Buy or Life Modules.** Those two follow
the C# code and the game data, but nothing made in Chummer was there to compare
with. Check a character of each before relying on them.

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
| Buying, fitting, equipping, selling: gear, weapons, accessories, armor, armor mods, cyberware, bioware, vehicles, drones, vehicle mods, weapon mounts | Done |
| Requirements (`required`, `forbidden`) | Done for items, spells, complex forms, qualities, adept powers and metamagics. What does not fit is hidden and refused, unless the gamemaster allows it |
| Karma: attributes, skills, skill groups, specializations, knowledge skills, spells, complex forms | Done |
| Qualities: gaining, levels, buying off, mentor spirits and everything else they grant | Done |
| Initiation and submersion, metamagics, echoes, arts, enhancements | Done |
| Adept powers, power points, discounts of the ways | Done, not checked |
| Bonding foci | Done, except stacked foci |
| Karma: joining a group, rituals and enchantments learned with a grade instead of a metamagic, qualities paid in stages | To do |
| Undo in the ledger | Done for everything above that can be bought, and for manual entries |
| Vehicles: numbers, slots, condition monitors | Ported, not checked against Chummer |
| Lifestyles, contacts, traditions, martial arts, dossier | Done, except the portrait, advanced lifestyles and lifestyle qualities |
| Weapons: accessories, loaded ammunition, smartlink, recoil, ranges, specializations, bonuses | Ported, not checked against Chummer |
| Loading, firing and unloading | Done, saved the way Chummer does |
| Vehicle weapons | Done with Gunnery and with the Pilot and its autosofts, not checked |
| Improvements from new items | Done, except the kinds below |
| Character creation: Priority, Sum to Ten | Done, checked |
| Character creation: Point Buy, Life Modules | Done, not checked against Chummer |
| Checks of a new character before play | Ported, not checked. Drones with parts downgraded too far are not noticed |
| Creation: bound spirits and sprites, A.I. programs, critters | To do |
| Custom data (`override_`, `custom_`, `amend_`) | Done. Downloading new versions of packs is not |
| Settings editor, player-made settings | Done, except the options listed on the page under "Not in this app yet" |
| Only offering what is in the books of the rules | Done |
| Descriptions from the player's own rulebooks | Done, see below, only tried with made-up books |
| Printing and export | Done, see below, except Chummer's own sheet designs, Squad Manager and sheets in other languages |
| Translations | To do |
| GM dashboard, initiative tracker | Done, see below. Chummer has no hosting |
| Critters and spirits as characters of their own | To do. In a fight they have the numbers from the game data |

The program says so when an item has an effect it does not apply. Those are:
`addparentweaponaccessory`, `choosegear`, `selectmodsfromcategory`, `skillsoft`,
`selectexpertise` (the quality Inspired) and `selectinherentaiprogram` (Inherent
Program). A quality that another one grants is given without checking whether the
character may have it.

One thing is different on purpose: Chummer adds a weapon's own damage, AP,
accuracy and range bonuses to its dice pool as well. That looks like a mistake,
so it is not copied.

Old characters, from before files named their rules, are offered everything in
the game data, because they do not say which books they use.

Custom data differs in two small ways. When a pack changes an entry that does
not exist, Chummer leaves an empty entry behind and this app does not. Two of
Chummer's own packs share an id, so rules name those by their folder.

Smaller things that are not ported: A.I. home node values, reflex recorder
optimization, drug attribute modifiers, shapeshifter alternate attributes,
cyberleg movement and carried weight encumbrance.

## Suggested order

1. Setting a portrait.
2. Advanced lifestyles and lifestyle qualities.
3. A.I. programs, bound spirits and sprites in creation.
4. Critters as characters of their own.
5. Translations.
