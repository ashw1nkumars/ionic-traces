//! SPICE numeric literals with engineering suffixes.

/// Parses a SPICE number such as `4.7k`, `1meg`, `10uF` or `1e-9`.
///
/// Suffixes are case-insensitive. `m` is milli and `meg` is mega, as in SPICE.
/// Trailing letters after the suffix are unit names and are ignored.
pub fn parse_value(text: &str) -> Option<f64> {
    let s = text.trim().to_ascii_lowercase();
    let bytes = s.as_bytes();
    let mut end = 0;
    let mut seen_digit = false;
    let mut seen_dot = false;
    let mut seen_exp = false;
    while end < bytes.len() {
        let c = bytes[end];
        match c {
            b'0'..=b'9' => seen_digit = true,
            b'+' | b'-' if end == 0 => {}
            b'+' | b'-' if bytes[end - 1] == b'e' && seen_exp => {}
            b'.' if !seen_dot && !seen_exp => seen_dot = true,
            b'e' if seen_digit && !seen_exp && exponent_follows(&bytes[end + 1..]) => {
                seen_exp = true
            }
            _ => break,
        }
        end += 1;
    }
    if !seen_digit {
        return None;
    }
    let mantissa: f64 = s[..end].parse().ok()?;
    let rest = &s[end..];
    // Divide for negative powers: 10^k is exact in f64 for k <= 22, so
    // `5 / 1e6` rounds correctly where `5 * 1e-6` would not.
    let (mult, div) = if rest.starts_with("meg") {
        (1e6, 1.0)
    } else if rest.starts_with("mil") {
        (25.4, 1e6)
    } else {
        match rest.bytes().next() {
            Some(b'f') => (1.0, 1e15),
            Some(b'p') => (1.0, 1e12),
            Some(b'n') => (1.0, 1e9),
            Some(b'u') => (1.0, 1e6),
            Some(b'm') => (1.0, 1e3),
            Some(b'k') => (1e3, 1.0),
            Some(b'g') => (1e9, 1.0),
            Some(b't') => (1e12, 1.0),
            _ => (1.0, 1.0),
        }
    };
    if !rest.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    Some(mantissa * mult / div)
}

fn exponent_follows(rest: &[u8]) -> bool {
    match rest.first() {
        Some(b'0'..=b'9') => true,
        Some(b'+' | b'-') => matches!(rest.get(1), Some(b'0'..=b'9')),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-12 * b.abs().max(1e-30)
    }

    #[test]
    fn plain_numbers() {
        assert_eq!(parse_value("10"), Some(10.0));
        assert_eq!(parse_value("-2.5"), Some(-2.5));
        assert_eq!(parse_value("+.5"), Some(0.5));
        assert!(close(parse_value("1e-9").unwrap(), 1e-9));
        assert!(close(parse_value("2.5E3").unwrap(), 2500.0));
    }

    #[test]
    fn engineering_suffixes() {
        assert!(close(parse_value("4.7k").unwrap(), 4700.0));
        assert!(close(parse_value("1meg").unwrap(), 1e6));
        assert!(close(parse_value("1MEG").unwrap(), 1e6));
        assert!(close(parse_value("3m").unwrap(), 3e-3));
        assert!(close(parse_value("10u").unwrap(), 10e-6));
        assert!(close(parse_value("2n").unwrap(), 2e-9));
        assert!(close(parse_value("5p").unwrap(), 5e-12));
        assert!(close(parse_value("7f").unwrap(), 7e-15));
        assert!(close(parse_value("1g").unwrap(), 1e9));
        assert!(close(parse_value("1t").unwrap(), 1e12));
    }

    #[test]
    fn trailing_units_are_ignored() {
        assert!(close(parse_value("10uF").unwrap(), 10e-6));
        assert!(close(parse_value("1kohm").unwrap(), 1000.0));
        assert!(close(parse_value("5V").unwrap(), 5.0));
        assert!(close(parse_value("1.5mA").unwrap(), 1.5e-3));
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(parse_value(""), None);
        assert_eq!(parse_value("k"), None);
        assert_eq!(parse_value("abc"), None);
        assert_eq!(parse_value("1.2.3"), None);
        assert_eq!(parse_value("1k2"), None);
    }
}
