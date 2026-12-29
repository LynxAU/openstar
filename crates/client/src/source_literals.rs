//! The name-like string literals of Rust source, for `build.rs`: an Apollo event Openstar fires has its name in such a
//! literal, though it may reach the fire call through a variable, a `match` or a table (`events_todo.rs`). Comments and
//! items under `#[cfg(test)]` are left out. `std` only, since `build.rs` compiles this file too.

use std::collections::BTreeSet;

/// Adds to `out` every literal of `src` that reads as a name (a letter, then letters, digits and `_`).
pub(crate) fn collect(src: &str, out: &mut BTreeSet<String>) {
    let s = src.as_bytes();
    let mut i = 0;
    // The bracket depth inside a `#[cfg(test)]` item being passed over.
    let mut test: Option<i32> = None;
    while i < s.len() {
        let rest = &s[i..];
        if rest.starts_with(b"//") {
            i += rest.iter().position(|&c| c == b'\n').unwrap_or(rest.len());
        } else if rest.starts_with(b"/*") {
            let mut depth = 0;
            while i < s.len() {
                if s[i..].starts_with(b"/*") {
                    (depth, i) = (depth + 1, i + 2);
                } else if s[i..].starts_with(b"*/") {
                    (depth, i) = (depth - 1, i + 2);
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        } else if test.is_none() && rest.starts_with(b"#[cfg(test)]") {
            test = Some(0);
            i += b"#[cfg(test)]".len();
        } else if let Some((start, end, next)) = string_at(s, i) {
            let text = &s[start..end];
            let named = text.first().is_some_and(u8::is_ascii_alphabetic)
                && text.iter().all(|&c| c.is_ascii_alphanumeric() || c == b'_');
            if test.is_none() && named {
                out.insert(src[start..end].to_owned());
            }
            i = next;
        } else if s[i] == b'\'' {
            // A character literal is passed over whole, so that `'"'` opens no string; a lifetime is not one.
            if rest.get(1) == Some(&b'\\') {
                i += 3 + rest.get(3..).and_then(|r| r.iter().position(|&c| c == b'\'')).map_or(0, |n| n + 1);
            } else {
                let width = src[i + 1..].chars().next().map_or(1, char::len_utf8);
                i += if s.get(i + 1 + width) == Some(&b'\'') { width + 2 } else { 1 };
            }
        } else {
            if let Some(depth) = &mut test {
                match s[i] {
                    b'{' | b'(' | b'[' => *depth += 1,
                    b'}' | b')' | b']' => *depth -= 1,
                    _ => {}
                }
                // The item ends with its closing brace or its `;`, a field or arm also with its parent's brace.
                if *depth < 0 || (*depth == 0 && matches!(s[i], b'}' | b';')) {
                    test = None;
                }
            }
            i += 1;
        }
    }
}

/// The string literal starting at `i`: where its text starts and ends, and where the source goes on.
fn string_at(s: &[u8], i: usize) -> Option<(usize, usize, usize)> {
    let in_name = i > 0 && (s[i - 1].is_ascii_alphanumeric() || s[i - 1] == b'_');
    let mut j = i;
    if !in_name && matches!(s[j], b'b' | b'c') {
        j += 1;
    }
    let raw = s.get(j) == Some(&b'r') && (!in_name || j > i);
    let mut hashes = 0;
    if raw {
        j += 1;
        while s.get(j) == Some(&b'#') {
            (hashes, j) = (hashes + 1, j + 1);
        }
    }
    if s.get(j) != Some(&b'"') {
        return None;
    }
    let start = j + 1;
    let mut end = start;
    while end < s.len() {
        if !raw && s[end] == b'\\' {
            end += 2;
            continue;
        }
        if s[end] == b'"' && s[end + 1..].iter().take(hashes).filter(|&&c| c == b'#').count() == hashes {
            return Some((start, end, end + 1 + hashes));
        }
        end += 1;
    }
    Some((start, s.len(), s.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_code_but_not_of_comments_or_tests() {
        let src = r####"
            fn f<'a>(x: &'a str) { fire("One"); let q = '"'; let e = '\''; fire(r#"Two"#); g(b"Three", "not a name") }
            // "Comment" /* "Block" */
            /* "Outer" /* "Inner" */ "Still" */
            #[cfg(test)]
            mod tests { const A: [u8; 2] = *b"In"; fn g() { fire("Test") } }
            #[cfg(test)]
            const B: [&str; 1] = ["Const"];
            const C: &str = "Four";
        "####;
        let mut out = BTreeSet::new();
        collect(src, &mut out);
        assert_eq!(out.into_iter().collect::<Vec<_>>(), ["Four", "One", "Three", "Two"]);
    }
}
