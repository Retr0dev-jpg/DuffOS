//! What takes the place of `watch.rs` in a build that is not for tests: the
//! same functions, which do nothing, and a record that takes no room.

use crate::arch::percpu::PerCpu;

pub struct Watch;

impl Watch {
    pub const fn new() -> Self {
        Self
    }

    pub fn spin_lock_wanted(&self, _name: &'static str, _cpu: &PerCpu) {}

    pub fn spin_lock_taken(&self, _name: &'static str, _cpu: &PerCpu) {}

    pub fn spin_lock_released(&self, _cpu: &PerCpu) {}

    pub fn mutex_wanted(&self, _name: &'static str) {}

    pub fn mutex_taken(&self, _name: &'static str) {}

    pub fn mutex_released(&self) {}
}

pub fn start_watch() {}

pub fn stop_watch() {}

pub fn watched() -> Option<(usize, u32)> {
    None
}

pub fn check_nothing_held() {}
