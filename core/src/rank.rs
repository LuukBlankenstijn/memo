const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

pub fn normalize(rank: &str) -> Option<&str> {
    let trimmed = rank.trim_end_matches('0');
    let valid = !trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_alphanumeric());
    valid.then_some(trimmed)
}

pub fn between(low: Option<&str>, high: Option<&str>) -> String {
    let rank = midpoint(low.unwrap_or("").as_bytes(), high.map(str::as_bytes));
    String::from_utf8(rank).expect("ranks are ASCII")
}

fn digit(byte: u8) -> usize {
    DIGITS
        .iter()
        .position(|&d| d == byte)
        .expect("ranks are normalized")
}

fn midpoint(low: &[u8], high: Option<&[u8]>) -> Vec<u8> {
    if let Some(high) = high {
        let shared = high
            .iter()
            .enumerate()
            .take_while(|&(i, &h)| low.get(i).copied().unwrap_or(b'0') == h)
            .count();
        if shared > 0 {
            let mut rank = high[..shared].to_vec();
            rank.extend(midpoint(
                low.get(shared..).unwrap_or(&[]),
                Some(&high[shared..]),
            ));
            return rank;
        }
    }
    let low_digit = low.first().map_or(0, |&b| digit(b));
    let high_digit = high.map_or(DIGITS.len(), |h| digit(h[0]));
    if high_digit - low_digit > 1 {
        return vec![DIGITS[(low_digit + high_digit) / 2]];
    }
    match high {
        Some(high) if high.len() > 1 => vec![high[0]],
        _ => {
            let mut rank = vec![DIGITS[low_digit]];
            rank.extend(midpoint(low.get(1..).unwrap_or(&[]), None));
            rank
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(low: Option<&str>, high: Option<&str>) -> String {
        let rank = between(low, high);
        assert_eq!(normalize(&rank), Some(rank.as_str()));
        assert!(
            low.is_none_or(|low| low < rank.as_str()),
            "{low:?} < {rank}"
        );
        assert!(
            high.is_none_or(|high| rank.as_str() < high),
            "{rank} < {high:?}"
        );
        rank
    }

    #[test]
    fn known_midpoints() {
        assert_eq!(check(None, None), "V");
        assert_eq!(check(Some("V"), None), "k");
        assert_eq!(check(None, Some("V")), "F");
        assert_eq!(check(Some("V"), Some("W")), "VV");
        assert_eq!(check(Some("z"), None), "zV");
        assert_eq!(check(None, Some("01")), "00V");
    }

    #[test]
    fn repeated_insertion_stays_ordered() {
        let mut high = "V".to_string();
        for _ in 0..200 {
            high = check(None, Some(&high));
        }
        let mut low = "V".to_string();
        for _ in 0..200 {
            low = check(Some(&low), Some("W"));
        }
        let mut end = "V".to_string();
        for _ in 0..200 {
            end = check(Some(&end), None);
        }
    }

    #[test]
    fn normalize_strips_trailing_zeros_and_rejects_garbage() {
        assert_eq!(normalize("V00"), Some("V"));
        assert_eq!(normalize("000"), None);
        assert_eq!(normalize("a-b"), None);
    }
}
