//! LuaJIT 2.1's table for integer keys, which decides the order in which `pairs()` visits them.
//!
//! PoB merges the allocated tree nodes in `pairs()` order (`CalcSetup.lua:427`), so reproducing
//! its results needs the table's layout, not just its keys (design note 0003 §3.3). This models
//! `lj_tab.c` and `lj_tab.h` of the image's LuaJIT (2.1 at `2460b3ff`, x64 with `LJ_GC64`) for
//! tables whose keys are integers that fit an `i32`:
//!
//! - the array part, holding keys `0..asize`, and the hash part, a power of two of nodes;
//! - a key's main position, the x86 variant of `hashrot` over the key's double;
//! - inserts that move a colliding node out of a foreign main position, with free nodes taken
//!   from the top down;
//! - the rehash when no free node is left, which sizes both parts from the live keys alone;
//! - a `nil` store to an absent key, which creates the key with a `nil` value, as the
//!   interpreter and the JIT both do.
//!
//! Values are only present or `nil`: the layout does not depend on them. The L0 numerics corpus
//! (fn `pairs`, crosscheck §8.1) checks the order against the image's LuaJIT.
//!
//! ```
//! use tc_core::calc::pob_math::lua_table::LuaTable;
//!
//! let mut table = LuaTable::new();
//! for key in [54447, 4203, 9485] {
//!     table.insert(key)?;
//! }
//! assert_eq!(table.keys().collect::<Vec<_>>(), [4203, 54447, 9485]);
//! assert_eq!(table.copied()?.keys().collect::<Vec<_>>(), [54447, 4203, 9485]);
//! # Ok::<(), tc_core::Error>(())
//! ```

use crate::Error;

/// `LJ_MAX_ABITS`: the array part's size classes.
const MAX_ABITS: usize = 28;
/// `LJ_MAX_ASIZE`: keys at or above it never go to the array part.
const MAX_ASIZE: u32 = (1 << (MAX_ABITS - 1)) + 1;
/// `LJ_MAX_HBITS`: a larger hash part is LuaJIT's "table overflow" error.
const MAX_HBITS: u32 = 26;

/// One hash node. A node with a key and no live value is a dead key: lookups still find it, but
/// an insert may take its slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Node {
    key: Option<i32>,
    live: bool,
    next: Option<u32>,
}

/// Where a key's value is stored.
#[derive(Clone, Copy)]
enum Slot {
    Array(usize),
    Hash(u32),
}

/// A LuaJIT table with integer keys, for its iteration order. [`LuaTable::new`] is a fresh `{}`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LuaTable {
    /// The array part: slot `i` holds key `i`.
    array: Vec<bool>,
    /// The hash part; empty while the table has none (LuaJIT's shared nil node).
    nodes: Vec<Node>,
    /// Free nodes are searched for below this index.
    free_top: u32,
}

impl LuaTable {
    /// A fresh empty table, as `{}` creates.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `t[key] = true`.
    ///
    /// # Errors
    ///
    /// [`Error::TableOverflow`] when the hash part would need more than 2^26 nodes, where LuaJIT
    /// raises "table overflow".
    pub fn insert(&mut self, key: i32) -> Result<(), Error> {
        self.store(key, true)
    }

    /// `t[key] = nil`. A key that is absent is created, with a `nil` value, so the store can
    /// change the layout and trigger a rehash.
    ///
    /// # Errors
    ///
    /// [`Error::TableOverflow`], as for [`LuaTable::insert`].
    pub fn store_nil(&mut self, key: i32) -> Result<(), Error> {
        self.store(key, false)
    }

    /// Whether `key` has a slot, live or dead, so that storing to it leaves the layout as it is.
    ///
    /// # Errors
    ///
    /// [`Error::TableInvariant`] when a hash chain has a cycle, which a sound layout never has.
    pub fn has_slot(&self, key: i32) -> Result<bool, Error> {
        if usize::try_from(key).is_ok_and(|index| index < self.array.len()) {
            return Ok(true);
        }
        Ok(self.find(key)?.is_some())
    }

    /// The live keys in `pairs()` order: the array part by index, then the hash part by node.
    pub fn keys(&self) -> impl Iterator<Item = i32> + '_ {
        let array = (0..)
            .zip(&self.array)
            .filter(|(_, live)| **live)
            .map(|(key, _)| key);
        let hash = self
            .nodes
            .iter()
            .filter(|node| node.live)
            .filter_map(|node| node.key);
        array.chain(hash)
    }

    /// PoB's `copyTable(t)`: a fresh table with every key inserted in `pairs()` order.
    ///
    /// # Errors
    ///
    /// [`Error::TableOverflow`], as for [`LuaTable::insert`].
    pub fn copied(&self) -> Result<Self, Error> {
        let mut copy = Self::new();
        for key in self.keys() {
            copy.insert(key)?;
        }
        Ok(copy)
    }

    fn store(&mut self, key: i32, live: bool) -> Result<(), Error> {
        let slot = self.slot(key)?;
        self.set(slot, live);
        Ok(())
    }

    /// Reinserts a live key during a resize, which sized the parts for it: no rehash.
    fn reinsert(&mut self, key: i32) -> Result<(), Error> {
        let slot = self.existing_or_new(key)?.ok_or(Error::TableInvariant)?;
        self.set(slot, true);
        Ok(())
    }

    fn set(&mut self, slot: Slot, live: bool) {
        match slot {
            Slot::Array(index) => {
                if let Some(value) = self.array.get_mut(index) {
                    *value = live;
                }
            }
            Slot::Hash(index) => self.node_mut(index).live = live,
        }
    }

    /// `lj_tab_set`: the key's slot, created if absent. A table with no room is rehashed once;
    /// the rehash sizes it for the key, so a second miss means the layout is corrupt.
    fn slot(&mut self, key: i32) -> Result<Slot, Error> {
        if let Some(slot) = self.existing_or_new(key)? {
            return Ok(slot);
        }
        self.rehash(key)?;
        self.existing_or_new(key)?.ok_or(Error::TableInvariant)
    }

    /// The key's slot without a rehash: its array slot, its node, or a new node; `None` when
    /// the hash part has no room.
    fn existing_or_new(&mut self, key: i32) -> Result<Option<Slot>, Error> {
        if let Some(index) = usize::try_from(key)
            .ok()
            .filter(|index| *index < self.array.len())
        {
            return Ok(Some(Slot::Array(index)));
        }
        let index = match self.find(key)? {
            Some(index) => Some(index),
            None => self.new_key(key)?,
        };
        Ok(index.map(Slot::Hash))
    }

    /// The next node of a chain walk that has taken `steps` steps so far. A walk longer than the
    /// hash part has a cycle, which a sound layout never has.
    fn chain_next(&self, index: u32, steps: &mut usize) -> Result<Option<u32>, Error> {
        *steps += 1;
        if *steps > self.nodes.len() {
            return Err(Error::TableInvariant);
        }
        Ok(self.node(index).next)
    }

    // INVARIANT: every node index comes from a main position, masked by `nodes.len() - 1`, from a
    // `next` link, which only points at nodes of the current part, or from `free_top`, which is
    // at most `nodes.len()`. A resize replaces the nodes and resets all three.
    #[expect(
        clippy::expect_used,
        reason = "node indexes are in range, see the INVARIANT"
    )]
    fn node(&self, index: u32) -> &Node {
        self.nodes
            .get(index as usize)
            .expect("node index is inside the hash part")
    }

    #[expect(
        clippy::expect_used,
        reason = "node indexes are in range, see the INVARIANT"
    )]
    fn node_mut(&mut self, index: u32) -> &mut Node {
        self.nodes
            .get_mut(index as usize)
            .expect("node index is inside the hash part")
    }

    /// The main position of `key`; the hash part must exist.
    fn main_position(&self, key: i32) -> u32 {
        let mask = u32::try_from(self.nodes.len().saturating_sub(1)).unwrap_or(u32::MAX);
        hash(key) & mask
    }

    /// The main position of the key at node `index`, if it has one.
    fn main_position_of(&self, index: u32) -> Option<u32> {
        self.node(index).key.map(|key| self.main_position(key))
    }

    fn find(&self, key: i32) -> Result<Option<u32>, Error> {
        if self.nodes.is_empty() {
            return Ok(None);
        }
        let (mut at, mut steps) = (Some(self.main_position(key)), 0);
        while let Some(index) = at {
            if self.node(index).key == Some(key) {
                return Ok(Some(index));
            }
            at = self.chain_next(index, &mut steps)?;
        }
        Ok(None)
    }

    /// `lj_tab_newkey` (Brent's variation): the node for a new key, or `None` when the table
    /// must be rehashed first.
    fn new_key(&mut self, key: i32) -> Result<Option<u32>, Error> {
        if self.nodes.is_empty() {
            return Ok(None);
        }
        let mut main = self.main_position(key);
        if self.node(main).live {
            let Some(free) = self.take_free() else {
                return Ok(None);
            };
            let mut collide = self.main_position_of(main).unwrap_or(main);
            if collide == main {
                self.node_mut(free).next = self.node(main).next;
                self.node_mut(main).next = Some(free);
                main = free;
            } else {
                let mut steps = 0;
                while self.node(collide).next != Some(main) {
                    collide = self
                        .chain_next(collide, &mut steps)?
                        .ok_or(Error::TableInvariant)?;
                }
                self.node_mut(collide).next = Some(free);
                *self.node_mut(free) = *self.node(main);
                let emptied = self.node_mut(main);
                emptied.next = None;
                emptied.live = false;
                self.rechain(main, free)?;
            }
        }
        self.node_mut(main).key = Some(key);
        Ok(Some(main))
    }

    /// The next free node below `free_top`, or `None` when none is left.
    fn take_free(&mut self) -> Option<u32> {
        while self.free_top > 0 {
            self.free_top -= 1;
            if self.node(self.free_top).key.is_none() {
                return Some(self.free_top);
            }
        }
        None
    }

    /// After a node moved from `main` to `moved`: relinks live keys in the moved chain whose main
    /// position is `main`, then every other live key not in its main position.
    fn rechain(&mut self, main: u32, moved: u32) -> Result<(), Error> {
        let (mut cursor, mut steps) = (moved, 0);
        while let Some(next) = self.chain_next(cursor, &mut steps)? {
            if !(self.node(next).live && self.main_position_of(next) == Some(main)) {
                cursor = next;
                continue;
            }
            self.node_mut(cursor).next = self.node(next).next;
            self.node_mut(next).next = self.node(main).next;
            self.node_mut(main).next = Some(next);
            while let Some(next) = self.chain_next(cursor, &mut steps)? {
                match self.main_position_of(next).filter(|_| self.node(next).live) {
                    Some(home) if home != cursor && home != next => {
                        self.node_mut(cursor).next = self.node(next).next;
                        self.node_mut(next).next = self.node(home).next;
                        self.node_mut(home).next = Some(next);
                    }
                    _ => cursor = next,
                }
            }
            return Ok(());
        }
        Ok(())
    }

    /// `rehashtab`: resizes both parts for the live keys plus `extra`.
    fn rehash(&mut self, extra: i32) -> Result<(), Error> {
        let mut bins = [0_usize; MAX_ABITS];
        let mut integers = self.count_array(&mut bins);
        let mut total = 1 + integers;
        for key in self
            .nodes
            .iter()
            .filter(|node| node.live)
            .filter_map(|node| node.key)
        {
            integers += count_integer(key, &mut bins);
            total += 1;
        }
        integers += count_integer(extra, &mut bins);
        let (array_size, in_array) = best_array_size(&bins, integers);
        self.resize(array_size, hash_bits(total.saturating_sub(in_array)))
    }

    /// `countarray`: counts the live array slots into `bins` by size class.
    fn count_array(&self, bins: &mut [usize; MAX_ABITS]) -> usize {
        let size = self.array.len();
        if size == 0 {
            return 0;
        }
        let (mut counted, mut index) = (0, 0);
        for (class, bin) in bins.iter_mut().enumerate() {
            let mut top = 2_usize << class;
            if top >= size {
                top = size - 1;
                if index > top {
                    break;
                }
            }
            let live = self
                .array
                .get(index..=top)
                .map_or(0, |slots| slots.iter().filter(|live| **live).count());
            index = top + 1;
            *bin += live;
            counted += live;
        }
        counted
    }

    /// `lj_tab_resize`: new parts of the given sizes, then the old live keys reinserted, the
    /// array keys that no longer fit first, then the hash nodes in node order.
    fn resize(&mut self, array_size: usize, hash_bits: u32) -> Result<(), Error> {
        if hash_bits > MAX_HBITS {
            return Err(Error::TableOverflow);
        }
        let old_nodes = std::mem::take(&mut self.nodes);
        if array_size > self.array.len() {
            self.array.resize(array_size, false);
        }
        let node_count: u32 = if hash_bits == 0 { 0 } else { 1 << hash_bits };
        self.nodes = vec![Node::default(); node_count as usize];
        self.free_top = node_count;
        if array_size < self.array.len() {
            let dropped = self.array.split_off(array_size);
            for (index, _) in (array_size..).zip(dropped).filter(|(_, live)| *live) {
                let key = i32::try_from(index).map_err(|_| Error::TableOverflow)?;
                self.reinsert(key)?;
            }
        }
        for key in old_nodes
            .iter()
            .filter(|node| node.live)
            .filter_map(|node| node.key)
        {
            self.reinsert(key)?;
        }
        Ok(())
    }
}

/// `hashnum` on x86 and x64: `hashrot` of the key's double, its high word shifted left by one.
fn hash(key: i32) -> u32 {
    let [b0, b1, b2, b3, b4, b5, b6, b7] = f64::from(key).to_bits().to_le_bytes();
    let mut lo = u32::from_le_bytes([b0, b1, b2, b3]);
    let mut hi = u32::from_le_bytes([b4, b5, b6, b7]) << 1;
    lo ^= hi;
    hi = hi.rotate_left(14);
    lo = lo.wrapping_sub(hi);
    hi = hi.rotate_left(5);
    hi ^= lo;
    hi.wrapping_sub(lo.rotate_left(13))
}

/// `countint`: 1, counted into its size class, when `key` could go to the array part.
fn count_integer(key: i32, bins: &mut [usize; MAX_ABITS]) -> usize {
    let Some(key) = u32::try_from(key).ok().filter(|key| *key < MAX_ASIZE) else {
        return 0;
    };
    let class = if key > 2 { floor_log2(key - 1) } else { 0 };
    if let Some(bin) = bins.get_mut(class as usize) {
        *bin += 1;
    }
    1
}

/// `bestasize`: the array size that is over half full for the most keys, and how many keys it
/// takes.
fn best_array_size(bins: &[usize; MAX_ABITS], integers: usize) -> (usize, usize) {
    let (mut size, mut taken, mut sum) = (0, 0, 0);
    for (class, &count) in bins.iter().enumerate() {
        if 2 * integers <= 1 << class || sum == integers {
            break;
        }
        if count > 0 {
            sum += count;
            if 2 * sum > 1 << class {
                size = (2 << class) + 1;
                taken = sum;
            }
        }
    }
    (size, taken)
}

/// `hsize2hbits`: the hash bits for `count` keys.
fn hash_bits(count: usize) -> u32 {
    match count {
        0 => 0,
        1 => 1,
        _ => 1 + floor_log2(u32::try_from(count - 1).unwrap_or(u32::MAX)),
    }
}

/// `lj_fls`: the index of the highest set bit; `x` is not 0.
fn floor_log2(x: u32) -> u32 {
    31 - x.leading_zeros()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(ops: &[i32]) -> LuaTable {
        let mut table = LuaTable::new();
        for &op in ops {
            table.insert(op).unwrap();
        }
        table
    }

    fn keys(table: &LuaTable) -> Vec<i32> {
        table.keys().collect()
    }

    // Expected orders are the harness LuaJIT's `pairs()` over the same inserts.
    #[test]
    fn insert_order_matches_luajit() {
        assert_eq!(keys(&table(&[54447, 4203, 9485])), [4203, 54447, 9485]);
        assert_eq!(
            keys(&table(&[54447, 4203, 9485, 61525, 13855])),
            [61525, 13855, 4203, 54447, 9485]
        );
    }

    #[test]
    fn copied_reinserts_in_pairs_order() {
        let copy = table(&[54447, 4203, 9485]).copied().unwrap();
        assert_eq!(keys(&copy), [54447, 4203, 9485]);
    }

    #[test]
    fn hash_of_zero_is_zero() {
        assert_eq!(hash(0), 0);
    }

    #[test]
    fn new_table_is_empty() {
        assert_eq!(keys(&LuaTable::new()), Vec::<i32>::new());
    }

    #[test]
    fn store_nil_on_absent_key_creates_a_dead_key() {
        let mut table = LuaTable::new();
        table.store_nil(70).unwrap();
        assert_eq!(keys(&table), Vec::<i32>::new());
        assert_eq!(table.nodes.iter().filter(|n| n.key == Some(70)).count(), 1);
    }

    #[test]
    fn store_nil_removes_a_live_key() {
        let mut table = table(&[100, 200, 300]);
        table.store_nil(200).unwrap();
        assert_eq!(keys(&table).len(), 2);
        assert!(!keys(&table).contains(&200));
    }

    #[test]
    fn dense_small_keys_move_to_the_array_part_in_order() {
        let table = table(&[5, 3, 1, 2, 4]);
        assert_eq!(keys(&table), [1, 2, 3, 4, 5]);
        assert!(table.array.len() > 5);
    }

    #[test]
    fn negative_and_large_keys_stay_in_the_hash_part() {
        let table = table(&[-1, i32::MIN, i32::MAX]);
        assert!(table.array.is_empty());
        let mut sorted = keys(&table);
        sorted.sort_unstable();
        assert_eq!(sorted, [i32::MIN, -1, i32::MAX]);
    }

    #[test]
    fn array_part_shrinks_and_reinserts_its_keys_into_the_hash() {
        let mut table = table(&[1, 2, 3, 4]);
        for key in [1, 2, 3] {
            table.store_nil(key).unwrap();
        }
        for key in 1000..1010 {
            table.insert(key).unwrap();
        }
        let mut sorted = keys(&table);
        sorted.sort_unstable();
        let mut want = vec![4];
        want.extend(1000..1010);
        assert_eq!(sorted, want);
    }

    /// The first key at or above `from` whose main position in a 4-node part is `slot`.
    fn key_at(slot: u32, from: i32) -> i32 {
        (from..).find(|key| hash(*key) & 3 == slot).unwrap()
    }

    // `lj_tab_newkey` moves `c` out of `x`'s main position and relinks `k`, which hangs off `c`
    // but has that main position, into the main position's chain. No insert sequence reaches
    // this layout in the corpus, so it is built by hand.
    #[test]
    fn new_key_rechains_a_key_left_behind_the_moved_node() {
        let (a, c, k) = (key_at(0, 1000), key_at(0, 2000), key_at(1, 3000));
        let x = key_at(1, k + 1);
        let node = |key, next| Node {
            key: Some(key),
            live: true,
            next,
        };
        let mut table = LuaTable {
            array: Vec::new(),
            nodes: vec![
                node(a, Some(1)),
                node(c, Some(2)),
                node(k, None),
                Node::default(),
            ],
            free_top: 4,
        };
        table.insert(x).unwrap();
        assert_eq!(table.nodes[1], node(x, Some(2)));
        assert_eq!(table.nodes[3], node(c, None));
        assert_eq!(table.nodes[0].next, Some(3));
        assert_eq!(table.find(k).unwrap(), Some(2));
    }

    #[test]
    fn hash_bits_rounds_up_to_a_power_of_two() {
        assert_eq!([0, 1, 2, 3, 4, 5, 9].map(hash_bits), [0, 1, 1, 2, 2, 3, 4]);
    }

    #[test]
    fn best_array_size_needs_more_than_half_full() {
        let mut bins = [0; MAX_ABITS];
        for key in [1, 2, 3, 4] {
            count_integer(key, &mut bins);
        }
        assert_eq!(best_array_size(&bins, 4), (5, 4));
        let mut sparse = [0; MAX_ABITS];
        for key in [1, 100] {
            count_integer(key, &mut sparse);
        }
        assert_eq!(best_array_size(&sparse, 2), (3, 1));
    }

    #[test]
    fn insert_into_a_cyclic_chain_is_an_invariant_error() {
        let (a, b) = (key_at(0, 1000), key_at(0, 2000));
        let x = key_at(0, b + 1);
        let node = |key, next| Node {
            key: Some(key),
            live: true,
            next,
        };
        let mut table = LuaTable {
            array: Vec::new(),
            nodes: vec![
                node(a, Some(1)),
                node(b, Some(0)),
                Node::default(),
                Node::default(),
            ],
            free_top: 4,
        };
        assert!(matches!(table.insert(x), Err(Error::TableInvariant)));
        assert!(matches!(table.store_nil(x), Err(Error::TableInvariant)));
    }

    #[test]
    fn insert_with_a_broken_predecessor_link_is_an_invariant_error() {
        let (a, c) = (key_at(0, 1000), key_at(1, 2000));
        let x = key_at(1, c + 1);
        let node = |key, next| Node {
            key: Some(key),
            live: true,
            next,
        };
        // `a` sits in `c`'s main position but no chain from `c`'s home leads to it.
        let mut table = LuaTable {
            array: Vec::new(),
            nodes: vec![
                node(c, None),
                node(a, None),
                Node::default(),
                Node::default(),
            ],
            free_top: 4,
        };
        assert!(matches!(table.insert(x), Err(Error::TableInvariant)));
    }

    #[test]
    fn resize_past_the_hash_limit_is_an_overflow() {
        let mut table = LuaTable::new();
        assert!(matches!(
            table.resize(0, MAX_HBITS + 1),
            Err(Error::TableOverflow)
        ));
    }

    #[cfg(not(target_arch = "wasm32"))]
    mod properties {
        use proptest::prelude::*;

        use super::*;

        /// The merge order after `ImportFromNodeList` removes `Init`'s start from `table` and
        /// inserts `class_start` and `allocated`.
        fn load(mut table: LuaTable, class_start: i32, allocated: &[i32]) -> Vec<i32> {
            table.store_nil(50459).unwrap();
            for &key in std::iter::once(&class_start).chain(allocated) {
                table.insert(key).unwrap();
            }
            table.copied().unwrap().keys().collect()
        }

        /// The table after `ResetNodes` stores nil for `reset`, in that order, from `Init`'s table.
        fn after_reset(reset: &[i32]) -> LuaTable {
            let mut table = LuaTable::new();
            table.insert(50459).unwrap();
            for &key in reset {
                table.store_nil(key).unwrap();
            }
            table
        }

        /// The merge order after the class and ascendancy starts swap in and `allocated` follows.
        fn load_from(mut table: LuaTable, allocated: &[i32]) -> Vec<i32> {
            table.store_nil(50459).unwrap();
            for &key in [54447, 32699].iter().chain(allocated) {
                table.insert(key).unwrap();
            }
            table.copied().unwrap().keys().collect()
        }

        #[test]
        fn has_slot_holds_for_live_and_dead_keys_only() {
            let mut table = LuaTable::new();
            assert!(!table.has_slot(7).unwrap());
            table.insert(70_000).unwrap();
            table.store_nil(70_001).unwrap();
            let before = table.clone();
            assert!(table.has_slot(70_000).unwrap());
            assert!(table.has_slot(70_001).unwrap());
            assert!(!table.has_slot(70_002).unwrap());
            table.store_nil(70_000).unwrap();
            table.store_nil(70_001).unwrap();
            assert_eq!(table.keys().count(), 0);
            assert_eq!(table.nodes.len(), before.nodes.len());
        }

        #[test]
        fn load_state_after_the_reset_depends_only_on_its_last_key() {
            let mut seed: u32 = 12_345;
            let mut keys = std::collections::BTreeSet::new();
            while keys.len() < 1_500 {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let key = i32::try_from((seed >> 8) % 65_535 + 1).unwrap();
                if ![50459, 54447, 32699].contains(&key) {
                    keys.insert(key);
                }
            }
            let ascending: Vec<i32> = keys.iter().copied().collect();
            let allocated: Vec<i32> = ascending.iter().copied().step_by(37).collect();
            let want = load_from(after_reset(&ascending), &allocated);
            for &last in &ascending {
                let rest = ascending.iter().copied().filter(|&key| key != last);
                let forwards: Vec<i32> = rest.clone().chain([last]).collect();
                let backwards: Vec<i32> = rest.rev().chain([last]).collect();
                let state = after_reset(&forwards);
                assert_eq!(state, after_reset(&backwards), "last key {last}");
                assert_eq!(load_from(state, &allocated), want, "last key {last}");
            }
        }

        #[test]
        fn insert_of_the_last_reset_key_reuses_its_dead_node() {
            let (other, key) = (65476, 8961);
            let mut reused = after_reset(&[other, key]);
            let mut fresh = after_reset(&[key, other]);
            for table in [&mut reused, &mut fresh] {
                table.store_nil(50459).unwrap();
                table.insert(key).unwrap();
            }
            assert_eq!(reused.find(key).unwrap(), Some(1));
            assert_eq!(fresh.find(key).unwrap(), Some(0));
        }

        proptest! {
            #[test]
            fn keys_are_the_live_set(ops in prop::collection::vec((-50_i32..70_000, any::<bool>()), 0..400)) {
                let mut table = LuaTable::new();
                let mut live = std::collections::BTreeSet::new();
                for (key, insert) in ops {
                    if insert {
                        table.insert(key).unwrap();
                        live.insert(key);
                    } else {
                        table.store_nil(key).unwrap();
                        live.remove(&key);
                    }
                }
                let got: Vec<i32> = table.keys().collect();
                prop_assert_eq!(got.len(), live.len());
                prop_assert_eq!(got.into_iter().collect::<std::collections::BTreeSet<_>>(), live);
            }

            #[test]
            fn load_order_depends_on_the_reset_order_only_through_reused_dead_keys(
                reset in prop::collection::btree_set(1_i32..65_536, 200..1_500),
                allocated in prop::collection::btree_set(1_i32..65_536, 1..120),
                class_start in 1_i32..65_536,
                rotation in any::<usize>(),
            ) {
                let reset: Vec<i32> = reset.into_iter().filter(|key| *key != 50459).collect();
                let allocated: Vec<i32> = allocated.into_iter().collect();
                let mut shuffled = reset.clone();
                let len = shuffled.len().max(1);
                shuffled.rotate_left(rotation % len);
                shuffled.reverse();
                let (forwards, backwards) = (after_reset(&reset), after_reset(&shuffled));
                let reuses_a_dead_key = |table: &LuaTable| {
                    std::iter::once(&class_start)
                        .chain(&allocated)
                        .filter(|key| **key != 50459)
                        .any(|key| table.has_slot(*key).unwrap())
                };
                prop_assume!(!reuses_a_dead_key(&forwards) && !reuses_a_dead_key(&backwards));
                prop_assert_eq!(
                    load(forwards, class_start, &allocated),
                    load(backwards, class_start, &allocated)
                );
            }
        }
    }
}
