use memo_core::{Error, Result};

const MIN_ID_SUFFIX: usize = 4;
const ULID_LENGTH: usize = 26;
const SHORT_ID_LENGTH: usize = 6;

pub fn short_id(id: &str) -> &str {
    let is_ulid = id.len() == ULID_LENGTH && id.bytes().all(|b| b.is_ascii_alphanumeric());
    if is_ulid {
        &id[ULID_LENGTH - SHORT_ID_LENGTH..]
    } else {
        id
    }
}

pub fn pick<'a, T>(
    reference: &str,
    what: &str,
    items: &'a [T],
    id: impl Fn(&T) -> &str,
    label: impl Fn(&T) -> &str,
) -> Result<&'a T> {
    let wanted = reference.to_lowercase();
    let rank = |item: &T| -> Option<u8> {
        let item_id = id(item);
        let item_label = label(item).to_lowercase();
        if !item_id.is_empty() && item_id == reference {
            Some(0)
        } else if reference.len() >= MIN_ID_SUFFIX && item_id.to_lowercase().ends_with(&wanted) {
            Some(1)
        } else if item_label == wanted {
            Some(2)
        } else if item_label.contains(&wanted) {
            Some(3)
        } else {
            None
        }
    };
    let best = items
        .iter()
        .filter_map(rank)
        .min()
        .ok_or_else(|| Error::NotFound(format!("{what} matching {reference:?}")))?;
    let matches: Vec<&T> = items
        .iter()
        .filter(|item| rank(item) == Some(best))
        .collect();
    match matches.as_slice() {
        [single] => Ok(single),
        several => {
            let listed: Vec<String> = several
                .iter()
                .map(|item| format!("  {:<6}  {}", short_id(id(item)), label(item)))
                .collect();
            Err(Error::InvalidArgument(format!(
                "{reference:?} matches {} {what}s, be more specific:\n{}",
                several.len(),
                listed.join("\n")
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEMS: [(&str, &str); 4] = [
        ("01JF00000000000000000ABCDEF", "Buy milk"),
        ("01JF00000000000000000XYZ123", "Buy oat milk"),
        ("01JF000000000000000000MILKS", "Call mum"),
        ("groceries", "Eggs"),
    ];

    fn find(reference: &str) -> Result<&'static str> {
        pick(reference, "todo", &ITEMS, |item| item.0, |item| item.1).map(|item| item.1)
    }

    #[test]
    fn ids_beat_exact_text_and_exact_text_beats_substrings() {
        assert_eq!(find("groceries").unwrap(), "Eggs");
        assert_eq!(find("bcdef").unwrap(), "Buy milk");
        assert_eq!(find("milks").unwrap(), "Call mum");
        assert_eq!(find("buy milk").unwrap(), "Buy milk");
        assert_eq!(find("oat").unwrap(), "Buy oat milk");
    }

    #[test]
    fn ambiguous_and_missing_references_fail() {
        let Err(Error::InvalidArgument(message)) = find("buy") else {
            panic!("expected an ambiguity error");
        };
        assert!(message.contains("ABCDEF  Buy milk") && message.contains("XYZ123  Buy oat milk"));
        assert!(matches!(find("bread"), Err(Error::NotFound(_))));
    }
}
