//! Shadowrun 5e rules, ported from Chummer5a.
//!
//! * [`dom`][]: the XML tree characters and game data are kept in.
//! * [`character`][]: a `.chum5` save and the changes play makes to it.
//! * [`catalog`][]: the game data files. [`settings`]: the house-rule options.
//! * [`improvement`][]: the modifiers everything else is computed from.
//! * [`engine`][]: turns a character into a [`engine::Sheet`] of final numbers,
//!   each with the parts it was added up from.
//! * [`dice`][]: rolling.

pub mod catalog;
pub mod character;
pub mod dice;
pub mod dom;
pub mod engine;
pub mod expr;
pub mod improvement;
pub mod num;
pub mod settings;
