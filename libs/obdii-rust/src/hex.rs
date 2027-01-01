/// Whether `text` is made of hex digits, and has any.
pub(crate) fn is_hex(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// `"410D39"` as bytes; `None` if it isn't an even number of hex digits.
pub(crate) fn hex_bytes(hex: &str) -> Option<Vec<u8>> {
    let digits: Vec<u8> = hex
        .chars()
        .map(|c| c.to_digit(16).and_then(|digit| u8::try_from(digit).ok()))
        .collect::<Option<_>>()?;
    let pairs = digits.chunks_exact(2);
    if !pairs.remainder().is_empty() {
        return None;
    }
    Some(pairs.map(|pair| pair[0] << 4 | pair[1]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_text() {
        assert_eq!(hex_bytes("410D39").unwrap(), [0x41, 0x0D, 0x39]);
        assert_eq!(hex_bytes("ff").unwrap(), [0xFF]);
        assert!(hex_bytes("").unwrap().is_empty());
        assert_eq!(hex_bytes("410"), None);
        assert_eq!(hex_bytes("4G"), None);
        assert_eq!(hex_bytes("Ω4"), None);
        assert!(is_hex("0aF"));
        assert!(!is_hex(""));
        assert!(!is_hex("7E8 "));
    }
}
