use std::fmt;

/// What a module says about itself, read with UDS
/// ([`DiagnosticModule::read_identification`](crate::DiagnosticModule::read_identification)).
///
/// Each is `None` if the module doesn't tell. A value that isn't text is given in hex.
///
/// The VIN isn't among them on purpose: it is personal data, and not needed to tell modules apart.
#[derive(Clone, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct ModuleIdentification {
    /// Its name, e.g. "ABS ESP" (identifier F197).
    pub system_name: Option<String>,
    /// The car maker's part number (F187).
    pub part_number: Option<String>,
    /// The version of its software (F189).
    pub software_version: Option<String>,
    /// The number of its hardware (F191).
    pub hardware_number: Option<String>,
    /// Its serial number (F18C). There is only one module, and so one car, with this number: don't
    /// log it. The `Debug` output of this struct doesn't show it.
    pub serial_number: Option<String>,
}

impl fmt::Debug for ModuleIdentification {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModuleIdentification")
            .field("system_name", &self.system_name)
            .field("part_number", &self.part_number)
            .field("software_version", &self.software_version)
            .field("hardware_number", &self.hardware_number)
            .field("serial_number", &self.serial_number.as_ref().map(|_| "…"))
            .finish()
    }
}

/// An identifier's data as text, without the padding that modules add (spaces, 00 and FF). In hex
/// if it isn't text, `None` if there is nothing else.
pub(crate) fn identifier_text(data: &[u8]) -> Option<String> {
    let is_value = |byte: &u8| !matches!(byte, 0x00 | 0xFF | b' ');
    let start = data.iter().position(is_value)?;
    let end = data.iter().rposition(is_value)?;
    let value = &data[start..=end];
    Some(if value.iter().all(|byte| matches!(byte, b' '..=b'~')) {
        value.iter().copied().map(char::from).collect()
    } else {
        value.iter().map(|byte| format!("{byte:02X}")).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_text_or_hex_without_its_padding() {
        let text = |data: &[u8]| identifier_text(data);
        assert_eq!(text(b"ABS ESP \x00\xFF").unwrap(), "ABS ESP");
        assert_eq!(text(b"\x00  1K0").unwrap(), "1K0");
        assert_eq!(text(b"~!").unwrap(), "~!");
        assert_eq!(text(&[0x01, 0x02, 0x0A]).unwrap(), "01020A");
        // One byte that isn't text is enough, also in the middle.
        assert_eq!(text(b"A\x00B").unwrap(), "410042");
        assert_eq!(text(b"A\x7F").unwrap(), "417F");
        assert_eq!(text(&[0xFF, 0x00, 0x20]), None);
        assert_eq!(text(&[]), None);
    }

    #[test]
    fn the_serial_number_is_not_in_the_debug_output() {
        let id = ModuleIdentification {
            part_number: Some("SIM0ABS0001".into()),
            serial_number: Some("SIM000100042".into()),
            ..ModuleIdentification::default()
        };
        let output = format!("{id:?}");
        assert!(output.contains("SIM0ABS0001") && !output.contains("00042"));
        assert!(output.contains(r#"serial_number: Some("…")"#), "{output}");
    }
}
