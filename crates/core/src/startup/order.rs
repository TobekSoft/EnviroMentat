//! Whether two file names could sort differently by language (spec §7.1): bash sorts
//! `/etc/profile.d/*.sh` by the session's `LC_COLLATE`, the app by bytes.
//!
//! Decided without the C library's collation, which would need `unsafe` or a new crate:
//! languages compare letters and digits first, ignoring case and punctuation. Two ASCII
//! names whose letters and digits, compared that way, differ and give the same order as
//! their bytes sort the same everywhere. Anything else could differ. Accepted: the few
//! alphabets that move a letter (Estonian puts `z` after `s`).

use std::cmp::Ordering;

/// Whether `a` and `b` (file names, not paths) could come in a different order under
/// some language setting than in byte order.
pub fn could_sort_differently(a: &[u8], b: &[u8]) -> bool {
    if !a.is_ascii() || !b.is_ascii() {
        return true;
    }
    match first_level(a).cmp(&first_level(b)) {
        // A tie at the first level is decided by case and punctuation, by rules that
        // vary between languages.
        Ordering::Equal => true,
        by_language => by_language != a.cmp(b),
    }
}

/// What languages compare first: the letters and digits, lower-cased, punctuation left
/// out. Digits come before letters, as in byte order.
fn first_level(name: &[u8]) -> Vec<u8> {
    name.iter()
        .filter(|byte| byte.is_ascii_alphanumeric())
        .map(u8::to_ascii_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn differ(a: &str, b: &str) -> bool {
        could_sort_differently(a.as_bytes(), b.as_bytes())
    }

    #[test]
    fn the_cases_checked_for_the_spec() {
        // Checked 2026-12-12 with `ls` on made-up files: `C` gives
        // `B.sh a-b.sh a_c.sh ab.sh c.sh`, `en_AU.UTF-8` gives
        // `a-b.sh ab.sh a_c.sh B.sh c.sh`.
        assert!(differ("B.sh", "a-b.sh"), "a capital");
        assert!(differ("a_c.sh", "ab.sh"), "punctuation bytes put first");
        assert!(differ("ab.sh", "a-b.sh"), "a tie, decided by punctuation");
        assert!(!differ("ab.sh", "c.sh"));
        assert!(
            !differ("a_c.sh", "c.sh"),
            "punctuation that changes nothing"
        );
    }

    #[test]
    fn plain_names_sort_the_same_everywhere() {
        // On the real machine: digits before letters in both orders.
        assert!(!differ("01-locale-fix.sh", "dotnet.sh"));
        assert!(!differ("bash_completion.sh", "dotnet.sh"));
        assert!(!differ("flatpak.sh", "vte-2.91.sh"));
    }

    #[test]
    fn non_ascii_could_sort_anywhere() {
        assert!(differ("é.sh", "f.sh"));
    }

    #[test]
    fn the_order_of_the_arguments_doesnt_matter() {
        for (a, b) in [("B.sh", "a-b.sh"), ("ab.sh", "c.sh"), ("é.sh", "f.sh")] {
            assert_eq!(differ(a, b), differ(b, a), "{a} {b}");
        }
    }
}
