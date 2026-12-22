//! The player's own rulebooks as PDF files: which book a file is, where its
//! page 1 is, and what a page says about something. The game data has only
//! names, numbers and page references, so this is where descriptions come
//! from. Nothing of a book is kept or sent anywhere.

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use chummer_core::catalog::Catalog;
use chummer_core::dom::Element;
use chummer_core::passage::{self, Page, Passage, Piece};
use pdf_oxide::extractors::SpanMergingConfig;
use pdf_oxide::PdfDocument;
use serde::{Deserialize, Serialize};

mod shelf;
pub use shelf::{Answer, Question, Shelf};

/// Where a book is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Book {
    pub path: PathBuf,
    /// How many pages the file has before what the book calls page 1.
    pub offset: i32,
    /// Whether the player said so, and looking again leaves it alone.
    #[serde(default)]
    pub by_hand: bool,
}

/// The books by their code, such as `SR5`.
pub type Books = BTreeMap<String, Book>;

/// An open file. Broken ones give errors, whatever the library does.
pub struct Pdf {
    doc: PdfDocument,
    pub pages: usize,
}

fn careful<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err("The file could not be read.".into()))
}

impl Pdf {
    pub fn open(path: &Path) -> Result<Pdf, String> {
        careful(|| {
            let doc = PdfDocument::open(path).map_err(|e| e.to_string())?;
            if doc.is_encrypted() && !doc.authenticate(b"").map_err(|e| e.to_string())? {
                return Err("The file has a password.".into());
            }
            let pages = doc.page_count().map_err(|e| e.to_string())?;
            Ok(Pdf { doc, pages })
        })
    }

    /// The text of a page, counted from 0.
    pub fn page(&self, index: usize) -> Result<Page, String> {
        careful(|| {
            let (x0, y0, x1, y1) = self.doc.get_page_media_box(index).map_err(|e| e.to_string())?;
            let (left, top) = (x0.min(x1), y0.max(y1));
            // Its plain `extract_spans` first looks through the whole book for
            // running headers, which takes many seconds.
            let how = SpanMergingConfig::default();
            let spans = self.doc.extract_spans_with_config(index, how).map_err(|e| e.to_string())?;
            let pieces = spans.into_iter().map(|s| {
                let name = s.font_name.to_lowercase();
                let heavy = ["bold", "black", "heavy", "demi"].iter().any(|w| name.contains(w));
                Piece {
                    x: s.bbox.x - left,
                    y: top - s.bbox.y,
                    width: s.bbox.width,
                    size: s.font_size,
                    bold: heavy || s.font_weight.is_bold(),
                    text: s.text,
                }
            });
            Ok(Page { width: (x1 - x0).abs(), height: (y1 - y0).abs(), pieces: pieces.collect() })
        })
    }

    /// What the book says about something on one of its pages. References are
    /// sometimes a page off.
    pub fn find(&self, page: i32, offset: i32, names: &[&str]) -> Option<Passage> {
        [page, page + 1, page - 1].into_iter().find_map(|n| {
            let first = usize::try_from(n + offset - 1).ok().filter(|i| *i < self.pages)?;
            let pages: Vec<Page> =
                (first..(first + 3).min(self.pages)).map_while(|i| self.page(i).ok()).collect();
            names.iter().filter(|n| !n.is_empty()).find_map(|n| passage::find(&pages, n))
        })
    }

    /// The offset that the numbers printed on the pages agree on.
    fn offset(&self) -> Option<i32> {
        let mut votes: BTreeMap<i32, usize> = BTreeMap::new();
        let step = (self.pages / 14).max(1);
        for i in (0..self.pages).skip(self.pages / 10).step_by(step).take(14) {
            let Some(n) = self.page(i).ok().and_then(|p| passage::printed_number(&p)) else { continue };
            *votes.entry(i as i32 + 1 - n).or_default() += 1;
        }
        let best = votes.into_iter().max_by_key(|v| v.1)?;
        (best.1 >= 2 || self.pages < 8).then_some(best.0)
    }
}

/// The page of a reference: `77`, or the first of `77-78`.
pub fn page_number(text: &str) -> Option<i32> {
    let digits: String = text.trim().chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|n| *n > 0)
}

/// A sentence that is in a book, and on which page.
struct Sign {
    code: String,
    text: String,
    page: i32,
}

/// What to know books by.
pub struct Signs {
    sentences: Vec<Sign>,
    /// Codes and names, the longest names first.
    names: Vec<(String, String)>,
}

/// The letters of a title that tell books apart.
fn title(name: &str) -> String {
    let short = name.split(" (").next().unwrap_or(name);
    let t = passage::letters(&short.replace('&', " and "));
    ["shadowrun5thedition", "shadowrunfifthedition", "shadowrun5e", "shadowrun", "sr5e", "sr5"]
        .iter()
        .fold(t, |t, w| t.replace(w, ""))
}

impl Signs {
    pub fn new(catalog: &Catalog) -> Signs {
        let books = || catalog.list("books", "books");
        let mut sentences: Vec<Sign> = books()
            .flat_map(|b| b.child("matches").into_iter().flat_map(Element::children).map(move |m| (b, m)))
            .map(|(b, m)| Sign {
                code: b.text("code").into(),
                text: passage::letters(m.text("text")),
                page: m.int("page"),
            })
            .filter(|s| s.text.chars().count() >= 12)
            .collect();
        sentences.sort_by_key(|s| std::cmp::Reverse(s.text.len()));
        let mut names: Vec<(String, String)> =
            books().map(|b| (b.text("code").to_string(), title(b.text("name")))).collect();
        names.retain(|n| n.1.len() >= 5);
        names.sort_by_key(|n| std::cmp::Reverse(n.1.len()));
        Signs { sentences, names }
    }

    /// Which book a file is, and its offset. The flag is whether its text
    /// says so and not only the name of the file.
    fn recognize(&self, path: &Path) -> Result<Option<(String, i32, bool)>, String> {
        let pdf = Pdf::open(path)?;
        for i in 0..pdf.pages.min(16) {
            let Ok(page) = pdf.page(i) else { continue };
            let text = passage::letters(&passage::all_text(&page));
            if let Some(s) = self.sentences.iter().find(|s| text.contains(&s.text)) {
                // The sentence says where the page is as well as the numbers.
                return Ok(Some((s.code.clone(), i as i32 + 1 - s.page, true)));
            }
        }
        let file = path.file_stem().map_or(String::new(), |n| title(&n.to_string_lossy()));
        let Some((code, _)) = self.names.iter().find(|n| file.contains(&n.1)) else { return Ok(None) };
        Ok(Some((code.clone(), pdf.offset().unwrap_or(0), false)))
    }
}

/// All PDF files in a folder and the folders in it.
fn files(dir: &Path, deep: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let path = e.path();
        // Links could go round in circles.
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() && deep > 0 {
            files(&path, deep - 1, out);
        } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("pdf")) && out.len() < 1000 {
            out.push(path);
        }
    }
}

/// What looking through a folder found.
#[derive(Debug, Default, Clone)]
pub struct Found {
    pub books: Books,
    /// Files that are no book the game data knows, or not readable, and why.
    pub others: Vec<(PathBuf, String)>,
}

/// Looks for books in a folder. `tell` hears how many files are done, and
/// of how many; it can stop the search by returning false.
pub fn search(signs: &Signs, dir: &Path, tell: impl Fn(usize, usize) -> bool) -> Found {
    let mut all = Vec::new();
    files(dir, 5, &mut all);
    let mut found = Found::default();
    let mut sure: Vec<String> = Vec::new();
    for (i, path) in all.iter().enumerate() {
        if !tell(i, all.len()) {
            break;
        }
        match signs.recognize(path) {
            Ok(Some((code, offset, text))) => {
                let known = found.books.get(&code).map(|b| b.path.clone());
                if known.is_none() || (text && !sure.contains(&code)) {
                    if let Some(p) = known {
                        found.others.push((p, format!("Another file is {code}")));
                    }
                    let book = Book { path: path.clone(), offset, by_hand: false };
                    if text {
                        sure.push(code.clone());
                    }
                    found.books.insert(code, book);
                } else {
                    found.others.push((path.clone(), format!("Another file is {code}")));
                }
            }
            Ok(None) => found.others.push((path.clone(), "Not a book the game data knows".into())),
            Err(e) => found.others.push((path.clone(), e)),
        }
    }
    tell(all.len(), all.len());
    found
}

/// The offset of a file the player chose for a book.
pub fn offset_of(signs: &Signs, path: &Path) -> Result<i32, String> {
    match signs.recognize(path)? {
        Some((_, offset, _)) => Ok(offset),
        None => Ok(Pdf::open(path)?.offset().unwrap_or(0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_pages() {
        assert_eq!(title("Shadowrun 5E - Run & Gun"), title("Run and Gun"));
        assert_eq!(title("Schattenhandbuch (German-Only)"), "schattenhandbuch");
        assert_eq!((page_number("77-78"), page_number("x"), page_number("0")), (Some(77), None, None));
    }
}
