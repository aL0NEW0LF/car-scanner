/// The two bytes of a fault code: `"P0301"` is `03 01`. `None` if it isn't one.
pub(crate) fn encode_dtc(code: &str) -> Option<[u8; 2]> {
    let digits = code.get(1..)?;
    let number = u16::from_str_radix(digits, 16).ok()?;
    if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) || number > 0x3FFF {
        return None;
    }
    let system = match code.as_bytes()[0].to_ascii_uppercase() {
        b'P' => 0,
        b'C' => 1,
        b'B' => 2,
        b'U' => 3,
        _ => return None,
    };
    Some((system << 14 | number).to_be_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fault_codes_as_bytes() {
        assert_eq!(encode_dtc("P0301"), Some([0x03, 0x01]));
        assert_eq!(encode_dtc("C0035"), Some([0x40, 0x35]));
        assert_eq!(encode_dtc("B1234"), Some([0x92, 0x34]));
        assert_eq!(encode_dtc("p0301"), Some([0x03, 0x01]));
        assert_eq!(encode_dtc("U3FFF"), Some([0xFF, 0xFF]));
        for wrong in [
            "", "P", "P030", "P03011", "P4000", "X0301", "P+301", "é0301",
        ] {
            assert_eq!(encode_dtc(wrong), None, "{wrong}");
        }
    }
}
