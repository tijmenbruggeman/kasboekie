//! Amounts are stored as whole euro cents (`i64`) so sums never drift.

/// Parse an amount as written in Dutch bank exports and by people:
/// `-25,00`, `+1.234,56`, `1234.56`, `€ 12,5`, `12`.
///
/// When both `.` and `,` appear, the last one is the decimal separator.
/// When only one appears it is the decimal separator unless it is followed
/// by exactly three digits and used as a thousands separator (`1.234`).
pub fn parse_amount(input: &str) -> Option<i64> {
    let mut s: String = input
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '€')
        .collect();
    if s.is_empty() {
        return None;
    }
    let negative = s.starts_with('-');
    if s.starts_with('-') || s.starts_with('+') {
        s.remove(0);
    }
    if s.is_empty() {
        return None;
    }

    let last_dot = s.rfind('.');
    let last_comma = s.rfind(',');
    let decimal_pos = match (last_dot, last_comma) {
        (Some(d), Some(c)) => Some(d.max(c)),
        (Some(p), None) | (None, Some(p)) => {
            let sep = s.as_bytes()[p] as char;
            let count = s.matches(sep).count();
            let digits_after = s.len() - p - 1;
            if count > 1 || (digits_after == 3 && p > 0) {
                None // thousands separator
            } else {
                Some(p)
            }
        }
        (None, None) => None,
    };

    let (int_part, frac_part) = match decimal_pos {
        Some(p) => (&s[..p], &s[p + 1..]),
        None => (s.as_str(), ""),
    };
    let int_digits: String = int_part
        .chars()
        .filter(|c| *c != '.' && *c != ',')
        .collect();
    if !int_digits.chars().all(|c| c.is_ascii_digit())
        || !frac_part.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    if frac_part.len() > 2 {
        return None;
    }
    if int_digits.is_empty() && frac_part.is_empty() {
        return None;
    }
    let euros: i64 = if int_digits.is_empty() {
        0
    } else {
        int_digits.parse().ok()?
    };
    let cents: i64 = match frac_part.len() {
        0 => 0,
        1 => frac_part.parse::<i64>().ok()? * 10,
        _ => frac_part.parse().ok()?,
    };
    let total = euros.checked_mul(100)?.checked_add(cents)?;
    Some(if negative { -total } else { total })
}

/// Convert a floating point euro amount (as found in spreadsheets) to cents.
pub fn from_f64(value: f64) -> i64 {
    (value * 100.0).round() as i64
}

/// Format cents the Dutch way: `€ 1.234,56` and `-€ 1.234,56`.
pub fn format(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    format!("{sign}€ {}", format_plain(cents.abs()))
}

/// Format cents with a leading `+` for positive amounts, for deltas.
pub fn format_signed(cents: i64) -> String {
    if cents > 0 {
        format!("+{}", format(cents))
    } else {
        format(cents)
    }
}

/// Format without currency sign, for editing: `1234,56` / `-12,00`.
pub fn format_edit(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.abs();
    format!("{sign}{},{:02}", abs / 100, abs % 100)
}

/// Compact format for chart axes: `€ 1,2k`, `€ 350`.
pub fn format_short(cents: i64) -> String {
    let euros = cents as f64 / 100.0;
    let sign = if euros < 0.0 { "-" } else { "" };
    let a = euros.abs();
    if a >= 1000.0 {
        format!(
            "{sign}€ {}k",
            format!("{:.1}", a / 1000.0).replace('.', ",")
        )
    } else {
        format!("{sign}€ {:.0}", a)
    }
}

fn format_plain(abs_cents: i64) -> String {
    let euros = abs_cents / 100;
    let cents = abs_cents % 100;
    let digits = euros.to_string();
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(ch);
    }
    format!("{grouped},{cents:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bank_amounts() {
        assert_eq!(parse_amount("-25,00"), Some(-2500));
        assert_eq!(parse_amount("+133,50"), Some(13350));
        assert_eq!(parse_amount("+1.234,56"), Some(123456));
        assert_eq!(parse_amount("-1.315,59"), Some(-131559));
    }

    #[test]
    fn parses_typed_amounts() {
        assert_eq!(parse_amount("12"), Some(1200));
        assert_eq!(parse_amount("12,5"), Some(1250));
        assert_eq!(parse_amount("12.5"), Some(1250));
        assert_eq!(parse_amount("1234.56"), Some(123456));
        assert_eq!(parse_amount("1.234"), Some(123400));
        assert_eq!(parse_amount("1,234.56"), Some(123456));
        assert_eq!(parse_amount("€ -7,99"), Some(-799));
        assert_eq!(parse_amount("-€7,99"), Some(-799));
        assert_eq!(parse_amount(",50"), Some(50));
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(parse_amount(""), None);
        assert_eq!(parse_amount("-"), None);
        assert_eq!(parse_amount("abc"), None);
        assert_eq!(parse_amount("1,2345"), None);
    }

    #[test]
    fn formats_dutch() {
        assert_eq!(format(123456), "€ 1.234,56");
        assert_eq!(format(-2500), "-€ 25,00");
        assert_eq!(format(5), "€ 0,05");
        assert_eq!(format(100_000_000), "€ 1.000.000,00");
        assert_eq!(format_signed(100), "+€ 1,00");
        assert_eq!(format_edit(-123456), "-1234,56");
        assert_eq!(format_short(123456), "€ 1,2k");
        assert_eq!(format_short(-35000), "-€ 350");
    }

    #[test]
    fn converts_floats() {
        assert_eq!(from_f64(-58.08), -5808);
        assert_eq!(from_f64(0.1 + 0.2), 30);
    }
}
