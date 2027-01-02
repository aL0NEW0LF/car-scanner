//! What the page with the fault codes says about what the car reports. The texts are those of the
//! Android app (`strings_codes.xml`, `strings_ecus.xml`).
//!
//! Several computers of a car may answer for the whole of it (engine, gearbox…). If one's answer is
//! missing, what the others say isn't the whole truth, and "No codes" would be a claim that nobody
//! made.

use obdii::{
    Dtc, FreezeFrame, MissingAnswer, MonitorStatus, PidSpec, PidValue, Readiness, TroubleCodes,
};

use super::why_missing;
use crate::units::DistanceUnit;
use crate::words::Text;
use crate::{t, tn};

/// Whose answers are missing and why, as part of a sentence. The computers are named by address, all
/// that the car tells.
pub fn missing_reasons(missing: &[MissingAnswer]) -> Text {
    let mut reasons: Vec<Text> = Vec::new();
    for answer in missing {
        let ecu = match answer.ecu.as_str() {
            "" => t!("one of the car's computers"),
            ecu => t!("computer {ecu}", ecu),
        };
        let reason = why_missing(answer.reason, ecu);
        if !reasons.contains(&reason) {
            reasons.push(reason);
        }
    }
    Text::joined(reasons, "; ")
}

/// One of the three lists of fault codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeList {
    Stored,
    Pending,
    Permanent,
}

/// What to show of a list.
#[derive(Debug, PartialEq, Eq)]
pub struct CodeListText<'a> {
    /// `None` if it can't be shown, not even as an empty one: the note says why.
    pub codes: Option<&'a [Dtc]>,
    pub note: Option<Text>,
}

impl CodeList {
    pub const ALL: [Self; 3] = [Self::Stored, Self::Pending, Self::Permanent];

    pub fn title(self) -> Text {
        match self {
            Self::Stored => t!("Stored codes"),
            Self::Pending => t!("Pending codes"),
            Self::Permanent => t!("Permanent codes"),
        }
    }

    pub fn description(self) -> Text {
        match self {
            Self::Stored => t!("Faults that the car has confirmed."),
            Self::Pending => {
                t!("Faults seen during this drive or the last one, not all of them confirmed yet.")
            }
            Self::Permanent => t!("Only the car can erase these."),
        }
    }

    fn service(self) -> u8 {
        match self {
            Self::Stored => 0x03,
            Self::Pending => 0x07,
            Self::Permanent => 0x0A,
        }
    }

    pub fn of(self, all: &TroubleCodes) -> CodeListText<'_> {
        let codes = match self {
            Self::Stored => Some(all.stored.as_slice()),
            Self::Pending => Some(all.pending.as_slice()),
            Self::Permanent => all.permanent.as_deref(),
        };
        self.text(codes, &all.missing)
    }

    fn text<'a>(self, codes: Option<&'a [Dtc]>, missing: &[MissingAnswer]) -> CodeListText<'a> {
        let is_empty = codes.is_none_or(<[Dtc]>::is_empty);
        let lost = missing.iter().filter(|one| one.service == self.service());
        let lost: Vec<MissingAnswer> = lost.cloned().collect();
        if lost.is_empty() {
            let note = match codes {
                None => Some(t!(
                    "They couldn't be read. Older cars often don't report them."
                )),
                // They are still there after a clear that worked, which would look as if it hadn't.
                Some(_) if self == Self::Permanent && !is_empty => Some(permanent_note()),
                Some(_) => None,
            };
            return CodeListText { codes, note };
        }
        let why = missing_reasons(&lost);
        if is_empty {
            let mut note = t!(
                "They couldn't all be read, so there may be some: {why}.",
                why
            );
            if self == Self::Stored {
                note = note.then(t!("Leave the ignition ON and click Read again."));
            }
            return CodeListText {
                codes: None,
                note: Some(note),
            };
        }
        let mut note = t!("There may be more codes: {why}.", why);
        if self == Self::Permanent {
            note = note.then(permanent_note());
        }
        CodeListText {
            codes,
            note: Some(note),
        }
    }
}

fn permanent_note() -> Text {
    t!(
        "Clearing the codes doesn't erase a permanent one. The car erases it by itself once its self-tests find the \
         fault gone, often after a few days of driving."
    )
}

/// The descriptions are in English only, as in the Android app.
pub fn meaning(code: Dtc) -> Text {
    match code.description() {
        Some(description) => Text::raw(description),
        None if code.is_manufacturer_specific() => {
            t!("Manufacturer-specific code: its meaning depends on the car maker.")
        }
        None => t!("No description in the offline list."),
    }
}

/// What to say about the freeze frame.
#[derive(Debug, PartialEq)]
pub struct FreezeFrameText<'a> {
    pub title: Text,
    pub details: Vec<Text>,
    pub values: &'a [PidValue],
}

pub fn freeze_frame(frame: Option<&FreezeFrame>) -> FreezeFrameText<'_> {
    let only = |title: Text| FreezeFrameText {
        title,
        details: vec![],
        values: &[],
    };
    let Some(frame) = frame else {
        return only(t!("No freeze frame could be read."));
    };
    let missing = missing_reasons(&frame.missing);
    let Some(code) = frame.dtc else {
        return only(if frame.missing.is_empty() {
            t!("None stored. The ECU saves one when it confirms a fault code.")
        } else {
            t!(
                "It couldn't be read, so there may be one: {missing}.",
                missing
            )
        });
    };
    let mut details = Vec::new();
    let description = code.description();
    details.extend(description.map(|text| {
        t!(
            "{name}: {value}",
            name = code.to_string(),
            value = text.as_ref()
        )
    }));
    let name = code.to_string();
    let has_only_zeros = has_only_zeros(&frame.values);
    let title = if has_only_zeros {
        t!(
            "The car saved {code} without the engine conditions: it gives 0 for every value.",
            code = name
        )
    } else {
        details.push(t!(
            "Shows whether the fault appeared cold or hot, at idle or under load, at what speed…"
        ));
        if frame.values.is_empty() {
            details.push(t!("Its values couldn't be read."));
        }
        t!("Engine conditions saved when {code} was set", code = name)
    };
    if !frame.missing.is_empty() {
        details.push(t!("There may be another one: {missing}.", missing));
    }
    FreezeFrameText {
        title,
        details,
        values: if has_only_zeros { &[] } else { &frame.values },
    }
}

/// Coolant and intake temperature, fuel trims, timing advance, barometric pressure and the ECU's
/// voltage.
const NEVER_ZERO: [u8; 9] = [0x05, 0x06, 0x07, 0x08, 0x09, 0x0E, 0x0F, 0x33, 0x42];

/// Some cars save only the fault code, and answer with zero bytes for every value. Decoded, they
/// look like engine conditions: a coolant at -40 °C, fuel trims of -100 %. Zeros alone don't tell,
/// since a few values can all be 0 at a standstill: one of them has to be impossible.
pub(super) fn has_only_zeros(values: &[PidValue]) -> bool {
    let is_zero = |value: &PidValue| {
        let spec = PidSpec::find(value.pid);
        spec.and_then(|spec| spec.decode(&vec![0; spec.byte_count]))
            .is_some_and(|zero| zero == *value)
    };
    values.iter().any(|value| NEVER_ZERO.contains(&value.pid)) && values.iter().all(is_zero)
}

/// What an inspection would think of the car.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Fails,
    /// Not ready, or nobody knows.
    Unsure,
    /// The car doesn't say anything about it.
    Nothing,
    Ready,
}

#[derive(Debug, PartialEq, Eq)]
pub struct VerdictText {
    pub verdict: Verdict,
    pub headline: Text,
    pub detail: Text,
}

pub fn verdict(readiness: Option<&Readiness>, status_reported: bool) -> VerdictText {
    let text = |verdict, headline: Text, detail: Text| VerdictText {
        verdict,
        headline,
        detail,
    };
    let Some(readiness) = readiness else {
        return if status_reported {
            text(
                Verdict::Unsure,
                t!("The check-engine light and the self-tests couldn't be read"),
                t!("The light may be on. Leave the ignition ON and click Read again."),
            )
        } else {
            text(
                Verdict::Nothing,
                t!("The car doesn't report its check-engine light or its self-tests"),
                t!(
                    "The light may be on. Look at the dashboard: it should come on with the ignition and go out once \
                     the engine is running."
                ),
            )
        };
    };
    let supported = readiness.supported().count();
    let incomplete = readiness.incomplete().count();
    if readiness.mil_on {
        text(
            Verdict::Fails,
            tn!(
                readiness.stored_code_count as usize,
                "Check-engine light ON ({count} stored code)",
                "Check-engine light ON ({count} stored codes)"
            ),
            t!("A lit check-engine light fails an emissions inspection. Fix the fault first."),
        )
    } else if !readiness.missing.is_empty() {
        // Neither the light nor the self-tests are known for the car then.
        let why = missing_reasons(&readiness.missing);
        text(
            Verdict::Unsure,
            t!("Not known for the whole car"),
            t!(
                "The check-engine light may be on and self-tests may be incomplete: {why}. Leave the ignition ON and \
                 click Read again.",
                why
            ),
        )
    } else if supported == 0 {
        text(
            Verdict::Nothing,
            no_self_tests(),
            t!(
                "The check-engine light is off, but without self-tests nothing here says whether the car is ready for \
                 an inspection."
            ),
        )
    } else if incomplete > 0 {
        text(
            Verdict::Unsure,
            tn!(
                incomplete,
                "Not ready: {count} of {supported} monitors incomplete",
                "Not ready: {count} of {supported} monitors incomplete",
                supported = supported
            ),
            t!("The check-engine light is off. Drive more before the inspection."),
        )
    } else {
        let headline = tn!(
            supported,
            "Ready: {count} supported monitor complete",
            "Ready: all {count} supported monitors complete"
        );
        text(Verdict::Ready, headline, t!("Check-engine light off."))
    }
}

fn no_self_tests() -> Text {
    t!("The car reports no self-tests")
}

/// What else is worth saying about the self-tests, one line each.
pub fn readiness_notes(readiness: &Readiness, distance: DistanceUnit) -> Vec<Text> {
    let mut notes = Vec::new();
    // Without the light, the verdict says so.
    if readiness.mil_on && !readiness.missing.is_empty() {
        notes.push(t!(
            "Some self-tests may be incomplete: {why}. Leave the ignition ON and click Read again.",
            why = missing_reasons(&readiness.missing)
        ));
    }
    notes.extend(since_clear(
        readiness.km_since_clear,
        readiness.warm_ups_since_clear,
        distance,
    ));
    if readiness.supported().next().is_none() {
        // The car reports none, which doesn't mean that they aren't fitted.
        if readiness.mil_on {
            notes.push(no_self_tests().sentence());
        }
    } else {
        let not_fitted = readiness.monitors.iter();
        let not_fitted = not_fitted.filter(|one| one.status == MonitorStatus::NotSupported);
        let names: Vec<_> = not_fitted.map(|one| monitor_name(one.name)).collect();
        if !names.is_empty() {
            let names = Text::joined(names, ", ");
            notes.push(t!("Not fitted on this engine: {names}.", names));
        }
    }
    if readiness.incomplete().next().is_some() {
        notes.push(t!(
            "Monitors reset when codes are cleared or the battery is disconnected. To complete them, start from cold \
             and drive 20–30 min mixing town driving, a stretch at a steady {speed} and some idling, then read again. EVAP \
             often needs a cold start with a part-full tank and can take several days.",
            speed = distance.steady_speed()
        ));
    }
    notes
}

fn since_clear(km: Option<u16>, warm_ups: Option<u8>, distance: DistanceUnit) -> Option<Text> {
    // The highest that the car can say.
    let or_more = |count: Text, is_highest: bool| match is_highest {
        true => t!("{count} or more", count),
        false => count,
    };
    let km = km.map(|km| or_more(Text::raw(distance.text(km)), km == u16::MAX));
    let warm_ups = warm_ups.map(|count| {
        let text = tn!(count.into(), "{count} warm-up", "{count} warm-ups");
        or_more(text, count == u8::MAX)
    });
    let counts: Vec<Text> = [km, warm_ups].into_iter().flatten().collect();
    (!counts.is_empty()).then(|| {
        let counts = Text::joined(counts, " · ");
        t!("Since codes were last cleared: {counts}.", counts)
    })
}

/// What newer editions of J1979 are said to use the place of the air conditioning's test for.
pub fn monitor_name(name: &'static str) -> Text {
    match name {
        "A/C refrigerant" => t!("Particulate filter (GPF) or A/C refrigerant"),
        name => Text::known(name),
    }
}

#[cfg(test)]
mod tests {
    use super::since_clear;
    use crate::units::DistanceUnit::{Kilometers, Miles};

    #[test]
    fn says_how_far_the_car_was_driven_since_the_codes_were_cleared() {
        let text = |km, warm_ups, unit| since_clear(km, warm_ups, unit).unwrap();
        let start = "Since codes were last cleared:";
        assert_eq!(
            text(Some(1873), Some(1), Kilometers),
            format!("{start} 1873 km · 1 warm-up.")
        );
        assert_eq!(text(Some(1873), None, Miles), format!("{start} 1164 mi."));
        // The car can't count any further.
        assert_eq!(
            text(Some(u16::MAX), Some(u8::MAX), Miles),
            format!("{start} 40722 mi or more · 255 warm-ups or more.")
        );
        assert_eq!(since_clear(None, None, Miles), None);
    }
}
