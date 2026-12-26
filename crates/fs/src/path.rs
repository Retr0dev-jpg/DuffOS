//! Path syntax.
//!
//! DuffOS paths are absolute, start with `/` and separate components with
//! `/`. `.` names the current folder and `..` its parent. Everything here is
//! purely textual; nothing looks at a disk.

use alloc::string::String;

use crate::name::names_equal;

/// The path separator.
pub const SEPARATOR: char = '/';
/// The root folder.
pub const ROOT: &str = "/";
/// The folder in the root folder that the volumes are in which the system does not run
/// from, each in one of its own. It is on none of them.
pub const VOLUMES: &str = "Volumes";

/// Turns `path` into a normalized absolute path.
///
/// A path that does not start with `/` is taken relative to `current`
/// (itself absolute). Repeated separators and `.` components disappear, each
/// `..` removes the component before it, and `..` at the root stays at the
/// root. The result has no trailing separator, except for the root itself.
pub fn normalize(current: &str, path: &str) -> String {
    let mut result = String::new();
    let relative = !path.starts_with(SEPARATOR);
    let prefix = if relative { current } else { "" };
    for component in prefix.split(SEPARATOR).chain(path.split(SEPARATOR)) {
        match component {
            "" | "." => {}
            ".." => {
                let cut = result.rfind(SEPARATOR).unwrap_or(0);
                result.truncate(cut);
            }
            name => {
                result.push(SEPARATOR);
                result.push_str(name);
            }
        }
    }
    if result.is_empty() {
        result.push(SEPARATOR);
    }
    result
}

/// The components of a normalized absolute path, outermost first.
pub fn components(path: &str) -> impl Iterator<Item = &str> {
    path.split(SEPARATOR).filter(|component| !component.is_empty())
}

/// Whether a normalized absolute path names a volume, or the folder they are in, and not
/// something on one. Whoever removes a folder with everything in it has to stop there.
pub fn is_a_volume(path: &str) -> bool {
    let mut components = components(path);
    match components.next() {
        None => true,
        Some(first) => names_equal(first, VOLUMES) && components.nth(1).is_none(),
    }
}

/// The name of the volume a normalized absolute path leads to, or to something on; `None`
/// for the one the system runs from. It says nothing about whether there is one of that name.
pub fn volume_of(path: &str) -> Option<&str> {
    let mut components = components(path);
    components.next().filter(|first| names_equal(first, VOLUMES)).and_then(|_| components.next())
}

/// Whether two normalized absolute paths are on the same volume, so that a file can go from
/// one to the other by a new name.
pub fn on_one_volume(a: &str, b: &str) -> bool {
    match (volume_of(a), volume_of(b)) {
        (Some(a), Some(b)) => names_equal(a, b),
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// The folder that contains `path` (a normalized absolute path). The parent
/// of the root is the root.
pub fn parent(path: &str) -> &str {
    match path.rfind(SEPARATOR) {
        Some(0) | None => ROOT,
        Some(index) => &path[..index],
    }
}

/// The last component of a normalized absolute path; `None` for the root.
pub fn file_name(path: &str) -> Option<&str> {
    let name = &path[path.rfind(SEPARATOR).map_or(0, |index| index + 1)..];
    (!name.is_empty()).then_some(name)
}

/// Appends `name` to the folder `base`.
pub fn join(base: &str, name: &str) -> String {
    let mut result = String::from(base);
    if !result.ends_with(SEPARATOR) {
        result.push(SEPARATOR);
    }
    result.push_str(name);
    result
}

/// What the name somebody has typed has to do with the name of a certain file or
/// folder in the same place, see [`leads_to`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeadsTo {
    /// It is that name, perhaps with other letters large and small.
    Yes,
    /// It is the name of something else.
    No,
    /// It can be a short name, as FAT32 has them beside the real ones
    /// (`SYSTEM~1`): only the volume knows what is behind it.
    AskTheVolume,
}

/// Whether the name `typed` leads to what is called `name`, as far as that can
/// be told without the volume. That is nearly always, and matters where the
/// question comes up at every piece of a file that is read.
///
/// A short name that is not the real one has a `~` in it. A few programs of
/// other systems can be told to do without; for a name of eight letters at most,
/// like those DuffOS protects, that makes the short name the same as the real one.
pub fn leads_to(typed: &str, name: &str) -> LeadsTo {
    if names_equal(typed, name) {
        LeadsTo::Yes
    } else if typed.contains('~') {
        LeadsTo::AskTheVolume
    } else {
        LeadsTo::No
    }
}

/// The folder in `/` where the repair of a volume puts what has lost its own. If something else
/// has that name a number stands behind it, `Recovered 2` ([`is_recovered`]).
pub const RECOVERED: &str = "Recovered";

/// Whether a folder in `/` with this name is one where a repair has put what had lost its own.
pub fn is_recovered(name: &str) -> bool {
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let plain = name.rsplit_once(' ').filter(|(_, number)| is_number(number)).map_or(name, |(plain, _)| plain);
    names_equal(plain, RECOVERED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_of_a_repair_can_have_a_number() {
        for name in ["Recovered", "recovered", "Recovered 2", "RECOVERED 13"] {
            assert!(is_recovered(name), "{name}");
        }
        for name in ["", "2", " 2", "Recovered ", "Recovered2", "Recovered 2 b", "Recovered letters", "Recovered 2 2", "Recover"] {
            assert!(!is_recovered(name), "{name:?}");
        }
    }

    #[test]
    fn normalize_absolute() {
        assert_eq!(normalize("/ignored", "/"), "/");
        assert_eq!(normalize("/ignored", "/a/b"), "/a/b");
        assert_eq!(normalize("/", "//a///b//"), "/a/b");
        assert_eq!(normalize("/", "/a/./b/."), "/a/b");
        assert_eq!(normalize("/", "/a/b/../c"), "/a/c");
        assert_eq!(normalize("/", "/a/../.."), "/");
        assert_eq!(normalize("/", "/../../x"), "/x");
    }

    #[test]
    fn normalize_relative() {
        assert_eq!(normalize("/", ""), "/");
        assert_eq!(normalize("/docs", ""), "/docs");
        assert_eq!(normalize("/docs", "."), "/docs");
        assert_eq!(normalize("/docs", ".."), "/");
        assert_eq!(normalize("/docs", "shell.txt"), "/docs/shell.txt");
        assert_eq!(normalize("/a/b", "../c/./d"), "/a/c/d");
        assert_eq!(normalize("/a/b", "../../../.."), "/");
        assert_eq!(normalize("/a/b/", "c"), "/a/b/c");
        assert_eq!(normalize("/", "my folder/file name.txt"), "/my folder/file name.txt");
    }

    #[test]
    fn what_is_a_volume() {
        for path in ["/", "/Volumes", "/volumes", "/Volumes/STICK", "/VOLUMES/Disk 1 partition 2"] {
            assert!(is_a_volume(path), "{path}");
        }
        for path in ["/Home", "/Volumes/STICK/a", "/Volumes/STICK/a/b", "/Home/Volumes", "/Volumes 2", "/Home/a"] {
            assert!(!is_a_volume(path), "{path}");
        }
    }

    #[test]
    fn a_path_says_which_volume_it_is_on() {
        for path in ["/", "/Home/a.txt", "/Volumes", "/Volumes 2/STICK", "/Home/Volumes/STICK"] {
            assert_eq!(volume_of(path), None, "{path}");
        }
        assert_eq!(volume_of("/Volumes/STICK"), Some("STICK"));
        assert_eq!(volume_of("/volumes/Disk 1 partition 2/a/b"), Some("Disk 1 partition 2"));
        assert!(on_one_volume("/", "/Home/a"));
        assert!(on_one_volume("/Volumes/STICK", "/volumes/stick/a/b"));
        assert!(!on_one_volume("/Volumes/STICK/a", "/Volumes/STICK 2/a"));
        assert!(!on_one_volume("/Volumes/STICK/a", "/Home/a"));
        assert!(!on_one_volume("/Home", "/Volumes/STICK"));
    }

    #[test]
    fn dots_inside_names_are_ordinary() {
        assert_eq!(normalize("/", "..."), "/...");
        assert_eq!(normalize("/", ".hidden/..x"), "/.hidden/..x");
    }

    #[test]
    fn parent_and_file_name() {
        assert_eq!(parent("/"), "/");
        assert_eq!(parent("/a"), "/");
        assert_eq!(parent("/a/b"), "/a");
        assert_eq!(file_name("/"), None);
        assert_eq!(file_name("/a"), Some("a"));
        assert_eq!(file_name("/a/b.txt"), Some("b.txt"));
    }

    #[test]
    fn components_and_join() {
        assert_eq!(components("/").count(), 0);
        assert_eq!(components("/a/b/c").collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(join("/", "a"), "/a");
        assert_eq!(join("/a", "b"), "/a/b");
    }

    #[test]
    fn only_a_short_name_has_to_be_asked_about() {
        assert_eq!(leads_to("System", "System"), LeadsTo::Yes);
        assert_eq!(leads_to("sYSTEM", "System"), LeadsTo::Yes);
        assert_eq!(leads_to("samples", "System"), LeadsTo::No);
        assert_eq!(leads_to("System2", "System"), LeadsTo::No);
        assert_eq!(leads_to("SYSTEM~1", "System"), LeadsTo::AskTheVolume);
        assert_eq!(leads_to("notes~", "System"), LeadsTo::AskTheVolume);
        assert_eq!(leads_to("a~1", "a~1"), LeadsTo::Yes);
    }

    #[test]
    fn the_short_names_that_are_made_here_are_asked_about() {
        use crate::fat32::name::{as_short_name, generate_short_name, short_name_to_string};
        for name in ["System", "Apps", "random seed", "a file with a long name.text", "caf\u{e9}"] {
            let short = generate_short_name(name, |_| false).unwrap();
            assert_eq!(leads_to(&short_name_to_string(&short, 0), name), LeadsTo::AskTheVolume, "{name}");
        }
        // One that is its own short name is found by itself.
        let (short, _) = as_short_name("SYSTEM").unwrap();
        assert_eq!(leads_to(&short_name_to_string(&short, 0), "System"), LeadsTo::Yes);
    }
}
