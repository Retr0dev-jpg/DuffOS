//! Path syntax.
//!
//! DuffOS paths are absolute, start with `/` and separate components with
//! `/`. `.` names the current folder and `..` its parent. Everything here is
//! purely textual; nothing looks at a disk.

use alloc::string::String;

/// The path separator.
pub const SEPARATOR: char = '/';
/// The root folder.
pub const ROOT: &str = "/";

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
