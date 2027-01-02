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

/// Whose answers are missing and why, as part of a sentence. The computers are named by address, all
/// that the car tells.
pub fn missing_reasons(missing: &[MissingAnswer]) -> String {
    let mut reasons: Vec<String> = Vec::new();
    for answer in missing {
        let ecu = match answer.ecu.as_str() {
            "" => "one of the car's computers".to_owned(),
            ecu => format!("computer {ecu}"),
        };
        let reason = why_missing(answer.reason, &ecu);
        if !reasons.contains(&reason) {
            reasons.push(reason);
        }
    }
    reasons.join("; ")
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
    pub note: Option<String>,
}

impl CodeList {
    pub const ALL: [Self; 3] = [Self::Stored, Self::Pending, Self::Permanent];

    pub fn title(self) -> &'static str {
        match self {
            Self::Stored => "Stored codes",
            Self::Pending => "Pending codes",
            Self::Permanent => "Permanent codes",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Stored => "Faults that the car has confirmed.",
            Self::Pending => {
                "Faults seen during this drive or the last one, not all of them confirmed yet."
            }
            Self::Permanent => "Only the car can erase these.",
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
                None => Some("They couldn't be read. Older cars often don't report them.".into()),
                // They are still there after a clear that worked, which would look as if it hadn't.
                Some(_) if self == Self::Permanent && !is_empty => Some(PERMANENT_NOTE.into()),
                Some(_) => None,
            };
            return CodeListText { codes, note };
        }
        let why = missing_reasons(&lost);
        if is_empty {
            let again = match self {
                Self::Stored => " Leave the ignition ON and click Read again.",
                _ => "",
            };
            let note = format!("They couldn't all be read, so there may be some: {why}.{again}");
            return CodeListText {
                codes: None,
                note: Some(note),
            };
        }
        let mut note = format!("There may be more codes: {why}.");
        if self == Self::Permanent {
            note = format!("{note} {PERMANENT_NOTE}");
        }
        CodeListText {
            codes,
            note: Some(note),
        }
    }
}

const PERMANENT_NOTE: &str = "Clearing the codes doesn't erase a permanent one. The car erases it by itself once its \
                              self-tests find the fault gone, often after a few days of driving.";

pub fn meaning(code: Dtc) -> String {
    match code.description() {
        Some(description) => description.into_owned(),
        None if code.is_manufacturer_specific() => {
            "Manufacturer-specific code: its meaning depends on the car maker.".into()
        }
        None => "No description in the offline list.".into(),
    }
}

/// What to say about the freeze frame.
#[derive(Debug, PartialEq)]
pub struct FreezeFrameText<'a> {
    pub title: String,
    pub details: Vec<String>,
    pub values: &'a [PidValue],
}

pub fn freeze_frame(frame: Option<&FreezeFrame>) -> FreezeFrameText<'_> {
    let only = |title: String| FreezeFrameText {
        title,
        details: vec![],
        values: &[],
    };
    let Some(frame) = frame else {
        return only("No freeze frame could be read.".into());
    };
    let missing = missing_reasons(&frame.missing);
    let Some(code) = frame.dtc else {
        return only(if missing.is_empty() {
            "None stored. The ECU saves one when it confirms a fault code.".into()
        } else {
            format!("It couldn't be read, so there may be one: {missing}.")
        });
    };
    let mut details = Vec::new();
    details.extend(code.description().map(|text| format!("{code}: {text}")));
    let has_only_zeros = has_only_zeros(&frame.values);
    let title = if has_only_zeros {
        format!("The car saved {code} without the engine conditions: it gives 0 for every value.")
    } else {
        details.push(
            "Shows whether the fault appeared cold or hot, at idle or under load, at what speed…"
                .into(),
        );
        if frame.values.is_empty() {
            details.push("Its values couldn't be read.".into());
        }
        format!("Engine conditions saved when {code} was set")
    };
    if !missing.is_empty() {
        details.push(format!("There may be another one: {missing}."));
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
    pub headline: String,
    pub detail: String,
}

pub fn verdict(readiness: Option<&Readiness>, status_reported: bool) -> VerdictText {
    let text = |verdict, headline: String, detail: String| VerdictText {
        verdict,
        headline,
        detail,
    };
    let Some(readiness) = readiness else {
        return if status_reported {
            text(
                Verdict::Unsure,
                "The check-engine light and the self-tests couldn't be read".into(),
                "The light may be on. Leave the ignition ON and click Read again.".into(),
            )
        } else {
            text(
                Verdict::Nothing,
                "The car doesn't report its check-engine light or its self-tests".into(),
                "The light may be on. Look at the dashboard: it should come on with the ignition and go out once the \
                 engine is running."
                    .into(),
            )
        };
    };
    let supported = readiness.supported().count();
    let incomplete = readiness.incomplete().count();
    if readiness.mil_on {
        let count = readiness.stored_code_count;
        let codes = if count == 1 { "code" } else { "codes" };
        text(
            Verdict::Fails,
            format!("Check-engine light ON ({count} stored {codes})"),
            "A lit check-engine light fails an emissions inspection. Fix the fault first.".into(),
        )
    } else if !readiness.missing.is_empty() {
        // Neither the light nor the self-tests are known for the car then.
        let why = missing_reasons(&readiness.missing);
        text(
            Verdict::Unsure,
            "Not known for the whole car".into(),
            format!(
                "The check-engine light may be on and self-tests may be incomplete: {why}. Leave the ignition ON and \
                 click Read again."
            ),
        )
    } else if supported == 0 {
        text(
            Verdict::Nothing,
            NO_SELF_TESTS.into(),
            "The check-engine light is off, but without self-tests nothing here says whether the car is ready for an \
             inspection."
                .into(),
        )
    } else if incomplete > 0 {
        text(
            Verdict::Unsure,
            format!("Not ready: {incomplete} of {supported} monitors incomplete"),
            "The check-engine light is off. Drive more before the inspection.".into(),
        )
    } else {
        let headline = if supported == 1 {
            "Ready: 1 supported monitor complete".into()
        } else {
            format!("Ready: all {supported} supported monitors complete")
        };
        text(Verdict::Ready, headline, "Check-engine light off.".into())
    }
}

const NO_SELF_TESTS: &str = "The car reports no self-tests";

/// What else is worth saying about the self-tests, one line each.
pub fn readiness_notes(readiness: &Readiness, distance: DistanceUnit) -> Vec<String> {
    let mut notes = Vec::new();
    // Without the light, the verdict says so.
    if readiness.mil_on && !readiness.missing.is_empty() {
        notes.push(format!(
            "Some self-tests may be incomplete: {}. Leave the ignition ON and click Read again.",
            missing_reasons(&readiness.missing)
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
            notes.push(format!("{NO_SELF_TESTS}."));
        }
    } else {
        let not_fitted = readiness.monitors.iter();
        let not_fitted = not_fitted.filter(|one| one.status == MonitorStatus::NotSupported);
        let names: Vec<_> = not_fitted.map(|one| monitor_name(one.name)).collect();
        if !names.is_empty() {
            notes.push(format!("Not fitted on this engine: {}.", names.join(", ")));
        }
    }
    if readiness.incomplete().next().is_some() {
        notes.push(format!(
            "Monitors reset when codes are cleared or the battery is disconnected. To complete them, start from cold \
             and drive 20–30 min mixing town driving, a stretch at a steady {} and some idling, then read again. EVAP \
             often needs a cold start with a part-full tank and can take several days.",
            distance.steady_speed()
        ));
    }
    notes
}

fn since_clear(km: Option<u16>, warm_ups: Option<u8>, distance: DistanceUnit) -> Option<String> {
    let or_more = |is_highest: bool| if is_highest { " or more" } else { "" };
    let km = km.map(|km| format!("{}{}", distance.text(km), or_more(km == u16::MAX)));
    let warm_ups = warm_ups.map(|count| {
        let unit = if count == 1 { "warm-up" } else { "warm-ups" };
        format!("{count} {unit}{}", or_more(count == u8::MAX))
    });
    let counts: Vec<String> = [km, warm_ups].into_iter().flatten().collect();
    (!counts.is_empty()).then(|| format!("Since codes were last cleared: {}.", counts.join(" · ")))
}

/// What newer editions of J1979 are said to use the place of the air conditioning's test for.
pub fn monitor_name(name: &'static str) -> &'static str {
    match name {
        "A/C refrigerant" => "Particulate filter (GPF) or A/C refrigerant",
        name => name,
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
