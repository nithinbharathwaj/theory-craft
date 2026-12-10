//! Containers that reserve their growth from a [`RequestBudget`] before they grow.

use std::collections::BTreeMap;
use std::collections::btree_map;
use std::mem::size_of;

use super::{BudgetExceeded, RequestBudget};

/// The capacity a [`BudgetedVec`] grows to first.
const FIRST_CAPACITY: usize = 4;

/// A vector that reserves its growth before it grows.
///
/// Each growth doubles the capacity and reserves the whole new buffer, so the reservations add up
/// to at least the old and new buffers that coexist while the vector reallocates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BudgetedVec<T> {
    items: Vec<T>,
}

impl<T> BudgetedVec<T> {
    /// An empty vector, which allocates nothing.
    #[must_use]
    pub const fn new() -> Self {
        Self { items: Vec::new() }
    }

    /// Appends `item`, reserving a larger buffer first when the vector is full.
    ///
    /// # Errors
    ///
    /// [`BudgetExceeded`] when the budget cannot cover the larger buffer; the vector is then
    /// unchanged.
    pub fn push(&mut self, item: T, budget: &mut RequestBudget) -> Result<(), BudgetExceeded> {
        if self.items.len() == self.items.capacity() {
            let grow = self.items.capacity().max(FIRST_CAPACITY);
            let new_capacity = self.items.capacity().saturating_add(grow);
            budget.reserve_bytes(new_capacity.saturating_mul(size_of::<T>()))?;
            self.items.reserve_exact(grow);
        }
        self.items.push(item);
        Ok(())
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

/// An ordered map that reserves room for each new key before inserting it.
///
/// A new key reserves twice its entry's size: the B-tree's nodes other than the root are at
/// least half full, so the allocated slots stay within twice the entries plus one root node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BudgetedMap<K, V> {
    entries: BTreeMap<K, V>,
}

impl<K: Ord, V> BudgetedMap<K, V> {
    /// An empty map, which allocates nothing.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    /// Sets `key` to `value` and returns the value it replaces. A new key reserves its room
    /// first; replacing a value reserves nothing.
    ///
    /// # Errors
    ///
    /// [`BudgetExceeded`] when the budget cannot cover a new key; the map is then unchanged.
    pub fn insert(
        &mut self,
        key: K,
        value: V,
        budget: &mut RequestBudget,
    ) -> Result<Option<V>, BudgetExceeded> {
        if let Some(slot) = self.entries.get_mut(&key) {
            return Ok(Some(std::mem::replace(slot, value)));
        }
        budget.reserve_bytes(size_of::<(K, V)>().saturating_mul(2))?;
        self.entries.insert(key, value);
        Ok(None)
    }

    /// The value of `key`, if it is set.
    #[must_use]
    pub fn get(&self, key: &K) -> Option<&V> {
        self.entries.get(key)
    }

    /// The entries, in key order.
    pub fn iter(&self) -> btree_map::Iter<'_, K, V> {
        self.entries.iter()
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

impl<'a, K, V> IntoIterator for &'a BudgetedMap<K, V> {
    type Item = (&'a K, &'a V);
    type IntoIter = btree_map::Iter<'a, K, V>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::{BudgetLimits, Counter};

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
    fn insert_reserves_for_new_keys_only() {
        let entry = 2 * size_of::<(u32, u64)>();
        let mut budget = budget(u64::try_from(2 * entry).unwrap());
        let mut map = BudgetedMap::new();
        assert_eq!(map.insert(2_u32, 20_u64, &mut budget), Ok(None));
        assert_eq!(map.insert(1, 10, &mut budget), Ok(None));
        assert_eq!(map.insert(2, 21, &mut budget), Ok(Some(20)));
        let exceeded = map.insert(3, 30, &mut budget).unwrap_err();
        assert_eq!(exceeded.counter, Counter::Memory);
        let entries: Vec<_> = map.iter().map(|(k, v)| (*k, *v)).collect();
        assert_eq!(entries, [(1, 10), (2, 21)]);
    }
}
