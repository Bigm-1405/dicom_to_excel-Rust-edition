//! Write the synthetic sample tree, for trying the program and for the
//! packaging smoke tests: `cargo run --example make_fixtures -- <folder>`.

#[path = "../tests/common/mod.rs"]
mod common;

fn main() {
    let Some(folder) = std::env::args_os().nth(1) else {
        eprintln!("usage: make_fixtures <folder>");
        std::process::exit(2);
    };
    common::sample_tree(std::path::Path::new(&folder));
}
