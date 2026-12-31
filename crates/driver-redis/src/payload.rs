const REFLECTED_JONES: u64 = 0x95ac_9329_ac4b_c9b5;
const CHECKSUM: usize = 8;
const VERSION: usize = 2;

const fn remainder(byte: u64) -> u64 {
    let mut value = byte;
    let mut bit = 0;
    while bit < 8 {
        value = if value & 1 == 1 {
            (value >> 1) ^ REFLECTED_JONES
        } else {
            value >> 1
        };
        bit += 1;
    }
    value
}

fn checksum(bytes: &[u8]) -> u64 {
    let table: [u64; 256] = std::array::from_fn(|byte| remainder(byte as u64));
    bytes.iter().fold(0, |sum, byte| {
        let [low, ..] = sum.to_le_bytes();
        let entry = table.get(usize::from(low ^ byte)).copied();
        entry.unwrap_or_default() ^ (sum >> 8)
    })
}

fn first_version_with(kind: u8) -> Option<u16> {
    match kind {
        0..=5 | 9..=15 => Some(9),
        16..=19 => Some(10),
        20 | 21 => Some(11),
        _ => None,
    }
}

pub(crate) fn for_older_servers(payload: Vec<u8>) -> Vec<u8> {
    let Some((covered, sum)) = payload.split_last_chunk::<CHECKSUM>() else {
        return payload;
    };
    let Some((value, own)) = covered.split_last_chunk::<VERSION>() else {
        return payload;
    };
    let first = value.first().copied().and_then(first_version_with);
    let Some(version) = first.filter(|first| *first < u16::from_le_bytes(*own)) else {
        return payload;
    };
    if checksum(covered) != u64::from_le_bytes(*sum) {
        return payload;
    }
    let mut portable = value.to_vec();
    portable.extend(version.to_le_bytes());
    let sum = checksum(&portable);
    portable.extend(sum.to_le_bytes());
    portable
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(value: &[u8], version: u16) -> Vec<u8> {
        let mut payload = value.to_vec();
        payload.extend(version.to_le_bytes());
        let sum = checksum(&payload);
        payload.extend(sum.to_le_bytes());
        payload
    }

    #[test]
    fn the_checksum_is_the_one_that_redis_uses() {
        assert_eq!(checksum(b"123456789"), 0xe9c6_d914_c4b8_d9ca);
    }

    #[test]
    fn a_known_form_gets_the_first_version_that_has_it() {
        for (kind, version) in [(0, 9), (5, 9), (11, 9), (18, 10), (20, 11), (21, 11)] {
            let value = [kind, 1, b'a'];
            let newer = for_older_servers(payload(&value, 80));
            assert_eq!(newer, payload(&value, version));
            assert_eq!(for_older_servers(newer.clone()), newer);
        }
    }

    #[test]
    fn a_new_or_damaged_form_stays_as_it_is() {
        let module = payload(&[7, 1, 2], 80);
        assert_eq!(for_older_servers(module.clone()), module);
        let mut damaged = payload(&[0, 1, b'a'], 80);
        if let Some(byte) = damaged.get_mut(1) {
            *byte ^= 1;
        }
        assert_eq!(for_older_servers(damaged.clone()), damaged);
        assert_eq!(for_older_servers(vec![0; 9]), vec![0; 9]);
    }
}
