//! A source file without what the compiler does not read of it.

/// `text` without its comments, the blanks at the ends of its lines and its empty lines: the same
/// for two files that differ only in those. What stands in a string is left alone.
pub(super) fn only(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let end = match b[i] {
            b'\r' if b.get(i + 1) == Some(&b'\n') => {
                i += 1;
                continue;
            }
            b'\n' => {
                while matches!(out.last(), Some(b' ' | b'\t')) {
                    out.pop();
                }
                if !matches!(out.last(), None | Some(b'\n')) {
                    out.push(b'\n');
                }
                i += 1;
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                i = after(b, i, b"\n").saturating_sub(1).max(i + 2);
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i = after_block(b, i);
                // It parts two words as a blank does.
                out.push(b' ');
                continue;
            }
            b'"' => after_quoted(b, i, b'"'),
            b'\'' if is_character(text, i) => after_quoted(b, i, b'\''),
            b'r' if starts_word(b, i) => after_raw(b, i).unwrap_or(i + 1),
            _ => i + 1,
        };
        out.extend_from_slice(&b[i..end]);
        i = end;
    }
    String::from_utf8(out).expect("only whole characters are left out")
}

/// Past the first `what` from `i` on, or the end (one past it where there is none, as if a line ended there).
fn after(b: &[u8], i: usize, what: &[u8]) -> usize {
    b[i..].windows(what.len()).position(|w| w == what).map_or(b.len() + 1, |at| i + at + what.len())
}

/// Past the comment `/* */` at `i`; they nest.
fn after_block(b: &[u8], mut i: usize) -> usize {
    let mut depth = 0;
    while i < b.len() {
        match &b[i..b.len().min(i + 2)] {
            b"/*" => (depth, i) = (depth + 1, i + 2),
            b"*/" => (depth, i) = (depth - 1, i + 2),
            _ => i += 1,
        }
        if depth == 0 {
            break;
        }
    }
    i
}

/// Past the text or character that opens at `i` with `mark`.
fn after_quoted(b: &[u8], i: usize, mark: u8) -> usize {
    let mut at = i + 1;
    while at < b.len() && b[at] != mark {
        at += if b[at] == b'\\' { 2 } else { 1 };
    }
    (at + 1).min(b.len())
}

/// Past the raw string (`r"`, `r#"`...) at `i`, if it is one.
fn after_raw(b: &[u8], i: usize) -> Option<usize> {
    let marks = b[i + 1..].iter().take_while(|&&c| c == b'#').count();
    let open = i + 1 + marks;
    (b.get(open) == Some(&b'"')).then(|| after(b, open + 1, &[b"\"", &b"#".repeat(marks)[..]].concat()).min(b.len()))
}

/// Whether the `'` at `i` opens a character, not a lifetime.
fn is_character(text: &str, i: usize) -> bool {
    let mut next = text[i + 1..].chars();
    match next.next() {
        Some('\\') => true,
        Some(_) => next.next() == Some('\''),
        None => false,
    }
}

/// Whether the letter at `i` begins a word, or follows the `b` or `c` that does (`br"`, `cr"`).
fn starts_word(b: &[u8], i: usize) -> bool {
    let in_word = |at: Option<usize>| at.is_some_and(|at| b[at] == b'_' || b[at] >= 0x80 || b[at].is_ascii_alphanumeric());
    let before = i.checked_sub(1);
    !in_word(before) || matches!(b[i - 1], b'b' | b'c') && !in_word(i.checked_sub(2))
}

#[cfg(test)]
mod tests {
    use super::only;

    #[test]
    fn comments_and_empty_lines_do_not_count() {
        let bare = "fn a() {\n    let x = 1;\n}\n";
        for same in [
            "//! About.\n\nfn a() {\n    // One.\n    let x = 1; // two\n}\n",
            "fn a() {\r\n    let x = 1;\r\n}\r\n",
            "/// A /* that does not open.\nfn a() {   \n\n\n    let x = 1;\t\n    // it's \"odd\n}\n",
            "fn a() {\n    /* a /* nested */\n one */\n    let x = 1;\n}\n// the end",
        ] {
            assert_eq!(only(same), bare, "{same}");
        }
        assert_eq!(only("a/**/b"), "a b");
    }

    #[test]
    fn code_and_strings_do() {
        for text in [
            "let a = \"// not one\\\" // nor this\";\n",
            "let a = \"two\n\n  // lines  \n\";\n",
            "let a = r\"\\\"; let b = 2;\n",
            "let a = r#\"a \" // b \"#;\n",
            "let a = br##\"\"# // \"##;\n",
            "let a = ['\"', '\\'', '/', '\\\\', '\u{e9}'];\n",
            "fn a<'a>(x: &'a str, r: &'a u8) -> u8 { b'/' / *r }\n",
            "let r#type = bar\"\";\n",
        ] {
            assert_eq!(only(text), text);
        }
        assert_ne!(only("let a = 1;\n"), only("let a = 2;\n"));
        assert_eq!(only("let a = '\"'; // \"\nlet b = 1;\n"), "let a = '\"';\nlet b = 1;\n");
        assert_eq!(only("f(&'a x); // it's\ng();\n"), "f(&'a x);\ng();\n");
    }

    #[test]
    fn every_source_of_the_translator_is_read_to_its_end() {
        for text in larp_shader::sources() {
            let code = only(text);
            assert_eq!(only(&code), code, "nothing is left to take out");
            assert!(code.trim_end().ends_with(['}', ';']), "{:?}", &code[code.len().saturating_sub(80)..]);
        }
    }
}
