//! Finds what a book says about something, on a page of which only the
//! pieces of text and where they are is known. Books have columns, headings
//! and page numbers, but nothing in a PDF says which is which.

/// A piece of text on a page, in points from the left and from the top.
#[derive(Debug, Clone, Default)]
pub struct Piece {
    pub text: String,
    pub x: f32,
    /// Where the text stands, from the top of the page.
    pub y: f32,
    pub width: f32,
    pub size: f32,
    pub bold: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Page {
    pub width: f32,
    pub height: f32,
    pub pieces: Vec<Piece>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Passage {
    pub title: String,
    pub paragraphs: Vec<String>,
    /// Whether there was more than fits here.
    pub cut: bool,
}

/// Longer ones are cut, as something went wrong then.
const LONGEST: usize = 6000;

#[derive(Debug, Clone)]
struct Line {
    text: String,
    x: f32,
    y: f32,
    size: f32,
    /// How far from the left the column begins.
    left: f32,
    /// How much of the start is bold.
    bold: String,
    /// Larger, bold or in capitals.
    heading: bool,
    caps: bool,
    all_bold: bool,
}

/// Only the letters and numbers of a text, all small.
pub fn letters(s: &str) -> String {
    clean(s).chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Without ligatures, odd spaces and soft hyphens.
fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\u{fb00}' => out.push_str("ff"),
            '\u{fb01}' => out.push_str("fi"),
            '\u{fb02}' => out.push_str("fl"),
            '\u{fb03}' => out.push_str("ffi"),
            '\u{fb04}' => out.push_str("ffl"),
            '\u{fb05}' | '\u{fb06}' => out.push_str("st"),
            '\u{ad}' | '\u{2010}' | '\u{2011}' => out.push('-'),
            c if c.is_whitespace() => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// The number printed on a page, at its top or bottom.
pub fn printed_number(page: &Page) -> Option<i32> {
    let edge = |p: &&Piece| p.y < page.height * 0.08 || p.y > page.height * 0.92;
    let mut all = page.pieces.iter().filter(edge).flat_map(|p| {
        let words = p.text.split_whitespace();
        words.filter_map(|w| w.parse::<i32>().ok()).filter(|n| (1..1000).contains(n)).collect::<Vec<_>>()
    });
    let first = all.next()?;
    all.all(|n| n == first).then_some(first)
}

/// Everything on a page as one text, without what is on its edges.
pub fn all_text(page: &Page) -> String {
    lines(page).iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")
}

/// The empty strips between columns.
fn gutters(pieces: &[&Piece], width: f32) -> Vec<(f32, f32)> {
    let n = width.max(1.0) as usize + 1;
    let mut cover = vec![0f32; n];
    for p in pieces {
        let (a, b) = (p.x.max(0.0) as usize, (p.x + p.width).ceil().max(0.0) as usize);
        cover[a.min(n)..b.min(n)].iter_mut().for_each(|c| *c += p.size);
    }
    let few = cover.iter().fold(0f32, |a, b| a.max(*b)) * 0.12;
    let Some(first) = cover.iter().position(|c| *c > few) else { return Vec::new() };
    let last = cover.iter().rposition(|c| *c > few).unwrap_or(first);
    let mut out: Vec<(f32, f32)> = Vec::new();
    let (mut start, mut edge) = (None, first);
    for (x, c) in cover.iter().enumerate().take(last + 1).skip(first) {
        match (*c <= few, start) {
            (true, None) => start = Some(x),
            (false, Some(s)) => {
                start = None;
                let wide = width * 0.15;
                if x - s >= 6 && (s - edge) as f32 >= wide && (last - x) as f32 >= wide {
                    out.push((s as f32, x as f32));
                    edge = x;
                }
            }
            _ => {}
        }
    }
    out
}

/// The lines of a page in the order they are read.
fn lines(page: &Page) -> Vec<Line> {
    let inside = |p: &&Piece| {
        (page.height * 0.05..page.height * 0.94).contains(&p.y) && p.size > 1.0 && !p.text.trim().is_empty()
    };
    let mut pieces: Vec<&Piece> = page.pieces.iter().filter(inside).collect();
    pieces.sort_by(|a, b| a.y.total_cmp(&b.y));
    let gutters = gutters(&pieces, page.width);
    // What stands on the same line, over all columns.
    let mut rows: Vec<Vec<&Piece>> = Vec::new();
    for p in pieces {
        match rows.last_mut() {
            Some(r) if (p.y - r[0].y).abs() < 0.4 * p.size.min(r[0].size) => r.push(p),
            _ => rows.push(vec![p]),
        }
    }
    // The band and column of every line: something that goes over several
    // columns begins a new band.
    let (mut band, mut all) = (0usize, Vec::new());
    for mut row in rows {
        row.sort_by(|a, b| a.x.total_cmp(&b.x));
        let mut runs: Vec<Vec<&Piece>> = Vec::new();
        for p in row {
            let apart = |last: &Piece| {
                let end = last.x + last.width;
                gutters.iter().any(|g| end <= g.0 + 3.0 && p.x >= g.1 - 3.0)
            };
            match runs.last_mut() {
                Some(r) if !apart(r[r.len() - 1]) => r.push(p),
                _ => runs.push(vec![p]),
            }
        }
        for run in runs {
            let (from, last) = (run[0].x, run[run.len() - 1]);
            let to = last.x + last.width;
            let column = gutters.iter().filter(|g| from >= g.1 - 3.0).count();
            if gutters.iter().any(|g| from < g.0 - 3.0 && to > g.1 + 3.0) {
                all.push(((band + 1, 0), line(&run)));
                band += 2;
            } else {
                all.push(((band, column), line(&run)));
            }
        }
    }
    // What was found in a band before a wide line went over it comes first.
    all.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.y.total_cmp(&b.1.y)));

    let mut sizes: Vec<(i32, usize)> = Vec::new();
    for (_, l) in &all {
        let size = (l.size * 2.0).round() as i32;
        match sizes.iter_mut().find(|s| s.0 == size) {
            Some(s) => s.1 += l.text.len(),
            None => sizes.push((size, l.text.len())),
        }
    }
    let body = sizes.iter().max_by_key(|s| s.1).map_or(10.0, |s| s.0 as f32 / 2.0);
    for i in 0..all.len() {
        let place = all[i].0;
        let left = all.iter().filter(|l| l.0 == place).map(|l| l.1.x).fold(f32::MAX, f32::min);
        let l = &mut all[i].1;
        l.left = left;
        l.heading = l.caps || l.all_bold || l.size > body * 1.12;
    }
    all.into_iter().map(|l| l.1).collect()
}

fn line(run: &[&Piece]) -> Line {
    let (mut text, mut bold, mut still) = (String::new(), String::new(), true);
    let mut end = run[0].x;
    for p in run {
        let gap = p.x - end;
        if gap > p.size * 0.15 && !text.ends_with(' ') && !text.is_empty() {
            text.push(' ');
        }
        let piece = clean(&p.text);
        still &= p.bold;
        if still {
            if gap > p.size * 0.15 && !bold.is_empty() {
                bold.push(' ');
            }
            bold.push_str(&piece);
        }
        text.push_str(&piece);
        end = p.x + p.width;
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let some = text.chars().filter(|c| c.is_alphabetic()).count() >= 2;
    Line {
        x: run[0].x,
        y: run[0].y,
        size: run.iter().map(|p| p.size).fold(0.0, f32::max),
        left: 0.0,
        caps: some && !text.chars().any(char::is_lowercase),
        all_bold: some && still,
        bold: bold.trim().to_string(),
        heading: false,
        text,
    }
}

/// What follows a name at the start of a text, whatever its signs and
/// capitals.
fn after<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let mut wanted = name.chars().peekable();
    for (i, c) in text.char_indices() {
        if wanted.peek().is_none() {
            return Some(text[i..].trim_start());
        }
        if c.is_alphanumeric() {
            for c in c.to_lowercase() {
                if wanted.next() != Some(c) {
                    return None;
                }
            }
        }
    }
    wanted.peek().is_none().then_some("")
}

/// Whether what follows a name in a heading can belong to the same thing.
fn belongs(rest: &str) -> bool {
    let first = rest.chars().next();
    first.is_none_or(|c| !c.is_alphabetic())
}

/// How a book may write a name from the game data.
fn names(name: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |s: &str| {
        let s = letters(s);
        if s.chars().count() >= 3 && !out.contains(&s) {
            out.push(s);
        }
    };
    add(name);
    // Without levels and choices: "Toxin Resistance (Rating 2)", "Fame: Local".
    let short = name.split(" (").next().unwrap_or(name);
    add(short);
    let numbers =
        |w: &str| w.chars().all(|c| c.is_ascii_digit()) || ["I", "II", "III", "IV", "V", "VI"].contains(&w);
    if let Some((rest, last)) = short.rsplit_once(' ') {
        if numbers(last) {
            add(rest);
        }
    }
    if let Some((first, second)) = short.split_once(": ") {
        add(second);
        add(first);
    }
    if let Some((first, second)) = short.split_once(", ") {
        add(&format!("{second} {first}"));
        add(first);
    }
    out
}

/// What the pages say about something with this name. The first page is
/// where it should begin; it may go on on the others.
pub fn find(pages: &[Page], name: &str) -> Option<Passage> {
    let first = lines(pages.first()?);
    let names = names(name);
    let (start, taken, run_in) = names.iter().find_map(|n| begin(&first, n))?;
    let title = &first[start];
    let mut title_text: Vec<&str> = first[start..start + taken].iter().map(|l| l.text.as_str()).collect();
    let mut rest: Vec<Line> = Vec::new();
    if run_in {
        title_text = Vec::new();
        rest.push(Line { x: title.left, heading: false, ..title.clone() });
    }
    let (mut body, mut cut) = (false, false);
    let mut length = 0;
    let mut end = |l: &Line, before: Option<&Line>| {
        if run_in {
            // The next one also begins in bold, or like "Name: text".
            let fresh = before.is_none_or(|b| b.text.ends_with(['.', '!', '?', ')', '\u{201d}', '"']));
            let bold = letters(&l.bold).len() >= 3 && !title.bold.is_empty();
            let colon = title.bold.is_empty()
                && l.text.split_once(':').is_some_and(|(n, _)| {
                    n.len() < 40 && n.starts_with(char::is_uppercase) && !n.contains(['.', ','])
                });
            return l.heading || (fresh && (bold || colon));
        }
        let same = l.size >= title.size * 0.93 && l.caps >= title.caps && l.all_bold >= title.all_bold;
        if l.heading && same && body {
            return true;
        }
        // Costs and the like stand right below the name, often in capitals.
        body |= !l.heading;
        false
    };
    let mut done = false;
    'pages: for (i, page) in pages.iter().enumerate() {
        let all = if i == 0 { first[start + taken..].to_vec() } else { lines(page) };
        for l in all {
            if end(&l, rest.last()) {
                done = true;
                break 'pages;
            }
            length += l.text.len();
            if length > LONGEST {
                cut = true;
                break 'pages;
            }
            rest.push(l);
        }
    }
    cut |= !done && pages.len() > 2;
    let title = if run_in { clean(name) } else { title_text.join(" ") };
    let paragraphs = paragraphs(&rest);
    (!paragraphs.is_empty()).then_some(Passage { title, paragraphs, cut })
}

/// Where something begins: the line, how many the name takes, and whether
/// its text follows on the same line.
fn begin(lines: &[Line], name: &str) -> Option<(usize, usize, bool)> {
    let mut good: Option<(usize, usize)> = None;
    let mut fair: Option<(usize, usize)> = None;
    for i in 0..lines.len() {
        if !lines[i].heading {
            continue;
        }
        let mut text = String::new();
        for taken in 1..=3 {
            let Some(l) = lines.get(i + taken - 1) else { break };
            if !l.heading || (l.size - lines[i].size).abs() > 0.6 {
                break;
            }
            if taken > 1 && text.ends_with('-') {
                text.pop();
            } else if taken > 1 {
                text.push(' ');
            }
            text.push_str(&l.text);
            match after(&text, name) {
                Some("") => good = good.or(Some((i, taken))),
                Some(rest) if belongs(rest) => fair = fair.or(Some((i, taken))),
                _ => continue,
            }
            break;
        }
    }
    if let Some((i, taken)) = good.or(fair) {
        // A name alone at the end of a page still counts.
        return Some((i, taken, false));
    }
    let run_in = |l: &Line| {
        let bold = !l.bold.is_empty() && after(&l.bold, name).is_some_and(belongs);
        bold || after(&l.text, name).is_some_and(|r| r.starts_with(':'))
    };
    lines.iter().position(run_in).map(|i| (i, 1, true))
}

/// Puts the lines together again.
fn paragraphs(lines: &[Line]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut before: Option<&Line> = None;
    let mut bullet = false;
    for l in lines {
        let starts = l.text.starts_with(['•', '·', '●', '▪', '■', '◦', '►', '\u{f0b7}']);
        let new = match before {
            None => true,
            Some(b) => {
                let below = l.y > b.y && (l.left - b.left).abs() < 3.0;
                let indent = |l: &Line| l.x - l.left > 4.0;
                b.heading != l.heading
                    || (l.heading && b.text.contains(':'))
                    || starts
                    || (below && l.y - b.y > 1.65 * l.size.max(b.size))
                    || (indent(l) && !indent(b) && !bullet)
                    || (bullet && !indent(l) && b.text.ends_with(['.', '!', '?', ':']))
            }
        };
        if new {
            out.push(l.text.clone());
            bullet = starts;
        } else if let Some(last) = out.last_mut() {
            let small = l.text.starts_with(char::is_lowercase);
            if last.ends_with('-') && small {
                last.pop();
            } else if !last.ends_with('-') {
                last.push(' ');
            }
            last.push_str(&l.text);
        }
        before = Some(l);
    }
    out.retain(|p| !p.trim().is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(x: f32, y: f32, size: f32, bold: bool, text: &str) -> Piece {
        Piece { text: text.into(), x, y, width: text.chars().count() as f32 * size * 0.5, size, bold }
    }

    fn page(pieces: Vec<Piece>) -> Page {
        Page { width: 600.0, height: 800.0, pieces }
    }

    /// Two columns; the text goes on in the second one and on the next page.
    fn book() -> Vec<Page> {
        let words = "word word word word word word word word word word";
        let mut one = vec![piece(50.0, 60.0, 20.0, true, "POSITIVE QUALITIES THAT GO OVER BOTH COLUMNS")];
        one.push(piece(50.0, 100.0, 12.0, true, "TOUGH"));
        one.push(piece(80.0, 100.0, 12.0, true, " AS NAILS"));
        one.push(piece(50.0, 112.0, 9.0, true, "COST: 9 KARMA"));
        one.push(piece(50.0, 124.0, 10.0, false, "This is the \u{fb01}rst para-"));
        one.push(piece(50.0, 136.0, 10.0, false, "graph of it."));
        (0..40).for_each(|i| one.push(piece(50.0, 148.0 + 12.0 * i as f32, 10.0, false, words)));
        one.push(piece(320.0, 100.0, 10.0, false, "End of it."));
        one.push(piece(320.0, 120.0, 12.0, true, "WILL"));
        (0..30).for_each(|i| one.push(piece(320.0, 132.0 + 12.0 * i as f32, 10.0, false, words)));
        one.push(piece(500.0, 770.0, 8.0, false, "77"));
        let two = vec![
            piece(50.0, 100.0, 10.0, false, "Goes on."),
            piece(50.0, 120.0, 12.0, true, "NEXT"),
            piece(50.0, 132.0, 10.0, true, "Stunball:"),
            piece(100.0, 132.0, 10.0, false, "Stuns all."),
            piece(50.0, 144.0, 10.0, true, "Manabolt:"),
            piece(100.0, 144.0, 10.0, false, "Hurts one."),
            piece(50.0, 770.0, 8.0, false, "78 THINGS"),
        ];
        vec![page(one), page(two)]
    }

    #[test]
    fn columns_and_headings() {
        let b = book();
        let p = find(&b, "Tough as Nails (Rating 2)").unwrap();
        assert_eq!(p.title, "TOUGH AS NAILS");
        assert_eq!(p.paragraphs[0], "COST: 9 KARMA");
        assert!(p.paragraphs[1].starts_with("This is the first paragraph of it."));
        assert!(p.paragraphs.last().unwrap().ends_with("End of it."));
        assert!(!p.cut);
        let p = find(&b, "Will").unwrap();
        assert!(p.paragraphs.last().unwrap().ends_with("Goes on."), "{p:?}");
        assert!(find(&b, "Toughness").is_none());
    }

    #[test]
    fn names_in_front_of_their_text() {
        let b = book();
        let p = find(&b[1..], "Stunball").unwrap();
        assert_eq!(p.paragraphs, ["Stunball: Stuns all."]);
        assert_eq!(find(&b[1..], "manabolt").unwrap().paragraphs, ["Manabolt: Hurts one."]);
    }

    #[test]
    fn numbers_on_pages() {
        let b = book();
        assert_eq!((printed_number(&b[0]), printed_number(&b[1])), (Some(77), Some(78)));
        assert_eq!(printed_number(&Page::default()), None);
    }

    #[test]
    fn other_names() {
        assert_eq!(names("Aptitude II"), ["aptitudeii", "aptitude"]);
        assert_eq!(names("Grenade: Flash-Bang"), ["grenadeflashbang", "flashbang", "grenade"]);
        assert_eq!(names("Fake SIN (Rating 4)"), ["fakesinrating4", "fakesin"]);
    }
}
