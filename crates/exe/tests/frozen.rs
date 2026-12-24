//! The programs of earlier releases (`tests/frozen` of the repository) are
//! ones this system starts. The scenario `k-old-programs` runs them; here
//! they are only read, which takes no machine.

use std::fs;
use std::path::Path;

use duffos_abi::{ABI_OLDEST, ABI_VERSION};

#[test]
fn the_programs_of_earlier_releases_are_still_taken() {
    let releases = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/frozen");
    let mut programs = Vec::new();
    for release in fs::read_dir(&releases).unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.is_dir()) {
        let version = release.file_name().unwrap().to_str().unwrap().to_string();
        for file in fs::read_dir(&release).unwrap().map(|entry| entry.unwrap().path()) {
            let bytes = fs::read(&file).unwrap();
            let image = duffos_exe::parse(&bytes).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
            let abi = image.manifest.number("abi").unwrap();
            assert!((ABI_OLDEST..=ABI_VERSION).contains(&abi), "{}", file.display());
            // Those of 0.6.0 are linked to their address, and run where it is.
            assert_eq!(image.program.is_movable(), version != "0.6.0", "{}", file.display());
            // It says itself that it is of that release. That it is the very
            // file that was released is for the sums beside it to say, which
            // a test of xtask looks at.
            assert_eq!(image.manifest.get("version"), Some(version.as_str()), "{}", file.display());
            programs.push((version.clone(), image.manifest.get("id").unwrap().to_string(), abi));
        }
    }
    programs.sort();
    for id in ["faults", "hello", "notepad"] {
        assert!(programs.contains(&("0.6.0".into(), id.into(), 1)), "{id} is missing: {programs:?}");
    }
}
