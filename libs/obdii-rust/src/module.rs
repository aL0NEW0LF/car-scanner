use std::time::Duration;

use crate::client::CLEAR_TIMEOUT;
use crate::identification::identifier_text;
use crate::{DtcStatus, ModuleAddress, ModuleIdentification, ObdClient, ObdError, UdsTroubleCode};

/// A refusal: something in the request is out of range.
const REQUEST_OUT_OF_RANGE: u8 = 0x31;

/// Name, part number, software version, hardware number and serial number.
const IDENTIFICATION: [u16; 5] = [0xF197, 0xF187, 0xF189, 0xF191, 0xF18C];

/// Then the bus or the adapter has a problem, and each further request can take seconds to fail.
const MAX_IDENTIFICATION_ERRORS: usize = 2;

/// A UDS diagnostic session (ISO 14229-1). The programming session is left out on purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum UdsSession {
    /// The session a module is in after power-up; reading works here.
    Default,
    /// Unlocks more services on many modules. The module drops back to [`Default`](Self::Default)
    /// after a few seconds without requests, so send
    /// [`tester_present`](DiagnosticModule::tester_present) regularly while it is needed.
    Extended,
}

/// One control module (engine, gearbox, ABS, airbag…) on a CAN bus, reached at its own address
/// with UDS (ISO 14229-1). Get one with [`ObdClient::module`].
///
/// ```
/// # use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
/// use obdii::{ModuleAddress, ObdClient};
///
/// # async_io::block_on(async {
/// # let car = SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(SimulatedTime::new());
/// # let client = ObdClient::new(car);
/// # client.connect().await?;
/// let gearbox = client.module(ModuleAddress::new(0x7E1, 0x7E9).unwrap());
/// let name = gearbox.read_identifier(0xF197).await?;
/// assert_eq!(name.trim_ascii_end(), b"GEARBOX");
/// # Ok::<(), obdii::ObdError>(())
/// # }).unwrap();
/// ```
///
/// Its requests are queued with the client's others. Before each one, the client points the adapter
/// at this module if it isn't already, and back at all ECUs for requests to the whole car. So they
/// never mix with live values being read at the same time.
///
/// # Errors
///
/// Every request fails with
///
/// - [`ObdError::NoData`] if the module doesn't answer, [`ObdError::NegativeResponse`] if it
///   refuses.
/// - [`ObdError::WriteNotAllowed`] for one that changes something in the car, unless
///   [`ObdOptions::allow_writes`](crate::ObdOptions::allow_writes) is set.
/// - [`ObdError::WrongBus`] if the car's bus isn't the kind that the address is for
///   ([`ObdClient::can_reach`]).
/// - [`ObdError::Adapter`], [`ObdError::Timeout`] or [`ObdError::ConnectionLost`] if the adapter
///   or the link has a problem.
///
/// Behind an [extended address](ModuleAddress::extended), also with
///
/// - [`ObdError::UnsupportedAddress`] if the adapter can't send it. The request isn't sent then.
/// - [`ObdError::InvalidCommand`] if it doesn't fit in one frame (6 bytes), or would change
///   something in a module that reads the frame without the address, even with writes allowed.
/// - [`ObdError::LongReply`]: the addresses 01 to 07 get no flow control for the same reason, so
///   only replies of up to 6 bytes can be read from there.
#[derive(Debug, Clone, Copy)]
pub struct DiagnosticModule<'a> {
    client: &'a ObdClient,
    address: ModuleAddress,
}

impl<'a> DiagnosticModule<'a> {
    pub(crate) fn new(client: &'a ObdClient, address: ModuleAddress) -> Self {
        Self { client, address }
    }

    /// Where the module is.
    pub fn address(&self) -> ModuleAddress {
        self.address
    }

    /// Sends any request, e.g. `[0x22, 0xF1, 0x87]`, and returns the positive reply, starting with
    /// the service byte of the response.
    ///
    /// # Errors
    ///
    /// Those of [`DiagnosticModule`].
    pub async fn request(&self, request: &[u8]) -> Result<Vec<u8>, ObdError> {
        self.request_timeout(request, self.client.options().command_timeout)
            .await
    }

    /// The same with another time to wait for the reply.
    ///
    /// # Errors
    ///
    /// Those of [`DiagnosticModule`].
    pub async fn request_timeout(
        &self,
        request: &[u8],
        timeout: Duration,
    ) -> Result<Vec<u8>, ObdError> {
        self.client
            .request_module(self.address, request, timeout)
            .await
    }

    /// Switches the module to `session`.
    ///
    /// # Errors
    ///
    /// Those of [`DiagnosticModule`].
    pub async fn start_session(&self, session: UdsSession) -> Result<(), ObdError> {
        let id = match session {
            UdsSession::Default => 0x01,
            UdsSession::Extended => 0x03,
        };
        self.request(&[0x10, id]).await.map(drop)
    }

    /// Tells the module that a tester is still there, so that it stays in its session.
    ///
    /// # Errors
    ///
    /// Those of [`DiagnosticModule`].
    pub async fn tester_present(&self) -> Result<(), ObdError> {
        self.request(&[0x3E, 0x00]).await.map(drop)
    }

    /// Reads a data identifier (UDS service 22), e.g. 0xF187 for the part number, and returns its
    /// data. 0xF190 is the VIN, which is personal data.
    ///
    /// # Errors
    ///
    /// Those of [`DiagnosticModule`].
    pub async fn read_identifier(&self, identifier: u16) -> Result<Vec<u8>, ObdError> {
        let [high, low] = identifier.to_be_bytes();
        let mut reply = self.request(&[0x22, high, low]).await?;
        Ok(reply.split_off(reply.len().min(3)))
    }

    /// Reads what the module says about itself: its name, part number, software version, hardware
    /// number and serial number. Each is asked for on its own, as many modules refuse several at once.
    ///
    /// What the module refuses or doesn't answer is `None`, and so is a value that got lost.
    ///
    /// ```
    /// # use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
    /// use obdii::{ModuleAddress, ObdClient};
    ///
    /// # async_io::block_on(async {
    /// # let car = SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(SimulatedTime::new());
    /// # let client = ObdClient::new(car);
    /// # client.connect().await?;
    /// let abs = client.module(ModuleAddress::new(0x760, 0x768).unwrap());
    /// let id = abs.read_identification().await?;
    /// assert_eq!(id.system_name.unwrap(), "ABS ESP");
    /// assert_eq!(id.part_number.unwrap(), "SIM0ABS0001");
    /// # Ok::<(), obdii::ObdError>(())
    /// # }).unwrap();
    /// ```
    ///
    /// # Errors
    ///
    /// Those of [`DiagnosticModule`], if the module answered nothing at all, and
    /// [`ObdError::ConnectionLost`] in any case.
    pub async fn read_identification(&self) -> Result<ModuleIdentification, ObdError> {
        let mut texts = [const { None }; IDENTIFICATION.len()];
        let mut has_answered = false;
        let mut errors = vec![];
        for (text, identifier) in texts.iter_mut().zip(IDENTIFICATION) {
            match self.read_identifier(identifier).await {
                Ok(data) => {
                    has_answered = true;
                    *text = identifier_text(&data);
                }
                // After a reply that is too long, a shorter one can still be read.
                Err(ObdError::NegativeResponse { .. } | ObdError::LongReply { .. }) => {
                    has_answered = true;
                }
                // Some modules stay silent instead of refusing.
                Err(ObdError::NoData { .. }) => {}
                Err(error) if is_same_for_all(&error) => return Err(error),
                // A bad reply to one is no reason to lose the others.
                Err(error) => {
                    errors.push(error);
                    if errors.len() == MAX_IDENTIFICATION_ERRORS {
                        break;
                    }
                }
            }
        }
        if !has_answered {
            let no_data = || ObdError::NoData {
                command: format!("22{:04X}", IDENTIFICATION[0]),
            };
            return Err(errors.into_iter().next().unwrap_or_else(no_data));
        }
        let [
            system_name,
            part_number,
            software_version,
            hardware_number,
            serial_number,
        ] = texts;
        Ok(ModuleIdentification {
            system_name,
            part_number,
            software_version,
            hardware_number,
            serial_number,
        })
    }

    /// Reads the fault codes of this module that failed, now or since they were last cleared (UDS
    /// service 19): those that match [`DtcStatus::FAILED`].
    ///
    /// It leaves out codes whose test only hasn't run yet: after a clear, many modules list every
    /// code they know that way. An empty list means that there are no others.
    ///
    /// ```
    /// # use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
    /// use obdii::{ModuleAddress, ObdClient};
    ///
    /// # async_io::block_on(async {
    /// # let car = SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(SimulatedTime::new());
    /// # let client = ObdClient::new(car);
    /// # client.connect().await?;
    /// let abs = client.module(ModuleAddress::new(0x760, 0x768).unwrap());
    /// for fault in abs.read_fault_codes().await? {
    ///     let now = if fault.status.test_failed() { "now" } else { "earlier" };
    ///     println!("{}, failed {now}", fault.code); // C0035, failed earlier
    /// #   assert_eq!((fault.code.to_string().as_str(), now), ("C0035", "earlier"));
    /// }
    /// # Ok::<(), obdii::ObdError>(())
    /// # }).unwrap();
    /// ```
    ///
    /// # Errors
    ///
    /// Those of [`DiagnosticModule`].
    pub async fn read_fault_codes(&self) -> Result<Vec<UdsTroubleCode>, ObdError> {
        self.read_fault_codes_with(DtcStatus::FAILED).await
    }

    /// Reads the fault codes with at least one of the status bits in `mask`.
    /// [`DtcStatus::ANY`] is for every code that the module sends.
    ///
    /// # Errors
    ///
    /// Those of [`DiagnosticModule`].
    pub async fn read_fault_codes_with(&self, mask: u8) -> Result<Vec<UdsTroubleCode>, ObdError> {
        let reply = match self.request(&[0x19, 0x02, mask]).await {
            // Perhaps it only knows the mask for all its codes. They are picked from the reply then.
            Err(ObdError::NegativeResponse {
                code: REQUEST_OUT_OF_RANGE,
                ..
            }) if mask != DtcStatus::ANY => self.request(&[0x19, 0x02, DtcStatus::ANY]).await?,
            result => result?,
        };
        Ok(UdsTroubleCode::list(&reply, mask))
    }

    /// Clears all fault codes of this module (UDS service 14).
    ///
    /// **This changes something in the car**: ask the user first. It needs
    /// [`ObdOptions::allow_writes`](crate::ObdOptions::allow_writes). It is sent once.
    ///
    /// # Errors
    ///
    /// Those of [`DiagnosticModule`]. The module refused after [`ObdError::NegativeResponse`], and
    /// nothing was sent after [`ObdError::WriteNotAllowed`], [`ObdError::WrongBus`],
    /// [`ObdError::UnsupportedAddress`] and [`ObdError::InvalidCommand`]. After any other error it
    /// may have cleared them, with only its answer lost: [read them](Self::read_fault_codes) again.
    pub async fn clear_fault_codes(&self) -> Result<(), ObdError> {
        let timeout = self.client.options().command_timeout.max(CLEAR_TIMEOUT);
        self.request_timeout(&[0x14, 0xFF, 0xFF, 0xFF], timeout)
            .await
            .map(drop)
    }
}

/// Whether an error has nothing to do with the request itself, so that no other one would work.
fn is_same_for_all(error: &ObdError) -> bool {
    match error {
        ObdError::ConnectionLost { .. }
        | ObdError::WrongBus { .. }
        | ObdError::UnsupportedAddress { .. }
        | ObdError::InvalidCommand { .. } => true,
        // Without the settings that point the adapter at this module, nothing can be asked.
        ObdError::Adapter { command, .. } => command.starts_with("AT"),
        _ => false,
    }
}
