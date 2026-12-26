use super::FxNodeRef;

const NONE: u32 = u32::MAX;

/** The slots on the graphics card for one kind of particles. If all are taken, the oldest particle gives up its own. */
pub(crate) struct FxCardPool {
    first: u32,
    owners: Vec<Option<FxNodeRef>>,
    /** The neighbours of every taken slot, from the oldest particle to the newest. */
    next: Vec<u32>,
    previous: Vec<u32>,
    oldest: u32,
    newest: u32,
    free: Vec<u32>,
}

impl FxCardPool {
    pub fn new(first: u32, count: u32) -> FxCardPool {
        FxCardPool {
            first,
            owners: vec![None; count as usize],
            next: vec![NONE; count as usize],
            previous: vec![NONE; count as usize],
            oldest: NONE,
            newest: NONE,
            free: (0..count).rev().collect(),
        }
    }

    /** Takes a slot for a new particle, and returns whose particle had it until now. None if the pool has no slots. */
    pub fn take(&mut self, owner: FxNodeRef) -> Option<(u32, Option<FxNodeRef>)> {
        let mut displaced = None;
        let slot = match self.free.pop() {
            Some(slot) => slot,
            None if self.oldest == NONE => return None,
            None => {
                let slot = self.oldest;
                displaced = self.unlink(slot);
                slot
            }
        };
        let place = slot as usize;
        self.owners[place] = Some(owner);
        self.previous[place] = self.newest;
        self.next[place] = NONE;
        match self.newest {
            NONE => self.oldest = slot,
            newest => self.next[newest as usize] = slot,
        }
        self.newest = slot;
        Some((self.first + slot, displaced))
    }

    pub fn give_back(&mut self, slot: u32) {
        let slot = slot - self.first;
        self.unlink(slot);
        self.free.push(slot);
    }

    fn unlink(&mut self, slot: u32) -> Option<FxNodeRef> {
        let (previous, next) = (self.previous[slot as usize], self.next[slot as usize]);
        match previous {
            NONE => self.oldest = next,
            previous => self.next[previous as usize] = next,
        }
        match next {
            NONE => self.newest = previous,
            next => self.previous[next as usize] = previous,
        }
        self.owners[slot as usize].take()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{FxNode, FxNodeKind};
    use super::*;
    use std::rc::Rc;

    #[test]
    fn the_oldest_particle_makes_room() {
        let mut pool = FxCardPool::new(10, 3);
        let nodes: Vec<FxNodeRef> = (0..5).map(|_| FxNode::new(FxNodeKind::Node)).collect();
        for (index, node) in nodes[..3].iter().enumerate() {
            let (slot, displaced) = pool.take(node.clone()).expect("a slot");
            assert_eq!(slot, 10 + index as u32);
            assert!(displaced.is_none());
        }
        let displaced = |taken: Option<(u32, Option<FxNodeRef>)>| {
            let (slot, owner) = taken.expect("a slot");
            (slot, owner.expect("someone had it"))
        };
        let (slot, owner) = displaced(pool.take(nodes[3].clone()));
        assert_eq!(slot, 10);
        assert!(Rc::ptr_eq(&owner, &nodes[0]));

        pool.give_back(12);
        let (slot, owner) = pool.take(nodes[4].clone()).expect("a slot");
        assert_eq!(slot, 12);
        assert!(owner.is_none());
        let (slot, owner) = displaced(pool.take(nodes[0].clone()));
        assert_eq!(slot, 11);
        assert!(Rc::ptr_eq(&owner, &nodes[1]));
    }

    #[test]
    fn an_empty_pool_has_no_slots() {
        let mut pool = FxCardPool::new(0, 0);
        assert!(pool.take(FxNode::new(FxNodeKind::Node)).is_none());
    }
}
