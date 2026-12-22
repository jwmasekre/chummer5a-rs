//! Looks things up on a thread of its own, as opening a book takes a while,
//! and remembers the answers.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chummer_core::passage::Passage;

use crate::{Books, Pdf};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Question {
    /// The code of the book.
    pub source: String,
    pub page: i32,
    /// What the book may call it, best first.
    pub names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The player has not said where this book is.
    NoBook,
    Wait,
    Found(Arc<Passage>),
    /// The page does not have it, or not so that it can be found.
    NotFound,
    /// The book cannot be opened.
    Broken(String),
}

type Known = Arc<Mutex<HashMap<Question, Answer>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The books of a player. Clones are the same shelf.
#[derive(Clone)]
pub struct Shelf {
    books: Arc<Books>,
    known: Known,
    ask: Sender<(Question, PathBuf, i32)>,
}

impl Shelf {
    /// `wake` is called when there is a new answer.
    pub fn new(books: Books, wake: impl Fn() + Send + 'static) -> Shelf {
        let (ask, asked) = channel::<(Question, PathBuf, i32)>();
        let known = Known::default();
        let answers = known.clone();
        std::thread::spawn(move || {
            // The last book stays open: people stay in one for a while.
            let mut open: Option<(PathBuf, Result<Pdf, String>)> = None;
            while let Ok((q, path, offset)) = asked.recv() {
                if open.as_ref().is_none_or(|o| o.0 != path) {
                    open = Some((path.clone(), Pdf::open(&path)));
                }
                let answer = match &open.as_ref().expect("just opened").1 {
                    Err(e) => Answer::Broken(e.clone()),
                    Ok(pdf) => {
                        let names: Vec<&str> = q.names.iter().map(String::as_str).collect();
                        pdf.find(q.page, offset, &names)
                            .map_or(Answer::NotFound, |p| Answer::Found(Arc::new(p)))
                    }
                };
                lock(&answers).insert(q, answer);
                wake();
            }
        });
        Shelf { books: Arc::new(books), known, ask }
    }

    pub fn books(&self) -> &Books {
        &self.books
    }

    pub fn look_up(&self, q: &Question) -> Answer {
        let Some(book) = self.books.get(&q.source) else { return Answer::NoBook };
        let mut known = lock(&self.known);
        if let Some(a) = known.get(q) {
            return a.clone();
        }
        known.insert(q.clone(), Answer::Wait);
        let _ = self.ask.send((q.clone(), book.path.clone(), book.offset));
        Answer::Wait
    }
}
