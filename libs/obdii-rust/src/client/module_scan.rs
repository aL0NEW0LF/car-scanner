//! Which modules answer, and what each one has to say.

use std::time::Duration;

use super::ObdClient;
use crate::frame_parser::Bus;
use crate::{DiagnosticModule, ModuleAddress, ModuleIdentification, ObdError, UdsTroubleCode};

/// A module answers within this, or the adapter says `NO DATA`.
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const PROBE_ATTEMPTS: usize = 2;

/// For a module that is busy, or whose conditions aren't right yet.
const REFUSED_WAIT: Duration = Duration::from_millis(200);

/// Refusals that asking again doesn't change, because the module doesn't know the request, or not in
/// this session: general reject, service or sub-function not supported (also in the active session;
/// 80 is KWP 2000's code for that), wrong format, out of range.
const NOT_SUPPORTED: [u8; 8] = [0x10, 0x11, 0x12, 0x13, 0x31, 0x7E, 0x7F, 0x80];

/// The outcome of [`ObdClient::scan_modules`]: each address is in one of the two lists.
#[derive(Debug)]
#[non_exhaustive]
pub struct ModuleScan {
    /// The modules that answered.
    pub found: Vec<ScannedModule>,
    /// The addresses where none did, and why.
    pub unanswered: Vec<UnansweredModule>,
}

/// A module that answered a [scan](ObdClient::scan_modules), with what could be read from it.
#[derive(Debug)]
#[non_exhaustive]
pub struct ScannedModule {
    /// Where it is.
    pub address: ModuleAddress,
    /// What it says about itself; `None` if it told nothing.
    pub identification: Option<ModuleIdentification>,
    /// Its fault codes that failed, now or since they were last cleared, as
    /// [`read_fault_codes`](DiagnosticModule::read_fault_codes) gives them, or why there are none
    /// to show. Many engines don't tell them this way: see
    /// [`fault_codes_read_failed`](Self::fault_codes_read_failed).
    pub fault_codes: Result<Vec<UdsTroubleCode>, ObdError>,
}

impl ScannedModule {
    /// True if the module may have fault codes that should have been read: the reply was lost or
    /// cut short, the adapter reported an error, or the module refused for the moment.
    ///
    /// False if they were read, and if the module doesn't report them with UDS: it said so, or
    /// stayed silent each time ([`ObdError::NoData`]), as some do when they don't know a service.
    pub fn fault_codes_read_failed(&self) -> bool {
        self.fault_codes.as_ref().is_err_and(may_hide_codes)
    }
}

/// An address where no module answered a [scan](ObdClient::scan_modules).
#[derive(Debug)]
#[non_exhaustive]
pub struct UnansweredModule {
    /// Where it would be.
    pub address: ModuleAddress,
    /// Why each attempt failed, in order:
    ///
    /// - [`ObdError::NoData`] if nothing replied. Even then there may be a module: at another
    ///   address, or behind a gateway that doesn't pass the request on.
    /// - [`ObdError::Timeout`] if the adapter itself didn't finish its reply.
    /// - [`ObdError::UnsupportedAddress`] if it can't send to this kind of address.
    /// - [`ObdError::Adapter`] for an error on the bus, or a reply that makes no sense.
    ///
    /// Only the first says something about the car.
    pub attempts: Vec<ObdError>,
}

impl ObdClient {
    /// Where this car's standard OBD-II ECUs are, for a [scan](Self::scan_modules): the engine,
    /// often the gearbox, sometimes others that matter for the emissions.
    ///
    /// On 11-bit CAN, and before [`connect`](Self::connect), these are the 8 addresses reserved for
    /// them ([`ModuleAddress::OBD_ECUS`]), whether or not there is one. On 29-bit CAN none are
    /// reserved: these are the ECUs that have answered since connecting, and none if the adapter
    /// can't show who did.
    pub fn obd_modules(&self) -> Vec<ModuleAddress> {
        let car = self.car();
        if car.bus == Bus::Can29 {
            car.ecus.addresses().filter_map(normal_fixed).collect()
        } else {
            ModuleAddress::OBD_ECUS.to_vec()
        }
    }

    /// Finds out at which of `addresses` a module answers, and reads the identification and the
    /// fault codes of each.
    ///
    /// Only these addresses are asked, each once if it is given twice: guessed ones could be those
    /// of messages that the car's modules send each other. [`obd_modules`](Self::obd_modules) has
    /// the standard ones. The others depend on the make; leave out those that the car's bus can't
    /// carry ([`can_reach`](Self::can_reach)).
    ///
    /// The scan only reads. A module counts as found if it answers "tester present" (`3E 00`), even
    /// with a refusal. As a reply can get lost, an address is asked once more if it doesn't answer,
    /// and so is a module that doesn't give its fault codes, unless it says that it can't.
    ///
    /// ```
    /// # use obdii::simulator::{DemoScenario, SimulatedElm327, SimulatedTime};
    /// use obdii::{ModuleAddress, ObdClient};
    ///
    /// # async_io::block_on(async {
    /// # let car = SimulatedElm327::new(DemoScenario::IbizaRunning).with_time(SimulatedTime::new());
    /// # let client = ObdClient::new(car);
    /// # client.connect().await?;
    /// let mut addresses = client.obd_modules();
    /// addresses.push(ModuleAddress::new(0x760, 0x768).unwrap());
    /// let scan = client.scan_modules(&addresses).await?;
    /// for module in &scan.found {
    ///     let name = module.identification.as_ref().and_then(|id| id.system_name.as_deref());
    ///     match &module.fault_codes {
    ///         Ok(codes) => println!("{name:?}: {} fault codes", codes.len()),
    ///         Err(error) if module.fault_codes_read_failed() => println!("{name:?}: {error}"),
    ///         Err(_) => println!("{name:?} doesn't report fault codes this way"),
    ///     }
    /// }
    /// # assert_eq!(scan.found.len(), 3);
    /// # Ok::<(), obdii::ObdError>(())
    /// # }).unwrap();
    /// ```
    ///
    /// # Errors
    ///
    /// What one module refuses or doesn't answer is in the result. The scan itself fails with
    ///
    /// - [`ObdError::WrongBus`] if one of `addresses` is for another kind of bus than the car's.
    ///   Nothing was sent then.
    /// - [`ObdError::Adapter`] if the adapter refuses a command (`AT…`) that points it at a module:
    ///   all of them would seem to be missing. One that only can't send to some kinds of address
    ///   doesn't stop the scan.
    /// - [`ObdError::ConnectionLost`] if the link fails.
    pub async fn scan_modules(&self, addresses: &[ModuleAddress]) -> Result<ModuleScan, ObdError> {
        self.scan_modules_with(addresses, |_, _| {}).await
    }

    /// The same as [`scan_modules`](Self::scan_modules). After each address, `on_progress` is told
    /// how many are done, and how many there are.
    ///
    /// # Errors
    ///
    /// Those of [`scan_modules`](Self::scan_modules).
    pub async fn scan_modules_with(
        &self,
        addresses: &[ModuleAddress],
        mut on_progress: impl FnMut(usize, usize),
    ) -> Result<ModuleScan, ObdError> {
        let mut distinct: Vec<ModuleAddress> = vec![];
        for &address in addresses {
            if !self.can_reach(address) {
                return Err(ObdError::WrongBus { address });
            }
            if !distinct.contains(&address) {
                distinct.push(address);
            }
        }
        let mut scan = ModuleScan {
            found: vec![],
            unanswered: vec![],
        };
        for (i, &address) in distinct.iter().enumerate() {
            let module = self.module(address);
            match probe(module).await? {
                Ok(()) => {
                    let identification = unless_over(module.read_identification().await)?.ok();
                    scan.found.push(ScannedModule {
                        address,
                        identification: identification.filter(|id| *id != Default::default()),
                        fault_codes: self.scan_fault_codes(module).await?,
                    });
                }
                Err(attempts) => scan.unanswered.push(UnansweredModule { address, attempts }),
            }
            on_progress(i + 1, distinct.len());
        }
        Ok(scan)
    }

    /// The module's fault codes, or why they can't be read. If two attempts fail in different ways,
    /// it is the one that says more than that nothing answered: half a reply shows that the module
    /// has something to say.
    async fn scan_fault_codes(
        &self,
        module: DiagnosticModule<'_>,
    ) -> Result<Result<Vec<UdsTroubleCode>, ObdError>, ObdError> {
        let first = match unless_over(module.read_fault_codes().await)? {
            Ok(codes) => return Ok(Ok(codes)),
            Err(error) => error,
        };
        match first {
            // It would be cut short again.
            ObdError::LongReply { .. } => return Ok(Err(first)),
            _ if is_unsupported(&first) => return Ok(Err(first)),
            // Nothing is expected to come: this only lets time pass.
            ObdError::NegativeResponse { .. } => drop(self.elm.next_reply(REFUSED_WAIT).await?),
            _ => {}
        }
        Ok(match unless_over(module.read_fault_codes().await)? {
            Err(second) if may_hide_codes(&first) && !is_unsupported(&second) => Err(first),
            second => second,
        })
    }
}

/// Whether the module is there, or why each attempt to find out failed.
async fn probe(module: DiagnosticModule<'_>) -> Result<Result<(), Vec<ObdError>>, ObdError> {
    let mut attempts = vec![];
    for _ in 0..PROBE_ATTEMPTS {
        let answer = module.request_timeout(&[0x3E, 0x00], PROBE_TIMEOUT).await;
        match unless_over(answer)? {
            // Refused, but it's there.
            Ok(_) | Err(ObdError::NegativeResponse { .. }) => return Ok(Ok(())),
            Err(error) => {
                let is_final = matches!(error, ObdError::UnsupportedAddress { .. });
                attempts.push(error);
                if is_final {
                    break;
                }
            }
        }
    }
    Ok(Err(attempts))
}

/// Takes out the errors that end the scan, as every other module would seem to be missing.
fn unless_over<T>(result: Result<T, ObdError>) -> Result<Result<T, ObdError>, ObdError> {
    match result {
        Err(error) if error.is_connection_lost() || error.is_refused_setting() => Err(error),
        result => Ok(result),
    }
}

/// Whether the module doesn't know the request for its fault codes.
fn is_unsupported(error: &ObdError) -> bool {
    matches!(error, ObdError::NegativeResponse { code, .. } if NOT_SUPPORTED.contains(code))
}

/// Whether there may be fault codes, although reading them ended with `error`.
fn may_hide_codes(error: &ObdError) -> bool {
    !is_unsupported(error) && !matches!(error, ObdError::NoData { .. })
}

/// An ECU's address as a reply to all shows it, `18DAF1<ecu>`.
fn normal_fixed(ecu: &str) -> Option<ModuleAddress> {
    let ecu = ecu.strip_prefix("18DAF1").filter(|ecu| ecu.len() == 2)?;
    u8::from_str_radix(ecu, 16)
        .ok()
        .map(ModuleAddress::normal_fixed)
}
