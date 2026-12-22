use std::path::{Path, PathBuf};

use chummer_core::catalog::Catalog;
use chummer_core::character::Character;
use chummer_core::engine::{compute, Sheet};
use chummer_core::settings::Settings;
use chummer_data::*;

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

// Not every test needs it.
#[allow(dead_code)]
/// Calls `f` with every one of Chummer's test characters.
pub fn each(mut f: impl FnMut(&str, &Character, &Sheet, &Settings, &Catalog)) {
    let library = Library::open(&root().join("Chummer/data"), None, &[]).unwrap();
    let files = list_characters(&root().join("Chummer.Tests/TestFiles"));
    assert_eq!(files.len(), 34);
    for path in files {
        let ch = load_character(&path).unwrap();
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        // With the custom data the file names, as far as Chummer has it.
        let Loaded { mut settings, catalog, .. } = library.load(&ch);
        // These three were made with house rules that files of their age do
        // not record: they only say "default.xml". Averaging cyberlimbs over
        // 5 limbs explains every attribute of the first two, and essence
        // that is not rounded explains the 1.74500 of the third.
        match name.as_str() {
            "Bastion" | "Blindfire" => settings.limb_count = 5,
            "Fuzzy-chargen" => settings.dont_round_essence = true,
            _ => {}
        }
        let sheet = compute(&ch, &settings, &catalog);
        f(&name, &ch, &sheet, &settings, &catalog);
    }
}
