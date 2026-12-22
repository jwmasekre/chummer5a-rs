//! The game data together with what players added to it: custom data packs
//! and their own rules.

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

use chummer_core::amend::{apply, How};
use chummer_core::catalog::Catalog;
use chummer_core::character::Character;
use chummer_core::create::new_character;
use chummer_core::dom::Element;
use chummer_core::settings::{packs, Settings};

use crate::{at, load_catalog, read_xml, write_whole, Error};

type Version = [i64; 4];

fn version(s: &str) -> Version {
    let mut all = s.trim().split('.').map(|p| p.trim().parse().unwrap_or(0));
    std::array::from_fn(|_| all.next().unwrap_or(0))
}

/// Another pack that one needs, or that it does not go with.
#[derive(Debug, Clone, PartialEq)]
pub struct Wants {
    pub name: String,
    guid: String,
    least: Option<Version>,
    most: Option<Version>,
}

impl Wants {
    fn all(manifest: &Element, list: &str) -> Vec<Wants> {
        let all = manifest.child(list).into_iter().flat_map(Element::children);
        all.map(|w| Wants {
            name: w.text("name").to_string(),
            guid: w.text("guid").to_lowercase(),
            least: w.child("minversion").map(|v| version(v.own_text())),
            most: w.child("maxversion").map(|v| version(v.own_text())),
        })
        .filter(|w| !w.guid.is_empty())
        .collect()
    }

    fn is(&self, p: &Pack) -> bool {
        self.guid == p.guid
    }

    fn fits(&self, v: Version) -> bool {
        self.least.is_none_or(|l| v >= l) && self.most.is_none_or(|m| v <= m)
    }
}

/// A folder with custom data.
#[derive(Debug, Clone, Default)]
pub struct Pack {
    /// The name of the folder.
    pub name: String,
    pub path: PathBuf,
    /// Empty without a manifest.
    guid: String,
    version: Version,
    /// The version as its author writes it.
    pub release: String,
    pub about: String,
    pub authors: Vec<String>,
    pub needs: Vec<Wants>,
    pub clashes: Vec<Wants>,
    files: Vec<(How, String, PathBuf)>,
    /// Whole data files that Chummer does not have itself.
    whole: Vec<(String, PathBuf)>,
}

impl Pack {
    fn read(path: &Path, problems: &mut Vec<String>) -> Option<Pack> {
        let name = path.file_name()?.to_string_lossy().into_owned();
        let mut p = Pack { name, path: path.to_path_buf(), ..Pack::default() };
        let mut found = Vec::new();
        walk(path, 0, &mut found);
        found.sort();
        for f in found {
            let file = f.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            if file == "manifest.xml" {
                // Only the one at the top is about this pack.
                if f.parent() == Some(path) {
                    match read_xml(&f) {
                        Ok(m) => p.introduce(&m),
                        Err(e) => problems.push(e.to_string()),
                    }
                }
            } else if let Some((how, doc)) = How::of(&file) {
                p.files.push((how, doc, f));
            } else if let Some(doc) = file.strip_suffix(".xml") {
                p.whole.push((doc.to_string(), f));
            }
        }
        // In each folder what replaces entries comes first, then what is
        // new, then what changes entries.
        p.files.sort_by_key(|f| f.0);
        (!p.files.is_empty() || !p.whole.is_empty()).then_some(p)
    }

    fn introduce(&mut self, manifest: &Element) {
        self.guid = manifest.text("guid").trim().to_lowercase();
        self.release = manifest.text("version").trim().to_string();
        if self.release.is_empty() {
            self.release = "1.0".into();
        }
        self.version = version(&self.release);
        let all = |list: &str| manifest.child(list).into_iter().flat_map(Element::children);
        self.authors = all("authors").map(|a| a.text("name").to_string()).collect();
        let in_english = all("descriptions").find(|d| d.text("lang") == "en-us");
        self.about = in_english
            .or(all("descriptions").next())
            .map_or(String::new(), |d| d.text("text").trim().replace("\\n", "\n"));
        self.needs = Wants::all(manifest, "dependencies");
        self.clashes = Wants::all(manifest, "incompatibilities");
    }

    /// How rules refer to it, if no other pack has the same id.
    fn key(&self) -> String {
        match self.guid.as_str() {
            "" => self.name.clone(),
            guid => format!("{guid}>{}", self.release),
        }
    }

    /// The data files it changes.
    pub fn changes(&self) -> Vec<&str> {
        let mut all: Vec<&str> = self.files.iter().map(|f| f.1.as_str()).collect();
        all.extend(self.whole.iter().map(|w| w.0.as_str()));
        all.sort();
        all.dedup();
        all
    }

    /// Changes the data. One file that is wrong does not stop the others.
    fn apply(&self, catalog: &mut Catalog, problems: &mut Vec<String>) {
        for (doc, path) in &self.whole {
            if catalog.doc(doc).is_none() {
                match read_xml(path) {
                    Ok(e) => catalog.insert(doc, e),
                    Err(e) => problems.push(e.to_string()),
                }
            }
        }
        for (how, doc, path) in &self.files {
            // Chummer does not let these change either.
            if doc == "improvements" {
                continue;
            }
            let Some(data) = catalog.doc_mut(doc) else { continue };
            let done = read_xml(path).map_err(|e| e.message).and_then(|e| apply(data, *how, &e));
            if let Err(e) = done {
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                problems.push(format!("Not all of {file} in {} could be used: {e}", self.name));
            }
        }
    }
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if path.is_dir() && depth < 8 {
            walk(&path, depth + 1, out);
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")) {
            out.push(path);
        }
    }
}

/// Packs that had another name when old characters were made.
fn renamed(name: &str) -> String {
    name.replace("SR Missions Animal Prices", "Shadowrun Missions Animal Prices")
}

/// The rules of one character.
pub struct Loaded {
    pub settings: Settings,
    /// The game data with the custom data these rules use.
    pub catalog: Catalog,
    /// What is missing or did not work.
    pub warnings: Vec<String>,
}

#[derive(Default)]
pub struct Library {
    base: Catalog,
    packs: Vec<Pack>,
    /// File name and path of the player's own rules. The first is what
    /// characters refer to.
    own: Vec<(String, PathBuf)>,
    /// Where new rules go.
    home: Option<PathBuf>,
    /// Whether what only came out in German is not offered.
    no_german: bool,
    /// Things that did not load.
    pub problems: Vec<String>,
}

impl Library {
    /// Reads the game data, and custom data and rules from next to it, from
    /// the player's `home` folder, and from others: a Chummer folder, one
    /// with packs in it, or a pack.
    pub fn open(data: &Path, home: Option<&Path>, others: &[PathBuf]) -> Result<Library, Error> {
        let mut l = Library { base: load_catalog(data)?, ..Library::default() };
        l.home = home.map(Path::to_path_buf);
        let beside = data.parent().map(Path::to_path_buf);
        for dir in home.map(Path::to_path_buf).into_iter().chain(others.iter().cloned()).chain(beside) {
            let (custom, rules) = (dir.join("customdata"), dir.join("settings"));
            if custom.is_dir() || rules.is_dir() {
                l.add_packs(&custom);
                l.add_rules(&rules);
            } else if others.contains(&dir) {
                if !dir.is_dir() {
                    l.problems.push(format!("The folder {} is not there.", dir.display()));
                }
                l.add_packs(&dir);
            }
        }
        l.packs.sort_by_key(|p| p.name.to_lowercase());
        Ok(l)
    }

    fn add_packs(&mut self, dir: &Path) {
        let direct = |p: &Path| {
            let files = fs::read_dir(p).into_iter().flatten().flatten();
            files.into_iter().any(|e| {
                let name = e.file_name().to_string_lossy().to_lowercase();
                name == "manifest.xml" || How::of(&name).is_some()
            })
        };
        let folders: Vec<PathBuf> = if direct(dir) {
            vec![dir.to_path_buf()]
        } else {
            let all = fs::read_dir(dir).into_iter().flatten().flatten();
            all.map(|e| e.path()).filter(|p| p.is_dir()).collect()
        };
        for f in folders {
            if let Some(p) = Pack::read(&f, &mut self.problems) {
                // The same pack from two places is one pack.
                if !self.packs.iter().any(|q| q.key() == p.key() && q.name == p.name) {
                    self.packs.push(p);
                }
            }
        }
    }

    fn add_rules(&mut self, dir: &Path) {
        let mut all = Vec::new();
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            if path.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")) {
                all.push(path);
            }
        }
        all.sort();
        for path in all {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if self.own.iter().any(|o| o.0.eq_ignore_ascii_case(&name)) {
                continue;
            }
            match read_xml(&path) {
                Ok(e) if e.name == "settings" => {
                    self.put(&name, e);
                    self.own.push((name, path));
                }
                Ok(_) => {}
                Err(e) => self.problems.push(e.to_string()),
            }
        }
    }

    /// Puts rules in the list all others are in, under the name characters
    /// use for them.
    fn put(&mut self, name: &str, mut rules: Element) {
        rules.name = "setting".into();
        rules.set("id", name);
        self.forget(name);
        if let Some(d) = self.base.doc_mut("settings") {
            d.child_or_add("settings").push(rules);
        }
    }

    fn forget(&mut self, name: &str) {
        if let Some(d) = self.base.doc_mut("settings") {
            let list = d.child_or_add("settings");
            list.nodes.retain(|n| match n {
                chummer_core::dom::Node::Element(e) => !e.text("id").eq_ignore_ascii_case(name),
                _ => true,
            });
        }
    }

    /// Chummer's own rules and data with what a gamemaster sent, which is in
    /// `dir`. The player's own rules of the same name do not get in the way.
    pub fn for_game(&self, dir: &Path) -> Library {
        let mut l = Library { base: self.base.clone(), ..Library::default() };
        for (name, _) in &self.own {
            l.forget(name);
        }
        l.no_german = self.no_german;
        l.add_packs(&dir.join("customdata"));
        l.add_rules(&dir.join("settings"));
        l
    }

    /// Stops offering what is from books that only came out in German. What
    /// a character has of it stays as it is.
    pub fn hide_german(&mut self) {
        self.no_german = true;
        let only = |b: &Element| b.text("name").contains("(German-Only)");
        let books: Vec<String> = self
            .base
            .list("books", "books")
            .filter(|b| only(b))
            .map(|b| b.text("code").to_string())
            .collect();
        let names: Vec<String> = self.base.names().map(str::to_string).collect();
        // The rules look up the metatype of a character among those they
        // offer, so the page where one is chosen leaves these out itself.
        for name in names.iter().filter(|n| *n != "metatypes") {
            let from = if name == "books" { "code" } else { "source" };
            let german = |e: &Element| books.iter().any(|b| b == e.text(from).trim());
            let Some(doc) = self.base.doc(name) else { continue };
            if !doc.children().flat_map(Element::children).any(german) {
                continue;
            }
            for list in self.base.doc_mut(name).into_iter().flat_map(Element::children_mut) {
                for e in list.children_mut().filter(|e| german(e)) {
                    e.child_or_add("hide");
                }
            }
        }
    }

    pub fn hides_german(&self) -> bool {
        self.no_german
    }

    /// The game data without custom data, and all rules.
    pub fn base(&self) -> &Catalog {
        &self.base
    }

    pub fn packs(&self) -> &[Pack] {
        &self.packs
    }

    /// Whether these rules are the player's own, which can be changed.
    pub fn is_own(&self, id: &str) -> bool {
        self.file_of(id).is_some()
    }

    pub fn file_of(&self, id: &str) -> Option<&Path> {
        self.own.iter().find(|o| o.0.eq_ignore_ascii_case(id)).map(|o| o.1.as_path())
    }

    pub fn rules(&self, id: &str) -> Option<&Element> {
        self.base.by_id("settings", "settings", id)
    }

    /// The pack rules mean by a name, or by an id with the version they like
    /// best.
    pub fn pack(&self, key: &str) -> Option<&Pack> {
        match key.split_once('>') {
            Some((guid, v)) if guid.len() == 36 => {
                let want = version(v);
                let guid = guid.to_lowercase();
                let far = |p: &Pack| {
                    let d: [i64; 4] = std::array::from_fn(|i| (p.version[i] - want[i]).saturating_abs());
                    d
                };
                self.packs.iter().filter(|p| p.guid == guid).min_by_key(|p| far(p))
            }
            _ => {
                let key = renamed(key);
                let same = self.packs.iter().filter(|p| p.name.eq_ignore_ascii_case(&key));
                same.max_by(|a, b| a.version.cmp(&b.version).then(Ordering::Greater))
            }
        }
    }

    /// How rules refer to a pack. Two of Chummer's own share an id, so those
    /// go by their names.
    pub fn key_of(&self, p: &Pack) -> String {
        let key = p.key();
        match self.pack(&key) {
            Some(q) if q.path != p.path => p.name.clone(),
            _ => key,
        }
    }

    /// The game data with these packs, and what went wrong.
    pub fn with_packs<'a>(&self, keys: impl IntoIterator<Item = &'a str>) -> (Catalog, Vec<String>) {
        let (mut catalog, mut problems, mut missing) = (self.base.clone(), Vec::new(), Vec::new());
        for k in keys {
            match self.pack(k) {
                Some(p) => p.apply(&mut catalog, &mut problems),
                None => missing.push(k),
            }
        }
        if !missing.is_empty() {
            problems.insert(0, format!("Uses custom data that is not here: {}", missing.join(", ")));
        }
        (catalog, problems)
    }

    /// A new character with these rules.
    pub fn begin(&self, id: &str) -> Result<Character, String> {
        let on: Vec<String> =
            self.rules(id).map(packs).unwrap_or_default().into_iter().filter(|p| p.1).map(|p| p.0).collect();
        // Custom data can change which skills there are.
        new_character(&self.with_packs(on.iter().map(String::as_str)).0, id)
    }

    /// The rules and data for a character.
    pub fn load(&self, ch: &Character) -> Loaded {
        let key = ch.root.text("settings");
        let mut warnings = Vec::new();
        let setting = self.rules(key);
        let from_file = || -> Vec<String> {
            ch.items("customdatadirectorynames", "directoryname").map(|d| d.own_text().to_string()).collect()
        };
        let (settings, names) = match setting {
            Some(e) => {
                let on = packs(e).into_iter().filter(|p| p.1).map(|p| p.0).collect();
                (Settings::from_element(e), on)
            }
            None => {
                // Old files name the old default settings file.
                if !matches!(key, "" | "default.xml") {
                    let more = if key.ends_with(".xml") { format!(" ({key})") } else { String::new() };
                    warnings.push(format!(
                        "Made with rules this copy does not have{more}. Using the standard rules."
                    ));
                }
                (Settings::default(), from_file())
            }
        };
        let (catalog, problems) = self.with_packs(names.iter().map(String::as_str));
        warnings.extend(problems);
        Loaded { settings, catalog, warnings }
    }

    /// What is wrong with using these packs together, in this order.
    pub fn complaints(&self, keys: &[&str]) -> Vec<String> {
        let mut out = Vec::new();
        let used: Vec<&Pack> = keys.iter().filter_map(|k| self.pack(k)).collect();
        for k in keys.iter().filter(|k| self.pack(k).is_none()) {
            out.push(format!("{k} is not here"));
        }
        for (i, p) in used.iter().enumerate() {
            for w in &p.needs {
                let there: Vec<usize> = (0..used.len()).filter(|j| w.is(used[*j])).collect();
                if there.is_empty() {
                    out.push(format!("{} needs {}", p.name, w.name));
                } else if !there.iter().any(|j| w.fits(used[*j].version)) {
                    out.push(format!("{} needs another version of {}", p.name, w.name));
                } else if there.iter().any(|j| *j > i) {
                    out.push(format!("{} has to come before {}", w.name, p.name));
                }
            }
            for w in &p.clashes {
                if used.iter().any(|q| w.is(q) && w.fits(q.version)) {
                    out.push(format!("{} does not go with {}", p.name, w.name));
                }
            }
        }
        out
    }

    /// Writes rules to a file, the way Chummer does. Those without an id get
    /// a new file. Returns the name characters refer to them by.
    pub fn save_rules(&mut self, rules: &Element) -> Result<String, Error> {
        let there = self.file_of(rules.text("id")).map(Path::to_path_buf);
        let old = there.is_some();
        let path = match there {
            Some(p) => p,
            None => {
                let dir = self.home.as_ref().ok_or_else(|| Error {
                    path: PathBuf::new(),
                    message: "there is no folder for settings on this computer".into(),
                })?;
                let dir = dir.join("settings");
                fs::create_dir_all(&dir).map_err(|e| at(&dir)(&e))?;
                let plain = |c: char| if c.is_alphanumeric() || " -_'()".contains(c) { c } else { '_' };
                let name: String = rules.text("name").trim().chars().map(plain).collect();
                let name = if name.is_empty() { "Rules".to_string() } else { name };
                let free = |n: &String| {
                    let taken = self.own.iter().any(|o| o.0.eq_ignore_ascii_case(n));
                    // Old characters mean the standard rules by this one.
                    !taken && !dir.join(n).exists() && !n.eq_ignore_ascii_case("default.xml")
                };
                let mut all = (1..).map(|i| match i {
                    1 => format!("{name}.xml"),
                    i => format!("{name} {i}.xml"),
                });
                dir.join(all.find(free).expect("numbers do not run out"))
            }
        };
        let mut file = rules.clone();
        file.name = "settings".into();
        file.set("id", "00000000-0000-0000-0000-000000000000");
        write_whole(&path, &file.to_xml(), old)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.put(&name, file);
        if !old {
            self.own.push((name.clone(), path));
        }
        Ok(name)
    }

    /// Takes over a rules file someone sent, under its own name so that
    /// their characters find it.
    pub fn import_rules(&mut self, from: &Path) -> Result<String, Error> {
        let rules = read_xml(from)?;
        if rules.name != "settings" || rules.child("buildmethod").is_none() {
            return Err(at(from)(&"this is not a file with Chummer rules"));
        }
        let name = from.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if self.is_own(&name) {
            return Err(at(from)(&"there are rules in a file of this name already"));
        }
        let home = self.home.as_ref().ok_or_else(|| at(from)(&"there is no folder to keep it in"))?;
        let dir = home.join("settings");
        fs::create_dir_all(&dir).map_err(|e| at(&dir)(&e))?;
        let to = dir.join(&name);
        write_whole(&to, &rules.to_xml(), false)?;
        self.put(&name, rules);
        self.own.push((name.clone(), to));
        Ok(name)
    }

    /// Deletes rules of the player's own. The file stays as `.bak`.
    pub fn delete_rules(&mut self, id: &str) -> Result<(), Error> {
        let Some(path) = self.file_of(id).map(Path::to_path_buf) else { return Ok(()) };
        let mut to = path.clone().into_os_string();
        to.push(".bak");
        fs::rename(&path, &to).map_err(|e| at(&path)(&e))?;
        self.forget(id);
        self.own.retain(|o| !o.0.eq_ignore_ascii_case(id));
        Ok(())
    }
}
