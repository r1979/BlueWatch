//! A bounded map with Python `dict` eviction order: re-assigning a key keeps its place, and
//! the oldest inserted key goes first.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;

#[derive(Debug, Clone)]
pub(super) struct OrderedCache<K, V> {
    map: HashMap<K, (u64, V)>,
    order: BTreeMap<u64, K>,
    next: u64,
    cap: usize,
}

impl<K: Eq + Hash + Clone, V> OrderedCache<K, V> {
    pub(super) fn new(cap: usize) -> Self {
        Self {
            map: HashMap::new(),
            order: BTreeMap::new(),
            next: 0,
            cap,
        }
    }

    pub(super) fn get(&self, k: &K) -> Option<&V> {
        self.map.get(k).map(|(_, v)| v)
    }

    pub(super) fn contains(&self, k: &K) -> bool {
        self.map.contains_key(k)
    }

    /// `d[k] = v`, then drop the oldest key while over capacity.
    pub(super) fn insert(&mut self, k: K, v: V) {
        if let Some(slot) = self.map.get_mut(&k) {
            slot.1 = v;
            return;
        }
        let seq = self.next;
        self.next = self.next.wrapping_add(1);
        self.order.insert(seq, k.clone());
        self.map.insert(k, (seq, v));
        while self.map.len() > self.cap {
            let Some((_, old)) = self.order.pop_first() else {
                break;
            };
            self.map.remove(&old);
        }
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.map.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_oldest_insertion_and_updates_in_place() {
        let mut c = OrderedCache::new(2);
        c.insert(1, "a");
        c.insert(2, "b");
        c.insert(1, "c");
        assert_eq!(c.get(&1), Some(&"c"));
        c.insert(3, "d");
        assert!(!c.contains(&1));
        assert!(c.contains(&2) && c.contains(&3));
        assert_eq!(c.len(), 2);
    }
}
