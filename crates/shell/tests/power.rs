//! The command `power`, run on a laptop that is made up.

use duffos_fs::{FsError, Metadata, WriteMode};
use duffos_power::{Battery, Charge, Speed, Status};
use duffos_shell::{Env, Outcome, ProgramEnd, ProgramRead, Shell};

/// The computer the command runs on in these tests.
struct Lab {
    screen: String,
    status: Status,
    batteries: Vec<Battery>,
    /// Why the brightness cannot be changed, if it cannot.
    refused: Option<&'static str>,
}

impl Lab {
    fn new(status: Status, batteries: Vec<Battery>) -> Self {
        Self { screen: String::new(), status, batteries, refused: None }
    }

    /// Runs a command line and returns what it showed in the terminal.
    fn run(&mut self, line: &str) -> String {
        assert_eq!(Shell::new().execute(line, self), Outcome::Continue, "outcome of {line:?}");
        std::mem::take(&mut self.screen)
    }
}

impl Env for Lab {
    fn print(&mut self, text: &str) {
        self.screen.push_str(text);
    }

    fn power(&mut self) -> (Status, Vec<Battery>) {
        (self.status, self.batteries.clone())
    }

    fn set_brightness(&mut self, percent: u8) -> Result<(), String> {
        if let Some(reason) = self.refused {
            return Err(reason.into());
        }
        // The screen has five levels.
        self.status.brightness = Some(percent.div_ceil(20) * 20);
        Ok(())
    }

    // Nothing else is asked for.

    fn clear_screen(&mut self) {}

    fn interrupted(&mut self) -> bool {
        false
    }

    fn kernel_log(&mut self) -> String {
        String::new()
    }

    fn list(&mut self, _: &str) -> Result<Vec<Metadata>, FsError> {
        Err(FsError::NotFound)
    }

    fn metadata(&mut self, _: &str) -> Result<Metadata, FsError> {
        Err(FsError::NotFound)
    }

    fn read_at(&mut self, _: &str, _: u64, _: &mut [u8]) -> Result<usize, FsError> {
        Err(FsError::NotFound)
    }

    fn write(&mut self, _: &str, _: &[u8], _: WriteMode) -> Result<(), FsError> {
        Err(FsError::NoSpace)
    }

    fn create_dir(&mut self, _: &str) -> Result<(), FsError> {
        Err(FsError::NoSpace)
    }

    fn remove(&mut self, _: &str) -> Result<(), FsError> {
        Err(FsError::NotFound)
    }

    fn replace(&mut self, _: &str, _: &str) -> Result<(), FsError> {
        Err(FsError::NotFound)
    }

    fn rename(&mut self, _: &str, _: &str) -> Result<(), FsError> {
        Err(FsError::NotFound)
    }

    fn sync(&mut self, _: &str) -> Result<(), FsError> {
        Ok(())
    }

    fn open_notepad(&mut self, _: Option<&str>) -> Result<(), String> {
        Ok(())
    }

    fn start_program(&mut self, _: &str, _: &[String], _: &str) -> Result<(), String> {
        Ok(())
    }

    fn read_program(&mut self, _: &mut [u8]) -> ProgramRead {
        ProgramRead::Ended(ProgramEnd::Exited(0))
    }

    fn end_program(&mut self) {}

    fn registry_list(&mut self, _: &str) -> Result<Vec<(String, String)>, String> {
        Ok(Vec::new())
    }

    fn registry_set(&mut self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }

    fn registry_remove(&mut self, _: &str) -> Result<bool, String> {
        Ok(false)
    }
}

/// A laptop that runs on its battery.
fn laptop() -> Lab {
    let status = Status {
        places: 1,
        has_battery: true,
        lid_closed: Some(false),
        percent: Some(87),
        charge: Charge::Discharging,
        minutes: Some(175),
        has_brightness: true,
        brightness: Some(80),
        temperature: Some(412),
        critical: Some(1000),
        speed: Some(Speed::Balanced),
        ..Status::default()
    };
    let battery = Battery {
        name: "BAT0".into(),
        model: "TESTBAT".into(),
        maker: "DUFFOS".into(),
        is_present: true,
        full_mwh: Some(51_300),
        design_mwh: Some(57_000),
        cycles: Some(123),
        ..Battery::default()
    };
    Lab::new(status, vec![battery])
}

#[test]
fn it_says_what_there_is() {
    assert_eq!(
        laptop().run("power"),
        "\
Runs from         the battery
Battery           87 %, 2 h 55 min left
BAT0              TESTBAT by DUFFOS: 51.3 Wh of 57.0 Wh when new, 123 charges
Brightness        80 %
Lid               open
Temperature       41 degrees, too hot from 100 on
Processor         Balanced
"
    );
    // A computer that stands on a desk has none of it.
    assert_eq!(Lab::new(Status::default(), Vec::new()).run("power"), "Runs from         the plug\n");
}

#[test]
fn it_changes_the_brightness() {
    let mut laptop = laptop();
    assert_eq!(laptop.run("power /brightness 60"), "Brightness        60 %\n");
    assert_eq!(laptop.run("power -Brightness 35"), "Brightness        40 %\n");
    laptop.refused = Some("there is no screen");
    assert_eq!(laptop.run("power /brightness 60"), "power: there is no screen\n");

    for (line, reason) in [
        ("power /brightness", "a number from 0 to 100 is missing"),
        ("power /brightness 101", "\"101\" is no number from 0 to 100"),
        ("power /brightness bright", "\"bright\" is no number from 0 to 100"),
        ("power /sleep", "unexpected argument \"/sleep\""),
        ("power now 60", "unexpected argument \"now\""),
    ] {
        assert_eq!(laptop.run(line), format!("power: {reason} (usage: power [/brightness <0 to 100>])\n"));
    }
}
