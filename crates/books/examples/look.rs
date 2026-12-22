//! Prints what a book says about something, and how long it took:
//! `cargo run -p chummer_books --example look -- file.pdf 77 -5 Toughness`

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [file, page, offset, name] = &a[..] else {
        eprintln!("file, page, how many pages come before page 1, name");
        return;
    };
    let start = std::time::Instant::now();
    let pdf = chummer_books::Pdf::open(file.as_ref()).expect("the file opens");
    println!("opened after {:?}, {} pages", start.elapsed(), pdf.pages);
    let (page, offset) = (page.parse().expect("a page"), offset.parse().expect("a number"));
    for _ in 0..2 {
        let start = std::time::Instant::now();
        let found = pdf.find(page, offset, &[name]);
        println!("looked up in {:?}\n{found:#?}", start.elapsed());
    }
}
