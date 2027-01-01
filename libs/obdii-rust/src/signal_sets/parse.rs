use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::str::FromStr;

use serde_json::{Map, Value};

use super::address::hex;
use super::{ModuleEntry, Scaling, Signal, SignalCommand, SignalFormat, SignalSet, YearFilter};

/// The text isn't a signal set, or nothing in it is written as it should be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseSignalSetError(String);

impl fmt::Display for ParseSignalSetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not a signal set: {}", self.0)
    }
}

impl Error for ParseSignalSetError {}

type Object = Map<String, Value>;
type Result<T> = std::result::Result<T, ParseSignalSetError>;

fn error<T>(reason: impl Into<String>) -> Result<T> {
    Err(ParseSignalSetError(reason.into()))
}

/// Reads the text of an OBDb file, in the format of `signalsets/v3`.
impl FromStr for SignalSet {
    type Err = ParseSignalSetError;

    fn from_str(json: &str) -> Result<Self> {
        let root: Value = match serde_json::from_str(json) {
            Ok(root) => root,
            Err(e) => return error(e.to_string()),
        };
        let Some(entries) = root.get("commands").and_then(Value::as_array) else {
            return error("it has no \"commands\"");
        };
        let mut commands = Vec::new();
        let mut malformed = None;
        for entry in entries {
            match object(entry).and_then(command) {
                Ok(command) => commands.extend(command),
                Err(e) => malformed = Some(e),
            }
        }
        if let (true, Some(error)) = (commands.is_empty(), malformed) {
            return Err(error);
        }
        let entries = root.get("ecu").and_then(Value::as_array);
        let modules = entries
            .into_iter()
            .flatten()
            .filter_map(|entry| object(entry).and_then(module).ok());
        Ok(Self {
            commands,
            modules: modules.collect(),
        })
    }
}

fn object(value: &Value) -> Result<&Object> {
    value
        .as_object()
        .map_or_else(|| error(format!("{value} isn't an object")), Ok)
}

fn module(entry: &Object) -> Result<ModuleEntry> {
    Ok(ModuleEntry {
        header: entry.required("hdr", Value::as_str)?.to_owned(),
        extended_address: entry.text("eax")?,
        receive_address: entry.text("rax")?,
        years: entry
            .optional("filter", Value::as_object)?
            .map(years)
            .transpose()?,
        module_type: entry.required("type", Value::as_str)?.to_owned(),
    })
}

/// `None` for a service that this library doesn't know.
fn command(entry: &Object) -> Result<Option<SignalCommand>> {
    let request = entry.required("cmd", Value::as_object)?;
    let mut services = request.keys();
    let (Some(key), None) = (services.next(), services.next()) else {
        return error("a \"cmd\" has to have one service");
    };
    let service = match key.as_str() {
        "01" => 0x01,
        "21" => 0x21,
        "22" => 0x22,
        _ => return Ok(None),
    };
    let digits = if service == 0x22 { 4 } else { 2 };
    let session = |key| -> Result<Option<u8>> {
        let session = entry.optional(key, Value::as_str)?;
        session.map(|text| number(text, 2)).transpose()
    };
    let signals = entry.optional("signals", Value::as_array)?;
    Ok(Some(SignalCommand {
        header: entry.required("hdr", Value::as_str)?.to_owned(),
        receive_address: entry.text("rax")?,
        extended_address: entry.text("eax")?,
        service,
        identifier: number(request.required(key, Value::as_str)?, digits)?,
        refresh_seconds: entry.required("freq", Value::as_f64)?,
        diagnostic_session: session("din")?,
        session_after: session("dout")?,
        protocol: entry.text("proto")?,
        years: entry
            .optional("filter", Value::as_object)?
            .map(years)
            .transpose()?,
        debug: entry.optional("dbg", Value::as_bool)?.unwrap_or(false),
        signals: (signals.into_iter().flatten())
            .map(|entry| object(entry).and_then(signal))
            .collect::<Result<_>>()?,
        priority: entry.text("pri")?,
        tester_address: entry.text("tst")?,
    }))
}

fn signal(entry: &Object) -> Result<Signal> {
    let format = entry.required("fmt", Value::as_object)?;
    let bits = |value: &Value| value.as_u64()?.try_into().ok();
    Ok(Signal {
        id: entry.required("id", Value::as_str)?.to_owned(),
        name: entry.required("name", Value::as_str)?.to_owned(),
        description: entry.text("description")?,
        path: entry.text("path")?,
        hidden: entry.optional("hidden", Value::as_bool)?.unwrap_or(false),
        suggested_metric: entry.text("suggestedMetric")?,
        bit_offset: format.optional("bix", bits)?.unwrap_or(0),
        bit_length: format.required("len", bits)?,
        format: match format.optional("map", Value::as_object)? {
            Some(map) => SignalFormat::Enumerated(states(map)?),
            None => SignalFormat::Scaled(scaling(format)?),
        },
    })
}

fn scaling(format: &Object) -> Result<Scaling> {
    let number = |key| format.optional(key, Value::as_f64);
    let flag = |key| format.optional(key, Value::as_bool);
    Ok(Scaling {
        lsb_first: flag("blsb")?.unwrap_or(false),
        signed: flag("sign")?.unwrap_or(false),
        min: number("min")?.unwrap_or(0.0),
        max: format.required("max", Value::as_f64)?,
        add: number("add")?.unwrap_or(0.0),
        mul: number("mul")?.unwrap_or(1.0),
        div: number("div")?.unwrap_or(1.0),
        unit: format.required("unit", Value::as_str)?.to_owned(),
        null_min: number("nullmin")?,
        null_max: number("nullmax")?,
    })
}

/// A state is its text, or an object with the text as its `value`.
fn states(map: &Object) -> Result<BTreeMap<i64, String>> {
    map.iter()
        .map(|(raw, state)| {
            let Ok(raw) = raw.parse() else {
                return error(format!("\"{raw}\" isn't a number"));
            };
            let text = match state {
                Value::String(text) => text.clone(),
                Value::Object(state) => state.required("value", Value::as_str)?.to_owned(),
                Value::Array(_) => return error(format!("{state} isn't a state")),
                other => other.to_string(),
            };
            Ok((raw, text))
        })
        .collect()
}

fn years(filter: &Object) -> Result<YearFilter> {
    let year = |value: &Value| value.as_i64()?.try_into().ok();
    let list = |value: &Value| value.as_array()?.iter().map(year).collect();
    Ok(YearFilter {
        from: filter.optional("from", year)?,
        to: filter.optional("to", year)?,
        years: filter.optional("years", list)?.unwrap_or_default(),
    })
}

/// Exactly this many hexadecimal digits.
fn number<T: TryFrom<u32>>(text: &str, digits: usize) -> Result<T> {
    let number = hex(text).filter(|_| text.len() == digits);
    match number.and_then(|number| number.try_into().ok()) {
        Some(number) => Ok(number),
        None => error(format!("\"{text}\" isn't {digits} hexadecimal digits")),
    }
}

/// Reads what is at a key. Something of another type is an error, and not missing: without its session
/// or the address of its reply, a command would be sent in another way than the file says.
trait Fields {
    fn optional<'a, T>(
        &'a self,
        key: &str,
        read: impl FnOnce(&'a Value) -> Option<T>,
    ) -> Result<Option<T>>;

    fn required<'a, T>(
        &'a self,
        key: &str,
        read: impl FnOnce(&'a Value) -> Option<T>,
    ) -> Result<T> {
        let value = self.optional(key, read)?;
        value.map_or_else(|| error(format!("something has no \"{key}\"")), Ok)
    }

    fn text(&self, key: &str) -> Result<Option<String>> {
        Ok(self.optional(key, Value::as_str)?.map(str::to_owned))
    }
}

impl Fields for Object {
    fn optional<'a, T>(
        &'a self,
        key: &str,
        read: impl FnOnce(&'a Value) -> Option<T>,
    ) -> Result<Option<T>> {
        match self.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => match read(value) {
                Some(result) => Ok(Some(result)),
                None => error(format!("\"{key}\" can't be {value}")),
            },
        }
    }
}
