//! Where the adapter sends requests, and which replies it shows.

use std::time::Duration;

use super::{is_accepted, optional, rejected};
use crate::frame_parser::Bus;
use crate::{Elm327, ModuleAddress, ObdError};

/// The priority bits of standard 29-bit requests (`18DB33F1`), the adapter's default.
const RESET_PRIORITY: &str = "ATCP18";

/// Back to the adapter's own flow control.
const AUTOMATIC_FLOW_CONTROL: &str = "ATFCSM0";

const NO_REPLY: &str = "(no reply)";

/// Adapter commands that change where requests go or which replies are shown, each with the command
/// that takes it back; `None` if setting the header and `ATAR` does. `ATCFC` comes before `ATCF`,
/// its prefix.
const SETTINGS: [(&str, Option<&str>); 15] = [
    ("ATSH", None),
    ("ATCRA", None),
    ("ATAR", None),
    ("ATSR", None),
    ("ATRA", None),
    ("ATCFC", Some("ATCFC1")),
    ("ATCF", Some("ATCRA")),
    ("ATCM", Some("ATCRA")),
    ("ATCP", Some(RESET_PRIORITY)),
    ("ATTA", Some("ATTAF1")),
    ("ATFCSH", Some(AUTOMATIC_FLOW_CONTROL)),
    ("ATFCSD", Some(AUTOMATIC_FLOW_CONTROL)),
    ("ATFCSM", Some(AUTOMATIC_FLOW_CONTROL)),
    ("ATCEA", Some("ATCEA")),
    ("STCAF", Some("STCAF0")),
];

/// Whom a request is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    /// Every ECU (7DF), with replies from the OBD range: the adapter's defaults.
    AllEcus,
    Module(ModuleAddress),
    /// Where the settings that the user typed point. Only typed requests go there.
    Typed,
}

/// The kind of setting that a typed `command` changes, and what takes it back.
#[derive(Debug, Clone, Copy)]
pub(super) struct Setting {
    kind: &'static str,
    undo: Option<&'static str>,
}

impl Setting {
    pub fn changed_by(command: &str) -> Option<Self> {
        let (kind, undo) = SETTINGS
            .into_iter()
            .find(|(kind, _)| command.starts_with(kind))?;
        Some(Self { kind, undo })
    }
}

/// How sure it is that a setting for a module was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Certainty {
    /// The adapter confirmed it.
    Made,
    /// Sent, without an answer.
    MaybeMade,
    /// The same, and any other request could then change something in the car: see
    /// [`ModuleAddress::refusal`].
    MaybeMadeAndRisky,
}

/// The adapter, and what of the car decides how to set it up.
#[derive(Debug, Clone, Copy)]
pub(super) struct Adapter<'a> {
    pub elm: &'a Elm327,
    pub timeout: Duration,
    pub bus: Bus,
    /// The adapter's number for the protocol, if it could tell.
    pub protocol_number: Option<char>,
}

impl Adapter<'_> {
    async fn send(&self, command: &str) -> Result<Vec<String>, ObdError> {
        self.elm.send_timeout(command, self.timeout).await
    }

    /// Sends a command that must be accepted.
    async fn set_up(&self, command: &str) -> Result<(), ObdError> {
        let lines = self.send(command).await?;
        if is_accepted(&lines) {
            Ok(())
        } else {
            Err(rejected(command, &lines))
        }
    }

    /// Sends a command that older or clone adapters may not know. False if they don't: carry on
    /// without it.
    async fn set_up_optional(&self, command: &str) -> Result<bool, ObdError> {
        Ok(optional(self.send(command).await)?.is_some_and(|lines| is_accepted(&lines)))
    }

    /// Sends a command that the module at `address` can't be reached without.
    async fn set_up_for(&self, address: ModuleAddress, command: &str) -> Result<(), ObdError> {
        let unsupported = |reply: String| ObdError::UnsupportedAddress {
            address,
            command: command.to_owned(),
            reply,
        };
        let lines = match self.send(command).await {
            // Some clones don't even show a prompt after a command that they don't know.
            Err(ObdError::Timeout { .. }) => return Err(unsupported(NO_REPLY.to_owned())),
            lines => lines?,
        };
        if is_accepted(&lines) {
            Ok(())
        } else if is_not_known(&lines) {
            Err(unsupported(lines.join(" / ")))
        } else {
            Err(rejected(command, &lines))
        }
    }

    /// The header that the adapter uses by default for OBD requests on this protocol. `None` if it
    /// couldn't say which K-line or J1850 protocol it is: a wrong one would reach no ECU.
    fn functional_header(&self) -> Option<&'static str> {
        match (self.bus, self.protocol_number) {
            (Bus::Can11, _) => Some("7DF"),
            (Bus::Can29, _) => Some("DB33F1"),
            (Bus::Legacy, Some('1')) => Some("616AF1"),
            (Bus::Legacy, Some('2' | '3')) => Some("686AF1"),
            // The adapter puts the length in place of the 1. With a 0 there, it would add a fourth
            // byte for it.
            (Bus::Legacy, Some('4' | '5')) => Some("C133F1"),
            (Bus::Legacy, _) => None,
        }
    }
}

/// `?`: the adapter doesn't know the command, so it changed nothing.
fn is_not_known(lines: &[String]) -> bool {
    lines.iter().any(|line| line == "?")
}

/// Where the adapter points, and what it takes to point it elsewhere.
///
/// A future can be dropped between two commands, so **this is changed before each command that it
/// is about, and never says more than the adapter confirmed**.
#[derive(Debug)]
pub(super) struct Pointer {
    /// `None` while it is being changed, and if that didn't work: anything is possible then.
    at: Option<Target>,
    /// The settings that make up [`Target::Typed`], by kind, in the order typed.
    typed: Vec<(&'static str, String)>,
    /// What takes them back, beyond setting the header and the filter.
    undo_typed: Vec<&'static str>,
    /// What takes back settings for one module that would spoil any other request, such as an
    /// extended address in front of it.
    undo_module: Vec<(&'static str, Certainty)>,
}

impl Pointer {
    /// At the adapter's defaults.
    pub fn at_defaults() -> Self {
        Self {
            at: Some(Target::AllEcus),
            typed: vec![],
            undo_typed: vec![],
            undo_module: vec![],
        }
    }

    /// The adapter may still have the header, filter or address of a module from an earlier
    /// connection.
    pub fn in_doubt() -> Self {
        let mut undo_module: Vec<(&str, Certainty)> = Vec::new();
        for undo in SETTINGS.into_iter().filter_map(|(_, undo)| undo) {
            if undo_module.iter().all(|&(known, _)| known != undo) {
                undo_module.push((undo, Certainty::MaybeMade));
            }
        }
        Self {
            at: None,
            undo_module,
            ..Self::at_defaults()
        }
    }

    /// Where typed requests go.
    pub fn typed_target(&self) -> Target {
        if self.typed.is_empty() {
            Target::AllEcus
        } else {
            Target::Typed
        }
    }

    /// Sends a `command` that the user typed and that changes `setting`. Point at
    /// [`typed_target`](Self::typed_target) first.
    pub async fn change(
        &mut self,
        elm: &Elm327,
        setting: Setting,
        command: &str,
        timeout: Duration,
    ) -> Result<Vec<String>, ObdError> {
        self.at = None; // until the adapter confirms it
        if let Some(undo) = setting.undo.filter(|undo| !self.undo_typed.contains(undo)) {
            self.undo_typed.push(undo);
        }
        let lines = elm.send_timeout(command, timeout).await?;
        if is_accepted(&lines) {
            // The latest goes last: ATAR and ATCRA replace each other.
            self.typed.retain(|(kind, _)| *kind != setting.kind);
            self.typed.push((setting.kind, command.to_owned()));
            self.at = Some(Target::Typed);
        }
        Ok(lines)
    }

    /// Points the adapter at `target`, if it isn't already. Until every setting is confirmed, a
    /// request must not be sent.
    pub async fn point_at(&mut self, adapter: Adapter<'_>, target: Target) -> Result<(), ObdError> {
        if self.at == Some(target) {
            return Ok(());
        }
        match target {
            Target::AllEcus => self.point_at_all_ecus(adapter).await?,
            Target::Module(address) => self.point_at_module(adapter, address).await?,
            Target::Typed => {
                // What was typed goes on top of the defaults.
                if self.at != Some(Target::AllEcus) {
                    self.point_at_all_ecus(adapter).await?;
                }
                self.at = None;
                for (_, command) in &self.typed {
                    adapter.set_up(command).await?;
                }
            }
        }
        self.at = Some(target);
        Ok(())
    }

    async fn point_at_all_ecus(&mut self, adapter: Adapter<'_>) -> Result<(), ObdError> {
        let left = self.leave(adapter).await?;
        // The priority bits come first: a header typed with 8 digits changes them too.
        if adapter.bus == Bus::Can29 && !left.undone.contains(&RESET_PRIORITY) {
            adapter.set_up_optional(RESET_PRIORITY).await?;
        }
        if let Some(header) = adapter.functional_header() {
            adapter.set_up(&format!("ATSH{header}")).await?;
        }
        adapter.set_up("ATAR").await?;
        if left.has_custom_flow_control() {
            adapter.set_up_optional(AUTOMATIC_FLOW_CONTROL).await?;
        }
        Ok(())
    }

    async fn point_at_module(
        &mut self,
        adapter: Adapter<'_>,
        address: ModuleAddress,
    ) -> Result<(), ObdError> {
        let left = self.leave(adapter).await?;
        if address.needs_own_flow_control() {
            return self.point_at_special_module(adapter, address, &left).await;
        }
        // A header typed with 8 digits may have left other priority bits.
        let is_priority_unknown = matches!(left.from, None | Some(Target::Typed));
        if adapter.bus == Bus::Can29
            && is_priority_unknown
            && !left.undone.contains(&RESET_PRIORITY)
        {
            adapter.set_up_optional(RESET_PRIORITY).await?;
        }
        adapter
            .set_up(&format!("ATSH{}", address.header_hex()))
            .await?;
        adapter
            .set_up(&format!("ATCRA{}", address.response_hex()))
            .await?;
        if !address.is_standard_pair() {
            // Automatic flow control may not reach this module. Clones without these commands may
            // then miss replies longer than one frame.
            adapter
                .set_up_optional(&format!("ATFCSH{}", address.request_hex()))
                .await?;
            adapter.set_up_optional("ATFCSD300000").await?; // clear to send, no block limit, no gap
            adapter.set_up_optional("ATFCSM1").await?;
        } else if left.has_custom_flow_control() {
            adapter.set_up_optional(AUTOMATIC_FLOW_CONTROL).await?;
        }
        Ok(())
    }

    /// Points at a module with an extended address or a manufacturer's own 29-bit IDs. Unlike with
    /// 11-bit pairs, the adapter's automatic flow control must not be left to guess: it would go to
    /// an unrelated ID, or without the address. So it is replaced, or turned off if it can't be.
    async fn point_at_special_module(
        &mut self,
        adapter: Adapter<'_>,
        address: ModuleAddress,
        left: &Left,
    ) -> Result<(), ObdError> {
        use Certainty::{MaybeMade, MaybeMadeAndRisky};

        if address.bus() == Bus::Can29 {
            let priority = format!("ATCP{}", address.priority_hex());
            self.set_up_for_module(adapter, address, &priority, RESET_PRIORITY, MaybeMade)
                .await?;
        }
        adapter
            .set_up(&format!("ATSH{}", address.header_hex()))
            .await?;
        adapter
            .set_up(&format!("ATCRA{}", address.response_hex()))
            .await?;
        let flow_control = address.flow_control();
        if let Some(extended) = address.extended_address() {
            let doubt = if flow_control.is_some() {
                MaybeMade
            } else {
                MaybeMadeAndRisky
            };
            // No doubt may be left about the addresses that get no flow control, so ask first
            // whether the adapter knows the command, in the form that sets nothing.
            if flow_control.is_none() {
                adapter.set_up_for(address, "ATCEA").await?;
            }
            let command = format!("ATCEA{extended:02X}");
            self.set_up_for_module(adapter, address, &command, "ATCEA", doubt)
                .await?;
        }
        if let Some(reply) = address
            .extended_reply_address()
            .filter(|&reply| reply != ModuleAddress::TESTER)
        {
            // ATCEA puts back this one too.
            let command = format!("ATCER{reply:02X}");
            match self
                .set_up_for_module(adapter, address, &command, "ATCEA", MaybeMade)
                .await
            {
                // ELM327 before 2.2 and OBDLink take the tester address for this.
                Err(ObdError::UnsupportedAddress { .. }) => {
                    let command = format!("ATTA{reply:02X}");
                    self.set_up_for_module(adapter, address, &command, "ATTAF1", MaybeMade)
                        .await?;
                }
                result => result?,
            }
        }

        if let Some(message) = flow_control {
            let message: String = message.iter().map(|byte| format!("{byte:02X}")).collect();
            if adapter
                .set_up_optional(&format!("ATFCSH{}", address.request_hex()))
                .await?
                && adapter.set_up_optional(&format!("ATFCSD{message}")).await?
                && adapter.set_up_optional("ATFCSM1").await?
            {
                return Ok(());
            }
        }
        self.set_up_for_module(adapter, address, "ATCFC0", "ATCFC1", MaybeMade)
            .await?;
        if left.has_custom_flow_control() {
            adapter.set_up_optional(AUTOMATIC_FLOW_CONTROL).await?;
        }
        Ok(())
    }

    /// Sends a command that the module can't be reached without, and that `undo` takes back before
    /// the next request to anything else. `doubt` is how it stands until the adapter answers.
    async fn set_up_for_module(
        &mut self,
        adapter: Adapter<'_>,
        address: ModuleAddress,
        command: &str,
        undo: &'static str,
        doubt: Certainty,
    ) -> Result<(), ObdError> {
        let position = self
            .undo_module
            .iter()
            .position(|(known, _)| *known == undo);
        let position = position.unwrap_or_else(|| {
            self.undo_module.push((undo, doubt));
            self.undo_module.len() - 1
        });
        let result = adapter.set_up_for(address, command).await;
        match &result {
            Ok(()) => self.undo_module[position].1 = Certainty::Made,
            Err(ObdError::UnsupportedAddress { reply, .. })
                if reply != NO_REPLY && self.undo_module[position].1 != Certainty::Made =>
            {
                self.undo_module.remove(position); // nothing was set
            }
            Err(_) => {}
        }
        result
    }

    /// Takes back what would spoil a request to another target.
    async fn leave(&mut self, adapter: Adapter<'_>) -> Result<Left, ObdError> {
        let from = self.at.take();
        if matches!(from, None | Some(Target::Typed)) {
            // An adapter may not know one of these, but a timeout says nothing: it fails the
            // request.
            for command in &self.undo_typed {
                adapter.send(command).await?;
            }
        }
        let undone = self.undo_module_settings(adapter).await?;
        Ok(Left { from, undone })
    }

    /// Takes back [`set_up_for_module`](Self::set_up_for_module)'s settings and returns the
    /// commands sent. Fails, and so does the request that needs it, unless the adapter confirms
    /// each: with an address still in front, a request would mean something else.
    async fn undo_module_settings(
        &mut self,
        adapter: Adapter<'_>,
    ) -> Result<Vec<&'static str>, ObdError> {
        let mut undone = vec![];
        while let Some(&(command, certainty)) = self.undo_module.first() {
            match adapter.send(command).await {
                Ok(lines) if is_accepted(&lines) => {}
                Ok(lines) if certainty != Certainty::Made && is_not_known(&lines) => {}
                Ok(lines) => return Err(rejected(command, &lines)),
                // Silent both times: it doesn't know these commands. Otherwise, or if that would
                // be a risky mistake, only a new connection helps.
                Err(ObdError::Timeout { .. }) if certainty == Certainty::MaybeMade => {}
                Err(error) => return Err(error),
            }
            self.undo_module.remove(0);
            undone.push(command);
        }
        Ok(undone)
    }
}

/// How the adapter was left before it is pointed elsewhere.
struct Left {
    from: Option<Target>,
    /// The commands that took back a module's settings.
    undone: Vec<&'static str>,
}

impl Left {
    /// Whether flow control may still be set for another module.
    fn has_custom_flow_control(&self) -> bool {
        let was_on = match self.from {
            Some(Target::AllEcus | Target::Typed) => false,
            Some(Target::Module(address)) => !address.is_standard_pair(),
            None => true,
        };
        was_on && !self.undone.contains(&AUTOMATIC_FLOW_CONTROL)
    }
}
