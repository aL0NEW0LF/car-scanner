use std::time::Duration;

use crate::{ModuleAddress, ObdClient, ObdError};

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
}
