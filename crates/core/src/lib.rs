//! Shadowrun 5e rules, ported from Chummer5a.
//!
//! * [`dom`][]: the XML tree characters and game data are kept in.
//! * [`character`][]: a `.chum5` save and the changes play makes to it.
//! * [`catalog`][]: the game data files. [`settings`]: the house-rule options.
//! * [`amend`][]: custom data, which changes those files. [`xpath`][]: the
//!   conditions in it.
//! * [`improvement`][]: the modifiers everything else is computed from.
//! * [`engine`][]: turns a character into a [`engine::Sheet`] of final numbers,
//!   each with the parts it was added up from.
//! * [`items`][]: making items from the game data, and what they cost.
//!   [`bonus`][]: the improvements their bonuses turn into.
//! * [`effects`][]: what something does, in plain words.
//! * [`shop`][]: buying, selling, wearing and undoing. [`advance`][]: spending
//!   karma. [`essence`][]: what losing essence does to Magic and Resonance.
//! * [`lifestyle`][]: what a lifestyle costs.
//! * [`budget`][]: what a character in creation has left to spend.
//! * [`create`][]: new characters, their metatype, priorities and points.
//! * [`background`][]: contacts, lifestyles, traditions and martial arts.
//! * [`validity`][]: what keeps a new character out of play.
//! * [`traits`][]: qualities, initiation, adept powers and foci.
//! * [`requirements`][]: what may be bought or learned at all.
//! * [`weapons`][]: what a weapon does with all that is on and in it.
//! * [`vehicles`][]: what a vehicle or drone can do with its modifications.
//! * [`print`][]: everything worked out, as Chummer prints and exports it.
//!   [`paper`][]: that as a sheet to print.
//! * [`passage`][]: what a page of a book says about something.
//! * [`dice`][]: rolling.

pub mod advance;
pub mod amend;
pub mod background;
pub mod bonus;
mod bonus_table;
pub mod budget;
pub mod catalog;
pub mod character;
mod costs;
pub mod create;
pub mod dice;
pub mod dom;
pub mod effects;
pub mod engine;
pub mod essence;
pub mod expr;
mod grants;
pub mod improvement;
pub mod items;
pub mod lifestyle;
pub mod num;
pub mod paper;
pub mod passage;
pub mod print;
pub mod requirements;
pub mod settings;
pub mod shop;
pub mod traits;
pub mod validity;
pub mod vehicles;
pub mod weapons;
pub mod xpath;
