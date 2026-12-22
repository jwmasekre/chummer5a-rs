//! Reads `book.pdf`, a book with made-up text that is laid out like the
//! rulebooks. `book.html` is what it was printed from.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chummer_books::{offset_of, search, Answer, Book, Books, Pdf, Question, Shelf, Signs};
use chummer_core::catalog::Catalog;
use chummer_core::dom::Element;

fn file() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/book.pdf")
}

fn signs() -> Signs {
    let text =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Chummer/data/books.xml"));
    let mut catalog = Catalog::default();
    catalog.insert("books", Element::parse(text.unwrap().trim_start_matches('\u{feff}')).unwrap());
    Signs::new(&catalog)
}

#[test]
fn a_page_is_read() {
    let pdf = Pdf::open(&file()).unwrap();
    // Page 9 of the book is the fourth of the file.
    let find = |page, name| pdf.find(page, -5, &[name]);
    let p = find(9, "Ambidextrous").unwrap();
    assert_eq!((p.title.as_str(), p.paragraphs[0].as_str()), ("AMBIDEXTROUS", "COST: 4 KARMA"));
    assert_eq!(p.paragraphs.len(), 3);
    assert!(
        p.paragraphs[2].contains("The runner has practiced this")
            && p.paragraphs[2].contains("Difficult affairs")
    );
    // Into the next column, and the next page.
    let p = find(9, "Aptitude").unwrap();
    assert!(p.paragraphs.last().unwrap().ends_with("a second line for sure."), "{p:?}");
    let p = find(9, "Bilingual").unwrap();
    assert!(p.paragraphs.last().unwrap().ends_with("over here on the next page."), "{p:?}");
    // Over two lines, in front of its text, and with something behind it.
    assert_eq!(
        find(10, "Cyberpsychosis and Long Names for Testing").unwrap().paragraphs,
        ["Long name text."]
    );
    let p = find(10, "Stunball").unwrap();
    assert!(p.paragraphs[0].starts_with("Stunball: Stunball text") && !p.paragraphs[0].contains("Manabolt"));
    assert!(find(10, "Prejudiced").unwrap().paragraphs[0].starts_with("Prejudiced text."));
    // A page off is no problem, something else is.
    assert!(find(10, "Analytical Mind").is_some());
    assert_eq!(find(9, "Toughness"), None);
    assert_eq!(find(900, "Aptitude"), None);
}

#[test]
fn books_are_known() {
    let dir = std::env::temp_dir().join(format!("chummer-books-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("core")).unwrap();
    // By a sentence in it, whatever its name; and one that is no book.
    std::fs::copy(file(), dir.join("core/whatever.PDF")).unwrap();
    std::fs::write(dir.join("Run & Gun.pdf"), "nothing").unwrap();
    std::fs::write(dir.join("notes.txt"), "nothing").unwrap();
    let found = search(&signs(), &dir, |_, _| true);
    assert_eq!(found.books.len(), 1);
    assert_eq!(found.books["SR5"], Book { path: dir.join("core/whatever.PDF"), offset: -5, by_hand: false });
    assert_eq!(found.others.len(), 1);
    assert_eq!(offset_of(&signs(), &file()), Ok(-5));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_shelf_answers() {
    let book = Book { path: file(), offset: -5, by_hand: false };
    let broken = Book { path: "nowhere.pdf".into(), offset: 0, by_hand: true };
    let shelf = Shelf::new(Books::from([("SR5".into(), book), ("RG".into(), broken)]), || ());
    let ask = |source: &str, name: &str| {
        let q = Question { source: source.into(), page: 9, names: vec![name.into()] };
        let start = Instant::now();
        loop {
            match shelf.look_up(&q) {
                Answer::Wait if start.elapsed() < Duration::from_secs(20) => {
                    std::thread::sleep(Duration::from_millis(5))
                }
                a => return a,
            }
        }
    };
    assert!(matches!(ask("SR5", "Aptitude"), Answer::Found(_)));
    assert_eq!(ask("SR5", "Nothing"), Answer::NotFound);
    assert!(matches!(ask("RG", "Aptitude"), Answer::Broken(_)));
    assert_eq!(ask("SG", "Aptitude"), Answer::NoBook);
}

/// Shops sell books that only the buyer may change: encrypted, but with no
/// password to read them.
#[test]
fn protected_books_open() {
    for kind in ["rc4", "aes"] {
        let pdf = Pdf::open(&file().with_file_name(format!("book-{kind}.pdf"))).unwrap();
        assert!(pdf.find(9, -5, &["Aptitude"]).is_some(), "{kind}");
    }
}

/// One page of a long book does not need all the others.
#[test]
fn long_books_are_quick() {
    let pdf = Pdf::open(&file().with_file_name("book-long.pdf")).unwrap();
    assert_eq!(pdf.pages, 400);
    let start = Instant::now();
    assert!(pdf.page(303).is_ok());
    assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
}
