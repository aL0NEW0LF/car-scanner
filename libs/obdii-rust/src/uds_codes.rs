use std::fmt;

use crate::Dtc;

/// A fault code of one module, read with UDS
/// ([`DiagnosticModule::read_fault_codes`](crate::DiagnosticModule::read_fault_codes)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct UdsTroubleCode {
    /// The code, such as `C0035`.
    pub code: Dtc,
    /// What kind of failure it is: the third byte of the code, with the meanings that SAE J2012
    /// gives it. 0 if the module doesn't say more.
    pub failure_type: u8,
    /// What its test found, and when.
    pub status: DtcStatus,
}

impl UdsTroubleCode {
    /// From `59 02 <availability>`, then 4 bytes per code. The groups of zeros that fill up a list
    /// are left out, and what doesn't match `mask`, in case the module didn't look at it.
    pub(crate) fn list(reply: &[u8], mask: u8) -> Vec<Self> {
        // Which status bits the module uses. If none, its codes can't be told apart: all are kept.
        let uses_no_status = reply.get(2) == Some(&0);
        let all = mask == DtcStatus::ANY || uses_no_status;
        let codes = reply.get(3..).unwrap_or_default().chunks_exact(4);
        codes
            .filter_map(|bytes| <[u8; 4]>::try_from(bytes).ok())
            .filter(|[.., status]| all || status & mask != 0)
            .filter_map(|[high, low, failure_type, status]| {
                Some(Self {
                    code: Dtc::from_bytes([high, low])?,
                    failure_type,
                    status: DtcStatus::new(status),
                })
            })
            .collect()
    }
}

/// The status of a [`UdsTroubleCode`]: 8 bits, defined by ISO 14229-1.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct DtcStatus(u8);

impl DtcStatus {
    /// The bits that say that something failed, now or since the codes were last cleared. The other
    /// two, 10 and 40, are for a test that hasn't run.
    pub const FAILED: u8 = 0xAF;

    /// Every bit, for all codes that a module sends.
    pub const ANY: u8 = 0xFF;

    /// From the byte that the module sends.
    pub const fn new(bits: u8) -> Self {
        Self(bits)
    }

    /// The byte that the module sent.
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// The last test failed: the fault is there now.
    pub const fn test_failed(self) -> bool {
        self.0 & 0x01 != 0
    }

    /// A test failed in this operation cycle, mostly since the ignition was turned on.
    pub const fn test_failed_this_cycle(self) -> bool {
        self.0 & 0x02 != 0
    }

    /// A test failed in this operation cycle or the last one. It can be
    /// [confirmed](Self::confirmed) as well.
    pub const fn pending(self) -> bool {
        self.0 & 0x04 != 0
    }

    /// It is stored in the module's fault memory.
    pub const fn confirmed(self) -> bool {
        self.0 & 0x08 != 0
    }

    /// The test hasn't run to its end since the codes were last cleared.
    pub const fn test_not_completed_since_clear(self) -> bool {
        self.0 & 0x10 != 0
    }

    /// A test failed at least once since the codes were last cleared.
    pub const fn test_failed_since_clear(self) -> bool {
        self.0 & 0x20 != 0
    }

    /// The test hasn't run to its end in this operation cycle.
    pub const fn test_not_completed_this_cycle(self) -> bool {
        self.0 & 0x40 != 0
    }

    /// The module wants a warning lamp to be on.
    pub const fn warning_indicator(self) -> bool {
        self.0 & 0x80 != 0
    }
}

impl fmt::Debug for DtcStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DtcStatus({:02X})", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(reply: &[u8], mask: u8) -> Vec<(String, u8, u8)> {
        let codes = UdsTroubleCode::list(reply, mask);
        let parts = |fault: &UdsTroubleCode| {
            let code = fault.code.to_string();
            (code, fault.failure_type, fault.status.bits())
        };
        codes.iter().map(parts).collect()
    }

    #[test]
    fn zeros_and_half_a_code_are_left_out() {
        let reply = [
            0x59, 0x02, 0xFF, 0x03, 0x01, 0x00, 0x2F, 0x00, 0x00, 0x00, 0x00, 0x12,
        ];
        assert_eq!(
            list(&reply, DtcStatus::ANY),
            [("P0301".to_owned(), 0x00, 0x2F)]
        );
        for length in 0..=3 {
            assert_eq!(list(&reply[..length], DtcStatus::ANY), []);
            assert_eq!(list(&reply[..length], DtcStatus::FAILED), []);
        }
    }

    #[test]
    fn which_statuses_are_faults() {
        let is_fault = |status, availability| {
            let reply = [0x59, 0x02, availability, 0x40, 0x35, 0x00, status];
            !list(&reply, DtcStatus::FAILED).is_empty()
        };
        // Never failed: passed, or not tested since the clear, in this cycle, or both.
        for status in [0x00, 0x10, 0x40, 0x50] {
            assert!(!is_fault(status, 0xFF), "{status:02X}");
        }
        // Any sign of a failure counts, also when the test hasn't run again since.
        for bit in [0x01, 0x02, 0x04, 0x08, 0x20, 0x80] {
            assert!(
                is_fault(bit, 0xFF) && is_fault(bit | 0x50, 0xFF),
                "{bit:02X}"
            );
        }
        // A module that uses no status bits can't say which failed: none is hidden.
        assert!(is_fault(0x00, 0x00));
    }

    #[test]
    fn every_code_includes_those_that_passed() {
        let passed = [0x59, 0x02, 0xFF, 0x40, 0x35, 0x00, 0x00];
        assert_eq!(list(&passed, DtcStatus::ANY).len(), 1);
        assert_eq!(list(&passed, 0xFE).len(), 0);
    }

    #[test]
    fn each_bit_has_its_name() {
        let bits: [fn(DtcStatus) -> bool; 8] = [
            DtcStatus::test_failed,
            DtcStatus::test_failed_this_cycle,
            DtcStatus::pending,
            DtcStatus::confirmed,
            DtcStatus::test_not_completed_since_clear,
            DtcStatus::test_failed_since_clear,
            DtcStatus::test_not_completed_this_cycle,
            DtcStatus::warning_indicator,
        ];
        for (i, is) in bits.iter().enumerate() {
            assert!(is(DtcStatus::new(1 << i)) && !is(DtcStatus::new(!(1 << i))));
        }
        assert_eq!(format!("{:?}", DtcStatus::new(0x2F)), "DtcStatus(2F)");
    }
}
