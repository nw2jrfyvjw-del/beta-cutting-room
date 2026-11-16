//! fix16b (C16-09): a cheap check that a page's copy of the job database matches the server's.
//!
//! Every change the server sends (a save answer or a poll) carries `check`: the revision, a
//! hash of the project version (its revision and last audit entry) and a hash of the records in
//! the change as the server holds them. After applying the change, the app hashes the same
//! records of its own copy (`apps/web/src/server/check.ts`, the same steps) and compares; on a
//! mismatch it loads the whole job database again and logs it.
//!
//! The hash reads JSON values, so both sides get the same number from the same data: numbers
//! by their 64-bit float bits, strings by their UTF-8 bytes, object members in any order. It
//! catches mistakes, not attacks.
use serde_json::Value;

const SEEDS: [u32; 2] = [0x811c_9dc5, 0x2f1b_3c4d];
const PRIME: u32 = 0x0100_0193;

fn fmix(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^ (h >> 16)
}
fn bytes(seed: u32, tag: u8, b: &[u8]) -> u32 {
    let mut h = (seed ^ u32::from(tag)).wrapping_mul(PRIME);
    for &x in b {
        h = (h ^ u32::from(x)).wrapping_mul(PRIME);
    }
    fmix(h ^ b.len() as u32)
}
fn value(seed: u32, v: &Value) -> u32 {
    match v {
        Value::Null => bytes(seed, b'n', &[]),
        Value::Bool(true) => bytes(seed, b't', &[]),
        Value::Bool(false) => bytes(seed, b'f', &[]),
        Value::Number(n) => bytes(
            seed,
            b'#',
            &n.as_f64().unwrap_or(0.0).to_bits().to_le_bytes(),
        ),
        Value::String(s) => bytes(seed, b'"', s.as_bytes()),
        Value::Array(items) => {
            let mut h = bytes(seed, b'[', &[]);
            for x in items {
                h = fmix(h.wrapping_add(value(seed, x)).wrapping_add(0x9e37_79b9));
            }
            fmix(h ^ items.len() as u32)
        }
        Value::Object(members) => {
            let mut sum = 0u32;
            for (k, x) in members {
                sum = sum.wrapping_add(member(seed, k, x));
            }
            fmix(bytes(seed, b'{', &[]) ^ sum ^ members.len() as u32)
        }
    }
}
fn member(seed: u32, key: &str, x: &Value) -> u32 {
    fmix(bytes(seed, b'k', key.as_bytes()) ^ value(seed, x).rotate_left(16))
}

/// The hash of some records (id and record; null for a deleted one), in any order: 16 hex
/// digits.
pub fn records<'a>(items: impl Iterator<Item = (&'a String, &'a Value)> + Clone) -> String {
    SEEDS
        .iter()
        .map(|&seed| {
            let (mut sum, mut n) = (0u32, 0u32);
            for (id, r) in items.clone() {
                sum = sum.wrapping_add(member(seed, id, r));
                n = n.wrapping_add(1);
            }
            format!("{:08x}", fmix(sum ^ n))
        })
        .collect()
}
/// The hash of a project version from its `tail` (revision and last audit entry): 16 hex
/// digits. Two copies of one revision with different histories (a restored backup, a repaired
/// journal) differ.
pub fn state(tail: &str) -> String {
    SEEDS
        .iter()
        .map(|&seed| format!("{:08x}", bytes(seed, b's', tail.as_bytes())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The same data and numbers as `check.test.ts` in the app: the two sides must agree.
    pub(crate) const FIXTURE: &str = r#"{"order1":{"id":"order1","kind":"order","n":[1,2.5,-0.0,1e21,0.1,12345678901],"t":"Navy – नीला ✓","ok":true,"none":null,"nested":{"b":[],"a":{}}},"gone":null}"#;
    #[test]
    fn hashes_match_the_app() {
        let v: Value = serde_json::from_str(FIXTURE).unwrap();
        let m = v.as_object().unwrap();
        assert_eq!(records(m.iter()), "bbe31aa42855e300");
        assert_eq!(
            state("12|1763000000000|Asha|set_order_quantity"),
            "58ec8a61d2d0e6f5"
        );
        // Member order does not matter; values do.
        let swapped: Value = serde_json::from_str(r#"{"gone":null,"order1":{"nested":{"a":{},"b":[]},"none":null,"ok":true,"t":"Navy – नीला ✓","n":[1,2.5,-0.0,1e21,0.1,12345678901],"kind":"order","id":"order1"}}"#).unwrap();
        assert_eq!(
            records(swapped.as_object().unwrap().iter()),
            records(m.iter())
        );
        let changed: Value = serde_json::from_str(&FIXTURE.replace("2.5", "2.6")).unwrap();
        assert_ne!(
            records(changed.as_object().unwrap().iter()),
            records(m.iter())
        );
        // Array order matters.
        let reordered: Value =
            serde_json::from_str(&FIXTURE.replace("[1,2.5,", "[2.5,1,")).unwrap();
        assert_ne!(
            records(reordered.as_object().unwrap().iter()),
            records(m.iter())
        );
    }
}
