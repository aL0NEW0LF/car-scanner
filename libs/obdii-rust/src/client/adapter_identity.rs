//! What the adapter is and can do, found out by asking it.

use std::collections::BTreeMap;
use std::time::Duration;

use super::target::Target;
use super::{ObdClient, is_accepted, optional, parse_voltage};
use crate::ObdError;

/// What kind of adapter [`ObdClient::identify_adapter`] found, judged by how it answers and not by
/// its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AdapterFamily {
    /// An STN chip (STN11xx, STN21xx, STN22xx: the OBDLink adapters and others), or an adapter that
    /// answers like one. They keep to the ELM327's commands and add their own.
    Stn,
    /// It answers the way Elm Electronics' ELM327 of the version it claims does. A faithful copy
    /// can't be told from the original.
    Elm327,
    /// There is evidence that it isn't the ELM327 it claims to be: Elm Electronics never made that
    /// version (such as 1.5), or it refuses a command that version has, or it accepts one no ELM327
    /// has. Most inexpensive adapters are like this. It says nothing about how well the adapter
    /// reads the standard OBD-II data.
    Clone,
    /// It didn't answer enough to tell.
    Unknown,
}

/// Something an adapter can do or not, that this library makes use of.
///
/// That an adapter accepts a command is all that can be found out without a car that needs it: a
/// clone may accept one and ignore it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum AdapterCapability {
    /// CAN extended addressing (`AT CEA`): the first data byte of each frame names the module, as in
    /// BMW and Mini cars. Without it, their modules can't be reached, only the standard OBD-II data.
    ExtendedAddressing,
    /// Flow control set by hand (`AT FC SM`), which [`ObdClient::module`] uses for a
    /// [`ModuleAddress`](crate::ModuleAddress) whose two IDs aren't 8 apart. Without it, such a
    /// module's replies longer than one frame (names, part numbers, lists of fault codes) may be
    /// missing. Other modules aren't affected.
    CustomFlowControl,
    /// Measuring the voltage at the OBD port: see [`ObdClient::read_battery_voltage`].
    BatteryVoltage,
    /// Showing which ECU sent a reply (`AT H1`). Without it, the replies of several ECUs to one
    /// request can't be told apart. Only known after [`ObdClient::connect`], which turns it on.
    Headers,
}

/// What the connected adapter is and can do: see [`ObdClient::identify_adapter`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AdapterIdentity {
    /// What kind of adapter it is.
    pub family: AdapterFamily,
    /// The firmware of an [`AdapterFamily::Stn`] adapter, e.g. "STN2120 v5.6.19"; `None` for the
    /// others.
    pub firmware: Option<String>,
    /// What the adapter calls itself: "OBDLink MX+ r3.2.1", or on most others "OBDII to RS232
    /// Interpreter". `None` if it doesn't say. Anything in it that could be a serial number is left
    /// out.
    pub description: Option<String>,
    /// Whether the adapter accepts what each capability needs. One that couldn't be found out is
    /// missing.
    pub capabilities: BTreeMap<AdapterCapability, bool>,
}

impl AdapterIdentity {
    /// Whether the adapter accepts what `capability` needs; `None` if that isn't known.
    pub fn supports(&self, capability: AdapterCapability) -> Option<bool> {
        self.capabilities.get(&capability).copied()
    }
}

/// Adapters answer these commands themselves, well within this.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(1);

const REFUSED: &str = "?";

/// The command that shows each capability, harmless on its own: the last two turn off what is off
/// by default. From the oldest to the one that a clone is least likely to know.
const COMMANDS: [(AdapterCapability, &str); 3] = [
    (AdapterCapability::BatteryVoltage, "ATRV"),
    (AdapterCapability::CustomFlowControl, "ATFCSM0"),
    (AdapterCapability::ExtendedAddressing, "ATCEA"),
];

/// The versions Elm Electronics released, oldest first. There will be no others: the company closed
/// in 2022.
const ELM_VERSIONS: [&str; 13] = [
    "1.0", "1.0a", "1.1", "1.2", "1.2a", "1.3", "1.3a", "1.4", "1.4b", "2.0", "2.1", "2.2", "2.3",
];

impl ObdClient {
    /// Finds out what the adapter is and can do, by asking it: the version a clone claims says
    /// little about the commands it has. Call it once after [`connect`](Self::connect). It sends 6
    /// short commands (7 to an STN chip) that the adapter answers itself, without a word to the car,
    /// and other requests can run in between.
    ///
    /// The commands only ask, or turn off what is off already, so nothing is left changed in the
    /// adapter: settings typed for [`send_raw`](Self::send_raw) are set again for its next request.
    /// Serial numbers are not asked for.
    ///
    /// Some clones go silent on commands they don't know. The first silence ends the questions, and
    /// what is left stays unknown. The next request then waits up to 1.5 seconds longer, to stay in
    /// step with the adapter.
    ///
    /// ```
    /// use obdii::{AdapterCapability, AdapterFamily, ObdClient};
    /// # use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
    ///
    /// # async_io::block_on(async {
    /// # let transport =
    /// #     SimulatedElm327::new(DemoScenario::FlakyClone).with_time(SimulatedTime::new());
    /// let client = ObdClient::new(transport);
    /// client.connect().await?;
    ///
    /// let adapter = client.identify_adapter().await?;
    /// if adapter.supports(AdapterCapability::ExtendedAddressing) == Some(false) {
    ///     println!("It can't reach the modules of a BMW");
    /// }
    /// # assert_eq!(adapter.family, AdapterFamily::Clone);
    /// # Ok::<(), obdii::ObdError>(())
    /// # }).unwrap();
    /// ```
    ///
    /// # Errors
    ///
    /// [`ObdError::ConnectionLost`] if the link fails. An adapter that doesn't answer isn't an
    /// error.
    pub async fn identify_adapter(&self) -> Result<AdapterIdentity, ObdError> {
        Questions {
            client: self,
            has_stopped: false,
        }
        .ask()
        .await
    }

    /// Whether the adapter accepted `ATH1`; `None` before connecting.
    fn headers_accepted(&self) -> Option<bool> {
        let car = self.car();
        (!car.supported_pids.is_empty()).then_some(car.headers)
    }
}

struct Questions<'a> {
    client: &'a ObdClient,
    /// The adapter went silent, or its replies can't be trusted any more.
    has_stopped: bool,
}

impl Questions<'_> {
    async fn ask(mut self) -> Result<AdapterIdentity, ObdError> {
        let version = self.reply("ATI").await?;
        let version = version.and_then(|lines| lines.iter().find_map(|line| claimed_version(line)));
        let mut capabilities = BTreeMap::new();
        for (capability, command) in COMMANDS {
            if let Some(accepted) = self.accepts(command).await? {
                capabilities.insert(capability, accepted);
            }
        }
        if let Some(accepted) = self.client.headers_accepted() {
            capabilities.insert(AdapterCapability::Headers, accepted);
        }
        let description = self.describe("AT@1").await?;

        // No ELM327 knows this one.
        let to_stn = self.reply("STI").await?.unwrap_or_default();
        if let Some(firmware) = to_stn.iter().find_map(|line| stn_firmware(line)) {
            return Ok(AdapterIdentity {
                family: AdapterFamily::Stn,
                firmware: Some(firmware),
                description: self.describe("STDI").await?.or(description),
                capabilities,
            });
        }
        let accepts_anything = is_accepted(&to_stn);
        if accepts_anything {
            // So its other OKs mean nothing.
            let was_asked = |capability| COMMANDS.iter().any(|&(asked, _)| asked == capability);
            capabilities.retain(|&capability, accepted| !(*accepted && was_asked(capability)));
        }

        let is_clone = accepts_anything
            || (version.as_deref())
                .is_some_and(|claimed| isnt_what_it_claims(claimed, &capabilities));
        let family = if is_clone {
            AdapterFamily::Clone
        } else if version.is_some() && to_stn.iter().any(|line| line == REFUSED) {
            AdapterFamily::Elm327
        } else {
            AdapterFamily::Unknown
        };
        Ok(AdapterIdentity {
            family,
            firmware: None,
            description,
            capabilities,
        })
    }

    /// Whether the adapter knows `command`; `None` if its reply doesn't tell.
    async fn accepts(&mut self, command: &str) -> Result<Option<bool>, ObdError> {
        let Some(lines) = self.reply(command).await? else {
            return Ok(None);
        };
        if is_accepted(&lines) || lines.iter().any(|line| parse_voltage(line).is_some()) {
            return Ok(Some(true));
        }
        if lines.iter().any(|line| line == REFUSED) {
            return Ok(Some(false));
        }
        // Maybe the late reply to something else: the next ones could be off by one too.
        self.client.elm.mark_desynchronised().await;
        self.has_stopped = true;
        Ok(None)
    }

    async fn describe(&mut self, command: &str) -> Result<Option<String>, ObdError> {
        let lines = self.reply(command).await?.unwrap_or_default();
        let line = lines.iter().find(|line| *line != REFUSED && *line != "OK");
        Ok(line.and_then(|line| without_serial_numbers(line)))
    }

    /// The adapter is pointed at all ECUs first: turning off a setting that a module or a typed
    /// command needs would go unnoticed.
    async fn reply(&mut self, command: &str) -> Result<Option<Vec<String>>, ObdError> {
        if self.has_stopped {
            return Ok(None);
        }
        let reply = self.client.send(Target::AllEcus, command, ANSWER_TIMEOUT);
        let reply = optional(reply.await)?;
        self.has_stopped = reply.is_none();
        Ok(reply)
    }
}

fn isnt_what_it_claims(version: &str, capabilities: &BTreeMap<AdapterCapability, bool>) -> bool {
    let age = |version: &str| ELM_VERSIONS.iter().position(|&known| known == version);
    // The version that brought each capability.
    let since = |capability| match capability {
        AdapterCapability::BatteryVoltage | AdapterCapability::Headers => "1.0",
        AdapterCapability::CustomFlowControl => "1.1",
        AdapterCapability::ExtendedAddressing => "1.4",
    };
    let Some(claimed) = age(version) else {
        return true;
    };
    capabilities
        .iter()
        .any(|(&capability, &accepted)| !accepted && age(since(capability)) <= Some(claimed))
}

/// The "1.4b" of "ELM327 v1.4b".
fn claimed_version(line: &str) -> Option<String> {
    const NAME: &str = "elm327";
    let line = line.to_ascii_lowercase();
    line.match_indices(NAME).find_map(|(start, _)| {
        let version = line[start + NAME.len()..].trim_start();
        let version = version.strip_prefix('v').unwrap_or(version);
        let (whole, rest) = version.split_once('.')?;
        let decimals = count_digits(rest);
        if whole.is_empty() || count_digits(whole) < whole.len() || decimals == 0 {
            return None;
        }
        let letter = rest[decimals..].starts_with(|c: char| c.is_ascii_lowercase());
        let end = whole.len() + 1 + decimals + usize::from(letter);
        Some(version[..end].to_owned())
    })
}

/// "STN2120 v5.6.19", or only the chip if no version follows.
fn stn_firmware(line: &str) -> Option<String> {
    const CHIP: usize = "STN2120".len();
    let lowercase = line.to_ascii_lowercase();
    lowercase.match_indices("stn").find_map(|(start, name)| {
        let end = start + CHIP;
        if count_digits(&lowercase[start + name.len()..]) < CHIP - name.len() {
            return None;
        }
        Some(line[start..end + version_length(&lowercase[end..])].to_owned())
    })
}

/// How much of `text` is a version such as " v5.6.19".
fn version_length(text: &str) -> usize {
    let version = text.trim_start();
    let spaces = text.len() - version.len();
    let Some(numbers) = version.strip_prefix('v').filter(|_| spaces > 0) else {
        return 0;
    };
    let mut length = 0;
    for part in numbers.split('.') {
        let digits = count_digits(part);
        if digits == 0 {
            break;
        }
        length += digits + 1; // with the v or the point before it
        if digits < part.len() {
            break;
        }
    }
    if length == 0 { 0 } else { spaces + length }
}

fn count_digits(text: &str) -> usize {
    text.bytes().take_while(u8::is_ascii_digit).count()
}

/// The words of `line` that can't hold a serial number. Those of STN adapters have 12 digits; chip
/// names have 4, and revisions fewer.
fn without_serial_numbers(line: &str) -> Option<String> {
    let has_serial_number =
        |word: &str| (word.as_bytes().windows(5)).any(|part| part.iter().all(u8::is_ascii_digit));
    let words: Vec<&str> = line
        .split(' ')
        .filter(|word| !has_serial_number(word))
        .collect();
    let text = words.join(" ");
    (!text.trim().is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_found_in_what_adapters_say() {
        for (line, version) in [
            ("ELM327 v1.4b", Some("1.4b")),
            ("elm327v2.1", Some("2.1")),
            ("ELM327  V2.3", Some("2.3")),
            ("ELM327 1.3A", Some("1.3a")),
            ("ELM327, not ELM327 v1.0", Some("1.0")),
            ("ELM327 v1.5.2", Some("1.5")),
            ("ELM327 v10.12", Some("10.12")),
            ("ELM327 v1", None),
            ("ELM327 v1.", None),
            ("ELM327 v.5", None),
            ("ELM327 vx.5", None),
            ("ELM327", None),
            ("OBDII v1.5", None),
            ("\u{e9}ELM327 v2.1\u{e9}", Some("2.1")),
        ] {
            assert_eq!(claimed_version(line).as_deref(), version, "{line}");
        }
        for (line, firmware) in [
            ("STN2120 v5.6.19", Some("STN2120 v5.6.19")),
            ("stn1110 V4.0.1 beta", Some("stn1110 V4.0.1")),
            ("STN1110  v4", Some("STN1110  v4")),
            ("STN1110 v4.0b", Some("STN1110 v4.0")),
            ("STN1110 v4..1", Some("STN1110 v4")),
            ("STN1110 v4.", Some("STN1110 v4")),
            ("STN1110v4.0", Some("STN1110")),
            ("STN1110 version 4", Some("STN1110")),
            ("STN11105", Some("STN1110")),
            ("STN111", None),
            ("STN", None),
            ("an STN, STN2255", Some("STN2255")),
            ("STN\u{e9}\u{e9}", None),
            ("?", None),
        ] {
            assert_eq!(stn_firmware(line).as_deref(), firmware, "{line}");
        }
        for (line, kept) in [
            ("OBDLink r3.2.1", Some("OBDLink r3.2.1")),
            ("STN2120 1234", Some("STN2120 1234")),
            ("A12345B OBD", Some("OBD")),
            ("12345", None),
            (" ", None),
            ("", None),
        ] {
            assert_eq!(without_serial_numbers(line).as_deref(), kept, "{line}");
        }
    }
}
