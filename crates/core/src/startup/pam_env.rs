//! PAM's `pam_env` formats (spec §7.2).
//!
//! - **`/etc/environment` and `envfile=` files** (such as `/etc/default/locale`):
//!   `NAME=value` per line, an optional `export ` prefix, quotes only around the whole
//!   value, no expansion. From `man pam_env.conf` and the module's own messages
//!   ("Quotes must cover the entire string", "Unterminated quoted string"), 2026-12-11;
//!   not tested, since that needs a login. A line ends at its first `#`, inside quotes
//!   too (PAM 1.5.3's code, 2026-12-27).
//! - **`pam_env.conf`** (`/etc/security/pam_env.conf`, `~/.pam_environment`):
//!   `NAME DEFAULT=… OVERRIDE=…`. Not parsed in v1; [`has_settings`] says whether a
//!   file sets anything, so the user can be told.

use super::word::{self, Word};
use super::{Parsed, Statement, ignored, logical_lines, trim_end, trim_start};
use crate::model::{Consequence, LineProblem};

/// Parses an `/etc/environment`-style file.
pub fn parse(text: &[u8]) -> Parsed {
    let mut parsed = Parsed::default();
    for (line, content) in logical_lines(text) {
        // `split` always gives a first piece: the whole line when there is no `#`.
        let content = content.split(|&byte| byte == b'#').next().unwrap_or(&[]);
        let content = trim_start(content);
        if content.is_empty() {
            continue;
        }
        let content = content.strip_prefix(b"export ").unwrap_or(content);
        let Some(equals) = content.iter().position(|&byte| byte == b'=') else {
            parsed
                .notes
                .push(ignored(line, LineProblem::NoEquals, Consequence::LeftOut));
            continue;
        };
        let name = &content[..equals];
        if !word::is_name(name) {
            parsed.notes.push(ignored(
                line,
                LineProblem::InvalidName,
                Consequence::LeftOut,
            ));
            continue;
        }
        let Some(value) = unquote(trim_end(&content[equals + 1..])) else {
            parsed.notes.push(ignored(
                line,
                LineProblem::QuotesNotAroundWholeValue,
                Consequence::IgnoredByPam,
            ));
            continue;
        };
        parsed.statements.push(Statement::Assign {
            name: name.to_vec(),
            value: Word::literal(value),
            line,
            exported: true,
            may_not_run: None,
        });
    }
    parsed
}

/// The value without the quotes around it. `None` if a quote appears anywhere else.
fn unquote(value: &[u8]) -> Option<&[u8]> {
    let is_quote = |byte: &u8| matches!(byte, b'"' | b'\'');
    match value {
        // Starts and ends with the same quote, with none in between.
        [open, inner @ .., close]
            if is_quote(open) && open == close && !inner.iter().any(is_quote) =>
        {
            Some(inner)
        }
        _ if value.iter().any(is_quote) => None,
        _ => Some(value),
    }
}

/// Whether a `pam_env.conf`-format file sets anything: any line that isn't blank or a
/// comment.
pub fn has_settings(text: &[u8]) -> bool {
    logical_lines(text).iter().any(|(_, content)| {
        let content = trim_start(content);
        !content.is_empty() && !content.starts_with(b"#")
    })
}

/// Whether a `pam_env.conf`-format file has a line about the variable `name`. Its lines
/// aren't worked out here, only whether one could change it.
pub fn mentions(text: &[u8], name: &[u8]) -> bool {
    logical_lines(text).iter().any(|(_, content)| {
        content
            .split(|byte| byte.is_ascii_whitespace())
            .find(|word| !word.is_empty())
            == Some(name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(text: &str) -> Vec<(u32, String, String)> {
        parse(text.as_bytes())
            .statements
            .into_iter()
            .map(|statement| match statement {
                Statement::Assign {
                    name, value, line, ..
                } => {
                    let expanded = value.expand(&|_| None);
                    assert!(!expanded.estimated(), "pam_env never expands");
                    (
                        line,
                        String::from_utf8(name).unwrap(),
                        String::from_utf8(expanded.value).unwrap(),
                    )
                }
                other => panic!("unexpected {other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_conf_line_is_about_its_first_word() {
        let text = b"# PATH DEFAULT=/x\n  PATH\tDEFAULT=/bin\nPAGER DEFAULT=PATH\n";
        assert!(mentions(text, b"PATH"));
        assert!(mentions(text, b"PAGER"));
        assert!(!mentions(
            b"#PATH DEFAULT=/x\nMYPATH DEFAULT=PATH\n",
            b"PATH"
        ));
    }

    /// As PAM 1.5.3's own code does, inside quotes too.
    #[test]
    fn a_line_ends_at_its_first_hash() {
        assert_eq!(
            values("URL=http://x/#frag\nPATH=\"/usr/bin:/bin\" # mine\n  # A=1\nB=#\n"),
            [
                (1, "URL".into(), "http://x/".into()),
                (2, "PATH".into(), "/usr/bin:/bin".into()),
                (4, "B".into(), "".into()),
            ]
        );
    }

    #[test]
    fn plain_export_and_quoted_lines() {
        assert_eq!(
            values("PATH=/usr/bin:/bin\nexport LANG=C\nA=\"x y\"\nB='$HOME'\n"),
            [
                (1, "PATH".into(), "/usr/bin:/bin".into()),
                (2, "LANG".into(), "C".into()),
                (3, "A".into(), "x y".into()),
                (4, "B".into(), "$HOME".into()),
            ]
        );
    }

    #[test]
    fn dollar_signs_are_kept_as_written() {
        assert_eq!(values("A=$B/x")[0].2, "$B/x");
    }

    #[test]
    fn quotes_not_around_the_whole_value_leave_the_line_out() {
        for text in ["A=a\"b\"", "A=\"open", "A=\"a\"b\"", "A='mixed\""] {
            let parsed = parse(text.as_bytes());
            assert!(parsed.statements.is_empty(), "{text}");
            assert_eq!(parsed.notes.len(), 1, "{text}");
        }
    }

    #[test]
    fn comments_blanks_and_bad_lines() {
        let parsed = parse(b"# c\n\nno equals\n=x\nOK=1\n");
        assert_eq!(parsed.statements.len(), 1);
        assert_eq!(
            parsed.notes,
            [
                ignored(3, LineProblem::NoEquals, Consequence::LeftOut),
                ignored(4, LineProblem::InvalidName, Consequence::LeftOut),
            ]
        );
    }

    #[test]
    fn pam_env_conf_settings_are_detected() {
        assert!(!has_settings(b"# only comments\n\n   # and blanks\n"));
        assert!(has_settings(b"# c\nPAGER DEFAULT=less\n"));
    }
}
