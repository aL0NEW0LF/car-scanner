//! What the app says, in the user's language. The English text stands in the code and is the key to the others,
//! which are in `assets/languages`:
//!
//! ```ignore
//! t!("Attempt {attempt} failed: {reason}.", attempt, reason = error.short())
//! tn!(rows, "{count} row", "{count} rows")
//! ```
//!
//! A [`Text`] is only put into words when it is shown, so what is on screen changes with the language, and
//! the state of the app can keep it. What was typed or read stays as it is, and so do numbers.

use std::cell::Cell;
use std::fmt::{self, Display};
use std::sync::LazyLock;

use gpui_kit::{IntoElement, SharedString};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    English,
    French,
}

thread_local! {
    /// Texts are only put into words on the main thread. Each test has its own thread, and so its own language.
    static CURRENT: Cell<Language> = const { Cell::new(Language::English) };
}

pub fn speak(language: Language) {
    CURRENT.set(language);
}

impl Language {
    pub fn current() -> Self {
        CURRENT.get()
    }

    /// That of the computer, if the app speaks it.
    pub fn of_system() -> Self {
        sys_locale::get_locale().map_or(Self::English, |locale| Self::of_locale(&locale))
    }

    /// `fr-CA` and `fr_FR.UTF-8` are French.
    fn of_locale(locale: &str) -> Self {
        let language = locale.split(['-', '_', '.']).next().unwrap_or_default();
        if language.eq_ignore_ascii_case("fr") {
            Self::French
        } else {
            Self::English
        }
    }

    fn dictionary(self) -> Option<&'static Dictionary> {
        static FRENCH: LazyLock<Dictionary> =
            LazyLock::new(|| Dictionary::parse(include_str!("../assets/languages/fr.json")));
        match self {
            Self::English => None,
            Self::French => Some(&FRENCH),
        }
    }

    /// Which form of a word goes with `count`: a name of the Unicode plural rules, as in the files.
    fn plural(self, count: usize) -> &'static str {
        let is_one = match self {
            Self::English => count == 1,
            Self::French => count < 2,
        };
        if is_one { "one" } else { "other" }
    }
}

/// The translations by their English text: each a text, or for a plural, by its English singular, the forms that
/// the language has.
struct Dictionary(Map<String, Value>);

impl Dictionary {
    fn parse(file: &str) -> Self {
        Self(serde_json::from_str(file).expect("the built-in translations can be read"))
    }

    fn phrase(&self, english: &str) -> Option<&str> {
        self.0.get(english)?.as_str()
    }

    fn plural(&self, one: &str, form: &str) -> Option<&str> {
        self.0.get(one)?.get(form)?.as_str()
    }

    /// A name of the library's, such as "Oxygen sensor, bank 1, sensor 2": as a whole or part by part, with
    /// its numbers as `{n}`. What isn't known stays English.
    fn known(&self, english: &str) -> String {
        if let Some(text) = self.phrase(english) {
            return text.to_owned();
        }
        let parts = english.split(", ").map(|part| {
            let (before, number) = match part.rsplit_once(' ') {
                Some((before, number)) if number.parse::<u32>().is_ok() => (before, number),
                _ => return self.phrase(part).unwrap_or(part).to_owned(),
            };
            let text = self.phrase(&format!("{before} {{n}}"));
            text.map_or_else(|| part.to_owned(), |text| text.replace("{n}", number))
        });
        parts.collect::<Vec<_>>().join(", ")
    }
}

/// Something to say. Two are equal if they say the same, in any language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Text {
    /// Nobody's to translate: from the car, the adapter, the system or the user.
    Raw(String),
    /// The library's English, which only the translations know: a value's name, a self-test…
    Known(String),
    /// Made by [`t!`](crate::t).
    Phrase(&'static str, Vec<Argument>),
    /// Made by [`tn!`](crate::tn).
    Plural {
        count: usize,
        one: &'static str,
        other: &'static str,
        arguments: Vec<Argument>,
    },
    /// With something between them, such as a space between two sentences.
    Joined(Vec<Text>, &'static str),
    /// What is part of a sentence elsewhere, as a sentence of its own.
    Sentence(Box<Text>),
}

/// What a `{name}` in a phrase stands for.
pub type Argument = (&'static str, Text);

impl Text {
    pub fn raw(text: impl Into<String>) -> Self {
        Self::Raw(text.into())
    }

    pub fn known(english: impl Into<String>) -> Self {
        Self::Known(english.into())
    }

    pub fn joined(texts: impl IntoIterator<Item = Self>, between: &'static str) -> Self {
        Self::Joined(texts.into_iter().collect(), between)
    }

    /// One sentence after another.
    pub fn then(self, next: Self) -> Self {
        Self::Joined(vec![self, next], " ")
    }

    pub fn sentence(self) -> Self {
        Self::Sentence(Box::new(self))
    }
}

impl Default for Text {
    fn default() -> Self {
        Self::Raw(String::new())
    }
}

impl Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let language = Language::current();
        let dictionary = language.dictionary();
        match self {
            Self::Raw(text) => f.write_str(text),
            Self::Known(english) => match dictionary {
                Some(dictionary) => f.write_str(&dictionary.known(english)),
                None => f.write_str(english),
            },
            Self::Phrase(english, arguments) => {
                let text = dictionary.and_then(|dictionary| dictionary.phrase(english));
                fill(f, text.unwrap_or(english), arguments)
            }
            Self::Plural {
                count,
                one,
                other,
                arguments,
            } => {
                let form = language.plural(*count);
                let text = dictionary.and_then(|dictionary| dictionary.plural(one, form));
                let english = if *count == 1 { one } else { other };
                fill(f, text.unwrap_or(english), arguments)
            }
            Self::Joined(texts, between) => {
                for (i, text) in texts.iter().enumerate() {
                    if i > 0 {
                        f.write_str(between)?;
                    }
                    text.fmt(f)?;
                }
                Ok(())
            }
            Self::Sentence(text) => {
                write!(f, "{}.", capitalised(&text.to_string()))
            }
        }
    }
}

pub fn capitalised(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.collect::<String>() + letters.as_str()
}

/// Puts the `arguments` into the places that have their names.
fn fill(f: &mut fmt::Formatter<'_>, pattern: &str, arguments: &[Argument]) -> fmt::Result {
    let mut rest = pattern;
    while let Some((before, after)) = rest.split_once('{') {
        let (name, after) = after.split_once('}').unwrap_or((after, ""));
        f.write_str(before)?;
        match arguments.iter().find(|(known, _)| *known == name) {
            Some((_, text)) => text.fmt(f)?,
            None => write!(f, "{{{name}}}")?,
        }
        rest = after;
    }
    f.write_str(rest)
}

impl From<Text> for String {
    fn from(text: Text) -> Self {
        text.to_string()
    }
}

impl From<Text> for SharedString {
    fn from(text: Text) -> Self {
        text.to_string().into()
    }
}

impl From<&Text> for SharedString {
    fn from(text: &Text) -> Self {
        text.to_string().into()
    }
}

impl IntoElement for Text {
    type Element = <SharedString as IntoElement>::Element;

    fn into_element(self) -> Self::Element {
        SharedString::from(self).into_element()
    }
}

/// What can stand in a phrase. Text that isn't a [`Text`] is taken as it is, in every language.
pub trait IntoArgument {
    fn into_argument(self) -> Text;
}

impl IntoArgument for Text {
    fn into_argument(self) -> Text {
        self
    }
}

impl IntoArgument for &Text {
    fn into_argument(self) -> Text {
        self.clone()
    }
}

macro_rules! raw_arguments {
    ($($kind:ty),*) => {
        $(impl IntoArgument for $kind {
            fn into_argument(self) -> Text {
                Text::Raw(self.to_string())
            }
        })*
    };
}

raw_arguments!(String, &String, &str, usize, u64, u32, u8);

/// A phrase, with a value for each `{name}` in it: `t!("Close {name} and retry.", name = adapter.name())`.
#[macro_export]
macro_rules! t {
    ($english:literal $(, $name:ident $(= $value:expr)?)* $(,)?) => {
        $crate::words::Text::Phrase(
            $english,
            vec![$((stringify!($name), $crate::t!(@argument $name $(= $value)?))),*],
        )
    };
    (@argument $name:ident = $value:expr) => {
        $crate::words::IntoArgument::into_argument($value)
    };
    (@argument $name:ident) => {
        $crate::words::IntoArgument::into_argument($name)
    };
}

/// A phrase that depends on a number, which is `{count}` in it: `tn!(rows, "{count} row", "{count} rows")`.
#[macro_export]
macro_rules! tn {
    ($count:expr, $one:literal, $other:literal $(, $name:ident = $value:expr)* $(,)?) => {{
        let count: usize = $count;
        $crate::words::Text::Plural {
            count,
            one: $one,
            other: $other,
            arguments: vec![
                ("count", $crate::words::IntoArgument::into_argument(count)),
                $((stringify!($name), $crate::words::IntoArgument::into_argument($value))),*
            ],
        }
    }};
}

#[cfg(test)]
mod tests;
