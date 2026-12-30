//! Generational typed arena for IR nodes.
//!
//! Provides O(1) insertion, lookup, mutation, and removal with ABA protection
//! via generation counters, without any `unsafe` code.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;

/// A compact generational key identifying an entry in an [`Arena<T>`].
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct ArenaKey<T> {
    index: u32,
    generation: u32,
    #[cfg_attr(feature = "serialize", serde(skip))]
    _marker: PhantomData<fn() -> T>,
}

impl<T> ArenaKey<T> {
    /// Creates a new key from raw index and generation components.
    #[must_use]
    #[inline]
    pub const fn from_raw(index: u32, generation: u32) -> Self {
        Self {
            index,
            generation,
            _marker: PhantomData,
        }
    }

    /// Returns the raw slot index.
    #[must_use]
    #[inline]
    pub const fn index(self) -> u32 {
        self.index
    }

    /// Returns the generation counter.
    #[must_use]
    #[inline]
    pub const fn generation(self) -> u32 {
        self.generation
    }
}

impl<T> Copy for ArenaKey<T> {}
impl<T> Clone for ArenaKey<T> {
    #[inline]
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> PartialEq for ArenaKey<T> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index && self.generation == other.generation
    }
}

impl<T> Eq for ArenaKey<T> {}

impl<T> Hash for ArenaKey<T> {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.index.hash(state);
        self.generation.hash(state);
    }
}

impl<T> fmt::Debug for ArenaKey<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ArenaKey({}v{})", self.index, self.generation)
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

/// A generational slot-map style arena storing values of type `T`.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct Arena<T> {
    slots: Vec<Slot<T>>,
    free_list: Vec<u32>,
    len: usize,
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Arena<T> {
    /// Creates an empty arena.
    #[must_use]
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            free_list: Vec::new(),
            len: 0,
        }
    }

    /// Creates an empty arena with pre-allocated capacity.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            slots: Vec::with_capacity(capacity),
            free_list: Vec::new(),
            len: 0,
        }
    }

    /// Returns the number of live elements in the arena.
    #[must_use]
    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` if the arena contains no live elements.
    #[must_use]
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Inserts a value and returns its unique [`ArenaKey`].
    pub fn insert(&mut self, value: T) -> ArenaKey<T> {
        self.len += 1;
        if let Some(index) = self.free_list.pop() {
            let slot = &mut self.slots[index as usize];
            slot.value = Some(value);
            ArenaKey::from_raw(index, slot.generation)
        } else {
            let index = self.slots.len() as u32;
            self.slots.push(Slot {
                generation: 1,
                value: Some(value),
            });
            ArenaKey::from_raw(index, 1)
        }
    }

    /// Returns a shared reference to the value for `key`, or `None` if stale/missing.
    #[must_use]
    #[inline]
    pub fn get(&self, key: ArenaKey<T>) -> Option<&T> {
        let slot = self.slots.get(key.index as usize)?;
        if slot.generation == key.generation {
            slot.value.as_ref()
        } else {
            None
        }
    }

    /// Returns a mutable reference to the value for `key`, or `None` if stale/missing.
    #[must_use]
    #[inline]
    pub fn get_mut(&mut self, key: ArenaKey<T>) -> Option<&mut T> {
        let slot = self.slots.get_mut(key.index as usize)?;
        if slot.generation == key.generation {
            slot.value.as_mut()
        } else {
            None
        }
    }

    /// Returns `true` if `key` currently points to a live entry.
    #[must_use]
    #[inline]
    pub fn contains(&self, key: ArenaKey<T>) -> bool {
        self.get(key).is_some()
    }

    /// Removes the entry for `key`, returning its value if live.
    pub fn remove(&mut self, key: ArenaKey<T>) -> Option<T> {
        let slot = self.slots.get_mut(key.index as usize)?;
        if slot.generation != key.generation {
            return None;
        }
        let value = slot.value.take()?;
        slot.generation = slot.generation.wrapping_add(1).max(1);
        self.free_list.push(key.index);
        self.len -= 1;
        Some(value)
    }

    /// Iterates over all live `(ArenaKey<T>, &T)` pairs.
    pub fn iter(&self) -> impl Iterator<Item = (ArenaKey<T>, &T)> {
        self.slots.iter().enumerate().filter_map(|(i, slot)| {
            slot.value
                .as_ref()
                .map(|v| (ArenaKey::from_raw(i as u32, slot.generation), v))
        })
    }

    /// Iterates over all live `(ArenaKey<T>, &mut T)` pairs.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (ArenaKey<T>, &mut T)> {
        self.slots.iter_mut().enumerate().filter_map(|(i, slot)| {
            let generation = slot.generation;
            slot.value
                .as_mut()
                .map(|v| (ArenaKey::from_raw(i as u32, generation), v))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arena_insert_get_remove_and_aba_protection() {
        let mut arena = Arena::new();
        let k1 = arena.insert("first");
        let k2 = arena.insert("second");
        assert_eq!(arena.len(), 2);
        assert_eq!(arena.get(k1), Some(&"first"));
        assert_eq!(arena.get(k2), Some(&"second"));

        assert_eq!(arena.remove(k1), Some("first"));
        assert_eq!(arena.len(), 1);
        assert_eq!(arena.get(k1), None);

        // Slot reuse increments generation so stale k1 still returns None.
        let k3 = arena.insert("third");
        assert_eq!(k3.index(), k1.index());
        assert_ne!(k3.generation(), k1.generation());
        assert_eq!(arena.get(k1), None);
        assert_eq!(arena.get(k3), Some(&"third"));
    }
}
