//! Campaigns, and playing them together.
//!
//! * A gamemaster has [`campaign::Campaign`]s: the runners (as whole
//!   `.chum5` files), the people the gamemaster plays, a fight, notes.
//! * [`host::Host`] opens one to the players: it answers on the local
//!   network when they look for games ([`UDP_PORT`]) and serves requests
//!   ([`TCP_PORT`]), one line of JSON per connection and one back.
//! * [`session::Session`] keeps a player's copy, a [`game::Game`], in step.
//!
//! Characters travel whole. Changes both sides made since they last agreed
//! are put together if they concern different parts of the character;
//! otherwise the gamemaster's version counts ([`sync::merge`]). What players
//! changed between sessions waits until the gamemaster accepts it.
//!
//! The players get the rules and custom data of the campaign from the
//! gamemaster, so everyone sees the same numbers.
//!
//! Nothing is encrypted: this is for a home network or a private one such
//! as a VPN.

pub mod campaign;
pub mod fight;
pub mod game;
pub mod host;
pub mod protocol;
pub mod session;
pub mod share;
pub mod sync;

pub const TCP_PORT: u16 = 47631;
pub const UDP_PORT: u16 = 47630;

use std::sync::{Arc, Mutex, MutexGuard};

/// Something that the window and the network threads both use.
pub type Shared<T> = Arc<Mutex<T>>;

pub fn shared<T>(t: T) -> Shared<T> {
    Arc::new(Mutex::new(t))
}

/// Goes on after a thread panicked: what it held is still better than
/// nothing.
pub fn lock<T>(s: &Mutex<T>) -> MutexGuard<'_, T> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

/// Tells the window that there is something new to show.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Moves the folder of a campaign or game out of the way, to `removed` in
/// the player's folder. Returns where it is now.
pub fn put_away(
    home: &std::path::Path,
    dir: &std::path::Path,
    name: &str,
) -> Result<std::path::PathBuf, String> {
    let to = home.join("removed");
    std::fs::create_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
    let to = to.join(free_name(&to, name, |_| false).trim_end_matches(".chum5"));
    let to = if to.exists() { to.with_file_name(format!("{name} {}", new_id())) } else { to };
    std::fs::rename(dir, &to).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(to)
}

fn id_ok(id: &str) -> bool {
    // Ids become file names, and come from other computers.
    uuid::Uuid::parse_str(id).is_ok() && id.len() == 36
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// A file name nothing has yet.
fn free_name(dir: &std::path::Path, name: &str, taken: impl Fn(&str) -> bool) -> String {
    let plain = |c: char| if c.is_alphanumeric() || " -_'()".contains(c) { c } else { '_' };
    let name: String = name.trim().chars().take(60).map(plain).collect();
    let name = if name.trim().is_empty() { "Unnamed" } else { name.trim() };
    let mut all = (1..).map(|i| match i {
        1 => format!("{name}.chum5"),
        i => format!("{name} {i}.chum5"),
    });
    all.find(|n| !taken(n) && !dir.join(n).exists()).expect("numbers do not run out")
}
