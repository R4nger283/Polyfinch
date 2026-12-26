//! A sorted table whose copies share their memory. Every step of the history keeps the whole
//! scene as it was, and of thousands of objects a step changes one: in a plain map each of five
//! hundred steps would list all of them again.

use std::collections::{BTreeSet, HashSet};
use std::fmt;
use std::sync::Arc;

/// So many entries are copied at most when one of them changes.
const BLOCK: usize = 32;

type Block<K, V> = Arc<Vec<(K, V)>>;

#[derive(Clone)]
pub(crate) struct Table<K, V> {
    /// In order. None of them is empty.
    blocks: Vec<Block<K, V>>,
    len: usize,
}

impl<K, V> Default for Table<K, V> {
    fn default() -> Self {
        Self {
            blocks: vec![],
            len: 0,
        }
    }
}

impl<K, V> Table<K, V> {
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> + Clone {
        let all = self.blocks.iter().flat_map(|block| block.iter());
        all.map(|(key, value)| (key, value))
    }

    pub fn keys(&self) -> impl Iterator<Item = &K> + Clone {
        self.iter().map(|(key, _)| key)
    }

    pub fn values(&self) -> impl Iterator<Item = &V> + Clone {
        self.iter().map(|(_, value)| value)
    }
}

impl<K: Copy + Ord, V: Clone> Table<K, V> {
    /// The block and the place in it, or where it would have to be.
    fn find(&self, key: K) -> Result<(usize, usize), (usize, usize)> {
        let begins_before = |block: &Block<K, V>| block.first().is_some_and(|(it, _)| *it <= key);
        let block = self.blocks.partition_point(begins_before).saturating_sub(1);
        let Some(entries) = self.blocks.get(block) else {
            return Err((0, 0));
        };
        match entries.binary_search_by_key(&key, |(it, _)| *it) {
            Ok(place) => Ok((block, place)),
            Err(place) => Err((block, place)),
        }
    }

    pub fn get(&self, key: &K) -> Option<&V> {
        let (block, place) = self.find(*key).ok()?;
        Some(&self.blocks[block][place].1)
    }

    pub fn contains_key(&self, key: &K) -> bool {
        self.find(*key).is_ok()
    }

    /// Only for something that is about to change: from here on the block is this table's own.
    pub fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        let (block, place) = self.find(*key).ok()?;
        Some(&mut Arc::make_mut(&mut self.blocks[block])[place].1)
    }

    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        let (mut block, mut place) = match self.find(key) {
            Ok((block, place)) => {
                let entry = &mut Arc::make_mut(&mut self.blocks[block])[place];
                return Some(std::mem::replace(&mut entry.1, value));
            }
            Err(place) => place,
        };
        self.len += 1;
        let size = self.blocks.get(block).map_or(BLOCK, |block| block.len());
        if size >= BLOCK && place == size {
            // New things have the highest numbers: the full blocks before them stay full.
            let next = (block + 1).min(self.blocks.len());
            self.blocks.insert(next, Arc::new(vec![(key, value)]));
            return None;
        }
        if self.blocks.is_empty() {
            self.blocks.push(Arc::new(vec![(key, value)]));
            return None;
        }
        if size >= BLOCK {
            let half = Arc::make_mut(&mut self.blocks[block]).split_off(BLOCK / 2);
            self.blocks.insert(block + 1, Arc::new(half));
            if place > BLOCK / 2 {
                (block, place) = (block + 1, place - BLOCK / 2);
            }
        }
        let entries = Arc::make_mut(&mut self.blocks[block]);
        // Many of these are kept, so not twice as much room as it needs.
        entries.reserve_exact(1);
        entries.insert(place, (key, value));
        None
    }

    pub fn retain(&mut self, mut is_kept: impl FnMut(&K, &V) -> bool) {
        let mut len = 0;
        self.blocks.retain_mut(|block| {
            let kept: Vec<_> = block.iter().map(|(key, it)| is_kept(key, it)).collect();
            let count = kept.iter().filter(|&&it| it).count();
            len += count;
            if count > 0 && count < block.len() {
                let kept = block.iter().zip(&kept).filter(|(_, kept)| **kept);
                *block = Arc::new(kept.map(|(entry, _)| entry.clone()).collect());
            }
            count > 0
        });
        self.len = len;
        self.join_small();
    }

    /// Deleting must not leave a long row of nearly empty blocks.
    fn join_small(&mut self) {
        self.blocks.dedup_by(|next, block| {
            let fits = block.len() + next.len() <= BLOCK / 2;
            if fits {
                Arc::make_mut(block).extend(next.iter().cloned());
            }
            fits
        });
    }
}

impl<K: Copy + Ord, T> Table<K, Arc<T>> {
    /// Keys that only one of them has, and those with something else behind them. What they
    /// share is not even looked at.
    pub fn changed_keys(&self, other: &Self, is_same: impl Fn(&T, &T) -> bool) -> Vec<K> {
        let own = |of: &Self, others: &Self| {
            let shared: HashSet<_> = others.blocks.iter().map(Arc::as_ptr).collect();
            let blocks = of.blocks.iter();
            let blocks = blocks.filter(|block| !shared.contains(&Arc::as_ptr(block)));
            let keys = blocks.flat_map(|block| block.iter().map(|(key, _)| *key));
            keys.collect::<Vec<_>>()
        };
        let mut keys: BTreeSet<K> = own(self, other).into_iter().collect();
        keys.extend(own(other, self));
        let differs = |key: &K| match (self.get(key), other.get(key)) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b) && !is_same(a, b),
            _ => true,
        };
        keys.into_iter().filter(differs).collect()
    }

    pub fn is_same(&self, other: &Self, is_same: impl Fn(&T, &T) -> bool) -> bool {
        self.len == other.len && self.changed_keys(other, is_same).is_empty()
    }
}

impl<K: Copy + Ord, V: Clone> FromIterator<(K, V)> for Table<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(entries: I) -> Self {
        let mut table = Self::default();
        for (key, value) in entries {
            table.insert(key, value);
        }
        table
    }
}

impl<K: PartialEq, V: PartialEq> PartialEq for Table<K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.iter().eq(other.iter())
    }
}

impl<K: fmt::Debug, V: fmt::Debug> fmt::Debug for Table<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use proptest::prelude::*;

    use super::*;

    fn numbers(range: std::ops::Range<u64>) -> Table<u64, Arc<u64>> {
        range.map(|it| (it, Arc::new(it))).collect()
    }

    fn check<V: Clone>(table: &Table<u64, V>) {
        let keys: Vec<_> = table.keys().copied().collect();
        assert!(keys.is_sorted_by(|a, b| a < b), "{keys:?}");
        assert_eq!(keys.len(), table.iter().count());
        for block in &table.blocks {
            assert!((1..=BLOCK).contains(&block.len()), "{}", block.len());
        }
    }

    proptest! {
        #[test]
        fn it_does_what_a_map_does(steps in prop::collection::vec((0..5_u8, 0..200_u64), 0..400)) {
            let (mut table, mut map) = (Table::default(), BTreeMap::new());
            let mut copies = vec![];
            for (what, key) in steps {
                match what {
                    0..=2 => prop_assert_eq!(table.insert(key, key * 2), map.insert(key, key * 2)),
                    3 => {
                        table.retain(|it, _| it % 7 != key % 7);
                        map.retain(|it, _| it % 7 != key % 7);
                    }
                    _ => {
                        let (a, b) = (table.get_mut(&key), map.get_mut(&key));
                        prop_assert_eq!(&a, &b);
                        if let (Some(a), Some(b)) = (a, b) {
                            (*a, *b) = (*a + 1, *b + 1);
                        }
                    }
                }
                prop_assert_eq!(table.get(&key), map.get(&key));
                prop_assert_eq!(table.contains_key(&key), map.contains_key(&key));
                copies.push((table.clone(), map.clone()));
            }
            // What came later has changed none of the copies.
            for (table, map) in copies {
                check(&table);
                prop_assert!(table.iter().eq(map.iter()));
                prop_assert_eq!(table.is_empty(), map.is_empty());
            }
        }

        #[test]
        fn differences_are_found_whatever_is_shared(
            changes in prop::collection::vec((0..3_u8, 0..150_u64), 0..20),
        ) {
            let before = numbers(0..120);
            let mut after = before.clone();
            for (what, key) in changes {
                match what {
                    0 => drop(after.insert(key, Arc::new(key))),
                    1 => drop(after.insert(key, Arc::new(1000))),
                    _ => after.retain(|it, _| *it != key),
                }
            }
            let (a, b): (BTreeMap<_, _>, BTreeMap<_, _>) =
                (before.iter().collect(), after.iter().collect());
            let expected: Vec<_> = (0..150).filter(|key| a.get(key) != b.get(key)).collect();
            prop_assert_eq!(before.changed_keys(&after, |a, b| a == b), expected.clone());
            prop_assert_eq!(after.changed_keys(&before, |a, b| a == b), expected.clone());
            prop_assert_eq!(before.is_same(&after, |a, b| a == b), expected.is_empty());
            prop_assert_eq!(before == after, expected.is_empty());
        }
    }

    #[test]
    fn a_change_copies_one_block() {
        let before = numbers(0..2000);
        assert_eq!(before.blocks.len(), 2000_usize.div_ceil(BLOCK));
        let mut after = before.clone();
        *after.get_mut(&700).unwrap() = Arc::new(0);
        after.insert(2000, Arc::new(0));
        after.retain(|key, _| *key != 1500);
        let own = after.blocks.iter().filter(|block| {
            let is_same = |other: &&Block<_, _>| Arc::ptr_eq(other, block);
            !before.blocks.iter().any(|other| is_same(&other))
        });
        assert_eq!(own.count(), 3);
        check(&after);
    }
}
