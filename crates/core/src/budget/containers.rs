//! Growth that reserves from a [`RequestBudget`] before it happens: capacity-aware reserves for
//! `Vec` and `HashMap`, and containers built on them.

use std::collections::HashMap;
use std::hash::{BuildHasher, Hash};
use std::mem::size_of;

use super::{BudgetExceeded, Counter, RequestBudget};

/// The capacity a vector or map grows to first.
const FIRST_CAPACITY: usize = 4;

/// The capacity to grow to when `len + additional` items do not fit in `capacity`: at least
/// double, so growth stays amortised. `None` when it fits.
fn target(len: usize, additional: usize, capacity: usize) -> Option<usize> {
    let needed = len.saturating_add(additional);
    (needed > capacity).then(|| needed.max(capacity.saturating_mul(2)).max(FIRST_CAPACITY))
}

/// Makes room in `vec` for `additional` more items, reserving the whole new buffer from `budget`
/// first when it must grow.
///
/// Each growth at least doubles the buffer, so the reservations of a vector add up to more than
/// the old and new buffers that coexist while it reallocates. A growth the platform cannot
/// address (over `isize::MAX` bytes, which is 2 GiB on wasm32) fails as exhausted memory.
///
/// # Errors
///
/// [`BudgetExceeded`] with [`Counter::Memory`]; the vector is then unchanged.
pub fn reserve_vec<T>(
    vec: &mut Vec<T>,
    additional: usize,
    budget: &mut RequestBudget,
) -> Result<(), BudgetExceeded> {
    let Some(capacity) = target(vec.len(), additional, vec.capacity()) else {
        return Ok(());
    };
    let bytes = capacity
        .checked_mul(size_of::<T>())
        .ok_or_else(|| budget.exceeded(Counter::Memory))?;
    budget.reserve_bytes(bytes)?;
    vec.try_reserve_exact(capacity - vec.len())
        .map_err(|_| budget.exceeded(Counter::Memory))
}

/// The most bytes a `HashMap` of `(K, V)` allocates for `capacity` items: std's table rounds
/// `capacity * 8 / 7` up to a power of two (at least 16 buckets below 15 items), and stores one
/// control byte per bucket, plus a 16-byte group and up to 16 bytes of alignment.
fn table_bytes<K, V>(capacity: usize) -> Option<usize> {
    let buckets = if capacity < 15 {
        16
    } else {
        capacity
            .checked_mul(8)?
            .div_ceil(7)
            .checked_next_power_of_two()?
    };
    buckets
        .checked_mul(size_of::<(K, V)>().checked_add(1)?)?
        .checked_add(32)
}

/// Makes room in `map` for `additional` more keys, reserving the largest table it may allocate
/// from `budget` first when it must grow. As [`reserve_vec`], it at least doubles.
///
/// # Errors
///
/// [`BudgetExceeded`] with [`Counter::Memory`]; the map is then unchanged.
pub fn reserve_map<K: Eq + Hash, V, S: BuildHasher>(
    map: &mut HashMap<K, V, S>,
    additional: usize,
    budget: &mut RequestBudget,
) -> Result<(), BudgetExceeded> {
    let Some(capacity) = target(map.len(), additional, map.capacity()) else {
        return Ok(());
    };
    let bytes = table_bytes::<K, V>(capacity).ok_or_else(|| budget.exceeded(Counter::Memory))?;
    budget.reserve_bytes(bytes)?;
    map.try_reserve(capacity - map.len())
        .map_err(|_| budget.exceeded(Counter::Memory))
}

/// Reserves, before one insertion into a `BTreeMap<K, V>`, the most one std B-tree node takes:
/// 11 entries, 12 edges and a header of two words.
///
/// Every node but the root holds at least 5 entries, so a map never holds more nodes than it
/// has had insertions, and one node per insertion bounds its peak from above.
///
/// # Errors
///
/// [`BudgetExceeded`] with [`Counter::Memory`].
pub fn reserve_btree_entry<K, V>(budget: &mut RequestBudget) -> Result<(), BudgetExceeded> {
    let word = size_of::<usize>();
    let entries = size_of::<K>()
        .saturating_add(size_of::<V>())
        .saturating_mul(11);
    budget.reserve_bytes(entries.saturating_add(14 * word))
}

/// A vector that reserves its growth before it grows ([`reserve_vec`]).
///
/// Not `Clone`: a copy would allocate without reserving.
#[derive(Debug, PartialEq, Eq)]
pub struct BudgetedVec<T> {
    items: Vec<T>,
}

impl<T> BudgetedVec<T> {
    /// An empty vector, which allocates nothing.
    #[must_use]
    pub const fn new() -> Self {
        Self { items: Vec::new() }
    }

    /// Makes room for `additional` more items, so that many pushes reserve nothing.
    ///
    /// # Errors
    ///
    /// [`BudgetExceeded`] with [`Counter::Memory`]; the vector is then unchanged.
    pub fn reserve(
        &mut self,
        additional: usize,
        budget: &mut RequestBudget,
    ) -> Result<(), BudgetExceeded> {
        reserve_vec(&mut self.items, additional, budget)
    }

    /// Appends `item`, reserving a larger buffer first when the vector is full.
    ///
    /// # Errors
    ///
    /// [`BudgetExceeded`] with [`Counter::Memory`]; the vector is then unchanged.
    pub fn push(&mut self, item: T, budget: &mut RequestBudget) -> Result<(), BudgetExceeded> {
        self.reserve(1, budget)?;
        self.items.push(item);
        Ok(())
    }

    /// Keeps only the items `keep` holds for, in their order. Shrinking reserves nothing.
    pub fn retain(&mut self, keep: impl FnMut(&T) -> bool) {
        self.items.retain(keep);
    }

    /// The items, in the order they were pushed.
    #[must_use]
    pub fn as_slice(&self) -> &[T] {
        &self.items
    }

    /// The items, in the order they were pushed.
    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.items.iter()
    }

    /// The items, mutably, in the order they were pushed.
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.items.iter_mut()
    }

    /// The number of items.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether there are no items.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

impl<T> Default for BudgetedVec<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a, T> IntoIterator for &'a BudgetedVec<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// An ordered map that reserves room for a new key before inserting it: a vector of entries
/// sorted by key, so its memory is exactly a [`BudgetedVec`]'s.
///
/// Lookups are binary searches; an insert shifts the entries after it, which suits the small
/// maps the engine keeps (results per actor).
#[derive(Debug, PartialEq, Eq)]
pub struct BudgetedMap<K, V> {
    entries: BudgetedVec<(K, V)>,
}

impl<K: Ord, V> BudgetedMap<K, V> {
    /// An empty map, which allocates nothing.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: BudgetedVec::new(),
        }
    }

    fn find(&self, key: &K) -> Result<usize, usize> {
        self.entries.items.binary_search_by(|(k, _)| k.cmp(key))
    }

    /// Sets `key` to `value` and returns the value it replaces. A new key reserves its room
    /// first; replacing a value reserves nothing.
    ///
    /// # Errors
    ///
    /// [`BudgetExceeded`] with [`Counter::Memory`] when the budget cannot cover a new key; the
    /// map is then unchanged.
    pub fn insert(
        &mut self,
        key: K,
        value: V,
        budget: &mut RequestBudget,
    ) -> Result<Option<V>, BudgetExceeded> {
        match self.find(&key) {
            Ok(at) => {
                let slot = self.entries.items.get_mut(at).map(|(_, slot)| slot);
                Ok(slot.map(|slot| std::mem::replace(slot, value)))
            }
            Err(at) => {
                self.entries.reserve(1, budget)?;
                self.entries.items.insert(at, (key, value));
                Ok(None)
            }
        }
    }

    /// The value of `key`, if it is set.
    #[must_use]
    pub fn get(&self, key: &K) -> Option<&V> {
        let at = self.find(key).ok()?;
        self.entries.items.get(at).map(|(_, value)| value)
    }

    /// The value of `key` to change in place, if it is set.
    #[must_use]
    pub fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        let at = self.find(key).ok()?;
        self.entries.items.get_mut(at).map(|(_, value)| value)
    }

    /// The entries, in key order.
    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.entries.iter().map(|(key, value)| (key, value))
    }

    /// The number of keys.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there are no keys.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl<K: Ord, V> Default for BudgetedMap<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::BudgetLimits;

    fn budget(memory: u64) -> RequestBudget {
        RequestBudget::new(BudgetLimits::default().with(Counter::Memory, memory))
    }

    #[test]
    fn push_reserves_each_doubled_buffer_before_growing() {
        let mut budget = budget(u64::MAX);
        let mut vec = BudgetedVec::new();
        for item in 0..9_u64 {
            vec.push(item, &mut budget).unwrap();
        }
        assert_eq!(vec.as_slice(), (0..9).collect::<Vec<_>>());
        assert_eq!(budget.used(Counter::Memory), (4 + 8 + 16) * 8);
    }

    #[test]
    fn retain_keeps_the_matching_items_in_order_and_reserves_nothing() {
        let mut budget = budget(u64::MAX);
        let mut vec = BudgetedVec::new();
        for item in 0..4_u64 {
            vec.push(item, &mut budget).unwrap();
        }
        let used = budget.used(Counter::Memory);
        vec.retain(|item| item % 2 == 1);
        assert_eq!(vec.as_slice(), [1, 3]);
        assert_eq!(budget.used(Counter::Memory), used);
    }

    #[test]
    fn push_beyond_the_memory_limit_fails_and_leaves_the_vector_unchanged() {
        let mut budget = budget(4 * 8);
        let mut vec = BudgetedVec::new();
        for item in 0..4_u64 {
            vec.push(item, &mut budget).unwrap();
        }
        let exceeded = vec.push(4, &mut budget).unwrap_err();
        assert_eq!(exceeded.counter, Counter::Memory);
        assert_eq!(vec.as_slice(), [0, 1, 2, 3]);
    }

    #[test]
    fn reserve_vec_beyond_the_address_space_fails_as_memory() {
        let mut budget = budget(u64::MAX);
        let mut vec: Vec<u64> = Vec::new();
        for additional in [usize::MAX, usize::MAX / 8] {
            let exceeded = reserve_vec(&mut vec, additional, &mut budget).unwrap_err();
            assert_eq!(exceeded.counter, Counter::Memory);
        }
        assert_eq!(vec.capacity(), 0);
    }

    #[test]
    fn reserve_map_covers_the_table_it_allocates() {
        let mut budget = budget(u64::MAX);
        let mut map: HashMap<u64, u64> = HashMap::new();
        for key in 0..100 {
            reserve_map(&mut map, 1, &mut budget).unwrap();
            let capacity = map.capacity();
            map.insert(key, key);
            assert_eq!(
                map.capacity(),
                capacity,
                "inserting {key} grew the map again"
            );
        }
        let largest = table_bytes::<u64, u64>(map.capacity()).unwrap();
        assert!(budget.used(Counter::Memory) >= u64::try_from(largest).unwrap());
        reserve_map(&mut map, 0, &mut budget).unwrap();
    }

    #[test]
    fn insert_reserves_for_new_keys_only_and_keeps_keys_sorted() {
        let mut budget = budget(u64::try_from(4 * size_of::<(u32, u64)>()).unwrap());
        let mut map = BudgetedMap::new();
        for (key, value) in [(3_u32, 30_u64), (1, 10), (4, 40), (2, 20)] {
            assert_eq!(map.insert(key, value, &mut budget), Ok(None));
        }
        assert_eq!(map.insert(2, 21, &mut budget), Ok(Some(20)));
        let exceeded = map.insert(5, 50, &mut budget).unwrap_err();
        assert_eq!(exceeded.counter, Counter::Memory);
        let entries: Vec<_> = map.iter().map(|(k, v)| (*k, *v)).collect();
        assert_eq!(entries, [(1, 10), (2, 21), (3, 30), (4, 40)]);
        assert_eq!((map.get(&4), map.get(&5)), (Some(&40), None));
        *map.get_mut(&4).unwrap() = 41;
        assert_eq!(map.get_mut(&5), None);
        assert_eq!(map.get(&4), Some(&41));
        assert_eq!(map.len(), 4);
    }
}
