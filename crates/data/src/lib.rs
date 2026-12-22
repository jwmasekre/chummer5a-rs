//! File access: the game data folder, custom data and rules, and saved
//! characters.

mod library;
pub use library::{Library, Loaded, Pack, Wants};

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chummer_core::catalog::Catalog;
use chummer_core::character::Character;
use chummer_core::dom::Element;
use chummer_core::settings::Settings;

#[derive(Debug)]
pub struct Error {
    pub path: PathBuf,
    pub message: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.message)
    }
}

impl std::error::Error for Error {}

fn at(path: &Path) -> impl Fn(&dyn std::fmt::Display) -> Error + '_ {
    move |e| Error { path: path.to_path_buf(), message: e.to_string() }
}

/// Looks for the game data: next to the program, then in the source tree.
pub fn find_data_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let near = [exe, std::env::current_dir().ok()];
    let candidates = near
        .into_iter()
        .flatten()
        .flat_map(|d| [d.join("data"), d.join("Chummer/data")])
        .chain([Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Chummer/data")]);
    candidates.into_iter().find(|d| d.join("skills.xml").is_file())
}

/// Loads every data file of a folder.
pub fn load_catalog(dir: &Path) -> Result<Catalog, Error> {
    let mut catalog = Catalog::default();
    let entries = fs::read_dir(dir).map_err(|e| at(dir)(&e))?;
    for entry in entries {
        let path = entry.map_err(|e| at(dir)(&e))?.path();
        if path.extension().is_none_or(|e| e != "xml") {
            continue;
        }
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        catalog.insert(&name, read_xml(&path)?);
    }
    // The words the data files refer to by a key. Without them the keys show.
    let words = [dir.join("lang/en-us.xml"), dir.join("../lang/en-us.xml")];
    if let Some(path) = words.iter().find(|p| p.is_file()) {
        catalog.insert_phrases(&read_xml(path)?);
    }
    if catalog.doc("skills").is_none() {
        return Err(at(dir)(&"there is no skills.xml here, so this is not Chummer's data folder"));
    }
    Ok(catalog)
}

pub fn read_xml(path: &Path) -> Result<Element, Error> {
    let text = fs::read_to_string(path).map_err(|e| at(path)(&e))?;
    Element::parse(&text).map_err(|e| at(path)(&e))
}

/// The settings a character was made with, and whether they were found. If
/// not (they were the player's own, say) the standard ones stand in.
pub fn settings_for(catalog: &Catalog, ch: &Character) -> (Settings, bool) {
    let key = ch.root.text("settings");
    // Old files name the old default settings file.
    if key.is_empty() || key == "default.xml" {
        return (Settings::default(), true);
    }
    match catalog.by_id("settings", "settings", key) {
        Some(e) => (Settings::from_element(e), true),
        None => (Settings::default(), false),
    }
}

pub fn load_character(path: &Path) -> Result<Character, Error> {
    let text = fs::read_to_string(path).map_err(|e| at(path)(&e))?;
    Character::parse(&text).map_err(|e| at(path)(&e))
}

/// Writes to a temporary file first, so a crash or a full disk cannot leave
/// half a character behind. The first save of a session keeps what was there
/// before as `<name>.bak` (`keep_backup`).
pub fn save_character(path: &Path, ch: &Character, keep_backup: bool) -> Result<(), Error> {
    write_whole(path, &ch.to_xml(), keep_backup)
}

/// Replaces a file in one go. With `keep_backup` the old one stays as `.bak`.
pub fn write_whole(path: &Path, text: &str, keep_backup: bool) -> Result<(), Error> {
    let fail = |e: io::Error| at(path)(&e);
    let suffixed = |s: &str| {
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(s);
        path.with_file_name(name)
    };
    let tmp = suffixed(".tmp");
    fs::write(&tmp, text).map_err(fail)?;
    if keep_backup && path.exists() {
        fs::copy(path, suffixed(".bak")).map_err(fail)?;
    }
    fs::rename(&tmp, path).map_err(fail)
}

/// The characters in a folder, by file name.
pub fn list_characters(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("chum5")))
        .collect();
    out.sort_by_key(|p| p.file_name().unwrap_or_default().to_string_lossy().to_lowercase());
    out
}
