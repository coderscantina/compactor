//! An open-addressing set of `u32` indexes into storage the caller owns, such as the start of a
//! name in the name buffer or a clone group's slot. The caller hashes and compares by index, so a
//! member costs 4 bytes, a quarter of a `HashMap<u64, u32>` entry.

/// An empty slot.
const EMPTY: u32 = u32::MAX;

#[derive(Default)]
pub(crate) struct IndexSet {
    /// Linear probing, at most three quarters full, a power of two long once used.
    slots: Vec<u32>,
    count: usize,
}

impl IndexSet {
    /// The member whose key `is_key` accepts, or `None`. `hash` is the key's hash.
    pub fn get(&self, hash: u64, is_key: impl Fn(u32) -> bool) -> Option<u32> {
        if self.slots.is_empty() {
            return None;
        }
        self.find(hash, is_key).ok().map(|slot| self.slots[slot])
    }

    /// Adds `index` under `hash` unless a member with the same key is there, and returns that
    /// member or `index`. `hash_of` hashes an existing member's key, for growing.
    pub fn insert(
        &mut self,
        index: u32,
        hash: u64,
        is_key: impl Fn(u32) -> bool,
        hash_of: impl Fn(u32) -> u64,
    ) -> u32 {
        if (self.count + 1) * 4 > self.slots.len() * 3 {
            self.grow(&hash_of);
        }
        match self.find(hash, is_key) {
            Ok(slot) => self.slots[slot],
            Err(slot) => {
                self.slots[slot] = index;
                self.count += 1;
                index
            }
        }
    }

    /// Takes the member with the key `is_key` accepts out of the set.
    pub fn remove(
        &mut self,
        hash: u64,
        is_key: impl Fn(u32) -> bool,
        hash_of: impl Fn(u32) -> u64,
    ) {
        if self.slots.is_empty() {
            return;
        }
        let Ok(mut hole) = self.find(hash, is_key) else {
            return;
        };
        // Backward shift: later members of the probe run move into the hole when their home slot
        // doesn't lie between the hole and them, so no lookup stops short at the hole.
        let mask = self.slots.len() - 1;
        let mut next = hole;
        loop {
            next = (next + 1) & mask;
            let member = self.slots[next];
            if member == EMPTY {
                break;
            }
            let home = hash_of(member) as usize & mask;
            if (next.wrapping_sub(home) & mask) >= (next.wrapping_sub(hole) & mask) {
                self.slots[hole] = member;
                hole = next;
            }
        }
        self.slots[hole] = EMPTY;
        self.count -= 1;
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Empties the set and keeps its room.
    pub fn clear(&mut self) {
        self.slots.fill(EMPTY);
        self.count = 0;
    }

    /// The slot holding the key, or the empty slot where it goes.
    fn find(&self, hash: u64, is_key: impl Fn(u32) -> bool) -> Result<usize, usize> {
        let mask = self.slots.len() - 1;
        let mut slot = hash as usize & mask;
        loop {
            match self.slots[slot] {
                EMPTY => return Err(slot),
                member if is_key(member) => return Ok(slot),
                _ => slot = (slot + 1) & mask,
            }
        }
    }

    /// Doubles the set, placing the members again.
    fn grow(&mut self, hash_of: impl Fn(u32) -> u64) {
        let size = (self.slots.len() * 2).max(1024);
        let old = std::mem::replace(&mut self.slots, vec![EMPTY; size]);
        let mask = size - 1;
        for member in old.into_iter().filter(|member| *member != EMPTY) {
            let mut slot = hash_of(member) as usize & mask;
            while self.slots[slot] != EMPTY {
                slot = (slot + 1) & mask;
            }
            self.slots[slot] = member;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removed_members_leave_the_rest_findable() {
        // Few distinct hashes, so long probe runs that wrap around the end.
        let hash = |key: u32| u64::from(key % 7) * 146 + 1020;
        let mut set = IndexSet::default();
        for key in 0..700 {
            set.insert(key, hash(key), |member| member == key, hash);
        }
        for key in (0..700).filter(|key| key % 3 == 0) {
            set.remove(hash(key), |member| member == key, hash);
        }
        for key in 0..700 {
            let found = set.get(hash(key), |member| member == key);
            assert_eq!(found, (key % 3 != 0).then_some(key), "{key}");
        }
        assert_eq!(set.count, 700 - 234);
    }
}
