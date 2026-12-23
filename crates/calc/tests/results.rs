//! Terms with the results that other programs have for them. Where the programs
//! are there, `src/second_source.rs` asks them for many more.

use duffos_calc::{State, eval};

#[test]
fn terms_come_to_what_other_programs_made_of_them() {
    let mut count = 0;
    let lines = include_str!("results.txt").lines();
    for line in lines.filter(|line| !line.is_empty() && !line.starts_with('#')) {
        let (term, expected) = line.split_once(" = ").unwrap();
        let result = match eval(term, &State::default()) {
            Ok(value) => value.to_string(),
            Err(error) => format!("{:?}", error.what),
        };
        assert_eq!(result, expected, "{term}");
        count += 1;
    }
    assert!(count > 300, "only {count} terms are there");
}
