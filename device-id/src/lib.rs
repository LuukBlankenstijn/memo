const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const CHUNK: usize = 13;

fn luhn_base32(chunk: &[u8]) -> Option<u8> {
    let mut factor = 1;
    let mut sum = 0;
    for &byte in chunk {
        let codepoint = ALPHABET.iter().position(|&letter| letter == byte)?;
        let addend = factor * codepoint;
        factor = if factor == 1 { 2 } else { 1 };
        sum += addend / 32 + addend % 32;
    }
    Some(ALPHABET[(32 - sum % 32) % 32])
}

pub fn valid_device_id(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    if groups.len() != 8 || groups.iter().any(|group| group.len() != 7) {
        return false;
    }
    let packed: Vec<u8> = groups.concat().into_bytes();
    packed.chunks(CHUNK + 1).all(|chunk| {
        let (data, check) = chunk.split_at(CHUNK);
        luhn_base32(data) == Some(check[0])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: [&str; 5] = [
        "SKXHS6O-MN2GDNF-QC752PC-CONYH7H-B6S44OY-WH73OIV-CPP6JJT-DKLXGQN",
        "I4C5FXY-2YVTGVK-ABGQMUK-Z5YSIAV-MNDQZOP-DKINXNJ-PTEWOCN-VLNHJAR",
        "62GY7IB-6KZM3EF-QSW27AR-TIHUYMC-QIA666O-ZX6QW7X-GNYHWYT-C5CTMAQ",
        "P56IOI7-MZJNU2Y-IQGDREY-DM2MGTI-MGL3BXN-PQ6W5BM-TBBZ4TJ-XZWICQ2",
        "MFZWI3D-BONSGYC-YLTMRWG-C43ENR5-QXGZDMM-FZWI3DP-BONSGYY-LTMRWAD",
    ];

    #[test]
    fn ids_syncthing_generated_are_valid() {
        for id in REAL {
            assert!(valid_device_id(id), "{id}");
        }
    }

    #[test]
    fn wrong_check_digits_and_spellings_are_rejected() {
        let flipped = REAL[0].replacen("SKXHS6O", "SKXHS6P", 1);
        for id in [
            flipped.as_str(),
            "AAAAAAA-BBBBBBB-CCCCCCC-DDDDDDD-EEEEEEE-FFFFFFF-GGGGGGG-2222222",
            &REAL[0].to_lowercase(),
            &REAL[0].replace('-', ""),
            "SKXHS6O-MN2GDNF",
            &REAL[0].replacen('S', "1", 1),
        ] {
            assert!(!valid_device_id(id), "{id}");
        }
    }
}
