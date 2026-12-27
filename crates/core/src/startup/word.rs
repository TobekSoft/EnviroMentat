//! A value as written in a startup file, before expansion: literal text and `$`
//! references (spec §7.2).
//!
//! Every format's parser produces a [`Word`]; [`Word::expand`] then fills in what the
//! earlier layers make known. A reference to something not known stays as written
//! (`/home/u/bin:$PATH` rather than `/home/u/bin:`): the earlier value isn't known
//! statically, and showing the reference is the honest estimate.

/// A value as a sequence of pieces.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Word(pub Vec<Part>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// Text taken as it is (quotes and escapes already removed).
    Literal(Vec<u8>),
    /// `$NAME`, `${NAME}`, `${NAME:-word}`, `${NAME:+word}` and the like.
    Param {
        name: Vec<u8>,
        op: ParamOp,
        /// The reference as written, shown when `name` isn't known.
        source: Vec<u8>,
    },
    /// Something only running the shell could give (`$(command)`, backticks, `$1`,
    /// `${#NAME}`, `~user`): kept as written.
    Unknowable(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamOp {
    /// `$NAME`, `${NAME}`.
    Plain,
    /// `${NAME:-word}` (`if_empty`: also when set but empty) or `${NAME-word}`: the
    /// word when the variable is unset.
    Default { word: Word, if_empty: bool },
    /// `${NAME:+word}` (`if_empty`: not when set but empty) or `${NAME+word}`: the word
    /// when the variable is set.
    Alternative { word: Word, if_empty: bool },
}

/// A value after expansion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Expanded {
    pub value: Vec<u8>,
    /// The parts left as written, in order: the value depends on them (spec §7.2).
    pub unknown: Vec<Missing>,
    /// The names whose values were filled in, in order, each once.
    pub filled: Vec<Vec<u8>>,
}

/// A part of a word that couldn't be filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Missing {
    /// A reference to a variable whose value isn't known.
    Reference(Vec<u8>),
    /// Something only running the shell gives, as written.
    Runtime(Vec<u8>),
}

impl Expanded {
    /// Whether anything from outside the word went into it, so the value is estimated.
    pub fn estimated(&self) -> bool {
        !self.unknown.is_empty() || !self.filled.is_empty()
    }

    /// Adds what a nested word (a `${NAME:-word}` default) needed.
    fn absorb(&mut self, inner: Expanded) {
        self.value.extend(inner.value);
        self.unknown.extend(inner.unknown);
        for name in inner.filled {
            self.fill(name);
        }
    }

    fn fill(&mut self, name: Vec<u8>) {
        if !self.filled.contains(&name) {
            self.filled.push(name);
        }
    }
}

impl Word {
    /// A word that is plain text.
    pub fn literal(bytes: impl Into<Vec<u8>>) -> Self {
        Word(vec![Part::Literal(bytes.into())])
    }

    /// How many times the word refers to `name`, in `${NAME:-word}`'s word too.
    pub fn uses(&self, name: &[u8]) -> usize {
        self.0
            .iter()
            .map(|part| match part {
                Part::Param { name: own, op, .. } => {
                    let inner = match op {
                        ParamOp::Plain => 0,
                        ParamOp::Default { word, .. } | ParamOp::Alternative { word, .. } => {
                            word.uses(name)
                        }
                    };
                    usize::from(own == name) + inner
                }
                Part::Literal(_) | Part::Unknowable(_) => 0,
            })
            .sum()
    }

    /// Fills in references from `lookup`, which gives a variable's value if the earlier
    /// layers make it known.
    //
    // `&dyn Fn(...)` is a reference to any function or closure with this signature; the
    // caller decides where values come from. It returns an owned `Vec<u8>` so the
    // closure doesn't need to prove how long a borrowed value would live.
    pub fn expand(&self, lookup: &dyn Fn(&[u8]) -> Option<Vec<u8>>) -> Expanded {
        let mut out = Expanded::default();
        for part in &self.0 {
            match part {
                Part::Literal(bytes) => out.value.extend_from_slice(bytes),
                Part::Unknowable(source) => {
                    out.value.extend_from_slice(source);
                    out.unknown.push(Missing::Runtime(source.clone()));
                }
                Part::Param { name, op, source } => {
                    let Some(known) = lookup(name) else {
                        // Not known: show the reference itself.
                        out.value.extend_from_slice(source);
                        out.unknown.push(Missing::Reference(name.clone()));
                        continue;
                    };
                    out.fill(name.clone());
                    match op {
                        ParamOp::Plain => out.value.extend(known),
                        ParamOp::Default { word, if_empty } => {
                            if known.is_empty() && *if_empty {
                                out.absorb(word.expand(lookup));
                            } else {
                                out.value.extend(known);
                            }
                        }
                        ParamOp::Alternative { word, if_empty } => {
                            if !(known.is_empty() && *if_empty) {
                                out.absorb(word.expand(lookup));
                            }
                        }
                    }
                }
            }
        }
        out
    }
}

/// The length of the variable name at the start of `bytes` (`[A-Za-z_][A-Za-z0-9_]*`),
/// 0 if there is none.
pub fn name_len(bytes: &[u8]) -> usize {
    match bytes.first() {
        Some(first) if first.is_ascii_alphabetic() || *first == b'_' => bytes
            .iter()
            .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
            .count(),
        _ => 0,
    }
}

/// Whether `bytes` is exactly a valid variable name.
pub fn is_name(bytes: &[u8]) -> bool {
    !bytes.is_empty() && name_len(bytes) == bytes.len()
}

/// Parses what was inside `${...}`. `source` is the whole reference as written;
/// `inner` parses the word after `:-` / `:+` (its rules depend on the format).
pub fn parse_braced(content: &[u8], source: &[u8], inner: &dyn Fn(&[u8]) -> Word) -> Part {
    let len = name_len(content);
    let unknowable = || Part::Unknowable(source.to_vec());
    if len == 0 {
        // `${#NAME}`, `${1}`, `${!NAME}` ...: not something to work out statically.
        return unknowable();
    }
    let name = content[..len].to_vec();
    let rest = &content[len..];
    let param = |op| Part::Param {
        name: name.clone(),
        op,
        source: source.to_vec(),
    };
    // `rest` is matched as a slice pattern: `[b':', b'-', word @ ..]` means "starts
    // with `:-`, and call the remainder `word`".
    match rest {
        [] => param(ParamOp::Plain),
        [b':', b'-', word @ ..] => param(ParamOp::Default {
            word: inner(word),
            if_empty: true,
        }),
        [b'-', word @ ..] => param(ParamOp::Default {
            word: inner(word),
            if_empty: false,
        }),
        [b':', b'+', word @ ..] => param(ParamOp::Alternative {
            word: inner(word),
            if_empty: true,
        }),
        [b'+', word @ ..] => param(ParamOp::Alternative {
            word: inner(word),
            if_empty: false,
        }),
        // `${NAME:=x}`, `${NAME%x}`, `${NAME/a/b}` ...
        _ => unknowable(),
    }
}

/// Where the `}` closing a `${` ends, given `bytes` starting just after the `{`:
/// nested `${...}` are skipped. `None` if it never closes.
pub fn closing_brace(bytes: &[u8]) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'{' => depth += 1,
            b'}' if depth == 0 => return Some(i),
            b'}' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A lookup over fixed values.
    fn expand(word: &Word, known: &[(&str, &str)]) -> (String, bool) {
        let map: HashMap<Vec<u8>, Vec<u8>> = known
            .iter()
            .map(|(name, value)| (name.as_bytes().to_vec(), value.as_bytes().to_vec()))
            .collect();
        let expanded = word.expand(&|name| map.get(name).cloned());
        // Asked before `value` is moved out of `expanded` below.
        let estimated = expanded.estimated();
        (String::from_utf8(expanded.value).unwrap(), estimated)
    }

    fn param(name: &str, op: ParamOp, source: &str) -> Part {
        Part::Param {
            name: name.into(),
            op,
            source: source.into(),
        }
    }

    fn literal(text: &str) -> Part {
        Part::Literal(text.into())
    }

    /// Parses `${...}` with plain-text inner words, for these tests.
    fn braced(source: &str) -> Part {
        let content = &source.as_bytes()[2..source.len() - 1];
        parse_braced(content, source.as_bytes(), &|w: &[u8]| Word::literal(w))
    }

    #[test]
    fn a_literal_is_certain() {
        assert_eq!(expand(&Word::literal("abc"), &[]), ("abc".into(), false));
    }

    #[test]
    fn a_known_reference_is_filled_in_but_estimated() {
        let word = Word(vec![
            param("HOME", ParamOp::Plain, "$HOME"),
            literal("/bin"),
        ]);
        assert_eq!(expand(&word, &[("HOME", "/h")]), ("/h/bin".into(), true));
    }

    #[test]
    fn an_unknown_reference_stays_as_written() {
        let word = Word(vec![
            literal("/opt/bin:"),
            param("PATH", ParamOp::Plain, "${PATH}"),
        ]);
        assert_eq!(expand(&word, &[]), ("/opt/bin:${PATH}".into(), true));
    }

    #[test]
    fn default_and_alternative() {
        let word = Word(vec![braced("${A:-fallback}")]);
        assert_eq!(expand(&word, &[("A", "set")]).0, "set");
        assert_eq!(expand(&word, &[("A", "")]).0, "fallback");
        assert_eq!(expand(&word, &[]).0, "${A:-fallback}");

        let word = Word(vec![braced("${A-fallback}")]);
        assert_eq!(expand(&word, &[("A", "")]).0, "");

        let word = Word(vec![literal("x"), braced("${A:+:alt}")]);
        assert_eq!(expand(&word, &[("A", "set")]).0, "x:alt");
        assert_eq!(expand(&word, &[("A", "")]).0, "x");

        let word = Word(vec![braced("${A+alt}")]);
        assert_eq!(expand(&word, &[("A", "")]).0, "alt");
    }

    #[test]
    fn unworkable_references_are_unknowable() {
        for source in ["${#A}", "${1}", "${A:=x}", "${A%/*}", "${!A}"] {
            assert_eq!(braced(source), Part::Unknowable(source.into()), "{source}");
        }
        let word = Word(vec![Part::Unknowable(b"$(id -u)".to_vec())]);
        assert_eq!(expand(&word, &[]), ("$(id -u)".into(), true));
    }

    #[test]
    fn names() {
        assert_eq!(name_len(b"PATH:x"), 4);
        assert_eq!(name_len(b"_a1-"), 3);
        assert_eq!(name_len(b"1A"), 0);
        assert!(is_name(b"XDG_DATA_DIRS"));
        assert!(!is_name(b"export X"));
        assert!(!is_name(b""));
    }

    #[test]
    fn closing_brace_skips_nested_ones() {
        assert_eq!(closing_brace(b"A}rest"), Some(1));
        assert_eq!(closing_brace(b"A:-${B}}x"), Some(7));
        assert_eq!(closing_brace(b"A:-\\}}"), Some(5));
        assert_eq!(closing_brace(b"A"), None);
    }
}
