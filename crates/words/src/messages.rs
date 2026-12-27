//! Messages from a Fluent file (spec §5): a front end's words kept as data, keyed by ID,
//! so a translation is a new file rather than a code change.

use fluent::concurrent::FluentBundle;
use fluent::{FluentArgs, FluentResource, FluentValue};

/// One language's messages, loaded from the text of a Fluent (`.ftl`) file.
//
// `concurrent::FluentBundle` rather than the plain one: it can be shared between
// threads, so one set of messages can live in a `static` (the GUI reads its files on a
// background thread).
pub struct Messages {
    bundle: FluentBundle<FluentResource>,
}

impl Messages {
    /// Loads `ftl`, the text of a Fluent file compiled into the program.
    ///
    /// # Panics
    ///
    /// If the file has a syntax error or a message twice. The files are compiled in, so
    /// that is a bug in the build, caught by each crate's tests (every message is used by
    /// a test), never something a user's machine can cause.
    pub fn new(ftl: &str) -> Self {
        let resource = match FluentResource::try_new(ftl.to_string()) {
            Ok(resource) => resource,
            Err((_, errors)) => panic!("a compiled-in Fluent file has errors: {errors:?}"),
        };
        // English only for now; the language becomes a choice with the first translation.
        let english = "en".parse().expect("\"en\" is a valid language tag");
        let mut bundle = FluentBundle::new_concurrent(vec![english]);
        // Off: Fluent would wrap each inserted value in invisible bidirectional-text marks
        // (U+2068, U+2069), for right-to-left languages. They'd be stray bytes in the CLI's
        // output and in copied text. Revisit with a right-to-left translation.
        bundle.set_use_isolating(false);
        if let Err(errors) = bundle.add_resource(resource) {
            panic!("a compiled-in Fluent file has a message twice: {errors:?}");
        }
        Messages { bundle }
    }

    /// The message `id`, with its variables filled in from `args` (name, value). A missing
    /// message shows as its ID, so the gap is visible rather than a crash.
    pub fn get(&self, id: &str, args: &[(&str, FluentValue)]) -> String {
        let Some(pattern) = self.bundle.get_message(id).and_then(|m| m.value()) else {
            return id.to_string();
        };
        let mut fluent_args = FluentArgs::new();
        for (name, value) in args {
            fluent_args.set(*name, value.clone());
        }
        // Errors (a variable not given) still give text, with the gap marked: shown as is.
        let mut errors = Vec::new();
        self.bundle
            .format_pattern(pattern, Some(&fluent_args), &mut errors)
            .into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variables_and_plurals() {
        let messages = Messages::new(
            "hello = Hello, { $name }.\n\
             items = { $count ->\n    [one] One item\n   *[other] { $count } items\n}\n",
        );
        assert_eq!(
            messages.get("hello", &[("name", "sam".into())]),
            "Hello, sam."
        );
        assert_eq!(messages.get("items", &[("count", 1.into())]), "One item");
        assert_eq!(messages.get("items", &[("count", 3.into())]), "3 items");
    }

    #[test]
    fn a_missing_message_shows_its_id() {
        assert_eq!(Messages::new("").get("nothing-here", &[]), "nothing-here");
    }

    #[test]
    #[should_panic(expected = "has errors")]
    fn a_broken_file_is_caught() {
        Messages::new("= no id\n");
    }
}
