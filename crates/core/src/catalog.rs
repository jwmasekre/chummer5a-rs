//! The game data: the files of `Chummer/data`, by name.

use std::collections::BTreeMap;

use rust_decimal::Decimal;

use crate::dom::Element;

#[derive(Debug, Default, Clone)]
pub struct Catalog {
    docs: BTreeMap<String, Element>,
}

impl Catalog {
    /// `name` is the file name without `.xml`.
    pub fn insert(&mut self, name: &str, root: Element) {
        self.docs.insert(name.to_string(), root);
    }

    pub fn doc(&self, name: &str) -> Option<&Element> {
        self.docs.get(name)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.docs.keys().map(String::as_str)
    }

    /// The entries of one list, such as `("gear", "gears")`.
    pub fn list<'a>(&'a self, doc: &str, list: &str) -> impl Iterator<Item = &'a Element> {
        self.docs.get(doc).and_then(|d| d.child(list)).into_iter().flat_map(Element::children)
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
