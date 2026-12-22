//! Shadowrun 5e rules, ported from Chummer5a.
//!
//! * [`dom`][]: the XML tree characters and game data are kept in.
//! * [`character`][]: a `.chum5` save and the changes play makes to it.
//! * [`catalog`][]: the game data files. [`settings`]: the house-rule options.
//! * [`improvement`][]: the modifiers everything else is computed from.
//! * [`engine`][]: turns a character into a [`engine::Sheet`] of final numbers,
//!   each with the parts it was added up from.
//! * [`items`][]: making items from the game data, and what they cost.
//!   [`bonus`][]: the improvements their bonuses turn into.
//! * [`shop`][]: buying, selling, wearing and undoing. [`advance`][]: spending
//!   karma. [`essence`][]: what losing essence does to Magic and Resonance.
//! * [`traits`][]: qualities, initiation, adept powers and foci.
//! * [`requirements`][]: what may be bought or learned at all.
//! * [`weapons`][]: what a weapon does with all that is on and in it.
//! * [`vehicles`][]: what a vehicle or drone can do with its modifications.
//! * [`dice`][]: rolling.

pub mod advance;
pub mod bonus;
mod bonus_table;
pub mod catalog;
pub mod character;
mod costs;
pub mod dice;
pub mod dom;
pub mod engine;
pub mod essence;
pub mod expr;
mod grants;
pub mod improvement;
pub mod items;
pub mod num;
pub mod requirements;
pub mod settings;
pub mod shop;
pub mod traits;
pub mod vehicles;
pub mod weapons;
