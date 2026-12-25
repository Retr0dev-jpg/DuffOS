//! How far something is that takes long: the check of a volume.

/// Says how far it is, in thousandths of the whole, and never that it went back.
pub(crate) struct Progress<'a> {
    say: &'a mut dyn FnMut(u32),
    /// What was said last.
    said: u32,
    /// What the part that is under way begins and ends with.
    from: u32,
    to: u32,
}

impl<'a> Progress<'a> {
    pub fn new(say: &'a mut dyn FnMut(u32)) -> Self {
        Self { say, said: 0, from: 0, to: 0 }
    }
}

impl Progress<'_> {
    pub fn said(&self) -> u32 {
        self.said
    }

    /// Another part begins, which ends at `to` per mille of the whole.
    pub fn part(&mut self, to: u32) {
        (self.from, self.to) = (self.said, to);
    }

    pub fn at(&mut self, done: u64, of: u64) {
        let now = self.from + (u64::from(self.to - self.from) * done.min(of) / of.max(1)) as u32;
        if now > self.said {
            self.said = now;
            (self.say)(now);
        }
    }

    pub fn end(&mut self) {
        self.to = 1000;
        self.at(1, 1);
    }
}
