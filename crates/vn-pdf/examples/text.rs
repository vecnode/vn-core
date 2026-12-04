//! Print the text of a PDF, page by page.
//!
//! ```text
//! cargo run -p vn-pdf --example text -- invoice.pdf
//! ```
//!
//! The example reads a path because it is a program; the crate itself does no I/O, which
//! is what lets it be tested with bytes and used from any application's own file policy.

use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: cargo run -p vn-pdf --example text -- <file.pdf>");
        std::process::exit(2);
    };
    let bytes = std::fs::read(&path)?;
    let document = vn_pdf::extract_text(&bytes)?;

    println!("pages: {}", document.pages.len());
    if let Some(title) = &document.metadata.title {
        println!("title: {title}");
    }
    for page in &document.pages {
        println!(
            "--- page {} ({:.0} x {:.0}) ---",
            page.number, page.width, page.height
        );
        println!("{}", page.text);
    }
    for problem in &document.problems {
        println!("problem: {problem}");
    }
    Ok(())
}
