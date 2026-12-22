//! Custom data: files that replace (`override_`), add to (`custom_`) or
//! change (`amend_`) the entries of a game data file. Follows Chummer's
//! `XmlManager`, so that packs made for it work here.

use fancy_regex::Regex;

use crate::dom::{Element, Node};
use crate::xpath::{quoted, Filter};

/// How a custom data file changes the file it is for, by the start of its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum How {
    Override,
    Custom,
    Amend,
}

impl How {
    /// Splits `amend_weapons.xml` into the kind and `weapons`.
    pub fn of(file: &str) -> Option<(How, String)> {
        let file = file.to_ascii_lowercase();
        let stem = file.strip_suffix(".xml")?;
        // `amend_my_gun_weapons.xml` is for weapons as well.
        let (kind, target) = (stem.split_once('_')?.0, stem.rsplit_once('_')?.1);
        let how = match kind {
            "override" => How::Override,
            "custom" => How::Custom,
            "amend" => How::Amend,
            _ => return None,
        };
        Some((how, target.to_string()))
    }
}

/// Applies one custom data file. After an error the rest of that file is
/// left out, but what it did before stays, as in Chummer.
pub fn apply(data: &mut Element, how: How, custom: &Element) -> Result<(), String> {
    match how {
        How::Override => replace(data, custom),
        How::Custom => add(data, custom),
        How::Amend => {
            for list in custom.children() {
                let mut a = Amending { data, waiting: Vec::new() };
                a.change(&mut list.clone(), &[])?;
            }
            Ok(())
        }
    }
}

fn marked(e: &Element) -> impl Iterator<Item = &Element> {
    e.children().filter(|c| c.attr("isidnode") == Some("True"))
}

fn equals(e: &Element) -> String {
    format!("{} = {}", e.name, quoted(&whole_text(e)))
}

fn whole_text(e: &Element) -> String {
    let one = |n: &Node| match n {
        Node::Text(t) => t.clone(),
        Node::Element(e) => whole_text(e),
    };
    e.nodes.iter().map(one).collect()
}

fn filter(source: &str) -> Result<Filter, String> {
    Filter::parse(source).map_err(|e| format!("in \"{source}\": {e}"))
}

/// The first element called `name` in the lists called `list` that matches.
fn find<'a>(
    data: &'a mut Element,
    list: impl Fn(&Element) -> bool,
    name: &str,
    f: &Filter,
) -> Option<&'a mut Element> {
    data.children_mut().filter(|l| list(l)).find_map(|l| {
        let last = l.named(name).count();
        let mut i = 0;
        l.children_mut().filter(|e| e.name == name).find(|e| {
            i += 1;
            f.matches(e, i, last)
        })
    })
}

fn replace(data: &mut Element, custom: &Element) -> Result<(), String> {
    for list in custom.children() {
        for new in list.children() {
            let id = new.child("id").or(new.child("name"));
            let same: Vec<String> = id.into_iter().chain(marked(new)).map(equals).collect();
            if same.is_empty() {
                continue;
            }
            let f = filter(&same.join(" and "))?;
            if let Some(old) = find(data, |l| l.name == list.name, &new.name, &f) {
                old.nodes = new.nodes.clone();
            }
        }
    }
    Ok(())
}

fn add(data: &mut Element, custom: &Element) -> Result<(), String> {
    for list in custom.children() {
        let same_list =
            |l: &Element| l.name == list.name && list.attrs.iter().all(|(k, v)| l.attr(k) == Some(v));
        let mut new = list.clone();
        let mut fresh = Vec::new();
        for e in list.children() {
            // What is there already stays as it is.
            let known = match e.child("id").or(e.child("name")) {
                Some(id) => find(data, same_list, &e.name, &filter(&equals(id))?).is_some(),
                None => false,
            };
            if !known {
                fresh.push(Node::Element(e.clone()));
            }
        }
        new.nodes = fresh;
        match data.child_mut(&list.name) {
            Some(old) if old.attrs.len() == list.attrs.len() => {
                if old.attrs.iter().all(|(k, v)| list.attr(k) == Some(v)) {
                    old.nodes.extend(new.nodes);
                }
            }
            _ => data.push(new),
        }
    }
    Ok(())
}

/// A step from an element to some of its children.
#[derive(Debug, Clone)]
struct Step {
    name: String,
    filter: Option<Filter>,
}

/// Where an element is: the numbers of the nodes that lead to it.
type Place = Vec<usize>;

struct Amending<'a> {
    data: &'a mut Element,
    /// Elements around the current one that are not there yet, and where
    /// they go if something inside them is added. Those with a condition,
    /// which nothing meets, are never made.
    waiting: Vec<(Element, Vec<Step>, bool)>,
}

const OWN: [&str; 5] = ["isidnode", "xpathfilter", "amendoperation", "addifnotfound", "regexpattern"];

/// Takes away the attributes that only say how to amend.
fn plain(e: &mut Element) {
    e.attrs.retain(|(k, _)| !OWN.contains(&k.as_str()));
    e.children_mut().for_each(plain);
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Do {
    Recurse,
    Append,
    Replace,
    Regex,
    Remove,
}

impl Amending<'_> {
    fn places(&self, path: &[Step]) -> Vec<Place> {
        let mut now: Vec<(Place, &Element)> = vec![(Vec::new(), self.data)];
        for s in path {
            let mut next = Vec::new();
            for (place, e) in now {
                let last = if s.filter.is_some() { e.named(&s.name).count() } else { 0 };
                let mut i = 0;
                for (at, n) in e.nodes.iter().enumerate() {
                    let Node::Element(c) = n else { continue };
                    if c.name != s.name {
                        continue;
                    }
                    i += 1;
                    if s.filter.as_ref().is_none_or(|f| f.matches(c, i, last)) {
                        let mut p = place.clone();
                        p.push(at);
                        next.push((p, c));
                    }
                }
            }
            now = next;
        }
        now.into_iter().map(|x| x.0).collect()
    }

    fn at(&mut self, place: &[usize]) -> &mut Element {
        let mut e = &mut *self.data;
        for i in place {
            e = match &mut e.nodes[*i] {
                Node::Element(c) => c,
                Node::Text(_) => unreachable!("places lead to elements"),
            };
        }
        e
    }

    fn append(&mut self, path: &[Step], new: &Element) {
        for place in self.places(path) {
            self.at(&place).push(new.clone());
        }
    }

    /// Applies one element of an amending file to the elements it is about,
    /// which are in those that `path` leads to.
    fn change(&mut self, new: &mut Element, path: &[Step]) -> Result<(), String> {
        let mut take = |name: &str| {
            let at = new.attrs.iter().position(|(k, _)| k == name)?;
            Some(new.attrs.remove(at).1)
        };
        take("isidnode");
        let operation = take("amendoperation").unwrap_or_default().to_ascii_uppercase();
        let condition = take("xpathfilter");
        let add_missing = take("addifnotfound").map(|t| t.trim().eq_ignore_ascii_case("true"));
        let pattern = take("regexpattern").unwrap_or_default();

        if operation == "ADDNODE" {
            plain(new);
            self.append(path, new);
            return Ok(());
        }

        let source = condition.unwrap_or_else(|| {
            // A lone <name> can be an entry of a list instead of what tells
            // entries apart.
            let more = |n: &&Element| operation == "REMOVE" || new.children().any(|c| c.name != n.name);
            let id = new.child("id").or(new.child("name").filter(more));
            id.into_iter().chain(marked(new)).map(equals).collect::<Vec<_>>().join(" and ")
        });
        let own = match source.is_empty() {
            true => None,
            false => Some(filter(&source)?),
        };
        let filtered = own.is_some();
        let mut inner = path.to_vec();
        inner.push(Step { name: new.name.clone(), filter: own });
        let found = self.places(&inner);

        let nested = new.children().next().is_some();
        let (what, add_missing) = match operation.as_str() {
            "REMOVE" => (Do::Remove, add_missing),
            "REPLACE" => (Do::Replace, add_missing),
            "APPEND" => (Do::Append, add_missing),
            "REGEXREPLACE" if pattern.trim().is_empty() => (Do::Replace, add_missing),
            "REGEXREPLACE" => (Do::Regex, add_missing),
            _ if nested => (Do::Recurse, add_missing),
            _ if found.is_empty() => (Do::Append, add_missing),
            _ => (Do::Replace, add_missing.or(Some(true))),
        };
        let add_missing = add_missing.unwrap_or(false);

        if what == Do::Recurse && (!found.is_empty() || !add_missing) {
            let mut children: Vec<Element> = new.children().cloned().collect();
            let known = self.waiting.is_empty() && !found.is_empty();
            if !known {
                self.waiting.push((new.clone(), path.to_vec(), filtered));
            }
            let depth = self.waiting.len();
            for c in &mut children {
                self.change(c, &inner)?;
            }
            // Adding something empties the list.
            if !known && self.waiting.len() == depth {
                self.waiting.pop();
            }
            return Ok(());
        }

        if found.is_empty() {
            if what == Do::Append || (add_missing && matches!(what, Do::Recurse | Do::Replace)) {
                // Chummer leaves an empty entry behind when the one to
                // change does not exist. This does not.
                if !filtered && !self.waiting.iter().any(|w| w.2) {
                    for (mut e, at, _) in std::mem::take(&mut self.waiting) {
                        e.nodes.clear();
                        self.append(&at, &e);
                    }
                }
                plain(new);
                self.append(path, new);
            }
            return Ok(());
        }

        let regex = match what {
            Do::Regex => Some(Regex::new(&pattern).map_err(|e| format!("in \"{pattern}\": {e}"))?),
            _ => None,
        };
        plain(new);
        // From the back, so that removing one does not move the others.
        for place in found.iter().rev() {
            let (last, parent) = place.split_last().expect("a list is inside the file");
            match what {
                Do::Remove => {
                    self.at(parent).nodes.remove(*last);
                }
                Do::Replace => self.at(parent).nodes[*last] = Node::Element(new.clone()),
                Do::Regex => {
                    let text = braced(new.own_text());
                    let regex = regex.as_ref().expect("made above");
                    let old = self.at(place);
                    if !old.own_text().is_empty() {
                        let changed = regex.replace_all(old.own_text(), text.as_str()).into_owned();
                        old.set_own_text(changed);
                    }
                }
                Do::Append if !new.nodes.is_empty() => {
                    let old = self.at(place);
                    for n in &new.nodes {
                        match n {
                            Node::Text(t) if !old.own_text().is_empty() => {
                                let text = format!("{}{t}", old.own_text());
                                old.set_own_text(text);
                            }
                            n => old.nodes.push(n.clone()),
                        }
                    }
                }
                Do::Append => {
                    if !self.at(place).nodes.is_empty() {
                        self.append(path, new);
                    }
                }
                Do::Recurse => unreachable!("done above"),
            }
        }
        if add_missing {
            for place in self.places(path) {
                if !found.iter().any(|f| f[..f.len() - 1] == place[..]) {
                    self.at(&place).push(new.clone());
                }
            }
        }
        Ok(())
    }
}

/// `$1F` means group 1 and an F in .NET, but a group called `1F` here.
fn braced(replacement: &str) -> String {
    let mut out = String::new();
    let mut chars = replacement.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c != '$' {
            continue;
        }
        let mut digits = String::new();
        while let Some(d) = chars.next_if(char::is_ascii_digit) {
            digits.push(d);
        }
        if !digits.is_empty() {
            out.push_str(&format!("{{{digits}}}"));
        } else if chars.next_if_eq(&'$').is_some() {
            out.push('$');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATA: &str = "<chummer><guns>\
        <gun><id>1</id><name>Colt</name><ammo>5(c)</ammo><bonus><acc>1</acc></bonus></gun>\
        <gun><id>2</id><name>Ares</name><ammo>9(m)</ammo></gun>\
        <gun><id>3</id><name>Ruger</name><ammo>6(cy)</ammo><tags><tag>old</tag></tags></gun>\
        </guns></chummer>";

    fn after(how: How, custom: &str) -> String {
        let mut data = Element::parse(DATA).unwrap();
        apply(&mut data, how, &Element::parse(&format!("<chummer>{custom}</chummer>")).unwrap()).unwrap();
        let xml = data.to_xml();
        xml.lines().skip(1).map(str::trim).collect::<String>()
    }

    /// The same with one replacement in the text of the whole file.
    fn with(old: &str, new: &str) -> String {
        assert!(DATA.contains(old));
        DATA.replacen(old, new, 1)
    }

    fn amended(custom: &str) -> String {
        after(How::Amend, &format!("<guns>{custom}</guns>"))
    }

    #[test]
    fn file_names() {
        assert_eq!(How::of("amend_weapons.xml"), Some((How::Amend, "weapons".into())));
        assert_eq!(How::of("custom_my_own_gear.xml"), Some((How::Custom, "gear".into())));
        assert_eq!(How::of("manifest.xml"), None);
        assert_eq!(How::of("notes_weapons.xml"), None);
    }

    #[test]
    fn overriding() {
        let got = after(
            How::Override,
            "<guns><gun><id>2</id><name>Ares X</name></gun><gun><id>9</id><name>None</name></gun></guns>",
        );
        assert_eq!(got, with("<name>Ares</name><ammo>9(m)</ammo>", "<name>Ares X</name>"));
    }

    #[test]
    fn adding() {
        let got = after(
            How::Custom,
            "<guns><gun><id>2</id><name>Other</name></gun><gun><name>New</name></gun></guns>\
             <bows><bow><name>Bow</name></bow></bows>",
        );
        let new = "<gun><name>New</name></gun></guns><bows><bow><name>Bow</name></bow></bows>";
        assert_eq!(got, with("</guns>", new));
    }

    #[test]
    fn changing_a_value() {
        let got = amended("<gun><name>Ares</name><ammo>15(c)</ammo></gun>");
        assert_eq!(got, with("9(m)", "15(c)"));
        // By id the name is a value like any other.
        let got = amended("<gun><id>2</id><name>Ares X</name></gun>");
        assert_eq!(got, with("Ares", "Ares X"));
    }

    #[test]
    fn what_is_missing_is_added() {
        let got = amended("<gun><name>Ares</name><weight>2</weight></gun>");
        assert_eq!(got, with("<ammo>9(m)</ammo>", "<ammo>9(m)</ammo><weight>2</weight>"));
        let got = amended("<gun><name>Ares</name><bonus><acc>2</acc></bonus></gun>");
        assert_eq!(got, with("<ammo>9(m)</ammo>", "<ammo>9(m)</ammo><bonus><acc>2</acc></bonus>"));
        assert_eq!(amended("<gun><name>Gone</name><ammo>1</ammo></gun>"), DATA);
    }

    #[test]
    fn operations() {
        assert_eq!(
            amended("<gun><name>Colt</name><bonus amendoperation='remove' /></gun>"),
            with("<bonus><acc>1</acc></bonus>", "")
        );
        assert_eq!(
            amended("<gun amendoperation='remove'><name>Ares</name></gun>"),
            with("<gun><id>2</id><name>Ares</name><ammo>9(m)</ammo></gun>", "")
        );
        assert_eq!(
            amended("<gun><name>Ruger</name><tags><tag amendoperation='addnode'>new</tag></tags></gun>"),
            with("<tag>old</tag>", "<tag>old</tag><tag>new</tag>")
        );
        assert_eq!(
            amended("<gun><name>Ruger</name><tags amendoperation='append'><tag>new</tag></tags></gun>"),
            with("<tag>old</tag>", "<tag>old</tag><tag>new</tag>")
        );
        assert_eq!(
            amended("<gun><name>Colt</name><bonus amendoperation='replace'><dam>2</dam></bonus></gun>"),
            with("<acc>1</acc>", "<dam>2</dam>")
        );
        assert_eq!(
            amended(
                "<gun><id>1</id><ammo amendoperation='regexreplace' regexpattern='([0-9]+)'>1$1</ammo></gun>"
            ),
            with("5(c)", "15(c)")
        );
        assert_eq!(amended("<gun><id>1</id><tags amendoperation='replace'><tag>x</tag></tags></gun>"), DATA);
        assert_eq!(
            amended(
                "<gun><id>1</id><tags amendoperation='replace' addifnotfound='True'><tag>x</tag></tags></gun>"
            ),
            with("</bonus>", "</bonus><tags><tag>x</tag></tags>")
        );
    }

    #[test]
    fn conditions_choose_several() {
        let all = "<gun xpathfilter=\"contains(ammo, 'c')\"><ammo>0</ammo></gun>";
        assert_eq!(amended(all), DATA.replace("5(c)", "0").replace("6(cy)", "0"));
        let gone = "<gun xpathfilter='not(tags)' amendoperation='remove' />";
        assert_eq!(amended(gone).matches("<gun>").count(), 1);
        let bad = Element::parse("<chummer><guns><gun xpathfilter='foo('/></guns></chummer>").unwrap();
        assert!(apply(&mut Element::parse(DATA).unwrap(), How::Amend, &bad).is_err());
    }
}
