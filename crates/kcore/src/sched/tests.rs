use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::thread;
use std::time::Duration;

use super::*;

/// The times of the tests: any unit, as long as it is the same one.
const TURN: u64 = 1000;
const PATIENCE: u64 = 50 * TURN;

/// Numbers that look like chance, and are the same in every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % limit as u64) as usize
    }

    fn one_in(&mut self, times: usize) -> bool {
        self.below(times) == 0
    }
}

// --- The lines ------------------------------------------------------------------

#[test]
fn whoever_has_waited_longest_stands_first_in_its_line() {
    let mut queues = Queues::<8>::new();
    for (slot, since) in [(3, 10), (1, 20), (6, 30)] {
        queues.push(slot, Level::Normal, Place::New, since);
    }
    // These have waited in other lines before.
    queues.push(0, Level::Normal, Place::New, 25);
    queues.push(7, Level::Normal, Place::New, 5);
    queues.push(5, Level::Normal, Place::New, 20);
    assert_eq!(queues.line(Level::Normal, Place::New).collect::<Vec<_>>(), [7, 3, 1, 5, 0, 6]);
    assert_eq!(queues.count(Level::Normal), 6);
    assert_eq!(queues.count(Level::Front), 0);
    assert_eq!(queues.oldest(|_| true), Some(7));
    assert_eq!(queues.oldest(|slot| slot != 7 && slot != 3), Some(1));
}

#[test]
fn anybody_can_leave_a_line() {
    let line = |queues: &Queues<4>| queues.line(Level::System, Place::Woken).collect::<Vec<_>>();
    for leaves in 0..4 {
        let mut queues = Queues::<4>::new();
        (0..4).for_each(|slot| queues.push(slot, Level::System, Place::Woken, slot as u64));
        assert!(queues.remove(leaves));
        assert!(!queues.remove(leaves));
        assert_eq!(queues.line_of(leaves), None);
        assert_eq!(line(&queues), (0..4).filter(|&slot| slot != leaves).collect::<Vec<_>>());
        queues.push(leaves, Level::System, Place::Woken, 9);
        assert_eq!(line(&queues).last(), Some(&leaves));
        (0..4).for_each(|slot| assert!(queues.remove(slot)));
        assert!(queues.is_empty());
        assert_eq!(line(&queues), []);
    }
}

#[test]
fn the_lines_are_served_by_level_and_then_by_place() {
    let mut queues = Queues::<8>::new();
    queues.push(0, Level::Background, Place::Woken, 0);
    queues.push(1, Level::Normal, Place::New, 0);
    queues.push(2, Level::Normal, Place::Begun, 0);
    queues.push(3, Level::Normal, Place::Woken, 0);
    queues.push(4, Level::Urgent, Place::New, 0);
    queues.push(5, Level::Front, Place::New, 0);
    assert_eq!(queues.all().collect::<Vec<_>>(), [4, 5, 3, 2, 1, 0]);
}

// --- One thing at a time ------------------------------------------------------------

/// Processors that do as they are told, with a clock that the test moves.
struct Machine<const TASKS: usize, const CPUS: usize> {
    sched: Sched<TASKS, CPUS>,
    now: u64,
}

impl<const TASKS: usize, const CPUS: usize> Machine<TASKS, CPUS> {
    fn new() -> Self {
        let mut sched = Sched::new();
        sched.set_times(TURN, PATIENCE);
        let mut this = Self { sched, now: 1 };
        (0..CPUS).for_each(|cpu| this.sched.begin(this.at(cpu)));
        this.obey();
        this
    }

    fn at(&self, cpu: usize) -> At {
        At { cpu, now: self.now }
    }

    /// All processors that have to look do so, until none has to.
    fn obey(&mut self) {
        loop {
            let set = self.sched.to_look();
            assert_eq!(self.sched.mistake(), None);
            if set == 0 {
                return;
            }
            for cpu in (0..CPUS).filter(|cpu| set & 1 << cpu != 0) {
                self.sched.look(self.at(cpu));
            }
        }
    }

    fn add(&mut self, slot: usize, level: Level) {
        self.sched.add(self.at(0), slot, level, None);
        self.obey();
    }

    /// The clock ticks for every processor, a turn after the last time.
    fn tick(&mut self) {
        self.now += TURN;
        for cpu in 0..CPUS {
            self.sched.tick(self.at(cpu));
        }
        self.obey();
    }

    /// What the processors run.
    fn runs(&self) -> [Option<usize>; CPUS] {
        core::array::from_fn(|cpu| self.sched.cpus[cpu].current)
    }

    fn wait(&mut self, cpu: usize) {
        self.sched.wait(self.at(cpu), Wait::Wake, None);
        self.obey();
    }

    fn wake(&mut self, slot: usize, need: Need) {
        self.sched.wake(self.at(0), slot, need);
        self.obey();
    }

    fn wait_for(&mut self, cpu: usize, holder: &Holder, misses: u32) -> bool {
        let taken = self.sched.wait_for(self.at(cpu), holder, misses, None) == Awaited::Taken;
        self.obey();
        taken
    }

    fn let_go(&mut self, cpu: usize, holder: &Holder) {
        if !holder.let_go() {
            self.sched.let_go(self.at(cpu), holder, true);
            self.obey();
        }
    }
}

#[test]
fn those_of_one_level_take_turns() {
    let mut machine = Machine::<8, 1>::new();
    (0..3).for_each(|slot| machine.add(slot, Level::Normal));
    let mut order = Vec::new();
    for _ in 0..7 {
        order.extend(machine.runs()[0]);
        machine.tick();
    }
    assert_eq!(order, [0, 1, 2, 0, 1, 2, 0]);
}

#[test]
fn whoever_is_of_a_higher_level_goes_first() {
    let mut machine = Machine::<8, 1>::new();
    machine.add(0, Level::Background);
    machine.add(1, Level::Normal);
    machine.add(2, Level::System);
    machine.add(3, Level::Front);
    assert_eq!(machine.runs(), [Some(2)]);
    // Alone at its level it goes on after every tick.
    machine.tick();
    assert_eq!(machine.runs(), [Some(2)]);
    for next in [Some(3), Some(1), Some(0), None] {
        machine.wait(0);
        assert_eq!(machine.runs(), [next]);
    }
    // And whoever is woken takes the processor from the others.
    for slot in 0..4 {
        machine.wake(slot, Need::Now);
    }
    assert_eq!(machine.runs(), [Some(2)]);
}

#[test]
fn nobody_waits_for_longer_than_the_patience() {
    let mut machine = Machine::<8, 1>::new();
    machine.add(0, Level::System);
    machine.add(1, Level::Background);
    machine.add(2, Level::Normal);
    let mut turns = Vec::new();
    for tick in 0..160 {
        if machine.runs()[0] != Some(0) {
            turns.push((tick, machine.runs()[0].unwrap()));
        }
        machine.tick();
    }
    // A turn each, with one of the first between them, and then the same again.
    assert_eq!(turns, [(50, 2), (52, 1), (101, 2), (103, 1), (152, 2), (154, 1)]);
}

/// Many have waited for too long, for one of a higher level computes without a pause. The
/// desktop is woken all the time, and waits for one of them, not for all.
#[test]
fn however_many_have_waited_for_too_long_the_system_waits_for_one_of_them() {
    let mut machine = Machine::<24, 1>::new();
    machine.add(0, Level::System);
    machine.wait(0);
    machine.add(1, Level::Front);
    (2..20).for_each(|slot| machine.add(slot, Level::Normal));
    let (mut longest, mut woken) = (0, None);
    // In tenths of a turn.
    let mut ran = [0; 24];
    let mut next_tick = machine.now + TURN;
    while machine.now < 3 * PATIENCE {
        machine.runs()[0].into_iter().for_each(|slot| ran[slot] += 1);
        machine.now += TURN / 10;
        if machine.now >= next_tick {
            next_tick += TURN;
            machine.sched.tick(machine.at(0));
            machine.obey();
        }
        if machine.runs() == [Some(0)] {
            longest = longest.max(machine.now - woken.take().unwrap());
            machine.wait(0);
        } else if woken.is_none() {
            woken = Some(machine.now);
            machine.wake(0, Need::Now);
        }
    }
    assert!(ran[2..20].iter().all(|&ran| ran >= 8), "{ran:?}");
    assert!(longest <= TURN + TURN / 5, "the system has waited for {} tenths of a turn", longest / (TURN / 10));
}

#[test]
fn a_chain_of_short_works_waits_for_one_of_them_only_once() {
    let mut machine = Machine::<24, 1>::new();
    for slot in 0..3 {
        machine.add(slot, Level::System);
        machine.wait(0);
    }
    (3..20).for_each(|slot| machine.add(slot, Level::Normal));
    machine.now += PATIENCE;
    machine.tick();
    let runs = machine.runs()[0].unwrap();
    // Each of the three does something short, wakes the next one, and sleeps.
    machine.wake(0, Need::Now);
    assert_eq!(machine.runs(), [Some(runs)]);
    machine.tick();
    for slot in 0..3 {
        assert_eq!(machine.runs(), [Some(slot)]);
        machine.now += TURN / 20;
        if slot < 2 {
            machine.wake(slot + 1, Need::Now);
        }
        machine.wait(0);
    }
}

#[test]
fn the_turn_of_somebody_who_has_waited_for_too_long_is_a_whole_one() {
    let mut machine = Machine::<8, 1>::new();
    machine.add(0, Level::Front);
    machine.add(1, Level::Background);
    machine.add(2, Level::System);
    machine.wait(0);
    assert_eq!(machine.runs(), [Some(0)]);
    machine.now += PATIENCE;
    machine.tick();
    assert_eq!(machine.runs(), [Some(1)]);
    machine.wake(2, Need::Now);
    assert_eq!(machine.runs(), [Some(1)]);
    machine.tick();
    assert_eq!(machine.runs(), [Some(2)]);
}

/// Several programs compute, and one reads a disk that takes a while.
#[test]
fn whoever_waits_for_a_device_does_not_stand_in_line_after_each_answer() {
    let mut machine = Machine::<8, 1>::new();
    (0..4).for_each(|slot| machine.add(slot, Level::Normal));
    // Until the last one has its turn.
    while machine.runs() != [Some(3)] {
        machine.tick();
    }
    let began = machine.now;
    let mut next_tick = machine.now + TURN;
    // A request takes a tenth of a turn, and a hundredth of a turn of the processor.
    for _ in 0..400 {
        machine.now += TURN / 100;
        machine.wait(0);
        machine.now += TURN / 10;
        if machine.now >= next_tick {
            next_tick += TURN;
            machine.sched.tick(machine.at(0));
            machine.obey();
        }
        assert!(machine.runs()[0].is_some_and(|slot| slot != 3));
        machine.wake(3, Need::Now);
        // It has used four turns by the end, and stood in line for each new one.
        while machine.runs() != [Some(3)] {
            machine.now = next_tick;
            next_tick += TURN;
            machine.sched.tick(machine.at(0));
            machine.obey();
        }
    }
    let took = machine.now - began;
    let alone = 400 * (TURN / 100 + TURN / 10);
    assert!(took < alone + 5 * 4 * TURN, "{took} instead of {alone}");
}

#[test]
fn whoever_was_interrupted_goes_on_with_the_rest_of_its_turn() {
    let mut machine = Machine::<8, 1>::new();
    machine.add(0, Level::System);
    machine.wait(0);
    machine.add(1, Level::Normal);
    machine.add(2, Level::Normal);
    machine.now += TURN / 4;
    machine.wake(0, Need::Now);
    assert_eq!(machine.runs(), [Some(0)]);
    machine.now += TURN / 4;
    machine.wait(0);
    assert_eq!(machine.runs(), [Some(1)]);
    assert_eq!(machine.sched.tasks[1].left, (TURN - TURN / 4) as i64);
}

#[test]
fn whoever_is_woken_soon_waits_for_the_next_tick() {
    let mut machine = Machine::<8, 1>::new();
    machine.add(0, Level::System);
    machine.wait(0);
    machine.add(1, Level::Normal);
    machine.wake(0, Need::Soon);
    machine.wake(0, Need::Soon);
    assert_eq!(machine.runs(), [Some(1)]);
    machine.tick();
    assert_eq!(machine.runs(), [Some(0)]);
    // The second wake-up counts for the next wait, and the one after that begins.
    machine.wait(0);
    assert_eq!(machine.runs(), [Some(0)]);
    machine.wait(0);
    assert_eq!(machine.runs(), [Some(1)]);
    // The one that computes has nothing more to do.
    machine.wake(0, Need::Soon);
    machine.wait(0);
    assert_eq!(machine.runs(), [Some(0)]);
    // Somebody needs it at once after all.
    machine.wait(0);
    machine.wake(1, Need::Now);
    machine.wake(0, Need::Soon);
    assert_eq!(machine.runs(), [Some(1)]);
    machine.wake(0, Need::Now);
    assert_eq!(machine.runs(), [Some(0)]);
}

#[test]
fn a_processor_with_nothing_to_do_takes_anybody_at_once() {
    let mut machine = Machine::<8, 2>::new();
    machine.add(0, Level::System);
    machine.wait(0);
    machine.add(1, Level::Normal);
    machine.wake(0, Need::Soon);
    assert!(machine.runs().contains(&Some(0)) && machine.runs().contains(&Some(1)));
}

#[test]
fn up_to_when_nobody_has_anything_to_do() {
    let mut machine = Machine::<4, 2>::new();
    assert_eq!(machine.sched.quiet_until(), Some(u64::MAX));
    machine.add(0, Level::Normal);
    machine.add(1, Level::Background);
    assert_eq!(machine.sched.quiet_until(), None);
    // One waits for a time, and the other still works. Then that one waits, too, and for less.
    for (slot, until) in [(0, 7), (1, 5)] {
        assert_eq!(machine.sched.quiet_until(), None);
        let cpu = machine.runs().iter().position(|&runs| runs == Some(slot)).unwrap();
        machine.sched.wait(machine.at(cpu), Wait::Wake, Some(until));
        machine.obey();
    }
    assert_eq!(machine.sched.quiet_until(), Some(5));
    // Its time is up. From that moment on there is something to do, before anybody has looked.
    machine.sched.end_waits(machine.at(0), 5);
    assert_eq!(machine.sched.quiet_until(), None);
    machine.obey();
    let cpu = machine.runs().iter().position(|&runs| runs == Some(1)).unwrap();
    assert_eq!(machine.sched.quiet_until(), None);
    // It waits for somebody to wake it, whenever that is.
    machine.wait(cpu);
    assert_eq!(machine.sched.quiet_until(), Some(7));
    // A processor that takes no more tasks has nothing to do.
    machine.sched.withdraw(machine.at(0), 1);
    machine.obey();
    assert_eq!(machine.sched.quiet_until(), Some(7));
}

#[test]
fn nobody_makes_room_while_a_processor_has_nothing_to_do() {
    let mut machine = Machine::<4, 2>::new();
    machine.add(0, Level::System);
    let waits_on = machine.runs().iter().position(|task| *task == Some(0)).unwrap();
    machine.wait(waits_on);
    machine.add(1, Level::Normal);
    let busy = machine.runs().iter().position(|task| *task == Some(1)).unwrap();
    // The clock ticks for the processor that computes, which looks for another task after
    // that anyway, and in the same interrupt somebody is woken.
    machine.now += TURN / 4;
    machine.sched.tick(machine.at(busy));
    machine.sched.wake(machine.at(busy), 0, Need::Now);
    machine.obey();
    assert_eq!(machine.runs()[busy], Some(1));
    assert_eq!(machine.runs()[1 - busy], Some(0));
}

#[test]
fn whoever_lets_the_others_go_first_does_so_whatever_its_level() {
    let mut machine = Machine::<8, 1>::new();
    machine.add(0, Level::System);
    machine.add(1, Level::Normal);
    machine.add(2, Level::Background);
    let yields = |machine: &mut Machine<8, 1>| {
        machine.sched.yield_turn(machine.at(0));
        machine.obey();
        machine.runs()[0]
    };
    assert_eq!(yields(&mut machine), Some(1));
    machine.tick();
    assert_eq!(machine.runs(), [Some(0)]);
    // Not to those in the background.
    assert_eq!(yields(&mut machine), Some(1));
    machine.wait(0);
    assert_eq!(machine.runs(), [Some(0)]);
    assert_eq!(yields(&mut machine), Some(0));
    // If it is needed meanwhile, it is back in its place, and does not lose what it was
    // needed for.
    machine.wake(1, Need::Now);
    assert_eq!(yields(&mut machine), Some(1));
    machine.wake(0, Need::Now);
    assert_eq!(machine.runs(), [Some(0)]);
    machine.wait(0);
    assert_eq!(machine.runs(), [Some(0)]);
}

/// The network's task lets the others go first after each look, and every frame that comes
/// brings it back. If frames come all the time, the desktop still has its share.
#[test]
fn whoever_lets_the_others_go_first_and_is_needed_again_at_once_gains_no_time_by_it() {
    let mut machine = Machine::<8, 1>::new();
    machine.add(0, Level::System);
    machine.add(1, Level::System);
    let mut ran = [0; 2];
    let mut next_tick = machine.now + TURN;
    while machine.now < PATIENCE / 2 {
        let slot = machine.runs()[0].unwrap();
        ran[slot] += 1;
        machine.now += TURN / 20;
        if slot == 0 {
            machine.sched.yield_turn(machine.at(0));
            machine.obey();
            machine.wake(0, Need::Now);
        }
        if machine.now >= next_tick {
            next_tick += TURN;
            machine.sched.tick(machine.at(0));
            machine.obey();
        }
    }
    let whole = ran[0] + ran[1];
    assert!(ran.iter().all(|&ran| ran > whole / 3), "{ran:?}");
}

#[test]
fn a_level_is_lent_as_long_as_somebody_waits() {
    let mut machine = Machine::<8, 1>::new();
    let (first, second) = (Holder::new(), Holder::new());
    // Task 0 in the background holds one, and task 1 holds the other and waits for the
    // first.
    machine.add(0, Level::Background);
    assert!(first.take(0));
    machine.add(1, Level::Normal);
    assert!(second.take(1));
    assert!(!machine.wait_for(0, &first, 0));
    assert_eq!(machine.runs(), [Some(0)]);
    machine.add(2, Level::Normal);
    // It has the level of the one that waits, and its turn.
    assert_eq!(machine.sched.tasks[0].runs_at(), Level::Normal);
    machine.add(3, Level::System);
    assert_eq!(machine.runs(), [Some(3)]);
    assert!(!machine.wait_for(0, &second, 0));
    // Through the one in between.
    assert_eq!(machine.sched.tasks[1].runs_at(), Level::System);
    assert_eq!(machine.sched.tasks[0].runs_at(), Level::System);
    assert_eq!(machine.runs(), [Some(0)]);
    machine.let_go(0, &first);
    assert_eq!(machine.sched.tasks[0].runs_at(), Level::Background);
    assert_eq!(machine.runs(), [Some(1)]);
    assert!(first.take(1));
    machine.let_go(0, &second);
    assert_eq!(machine.sched.tasks[1].runs_at(), Level::Normal);
    assert_eq!(machine.runs(), [Some(3)]);
    assert!(second.take(3));
}

#[test]
fn a_changed_level_changes_what_is_lent() {
    let mut machine = Machine::<8, 1>::new();
    let holder = Holder::new();
    machine.add(0, Level::Background);
    assert!(holder.take(0));
    machine.add(1, Level::Normal);
    assert!(!machine.wait_for(0, &holder, 0));
    machine.add(2, Level::Front);
    assert_eq!(machine.runs(), [Some(2)]);
    machine.sched.set_level(machine.at(0), 1, Level::System);
    machine.obey();
    assert_eq!(machine.runs(), [Some(0)]);
    machine.sched.set_level(machine.at(0), 1, Level::Background);
    machine.obey();
    assert_eq!(machine.runs(), [Some(2)]);
}

#[test]
fn whoever_has_missed_a_mutex_a_few_times_has_it_handed_over() {
    let mut machine = Machine::<8, 1>::new();
    let holder = Holder::new();
    machine.add(0, Level::Normal);
    machine.add(1, Level::Normal);
    assert!(holder.take(0));
    machine.tick();
    for misses in 0..=MISSES {
        assert_eq!(machine.runs(), [Some(1)]);
        assert!(!holder.take(1));
        assert!(!machine.wait_for(0, &holder, misses));
        assert_eq!(machine.runs(), [Some(0)]);
        machine.let_go(0, &holder);
        // It goes on, and wants it again at once.
        assert_eq!(machine.runs(), [Some(0)]);
        assert_eq!(holder.take(0), misses < MISSES);
        if misses < MISSES {
            machine.tick();
        }
    }
    assert_eq!(holder.task(), Some(1));
    // Now it is the other one that waits, and that lends.
    assert!(!machine.wait_for(0, &holder, 0));
    assert_eq!(machine.runs(), [Some(1)]);
    machine.let_go(0, &holder);
    assert_eq!(holder.task(), None);
}

#[test]
fn nobody_gets_a_mutex_who_may_never_run_again() {
    let mut machine = Machine::<8, 1>::new();
    let holder = Holder::new();
    machine.add(0, Level::Normal);
    machine.add(1, Level::Normal);
    assert!(holder.take(0));
    machine.tick();
    assert!(!machine.wait_for(0, &holder, MISSES));
    assert!(!holder.let_go());
    machine.sched.let_go(machine.at(0), &holder, false);
    assert_eq!(holder.task(), None);
    assert!(holder.take(0));
}

#[test]
fn an_interrupt_on_an_idle_processor_can_hold_a_mutex() {
    let mut machine = Machine::<8, 1>::new();
    let holder = Holder::new();
    machine.add(0, Level::Normal);
    machine.add(1, Level::Normal);
    // The slot of an idle task, which is behind all others.
    assert!(holder.take(8 + 1));
    assert!(!machine.wait_for(0, &holder, 0));
    machine.now += 1;
    assert!(!machine.wait_for(0, &holder, 0));
    assert_eq!(machine.runs(), [None]);
    machine.sched.give_up(machine.at(0), &holder, 0);
    assert!(!holder.let_go());
    machine.sched.let_go(machine.at(0), &holder, false);
    machine.obey();
    assert_eq!(machine.runs(), [Some(0)]);
}

#[test]
fn whoever_gives_up_stands_in_nobodys_way() {
    let mut machine = Machine::<8, 1>::new();
    let holder = Holder::new();
    (0..3).for_each(|slot| machine.add(slot, Level::Normal));
    assert!(holder.take(0));
    machine.tick();
    assert_eq!(machine.runs(), [Some(1)]);
    // The first of the two waits for three ticks, and the second for as long as it takes.
    machine.sched.wait_for(machine.at(0), &holder, 0, Some(3));
    machine.obey();
    assert_eq!(machine.runs(), [Some(2)]);
    machine.sched.set_level(machine.at(0), 2, Level::Front);
    machine.wait_for(0, &holder, 0);
    assert_eq!(machine.sched.tasks[0].runs_at(), Level::Front);
    // The time is up while the mutex changes hands: the second is woken, and somebody
    // else is faster.
    machine.sched.end_waits(machine.at(0), 3);
    machine.obey();
    assert_eq!(machine.sched.state(1), State::Ready);
    assert_eq!(machine.sched.tasks[0].lent, Some(Level::Front));
    machine.let_go(0, &holder);
    assert_eq!(machine.runs(), [Some(2)]);
    assert!(holder.take(2));
    machine.sched.give_up(machine.at(0), &holder, 1);
    assert!(holder.let_go());
}

#[test]
fn behind_whom_somebody_waits_who_was_woken_and_gave_up() {
    let mut machine = Machine::<8, 1>::new();
    let holder = Holder::new();
    (0..4).for_each(|slot| machine.add(slot, Level::Normal));
    assert!(holder.take(0));
    machine.tick();
    // The one that is woken first is the one with the higher level.
    machine.sched.set_level(machine.at(0), 1, Level::Front);
    machine.sched.wait_for(machine.at(0), &holder, 0, Some(9));
    machine.obey();
    // The holder waits for something else meanwhile.
    machine.wait(0);
    assert_eq!(machine.runs(), [Some(2)]);
    assert!(!machine.wait_for(0, &holder, 0));
    assert_eq!(machine.sched.state(2), State::Locked);
    // Another processor lets go of it, and somebody takes it before the first one comes.
    machine.sched.let_go(machine.at(0), &holder, true);
    assert_eq!(machine.sched.tasks[2].behind, Some(1));
    assert!(holder.take(3));
    machine.sched.give_up(machine.at(0), &holder, 1);
    assert_eq!(machine.sched.tasks[2].behind, Some(3));
    assert_eq!(machine.sched.tasks[1].lent, None);
    assert_eq!(machine.sched.mistake(), None);
}

#[test]
fn a_processor_prefers_whom_it_has_run_last() {
    let mut machine = Machine::<16, 4>::new();
    (0..8).for_each(|slot| machine.add(slot, Level::Normal));
    let mut moves = 0;
    let mut turns = [0; 8];
    let mut last = [None; 8];
    for tick in 0..400 {
        machine.tick();
        for (cpu, slot) in machine.runs().into_iter().enumerate() {
            let slot = slot.unwrap();
            turns[slot] += 1;
            if tick > 8 && last[slot] != Some(cpu) {
                moves += 1;
            }
            last[slot] = Some(cpu);
        }
    }
    assert_eq!(moves, 0);
    assert!(turns.iter().all(|&turns| (198..=202).contains(&turns)), "{turns:?}");
}

#[test]
fn five_of_a_kind_share_four_processors() {
    let mut machine = Machine::<16, 4>::new();
    (0..5).for_each(|slot| machine.add(slot, Level::Normal));
    let mut turns = [0u32; 5];
    for _ in 0..1000 {
        machine.tick();
        machine.runs().into_iter().flatten().for_each(|slot| turns[slot] += 1);
    }
    assert!(turns.iter().all(|&turns| (780..=820).contains(&turns)), "{turns:?}");
}

#[test]
fn whoever_loses_its_processor_takes_that_of_somebody_less_urgent() {
    let mut machine = Machine::<16, 2>::new();
    machine.add(0, Level::Front);
    machine.add(1, Level::Background);
    machine.add(2, Level::System);
    let runs = machine.runs();
    assert!(runs.contains(&Some(0)) && runs.contains(&Some(2)), "{runs:?}");
}

#[test]
fn a_task_for_one_processor_runs_on_no_other() {
    let mut machine = Machine::<16, 2>::new();
    machine.add(0, Level::Normal);
    machine.add(1, Level::Normal);
    let on = |machine: &Machine<16, 2>, slot| machine.runs().iter().position(|&runs| runs == Some(slot));
    machine.sched.add(machine.at(0), 5, Level::Normal, Some(1));
    machine.obey();
    for _ in 0..20 {
        machine.tick();
        assert_ne!(on(&machine, 5), Some(0));
    }
    machine.sched.set_level(machine.at(0), 5, Level::System);
    machine.obey();
    assert_eq!(on(&machine, 5), Some(1));
    // The processor goes, and the task that was there goes on elsewhere, but for this one.
    machine.sched.withdraw(machine.at(0), 1);
    assert_eq!(machine.sched.look(machine.at(1)), Some(Change { previous: Some(5), next: None }));
    for _ in 0..4 {
        machine.tick();
        assert_eq!(machine.runs()[1], None);
    }
    machine.sched.begin(machine.at(1));
    machine.obey();
    assert_eq!(on(&machine, 5), Some(1));
}

// --- Chance ---------------------------------------------------------------------------

/// How a task of the model goes on when it has the processor.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// It does anything.
    Free,
    /// It computes until then, and does nothing else.
    Computes(u64),
    /// It has seen that nothing has happened, and is about to wait for it.
    AboutToWait(Wait),
    /// It wants a mutex, which it has missed so many times, until this tick.
    Wants { mutex: usize, misses: u32, until: Option<u64> },
}

/// What the test knows about a task without asking the scheduler.
#[derive(Clone, Debug)]
struct Model {
    alive: bool,
    step: Step,
    /// The mutexes it holds, in the order in which it took them.
    holds: Vec<usize>,
    /// What has happened since it last looked: wake-ups and releases.
    events: [u32; 2],
    /// Since when it stands in line.
    in_line: Option<u64>,
}

/// A few processors with tasks that do whatever comes up.
struct World<const TASKS: usize, const CPUS: usize> {
    sched: Sched<TASKS, CPUS>,
    dice: Dice,
    now: u64,
    tick: u64,
    next_tick: [u64; CPUS],
    /// The processors that were told to look, and since when.
    told: [Option<u64>; CPUS],
    in_use: [bool; CPUS],
    mutexes: Vec<Holder>,
    /// Who holds each mutex, as far as the tasks know.
    owners: Vec<Option<usize>>,
    tasks: Vec<Model>,
    /// The tasks do nothing new, and end.
    ending: bool,
    patience: u64,
    longest_wait: u64,
    /// Since when the only processor runs somebody although somebody more urgent is in line.
    wrong_since: Option<u64>,
    handed_over: usize,
    given_up: usize,
}

const MUTEXES: usize = 4;

impl<const TASKS: usize, const CPUS: usize> World<TASKS, CPUS> {
    fn new(seed: u64) -> Self {
        let patience = PATIENCE / (1 + seed % 8);
        let mut sched = Sched::new();
        sched.set_times(TURN, patience);
        (0..CPUS).for_each(|cpu| sched.begin(At { cpu, now: 0 }));
        let nobody =
            Model { alive: false, step: Step::Free, holds: Vec::new(), events: [0; 2], in_line: None };
        Self {
            sched,
            dice: Dice(seed),
            now: 0,
            tick: 0,
            next_tick: core::array::from_fn(|cpu| TURN + cpu as u64 * TURN / CPUS as u64),
            told: [None; CPUS],
            in_use: [true; CPUS],
            mutexes: (0..MUTEXES).map(|_| Holder::new()).collect(),
            owners: vec![None; MUTEXES],
            tasks: vec![nobody; TASKS],
            ending: false,
            patience,
            longest_wait: 0,
            wrong_since: None,
            handed_over: 0,
            given_up: 0,
        }
    }

    fn at(&self, cpu: usize) -> At {
        At { cpu, now: self.now }
    }

    fn level(&mut self) -> Level {
        Level::ALL[self.dice.below(Level::ALL.len())]
    }

    /// Some time, and then something happens, somewhere.
    fn go_on(&mut self) {
        self.now += self.dice.below(TURN as usize / 20) as u64;
        for cpu in 0..CPUS {
            if self.now >= self.next_tick[cpu] && (cpu == 0 || self.in_use[cpu]) {
                self.next_tick[cpu] = self.now + TURN;
                if cpu == 0 {
                    self.tick += 1;
                    self.sched.end_waits(self.at(cpu), self.tick);
                }
                self.sched.tick(self.at(cpu));
                self.check();
            }
            // Whoever is told hears of it, some sooner and some later.
            let late = self.told[cpu].is_some_and(|since| self.now - since > TURN / 10);
            if late || self.told[cpu].is_some() && self.dice.one_in(2) {
                self.told[cpu] = None;
                self.sched.look(self.at(cpu));
                self.check();
            }
        }
        let cpu = self.dice.below(CPUS);
        match self.dice.below(if self.ending { 4 } else { 5 }) {
            4 => self.interrupt(cpu),
            _ => {
                if let Some(slot) = self.sched.cpus[cpu].current {
                    self.act(cpu, slot);
                }
            }
        }
        self.check();
    }

    /// What nobody on this processor has to do with: an interrupt, a new task, a processor
    /// that comes or goes.
    fn interrupt(&mut self, cpu: usize) {
        let slot = self.dice.below(TASKS);
        match self.dice.below(20) {
            0..=9 if self.tasks[slot].alive => self.happens(cpu, slot),
            10..=17 if !self.tasks[slot].alive => {
                let level = self.level();
                let only = self.dice.one_in(8).then_some(0);
                self.tasks[slot] = Model {
                    alive: true,
                    step: Step::Free,
                    holds: Vec::new(),
                    events: [0; 2],
                    in_line: None,
                };
                self.sched.add(self.at(cpu), slot, level, only);
            }
            18 if CPUS > 1 && self.dice.one_in(20) => {
                let cpu = 1 + self.dice.below(CPUS - 1);
                if self.in_use[cpu] {
                    self.in_use[cpu] = false;
                    self.sched.withdraw(self.at(0), cpu);
                    self.told[cpu] = Some(self.now);
                } else if self.told[cpu].is_none() {
                    // It has given back what it ran.
                    self.in_use[cpu] = true;
                    self.sched.begin(self.at(cpu));
                    self.next_tick[cpu] = self.now + TURN;
                }
            }
            _ => {}
        }
    }

    /// Something happens that the task in the slot `slot` may be waiting for.
    fn happens(&mut self, cpu: usize, slot: usize) {
        let need = if self.dice.one_in(3) { Need::Soon } else { Need::Now };
        if self.dice.one_in(2) {
            self.tasks[slot].events[0] += 1;
            self.sched.wake(self.at(cpu), slot, need);
        } else {
            self.tasks[slot].events[1] += 1;
            self.sched.release(self.at(cpu), slot);
        }
    }

    /// The task in the slot `slot`, which runs on the processor, does its next thing.
    fn act(&mut self, cpu: usize, slot: usize) {
        match self.tasks[slot].step {
            Step::AboutToWait(what) => {
                self.tasks[slot].step = Step::Free;
                let until = (self.ending || self.dice.one_in(4)).then_some(self.tick + 1 + self.dice.below(20) as u64);
                self.sched.wait(self.at(cpu), what, until);
            }
            Step::Wants { mutex, misses, until } => self.want(cpu, slot, mutex, misses, until),
            Step::Computes(until) if self.now < until => {}
            Step::Computes(_) => self.tasks[slot].step = Step::Free,
            Step::Free if self.ending => match self.tasks[slot].holds.last() {
                Some(_) => self.let_go(cpu, slot),
                None => self.end(cpu, slot),
            },
            Step::Free => match self.dice.below(24) {
                0..=2 => {
                    // It looks what there is, and waits if there is nothing.
                    let what = self.dice.below(2);
                    if core::mem::take(&mut self.tasks[slot].events[what]) == 0 {
                        self.tasks[slot].step = Step::AboutToWait([Wait::Wake, Wait::Release][what]);
                    }
                }
                3 => {
                    self.sched.yield_turn(self.at(cpu));
                }
                4..=7 => {
                    // In one order, or two would wait for each other.
                    let mutex = self.tasks[slot].holds.last().map_or(0, |last| last + 1) + self.dice.below(2);
                    if mutex < MUTEXES {
                        let until = self.dice.one_in(5).then_some(self.tick + self.dice.below(4) as u64);
                        self.tasks[slot].step = Step::Wants { mutex, misses: 0, until };
                    }
                }
                8..=12 => self.let_go(cpu, slot),
                13..=14 => {
                    let other = self.dice.below(TASKS);
                    if self.tasks[other].alive {
                        self.happens(cpu, other);
                    }
                }
                15 => {
                    let (other, level) = (self.dice.below(TASKS), self.level());
                    if self.tasks[other].alive {
                        self.sched.set_level(self.at(cpu), other, level);
                    }
                }
                16 if self.tasks[slot].holds.is_empty() && self.dice.one_in(3) => self.end(cpu, slot),
                17 if self.dice.one_in(4) => {
                    let turns = 1 + self.dice.below(60) as u64;
                    self.tasks[slot].step = Step::Computes(self.now + turns * TURN);
                }
                _ => {}
            },
        }
    }

    fn want(&mut self, cpu: usize, slot: usize, mutex: usize, misses: u32, until: Option<u64>) {
        let holder = &self.mutexes[mutex];
        let handed_over = holder.task() == Some(slot);
        if handed_over || holder.take(slot) {
            self.handed_over += usize::from(handed_over);
            self.has(slot, mutex);
            return;
        }
        if until.is_some_and(|until| self.tick >= until) {
            self.given_up += 1;
            self.sched.give_up(At { cpu, now: self.now }, holder, slot);
            self.tasks[slot].step = Step::Free;
            return;
        }
        match self.sched.wait_for(At { cpu, now: self.now }, holder, misses, until) {
            Awaited::Taken => self.has(slot, mutex),
            Awaited::Waits(_) => self.tasks[slot].step = Step::Wants { mutex, misses: misses + 1, until },
        }
    }

    /// The task has got the mutex, which nobody else must have.
    fn has(&mut self, slot: usize, mutex: usize) {
        assert_eq!(self.owners[mutex], None, "a mutex was given to two");
        self.owners[mutex] = Some(slot);
        self.tasks[slot].holds.push(mutex);
        self.tasks[slot].step = Step::Free;
    }

    fn let_go(&mut self, cpu: usize, slot: usize) {
        let Some(mutex) = self.tasks[slot].holds.pop() else {
            return;
        };
        assert_eq!(self.owners[mutex].take(), Some(slot));
        if !self.mutexes[mutex].let_go() {
            let hands_over = !self.dice.one_in(6);
            self.sched.let_go(self.at(cpu), &self.mutexes[mutex], hands_over);
        }
    }

    fn end(&mut self, cpu: usize, slot: usize) {
        // Somebody waits for its end.
        let other = self.dice.below(TASKS);
        if self.tasks[other].alive && other != slot {
            self.tasks[other].events[0] += 1;
            self.sched.wake(self.at(cpu), other, Need::Now);
        }
        self.sched.finish(self.at(cpu));
        self.tasks[slot].alive = false;
    }

    fn check(&mut self) {
        let set = self.sched.to_look();
        for (cpu, told) in self.told.iter_mut().enumerate() {
            if set & 1 << cpu != 0 {
                *told = told.or(Some(self.now));
            }
        }
        assert_eq!(self.sched.mistake(), None);
        for (slot, task) in self.tasks.iter_mut().enumerate() {
            let state = self.sched.state(slot);
            assert_eq!(task.alive, state != State::Finished);
            // Something has happened after it looked, and it waits all the same.
            assert!(state != State::Blocked || task.events[0] == 0, "a wake-up is lost");
            assert!(state != State::Held || task.events[1] == 0, "a release is lost");
            if state != State::Ready {
                task.in_line = None;
            } else {
                let since = *task.in_line.get_or_insert(self.now);
                self.longest_wait = self.longest_wait.max(self.now - since);
            }
        }
        if CPUS == 1 {
            self.check_order();
        }
        for (mutex, holder) in self.mutexes.iter().enumerate() {
            let owner = self.owners[mutex];
            // It can have been handed to somebody who has not run since.
            assert!(owner.is_none() || holder.task() == owner);
        }
    }

    /// The only processor is with somebody less urgent for no longer than one turn of a task
    /// that had waited for too long. It ends at a tick, up to half a turn late, and it takes a
    /// moment until the processor looks.
    fn check_order(&mut self) {
        let tasks = &self.sched.tasks;
        let runs = self.sched.cpus[0].current.map(|slot| tasks[slot].runs_at());
        // Those who let others go first, and those for whom nobody has to make room at once,
        // do not count.
        let more_urgent = (0..TASKS).any(|slot| {
            let task = &tasks[slot];
            let stands_at = self.sched.queues.line_of(slot).map(|(level, _)| level);
            stands_at == Some(task.runs_at()) && !task.soon && Some(task.runs_at()) > runs
        });
        if !more_urgent || !self.in_use[0] {
            self.wrong_since = None;
            return;
        }
        let wrong_for = self.now - *self.wrong_since.get_or_insert(self.now);
        assert!(
            wrong_for <= TURN * 3 / 2 + TURN / 5,
            "somebody less urgent has had the processor for {} hundredths of a turn",
            wrong_for * 100 / TURN
        );
    }

    fn run(mut self, steps: usize) -> Self {
        for _ in 0..steps {
            self.go_on();
        }
        // Everybody lets go of what it holds and ends. Whatever they still wait for happens.
        self.ending = true;
        for slot in 0..TASKS {
            if self.tasks[slot].alive {
                self.tasks[slot].events = [1; 2];
                self.sched.wake(self.at(0), slot, Need::Now);
                self.sched.release(self.at(0), slot);
            }
        }
        self.check();
        for _ in 0..200_000 {
            if self.tasks.iter().all(|task| !task.alive) {
                break;
            }
            self.go_on();
        }
        assert!(self.tasks.iter().all(|task| !task.alive), "a task does not come to its end: {:?}", self.tasks);
        assert!(self.sched.queues.is_empty());
        assert!(self.mutexes.iter().all(|holder| holder.task().is_none()));
        assert!(self.sched.tasks.iter().all(|task| task.lent.is_none()), "a level was not given back");
        // The patience, and then those who have lost theirs before, a turn or two each.
        let most = self.patience + 2 * TURN * (TASKS as u64 + 2);
        assert!(self.longest_wait <= most, "somebody has waited for {} turns", self.longest_wait / TURN);
        self
    }
}

fn worlds<const TASKS: usize, const CPUS: usize>(seeds: u64, steps: usize) {
    let (mut handed_over, mut given_up, mut longest, mut too_long) = (0, 0, 0, 0);
    for seed in 0..seeds {
        let world = World::<TASKS, CPUS>::new(seed * 7919 + TASKS as u64).run(steps);
        handed_over += world.handed_over;
        given_up += world.given_up;
        longest = longest.max(world.longest_wait);
        too_long += usize::from(world.longest_wait > world.patience);
    }
    println!(
        "{TASKS} tasks on {CPUS}: {handed_over} mutexes handed over, {given_up} times given up, {} turns in line at most, \
         {too_long} worlds in which the patience was needed",
        longest / TURN
    );
    // Or the test shows nothing.
    assert!(handed_over > 0 && given_up > 0 && too_long > 0);
}

#[test]
fn whatever_happens_nobody_starves_and_nothing_is_lost() {
    worlds::<8, 1>(40, 5_000);
    worlds::<12, 2>(40, 5_000);
    worlds::<24, 4>(30, 5_000);
    worlds::<40, 8>(20, 5_000);
}

/// The same for longer, and with as many tasks as there may be one day.
#[test]
#[ignore = "takes some minutes"]
fn whatever_happens_for_long() {
    worlds::<8, 1>(1000, 20_000);
    worlds::<12, 2>(1000, 20_000);
    worlds::<24, 4>(1000, 20_000);
    worlds::<40, 8>(500, 20_000);
    worlds::<128, 1>(20, 100_000);
    worlds::<128, 8>(20, 100_000);
}

// --- Real threads -----------------------------------------------------------------------

const THREADS: usize = 6;
/// The processor that does nothing but let time pass.
const CLOCK: usize = THREADS;

/// Every thread is a processor with one task of its own.
struct Threads {
    sched: Mutex<Sched<THREADS, { THREADS + 1 }>>,
    /// Whether each was told to look.
    bells: Vec<(Mutex<bool>, Condvar)>,
    tick: AtomicU64,
}

impl Threads {
    fn at(&self, cpu: usize) -> At {
        At { cpu, now: self.tick.load(Ordering::Relaxed) * TURN }
    }

    /// Does something with the books, and tells those who have to look.
    fn with<R>(&self, cpu: usize, f: impl FnOnce(&mut Sched<THREADS, { THREADS + 1 }>, At) -> R) -> R {
        let mut sched = self.sched.lock().unwrap();
        let result = f(&mut sched, self.at(cpu));
        let set = sched.to_look();
        drop(sched);
        for (_, (told, bell)) in self.bells.iter().enumerate().filter(|(cpu, _)| set & 1 << cpu != 0) {
            *told.lock().unwrap() = true;
            bell.notify_one();
        }
        result
    }

    /// Rests until the task of this thread has its processor again.
    fn rest(&self, number: usize) {
        while self.with(number, |sched, _| sched.state(number)) != State::Running {
            let (told, bell) = &self.bells[number];
            let told = told.lock().unwrap();
            let (mut told, result) = bell.wait_timeout_while(told, Duration::from_secs(20), |told| !*told).unwrap();
            assert!(!result.timed_out(), "somebody was not told");
            *told = false;
            drop(told);
            self.with(number, |sched, at| sched.look(at));
        }
    }

    fn lock(&self, number: usize, holder: &Holder, until: Option<u64>) -> bool {
        let mut misses = 0;
        while !holder.take(number) {
            if until.is_some_and(|until| self.tick.load(Ordering::Relaxed) >= until) {
                self.with(number, |sched, at| sched.give_up(at, holder, number));
                return false;
            }
            if self.with(number, |sched, at| sched.wait_for(at, holder, misses, until)) == Awaited::Taken {
                return true;
            }
            self.rest(number);
            if holder.task() == Some(number) {
                return true;
            }
            misses += 1;
        }
        true
    }

    fn unlock(&self, number: usize, holder: &Holder, hands_over: bool) {
        if !holder.let_go() {
            self.with(number, |sched, at| sched.let_go(at, holder, hands_over));
        }
    }
}

#[test]
fn many_threads_and_none_is_forgotten() {
    const ROUNDS: u64 = 20_000;
    let mut sched = Sched::new();
    sched.set_times(TURN, PATIENCE);
    let threads = Threads {
        sched: Mutex::new(sched),
        bells: (0..CLOCK).map(|_| Default::default()).collect(),
        tick: AtomicU64::new(0),
    };
    for number in 0..THREADS {
        let level = Level::ALL[number % Level::ALL.len()];
        threads.with(number, |sched, at| {
            sched.begin(at);
            sched.adopt(at, number, level);
        });
    }
    let holder = Holder::new();
    // Two numbers that are the same whenever nobody holds the mutex.
    let pair = (AtomicU64::new(0), AtomicU64::new(0));
    let given_up = AtomicU64::new(0);
    let done = AtomicU64::new(0);
    thread::scope(|scope| {
        for number in 0..THREADS {
            let (threads, holder, pair, given_up, done) = (&threads, &holder, &pair, &given_up, &done);
            scope.spawn(move || {
                for round in 0..ROUNDS {
                    // Half of them give up sooner or later.
                    let now = threads.tick.load(Ordering::Relaxed);
                    let until = (number % 2 == 0).then_some(now + round % 2);
                    if !threads.lock(number, holder, until) {
                        given_up.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    assert_eq!(holder.task(), Some(number));
                    let first = pair.0.load(Ordering::Relaxed);
                    pair.0.store(first + 1, Ordering::Relaxed);
                    if round % 64 == 0 {
                        thread::yield_now();
                    }
                    assert_eq!(pair.1.load(Ordering::Relaxed), first);
                    pair.1.store(first + 1, Ordering::Relaxed);
                    threads.unlock(number, holder, round % 5 != 0);
                }
                done.fetch_add(1, Ordering::Relaxed);
            });
        }
        while done.load(Ordering::Relaxed) < THREADS as u64 {
            thread::sleep(Duration::from_micros(200));
            let tick = threads.tick.fetch_add(1, Ordering::Relaxed) + 1;
            threads.with(CLOCK, |sched, at| sched.end_waits(at, tick));
        }
    });
    assert_eq!(holder.task(), None);
    let sched = threads.sched.lock().unwrap();
    assert_eq!(sched.mistake(), None);
    assert!(sched.tasks.iter().all(|task| task.lent.is_none()));
    assert_eq!(pair.0.load(Ordering::Relaxed) + given_up.load(Ordering::Relaxed), THREADS as u64 * ROUNDS);
}
