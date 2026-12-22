//! The game data: the files of `Chummer/data`, by name.

use std::collections::BTreeMap;
use std::sync::Arc;

use rust_decimal::Decimal;

use crate::dom::Element;

#[derive(Debug, Default, Clone)]
pub struct Catalog {
    // Shared, so that a copy with custom data only holds what differs.
    docs: BTreeMap<String, Arc<Element>>,
    phrases: Arc<BTreeMap<String, String>>,
}

impl Catalog {
    /// `name` is the file name without `.xml`.
    pub fn insert(&mut self, name: &str, root: Element) {
        self.docs.insert(name.to_string(), Arc::new(root));
    }

    /// Takes over the wording of a language file.
    pub fn insert_phrases(&mut self, root: &Element) {
        let all = root.child("strings").into_iter().flat_map(|s| s.named("string"));
        Arc::make_mut(&mut self.phrases)
            .extend(all.map(|s| (s.text("key").to_string(), s.text("text").to_string())));
    }

    /// The words for a key such as `LimitCondition_InUse`. Anything that is
    /// not a key stays as it is.
    pub fn phrase<'a>(&'a self, key: &'a str) -> &'a str {
        self.phrases.get(key).map_or(key, String::as_str)
    }

    pub fn doc(&self, name: &str) -> Option<&Element> {
        self.docs.get(name).map(|d| &**d)
    }

    /// A file to change. Other copies of the catalog keep theirs.
    pub fn doc_mut(&mut self, name: &str) -> Option<&mut Element> {
        self.docs.get_mut(name).map(Arc::make_mut)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.docs.keys().map(String::as_str)
    }

    /// The entries of one list, such as `("gear", "gears")`.
    pub fn list<'a>(&'a self, doc: &str, list: &str) -> impl Iterator<Item = &'a Element> {
        self.docs.get(doc).and_then(|d| d.child(list)).into_iter().flat_map(Element::children)
    }

    /// Whether a book is one that nothing is to be offered from.
    pub fn hides_book(&self, code: &str) -> bool {
        self.list("books", "books").any(|b| b.text("code") == code.trim() && b.child("hide").is_some())
    }

    pub fn by_id<'a>(&'a self, doc: &str, list: &str, id: &str) -> Option<&'a Element> {
        if id.is_empty() {
            return None;
        }
        self.list(doc, list).find(|e| e.text("id").eq_ignore_ascii_case(id))
    }

    pub fn by_name<'a>(&'a self, doc: &str, list: &str, name: &str) -> Option<&'a Element> {
        self.list(doc, list).find(|e| e.text("name") == name)
    }

    /// The Essence multiplier of a cyberware or bioware grade.
    pub fn grade_essence(&self, bioware: bool, grade: &str) -> Decimal {
        let doc = if bioware { "bioware" } else { "cyberware" };
        self.by_name(doc, "grades", grade).map(|g| g.dec("ess")).unwrap_or(Decimal::ONE)
    }
}
