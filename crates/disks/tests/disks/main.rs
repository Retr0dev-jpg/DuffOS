//! Changing disks as people have them.
//!
//! The disks are those of the tests of the installation: divided as Windows and Linux do
//! it, with bytes in every partition that can be compared afterwards, and disks that fail
//! or lose their power at any moment.

mod changes;
mod cuts;
#[allow(dead_code, reason = "the tests of the installation, whose module it is, need more of it")]
#[path = "../../../setup/tests/setup/disk.rs"]
mod disk;
mod images;
#[allow(dead_code, reason = "as above")]
#[path = "../../../setup/tests/setup/locks.rs"]
mod locks;
mod seen;
#[allow(dead_code, reason = "as above")]
#[path = "../../../setup/tests/setup/systems.rs"]
mod systems;

use duffos_disks::{Change, Failed, NewVolume, Plan, Step, Tools, carry_out};
use duffos_fs::VolumeKind;
use duffos_fs::block::BlockDevice;

use disk::{Contents, Recorder, Rng};
use systems::{look_at, ours};

/// A new volume.
fn volume(kind: VolumeKind, name: &str) -> NewVolume {
    NewVolume { kind, name: name.into() }
}

/// Lets `work` have tools as a program has them, with a person who stops it when `stop` says
/// so. Returns the steps that were told, too.
fn with_tools<T>(stop: &mut dyn FnMut() -> bool, work: impl FnOnce(&mut Tools<'_>) -> T) -> (T, Vec<Step>) {
    let mut rng = Rng::new(3);
    let mut steps = Vec::new();
    let mut say = |step, done, all| {
        assert!(done <= all, "{step:?}: {done} of {all}");
        if steps.last() != Some(&step) {
            steps.push(step);
        }
    };
    let result = work(&mut Tools {
        volumes: &mut ours(),
        random: &mut || rng.bytes(16).try_into().unwrap(),
        say: &mut say,
        stop,
    });
    (result, steps)
}

/// Carries out a plan on a disk that may fail.
fn change(disk: &mut dyn BlockDevice, plan: &Plan) -> Result<(), Failed> {
    with_tools(&mut || false, |tools| carry_out(disk, plan, tools)).0
}

/// The plan for a change that can be made.
fn plan(disk: &Contents, change: Change) -> Plan {
    Plan::new(&look_at(disk), None, change).unwrap_or_else(|why| panic!("{}", systems::english(&why)))
}

/// A disk after a change that went well.
fn changed(disk: &Contents, wanted: Change) -> Contents {
    let mut recorder = Recorder::new(disk.clone());
    change(&mut recorder, &plan(disk, wanted)).unwrap_or_else(|failed| panic!("{failed}"));
    recorder.contents
}
