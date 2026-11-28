//! Finds items with the same contents while reading as little as possible. An
//! item is one file, or all of a stream's files, which only match as a whole.
//!
//! 1. Only items whose files have the same sizes can match.
//! 2. Of those, small samples are compared. A match is then "likely".
//! 3. Likely matches are read completely, which confirms them.

use std::collections::BTreeMap;

use super::plan::Unit;

pub type Hash = [u8; 32];

/// Each file's size and fingerprint, in an order that ignores their names.
pub type Signature = Vec<(u64, Hash)>;

pub fn signature(sizes: &[u64], hashes: &[Hash]) -> Signature {
    let mut pairs: Signature = sizes.iter().copied().zip(hashes.iter().copied()).collect();
    pairs.sort_unstable();
    pairs
}

/// A name for a group that stays the same from one check to the next.
pub fn name_of(stream: bool, signature: &Signature) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&[u8::from(stream)]);
    for (size, hash) in signature {
        hasher.update(&size.to_le_bytes());
        hasher.update(hash);
    }
    hasher.finalize().to_hex()[..32].to_string()
}

/// Items that might match. `items` gives whether each is a stream, its files'
/// sizes, and whether it is on a source. Groups found only in the destination
/// are left out, as nothing would move.
pub fn by_size<'a>(items: impl Iterator<Item = (bool, &'a [u64], bool)>) -> Vec<Vec<usize>> {
    let mut groups: BTreeMap<(bool, Vec<u64>), (Vec<usize>, bool)> = BTreeMap::new();
    for (index, (stream, sizes, on_source)) in items.enumerate() {
        let mut sizes = sizes.to_vec();
        sizes.sort_unstable();
        // Empty files are all alike, and removing them frees nothing.
        if sizes.iter().all(|size| *size == 0) {
            continue;
        }
        let group = groups.entry((stream, sizes)).or_default();
        group.0.push(index);
        group.1 |= on_source;
    }
    groups
        .into_values()
        .filter(|(members, on_source)| members.len() > 1 && *on_source)
        .map(|(members, _)| members)
        .collect()
}

pub fn by_size_of(units: &[Unit]) -> Vec<Vec<usize>> {
    let sizes: Vec<Vec<u64>> = units
        .iter()
        .map(|unit| unit.parts.iter().map(|part| part.size).collect())
        .collect();
    by_size(
        units
            .iter()
            .zip(&sizes)
            .map(|(unit, sizes)| (unit.stream, sizes.as_slice(), unit.source.is_some())),
    )
}

/// Splits a group by fingerprint, keeping the parts that still have two or
/// more members. Members without a fingerprint are left out.
pub fn split(
    members: &[usize],
    fingerprint: impl Fn(usize) -> Option<Signature>,
) -> Vec<(Signature, Vec<usize>)> {
    let mut parts: BTreeMap<Signature, Vec<usize>> = BTreeMap::new();
    for &member in members {
        if let Some(signature) = fingerprint(member) {
            parts.entry(signature).or_default().push(member);
        }
    }
    parts
        .into_iter()
        .filter(|(_, members)| members.len() > 1)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_items_of_the_same_sizes_with_one_on_a_source_can_match() {
        let items: [(bool, &[u64], bool); 8] = [
            (false, &[10], true),
            (false, &[10], false),
            (false, &[11], true),
            // Two in the destination only.
            (false, &[12], false),
            (false, &[12], false),
            // A stream never matches a single file.
            (true, &[10], true),
            (false, &[0], true),
            (false, &[0], true),
        ];

        assert_eq!(by_size(items.into_iter()), [[0, 1]]);
    }

    #[test]
    fn a_streams_files_match_in_any_order_and_only_as_a_whole() {
        let [a, b, c] = [[1u8; 32], [2; 32], [3; 32]];
        let items = [
            signature(&[5, 7], &[a, b]),
            signature(&[7, 5], &[b, a]),
            signature(&[5, 7], &[a, c]),
        ];

        let parts = split(&[0, 1, 2], |at| Some(items[at].clone()));

        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].1, [0, 1]);
        assert_ne!(name_of(true, &items[0]), name_of(false, &items[0]));
    }

    #[test]
    fn an_item_that_cannot_be_read_matches_nothing() {
        let same = signature(&[5], &[[9; 32]]);

        let parts = split(&[0, 1], |at| (at == 0).then(|| same.clone()));

        assert!(parts.is_empty());
    }
}