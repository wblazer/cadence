use super::{Frame, Key, NONE};

#[derive(Default)]
pub(super) struct Slot {
    key: Key,
    chain: usize,
    older: usize,
    newer: usize,
    touched: u32,
    pub pending: bool,
    pub data: Vec<Frame>,
}

#[derive(Default)]
pub(crate) struct Cache {
    pub(super) slots: Vec<Slot>,
    table: Vec<usize>,
    len: usize,
    oldest: usize,
    newest: usize,
    epoch: u32,
}

impl Cache {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            slots: (0..capacity).map(|_| Slot::default()).collect(),
            table: vec![NONE; (capacity * 2).next_power_of_two()],
            len: 0,
            oldest: NONE,
            newest: NONE,
            epoch: 0,
        }
    }

    pub(super) fn grow(&mut self, space: &mut Self) {
        if self.slots.len() >= space.slots.len() {
            return;
        }
        space.slots[..self.len].swap_with_slice(&mut self.slots[..self.len]);
        space.len = self.len;
        space.oldest = self.oldest;
        space.newest = self.newest;
        space.epoch = self.epoch;
        for i in 0..self.len {
            space.index(i);
        }
        std::mem::swap(self, space);
    }

    pub(super) fn advance(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    fn bucket(&self, key: Key) -> usize {
        let x = key.token.wrapping_mul(0x9e3779b97f4a7c15)
            ^ (key.page as u64).wrapping_mul(0x517cc1b727220a95);
        (x >> 32) as usize & (self.table.len() - 1)
    }

    fn index(&mut self, i: usize) {
        let bucket = self.bucket(self.slots[i].key);
        self.slots[i].chain = self.table[bucket];
        self.table[bucket] = i;
    }

    fn unlink(&mut self, i: usize) {
        let Slot { older, newer, .. } = self.slots[i];
        if older == NONE {
            self.oldest = newer;
        } else {
            self.slots[older].newer = newer;
        }
        if newer == NONE {
            self.newest = older;
        } else {
            self.slots[newer].older = older;
        }
    }

    pub(super) fn available(&mut self, i: usize) {
        self.slots[i].touched = self.epoch.wrapping_sub(1);
        self.slots[i].older = self.newest;
        self.slots[i].newer = NONE;
        if self.newest != NONE {
            self.slots[self.newest].newer = i;
        } else {
            self.oldest = i;
        }
        self.newest = i;
    }

    #[inline]
    pub(super) fn find(&mut self, key: Key) -> Option<usize> {
        let mut i = self.table[self.bucket(key)];
        while i != NONE {
            let slot = &self.slots[i];
            if slot.key == key {
                if !slot.pending && slot.touched != self.epoch && self.newest != i {
                    self.unlink(i);
                    self.available(i);
                    self.slots[i].touched = self.epoch;
                }
                return Some(i);
            }
            i = slot.chain;
        }
        None
    }

    pub(super) fn claim(&mut self, key: Key) -> Option<usize> {
        self.advance();
        let i = if self.len < self.slots.len() {
            self.len += 1;
            self.len - 1
        } else {
            let i = self.oldest;
            if i == NONE {
                return None;
            }
            self.unlink(i);
            let bucket = self.bucket(self.slots[i].key);
            let next = self.slots[i].chain;
            let mut p = self.table[bucket];
            if p == i {
                self.table[bucket] = next;
            } else {
                while self.slots[p].chain != i {
                    p = self.slots[p].chain;
                }
                self.slots[p].chain = next;
            }
            i
        };
        self.slots[i].key = key;
        self.index(i);
        Some(i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_preserves_in_flight_ids_and_only_reclaims_available_pages() {
        let mut c = Cache::new(3);
        let key = |page| Key { token: 77, page };
        for page in 0..3 {
            let i = c.claim(key(page)).unwrap();
            assert_eq!(i, page);
            c.slots[i].pending = true;
        }
        assert!(c.claim(key(3)).is_none());
        c.slots[2].pending = false;
        c.slots[2].data.push([1., -1.]);
        c.available(2);
        let mut space = Cache::new(9);
        let stats = allocation_counter::measure(|| {
            c.grow(&mut space);
            for page in 0..3 {
                assert_eq!(c.find(key(page)), Some(page));
            }
            assert_eq!(c.slots[2].data[0], [1., -1.]);
            for page in 3..4096 {
                let i = c.claim(key(page)).unwrap();
                assert!(i >= 2);
                c.available(i);
                for prior in page.saturating_sub(6)..=page {
                    assert!(c.find(key(prior)).is_some());
                }
            }
            assert_eq!(c.find(key(0)), Some(0));
            assert_eq!(c.find(key(1)), Some(1));
        });
        assert_eq!((stats.count_total, stats.count_current), (0, 0));
    }
}
