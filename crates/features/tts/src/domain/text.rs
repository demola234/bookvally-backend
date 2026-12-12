//! Text cleanup before synthesis. Every character sent to a provider is
//! billed, and the normalized text is also the cache key, so cleanup that
//! makes two copies of a passage identical lets them share one recording.

use sha2::{Digest, Sha256};

/// Collapses whitespace, rejoins words hyphenated across line breaks and
/// drops lines that are only a page number. Paragraph breaks are kept as a
/// single blank line (engines pause on them).
pub fn normalize(text: &str) -> String {
    let mut paragraphs = Vec::new();
    for para in text.split("\n\n") {
        let mut out = String::new();
        for line in para.lines() {
            let line = line.trim();
            if line.is_empty() || is_page_number(line) {
                continue;
            }
            if out.ends_with('-') {
                // "exam-\nple" -> "example"; "Anglo-\nSaxon" -> "Anglo-Saxon"
                if line.starts_with(|c: char| c.is_lowercase()) {
                    out.pop();
                }
            } else if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(line);
        }
        let collapsed = out.split_whitespace().collect::<Vec<_>>().join(" ");
        if !collapsed.is_empty() {
            paragraphs.push(collapsed);
        }
    }
    paragraphs.join("\n\n")
}

fn is_page_number(line: &str) -> bool {
    line.len() <= 6 && line.chars().all(|c| c.is_ascii_digit())
}

/// Whether there's anything to say (not just punctuation or ornaments).
pub fn is_speakable(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

pub fn hash(normalized: &str) -> [u8; 32] {
    Sha256::digest(normalized.as_bytes()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapses_whitespace_and_keeps_paragraphs() {
        assert_eq!(
            normalize("  Hello   there,\n  world.\n\n\n Next  para. "),
            "Hello there, world.\n\nNext para."
        );
    }

    #[test]
    fn rejoins_hyphenated_words_and_drops_page_numbers() {
        assert_eq!(
            normalize("an exam-\nple of\n42\ntext"),
            "an example of text"
        );
        // A real hyphen before a capitalised word is kept.
        assert_eq!(normalize("Anglo-\nSaxon"), "Anglo-Saxon");
    }

    #[test]
    fn same_text_differently_wrapped_hashes_the_same() {
        assert_eq!(
            hash(&normalize("one two\nthree")),
            hash(&normalize("one  two three"))
        );
    }

    #[test]
    fn ornaments_are_not_speakable() {
        assert!(!is_speakable("* * *"));
        assert!(is_speakable("I."));
    }
}
