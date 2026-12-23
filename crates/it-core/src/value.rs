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
    let rest = &s[end..];
    // Fold the suffix into the decimal exponent and parse once, so `0.2u`
    // is the double nearest 2e-7 rather than 0.2 divided by 1e6.
    let (suffix_exp, mil) = if rest.starts_with("meg") {
        (6, false)
    } else if rest.starts_with("mil") {
        (-6, true)
    } else {
        match rest.bytes().next() {
            Some(b'f') => (-15, false),
            Some(b'p') => (-12, false),
            Some(b'n') => (-9, false),
            Some(b'u') => (-6, false),
            Some(b'm') => (-3, false),
            Some(b'k') => (3, false),
            Some(b'g') => (9, false),
            Some(b't') => (12, false),
            _ => (0, false),
        }
    };
    if !rest.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let (base, exp) = match s[..end].split_once('e') {
        Some((m, e)) => (m, e.parse::<i32>().ok()?),
        None => (&s[..end], 0),
    };
    let v: f64 = format!("{base}e{}", exp + suffix_exp).parse().ok()?;
    Some(if mil { v * 25.4 } else { v })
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
    fn suffixes_give_the_nearest_double() {
        assert_eq!(parse_value("0.2u"), Some(2e-7));
        assert_eq!(parse_value("0.1n"), Some(1e-10));
        assert_eq!(parse_value("1.5e3k"), Some(1.5e6));
        assert_eq!(parse_value("2.2meg"), Some(2.2e6));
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
