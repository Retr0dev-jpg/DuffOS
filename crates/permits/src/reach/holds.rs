//! What holds for a program that runs: what is written down about it, and what the user has said until it ends.
//!
//! Both are his word. Of a yes until the program ends he can take back everything with a no that is written down: that is the one he
//! sees in Settings. A no until it ends stands among his own rules, as if it was written down: a more precise yes wins
//! against it there, and a yes to just the same that comes later takes its place. Otherwise what he allows in Settings would do
//! nothing for a program that he has said no to and that runs on.

use super::{Entrance, Protocol, Rule, Rules, Said, Subnet, Wish, judge, judge_entrance};

/// The rules about one program that count at this moment.
#[derive(Clone, Debug, Default)]
pub struct Holds {
    /// What the user has written down, and what an administrator has.
    own: Rules,
    common: Rules,
    /// What the user has allowed, and what he has refused, until the program ends.
    yes_for_now: Rules,
    no_for_now: Rules,
    /// His own rules with those noes among them.
    own_with_noes: Rules,
}

impl Holds {
    /// What the user has written down.
    pub fn own(&self) -> &Rules {
        &self.own
    }

    /// What an administrator has.
    pub fn common(&self) -> &Rules {
        &self.common
    }

    /// Whether there is anything that holds until the program ends.
    pub fn has_some_for_now(&self) -> bool {
        !self.yes_for_now.is_empty() || !self.no_for_now.is_empty()
    }

    /// Takes in what is written down now.
    pub fn take(&mut self, own: Rules, common: Rules) {
        // What he has allowed since is his later word about that.
        let before = &self.own;
        self.no_for_now.0.retain(|no| own.about(&no.about) != Some(true) || before.about(&no.about) == Some(true));
        (self.own, self.common) = (own, common);
        self.put_together();
    }

    /// Takes in what the user has said until the program ends.
    pub fn say_for_now(&mut self, rule: Rule) {
        let (his, other) = match rule.allows {
            true => (&mut self.yes_for_now, &mut self.no_for_now),
            false => (&mut self.no_for_now, &mut self.yes_for_now),
        };
        other.forget(&rule.about);
        his.say_for_now(rule);
        self.put_together();
    }

    /// The last one has ended, and one starts anew.
    pub fn begin_anew(&mut self) {
        (self.yes_for_now, self.no_for_now) = (Rules::default(), Rules::default());
        self.put_together();
    }

    fn put_together(&mut self) {
        self.own_with_noes = self.own.clone();
        self.own_with_noes.0.extend(self.no_for_now.0.iter().cloned());
    }

    /// What all of it says to what the program wants ([`judge`]).
    pub fn judge(&self, wish: Wish<'_>, networks: &[Subnet]) -> Said {
        judge(&self.yes_for_now, &Rules::default(), wish, networks).or(judge(&self.own_with_noes, &self.common, wish, networks))
    }

    /// What it says about who may come to this port ([`judge_entrance`]).
    pub fn judge_entrance(&self, port: u16, protocol: Protocol) -> Entrance {
        let for_now = judge_entrance(&self.yes_for_now, &Rules::default(), port, protocol);
        for_now.or(judge_entrance(&self.own_with_noes, &self.common, port, protocol))
    }
}
