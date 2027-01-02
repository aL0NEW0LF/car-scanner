use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use obdii::simulator::DemoScenario;
use obdii::{Dtc, MissingReason, MonitorTests, PidSpec};

use super::{Dictionary, Language, Text, speak};
use crate::failure::refusal;
use crate::live::LiveValue;
use crate::settings::{LanguageChoice, ThemeChoice};
use crate::units::Choice as _;

/// Tests compare with what is shown.
impl PartialEq<&str> for Text {
    fn eq(&self, shown: &&str) -> bool {
        let text = self.to_string();
        text == *shown
    }
}

impl PartialEq<String> for Text {
    fn eq(&self, shown: &String) -> bool {
        let text = self.to_string();
        text == *shown
    }
}

impl Text {
    pub fn contains(&self, part: &str) -> bool {
        self.to_string().contains(part)
    }

    pub fn starts_with(&self, start: &str) -> bool {
        self.to_string().starts_with(start)
    }

    pub fn ends_with(&self, end: &str) -> bool {
        self.to_string().ends_with(end)
    }
}

fn french() -> &'static Dictionary {
    Language::French.dictionary().unwrap()
}

/// What stands in the code between `t!(` or `tn!(` and the texts' end: one text, or the two forms of a plural.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Phrase(String),
    Plural(String, String),
}

/// The text that starts with the quote at the start of `code`, as the compiler reads it, and what follows.
fn literal(code: &str) -> (String, &str) {
    let mut text = String::new();
    let mut letters = code.strip_prefix('"').expect("a text").chars();
    while let Some(letter) = letters.next() {
        match letter {
            '"' => return (text, letters.as_str()),
            '\\' => match letters.next() {
                Some('\r' | '\n') => letters = letters.as_str().trim_start().chars(),
                Some(quoted @ ('"' | '\\')) => text.push(quoted),
                other => panic!("what is \\{other:?} in {text}?"),
            },
            letter => text.push(letter),
        }
    }
    panic!("{text} has no end")
}

/// All texts in the code of the app, without those of tests.
fn keys() -> BTreeSet<Key> {
    fn files(folder: &Path, found: &mut Vec<String>) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files(&path, found);
            } else if !path.ends_with("tests.rs") && !path.ends_with("words.rs") {
                found.push(fs::read_to_string(path).unwrap());
            }
        }
    }
    let mut sources = vec![];
    files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut sources,
    );

    let mut keys = BTreeSet::new();
    for source in &sources {
        let code = source.split("#[cfg(test)]\nmod tests").next().unwrap();
        let code = code.split("#[cfg(test)]\r\nmod tests").next().unwrap();
        let starts_word = |at: usize| !code[..at].ends_with(|c: char| c.is_alphanumeric());
        for (at, start) in code.match_indices("t!(").filter(|(at, _)| starts_word(*at)) {
            let (text, _) = literal(code[at + start.len()..].trim_start());
            keys.insert(Key::Phrase(text));
        }
        for (at, _) in code
            .match_indices("tn!(")
            .filter(|(at, _)| starts_word(*at))
        {
            let after = &code[at..];
            let (one, after) = literal(&after[after.find('"').unwrap()..]);
            let (other, _) =
                literal(after.trim_start_matches(|c: char| c == ',' || c.is_whitespace()));
            keys.insert(Key::Plural(one, other));
        }
    }
    keys
}

/// The `{names}` in a text, in alphabetical order.
fn places(text: &str) -> Vec<&str> {
    let mut places: Vec<_> = text
        .split('{')
        .skip(1)
        .map(|rest| rest.split_once('}').expect("an end").0)
        .collect();
    places.sort_unstable();
    places.dedup();
    places
}

/// The library's texts that the app shows.
fn library_texts() -> BTreeSet<String> {
    let mut texts = BTreeSet::new();
    let mut add = |text: &str| {
        texts.insert(text.to_owned());
    };
    for spec in PidSpec::all() {
        add(spec.name);
        // The states of the fuel system; other values have a unit.
        for status in [0x00, 0x01, 0x02, 0x04, 0x08, 0x10] {
            let data = [vec![status], vec![0; spec.byte_count - 1]].concat();
            let value = spec.decode(&data).unwrap();
            if value.text.parse::<f64>().is_err() {
                add(&value.text);
            }
        }
    }
    for value in LiveValue::ALL {
        add(value.name());
    }
    for first in 0..=u8::MAX {
        if let Some(code) = Dtc::from_bytes([first, 1]) {
            add(code.system());
        }
        if let Some(name) = MonitorTests::monitor_name(first) {
            add(&name);
        }
        let (reason, _) = refusal(MissingReason::Refused { code: first }).unwrap();
        let Text::Known(reason) = reason else {
            panic!("{reason:?} isn't put into words")
        };
        add(&reason);
    }
    for demo in DemoScenario::ALL {
        add(demo.display_name());
        add(demo.description());
    }
    for choice in ThemeChoice::ALL {
        add(choice.label());
    }
    add(LanguageChoice::System.label());
    texts
}

#[test]
fn every_text_has_a_translation_and_every_translation_a_text() {
    let dictionary = french();
    let mut used = BTreeSet::new();
    for key in keys() {
        match key {
            Key::Phrase(text) => {
                let translated = dictionary.phrase(&text);
                let translated = translated.unwrap_or_else(|| panic!("no French for: {text}"));
                assert_eq!(places(translated), places(&text), "{text}");
                used.insert(text);
            }
            Key::Plural(one, other) => {
                let expected = [places(&one), places(&other)].concat();
                for form in ["one", "other"] {
                    let translated = dictionary.plural(&one, form);
                    let translated = translated.unwrap_or_else(|| panic!("no {form} for: {one}"));
                    for place in places(translated) {
                        assert!(expected.contains(&place), "{{{place}}} in: {translated}");
                    }
                }
                used.insert(one);
            }
        }
    }

    // What is left must be the library's: the code doesn't say it, so a text that has changed is found here.
    let others: BTreeSet<_> = dictionary
        .0
        .keys()
        .filter(|key| !used.contains(*key))
        .collect();
    let known = library_texts();
    let parts: BTreeSet<String> = known
        .iter()
        .flat_map(|text| text.split(", "))
        .map(|part| match part.rsplit_once(' ') {
            Some((before, number)) if number.parse::<u32>().is_ok() => format!("{before} {{n}}"),
            _ => part.to_owned(),
        })
        .collect();
    let elsewhere = MONTHS
        .iter()
        .chain(&SELF_TESTS)
        .chain(&NOT_SENT)
        .chain(&TEST_NAMES);
    let elsewhere: BTreeSet<_> = elsewhere.map(|text| (*text).to_owned()).collect();
    for other in others {
        assert!(
            known.contains(other) || parts.contains(other) || elsewhere.contains(other),
            "nothing says: {other}"
        );
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The names in the library's `readiness.rs`; `all_self_tests_have_a_french_name` asks the car for them.
const SELF_TESTS: [&str; 15] = [
    "Misfire",
    "Fuel system",
    "Components",
    "Catalyst",
    "Heated catalyst",
    "Evaporative system (EVAP)",
    "Secondary air system",
    "Oxygen sensor",
    "Oxygen sensor heater",
    "EGR / VVT system",
    "NMHC catalyst",
    "NOx / SCR aftertreatment",
    "Boost pressure",
    "Exhaust gas sensor",
    "Particulate filter (DPF)",
];

/// Why the library didn't send a typed command, in `guard.rs`.
const NOT_SENT: [&str; 4] = [
    "it is empty",
    "commands only have plain ASCII characters",
    "after it, a harmless request could change something in the car",
    "it holds a line break, so it is more than one command",
];

/// What a self-test measures: `test_name` in the library's `monitor_tests.rs`.
const TEST_NAMES: [&str; 12] = [
    "Voltage taken as the change from rich to lean",
    "Voltage taken as the change from lean to rich",
    "Low voltage the switching time is measured from",
    "High voltage the switching time is measured from",
    "Switching time, rich to lean",
    "Switching time, lean to rich",
    "Lowest voltage",
    "Highest voltage",
    "Time between two switches",
    "Length of a full cycle",
    "Average over the last 10 trips",
    "This trip or the last one",
];

#[test]
fn the_librarys_texts_are_translated() {
    let mut texts = library_texts();
    // This one has a better name here: see `codes::texts::monitor_name`.
    texts.extend(
        MONTHS
            .iter()
            .chain(&SELF_TESTS)
            .chain(&NOT_SENT)
            .chain(&TEST_NAMES)
            .map(|text| (*text).to_owned()),
    );
    for text in texts {
        // Each part of it; the same word in both languages counts.
        let dictionary = french();
        if dictionary.phrase(&text).is_some() {
            continue;
        }
        for part in text.split(", ") {
            let with_number = part
                .rsplit_once(' ')
                .map(|(before, _)| format!("{before} {{n}}"));
            assert!(
                dictionary.phrase(part).is_some()
                    || with_number.is_some_and(|key| dictionary.phrase(&key).is_some()),
                "no French for {part:?} of: {text}"
            );
        }
    }
}

#[test]
fn french_has_its_own_signs() {
    let texts = french()
        .0
        .values()
        .flat_map(|value| match value.as_object() {
            Some(forms) => forms.values().collect(),
            None => vec![value],
        });
    for text in texts.map(|text| text.as_str().unwrap()) {
        // A line must not start with one of these.
        for sign in [" :", " ;", " ?", " !", " »", "« ", "'", "\""] {
            assert!(!text.contains(sign), "{sign:?} in: {text}");
        }
    }
}

#[test]
fn speaks_the_computers_language_if_it_can() {
    for french in ["fr", "fr-FR", "fr-CA", "fr_FR.UTF-8", "FR"] {
        assert_eq!(Language::of_locale(french), Language::French, "{french}");
    }
    for other in ["en-US", "de-DE", "C", "", "fro", "frr-DE"] {
        assert_eq!(Language::of_locale(other), Language::English, "{other}");
    }
}

#[test]
fn a_text_is_put_into_words_when_it_is_shown() {
    let rows = |count| crate::tn!(count, "{count} row", "{count} rows");
    let text = crate::t!("Attempt {attempt}: {step}", attempt = 2_u32, step = rows(3));
    assert_eq!(text, "Attempt 2: 3 rows");
    assert_eq!([rows(0), rows(1)], ["0 rows", "1 row"]);

    speak(Language::French);
    assert_eq!(text, "Tentative 2\u{a0}: 3 lignes");
    // Zero is singular in French.
    assert_eq!(
        [rows(0), rows(1), rows(2)],
        ["0 ligne", "1 ligne", "2 lignes"]
    );
    let sentence = crate::t!("no answer").sentence().then(Text::raw("OK"));
    assert_eq!(sentence, "Pas de réponse. OK");
    // What isn't the app's or the library's stays as it is, also with a brace in it.
    assert_eq!(Text::raw("no answer"), "no answer");
    let typed = crate::t!("The command failed: {reason}.", reason = "{reason}");
    assert_eq!(typed, "La commande a échoué\u{a0}: {reason}.");
}

#[test]
fn a_name_of_the_library_is_known_by_its_parts() {
    let cases = [
        (
            "Oxygen sensor, bank 2, sensor 1",
            "Sonde lambda, banc 2, sonde 1",
        ),
        ("Misfires, cylinder 12", "Ratés d’allumage, cylindre 12"),
        ("Secondary air 3", "Air secondaire 3"),
        // With a comma of its own, and a number that isn't at the end.
        (
            "Switching time, rich to lean",
            "Temps de basculement, de riche à pauvre",
        ),
        (
            "Misfires, all cylinders",
            "Ratés d’allumage, tous les cylindres",
        ),
        // Such as a column of somebody else's trip file.
        ("Turbo 2, left", "Turbo 2, left"),
        ("", ""),
    ];
    for (english, translated) in cases {
        assert_eq!(Text::known(english), english);
        speak(Language::French);
        assert_eq!(Text::known(english), translated);
        speak(Language::English);
    }
}
