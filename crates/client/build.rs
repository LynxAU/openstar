//! Writes `$OUT_DIR/source_literals.rs`: the name-like string literals of the crates that fire Apollo events, which
//! `events_todo.rs` reads to say which events Openstar fires.

#[path = "src/source_literals.rs"]
mod source_literals;

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

/// The sources left out: the generated catalogues name things that nothing fires, tests fire what they like, and the
/// roadmap generators must not count their own words.
fn skipped(name: &str) -> bool {
    matches!(name, "generated" | "tests" | "tests.rs" | "events_todo.rs" | "natives_todo.rs" | "source_literals.rs")
        || name.ends_with("_tests.rs")
}

fn scan(dir: &Path, out: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(dir).expect("a source folder").flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if skipped(&name) {
            continue;
        }
        if path.is_dir() {
            scan(&path, out);
        } else if name.ends_with(".rs") {
            source_literals::collect(&std::fs::read_to_string(&path).expect("a source file"), out);
        }
    }
}

fn main() {
    let mut literals = BTreeSet::new();
    for dir in ["src", "../lua/src", "../ui/src"] {
        println!("cargo:rerun-if-changed={dir}");
        scan(Path::new(dir), &mut literals);
    }
    println!("cargo:rerun-if-changed=build.rs");
    let mut out = String::from("/// Sorted, for a binary search.\nstatic SOURCE_LITERALS: &[&str] = &[\n");
    for l in &literals {
        let _ = writeln!(out, "    {l:?},");
    }
    out.push_str("];\n");
    let dir = std::env::var("OUT_DIR").expect("OUT_DIR");
    std::fs::write(Path::new(&dir).join("source_literals.rs"), out).expect("writing the literals");
}
