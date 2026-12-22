//! The rules and custom data a gamemaster hands to the players.

use std::fs;
use std::path::{Component, Path, PathBuf};

use chummer_core::settings::packs;
use chummer_data::{write_whole, Library};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SharedPack {
    pub name: String,
    /// Path inside the pack, and contents.
    pub files: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Share {
    /// How characters refer to the rules.
    pub rules: String,
    pub name: String,
    /// The rules themselves, unless they are Chummer's.
    pub file: Option<String>,
    pub packs: Vec<SharedPack>,
}

/// A number that is the same for the same bytes on every computer (FNV-1a).
pub fn stamp(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

fn xml_files(root: &Path, dir: &Path, depth: usize, out: &mut Vec<(String, String)>) -> Result<(), String> {
    for e in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let path = e.path();
        if path.is_dir() && depth < 8 {
            xml_files(root, &path, depth + 1, out)?;
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")) {
            let inside = path.strip_prefix(root).map_err(|e| e.to_string())?;
            let parts: Vec<_> = inside.components().map(|c| c.as_os_str().to_string_lossy()).collect();
            out.push((
                parts.join("/"),
                fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?,
            ));
        }
    }
    out.sort();
    Ok(())
}

impl Share {
    /// Gathers what is needed for these rules. What cannot be read is left
    /// out and reported.
    pub fn gather(library: &Library, rules: &str) -> (Share, Vec<String>) {
        let mut problems = Vec::new();
        let Some(r) = library.rules(rules) else {
            return (Share::default(), vec!["The rules of this campaign are not here any more.".into()]);
        };
        let file = library.file_of(rules).and_then(|f| {
            fs::read_to_string(f).map_err(|e| problems.push(format!("{}: {e}", f.display()))).ok()
        });
        let mut all: Vec<SharedPack> = Vec::new();
        for (key, _) in packs(r).into_iter().filter(|p| p.1) {
            let Some(p) = library.pack(&key) else {
                problems.push(format!("The rules use custom data that is not here: {key}"));
                continue;
            };
            let mut files = Vec::new();
            if let Err(e) = xml_files(&p.path, &p.path, 0, &mut files) {
                problems.push(e);
            }
            all.push(SharedPack { name: p.name.clone(), files });
        }
        let share =
            Share { rules: rules.to_string(), name: r.text("name").trim().to_string(), file, packs: all };
        (share, problems)
    }

    pub fn stamp(&self) -> u64 {
        stamp(&serde_json::to_vec(self).unwrap_or_default())
    }

    /// Writes everything to the folder of a game, in place of what was
    /// there. File names come from another computer, so they are checked.
    pub fn unpack(&self, dir: &Path) -> Result<(), String> {
        let mut out: Vec<(PathBuf, &str)> = Vec::new();
        if let Some(text) = &self.file {
            out.push((Path::new("settings").join(inside(&self.rules, 1)?), text));
        }
        for p in &self.packs {
            let folder = Path::new("customdata").join(plain(&p.name)?);
            for (path, text) in &p.files {
                out.push((folder.join(inside(path, 9)?), text));
            }
        }
        for old in ["settings", "customdata"] {
            let old = dir.join(old);
            if old.is_dir() {
                fs::remove_dir_all(&old).map_err(|e| format!("{}: {e}", old.display()))?;
            }
        }
        for (path, text) in out {
            let path = dir.join(path);
            if let Some(d) = path.parent() {
                fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
            }
            write_whole(&path, text, false).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

/// One part of a path that is nothing but a name, on every system.
fn plain(name: &str) -> Result<&str, String> {
    let one = {
        let mut all = Path::new(name).components();
        matches!((all.next(), all.next()), (Some(Component::Normal(_)), None))
    };
    let odd = |c: char| c.is_control() || "/\\:*?\"<>|".contains(c);
    if one && !name.contains(odd) && !name.ends_with(['.', ' ']) && name.len() < 200 {
        Ok(name)
    } else {
        Err(format!("The host sent a file with a name that is not safe: {name:?}"))
    }
}

/// The path of an XML file inside a folder.
fn inside(path: &str, depth: usize) -> Result<PathBuf, String> {
    let parts = path.split('/').map(plain).collect::<Result<Vec<_>, _>>()?;
    if parts.len() > depth || !path.to_lowercase().ends_with(".xml") {
        return Err(format!("The host sent a file that does not belong here: {path:?}"));
    }
    Ok(parts.iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_lead_elsewhere_are_refused() {
        for bad in [
            "../x.xml",
            "a/../../x.xml",
            "/etc/x.xml",
            "C:\\x.xml",
            "a\\x.xml",
            "x.exe",
            "",
            "a//x.xml",
            "a/./x.xml",
        ] {
            assert!(inside(bad, 9).is_err(), "{bad}");
        }
        assert!(inside("a/b/x.xml", 9).is_ok());
        assert!(inside("a/x.xml", 1).is_err());
        assert!(plain("..").is_err() && plain("a/b").is_err() && plain("Remove Automatics").is_ok());
    }
}
