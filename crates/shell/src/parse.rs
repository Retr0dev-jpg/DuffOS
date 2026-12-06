//! Splitting a command line into words.
//!
//! The syntax is a small subset of what Unix shells understand:
//!
//! * words are separated by spaces or tabs;
//! * `'...'` takes everything up to the next `'` literally;
//! * `"..."` does the same, except that `\"` and `\\` stand for `"` and `\`;
//! * outside of quotes, `\` takes the next character literally;
//! * `> file` and `>> file` send the output of the command to a file.
//!
//! Nothing else is special: there are no variables, pipes or wildcards.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// Where the output of a command goes instead of the terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    /// The file, as written on the command line.
    pub path: String,
    /// `>>`: add to the end of the file instead of replacing it.
    pub append: bool,
}

/// A command line, taken apart.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandLine {
    /// The command name and its arguments. Empty for a blank line.
    pub words: Vec<String>,
    pub redirect: Option<Redirect>,
}

/// Why a command line could not be understood.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// A quote was opened and never closed.
    UnterminatedQuote(char),
    /// The line ends with a `\` that has nothing to escape.
    TrailingBackslash,
    /// `>` or `>>` is not followed by a file name.
    MissingRedirectTarget,
    /// The output is redirected more than once.
    SecondRedirect,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::UnterminatedQuote(quote) => write!(f, "missing closing {quote}"),
            ParseError::TrailingBackslash => f.write_str("nothing follows the final \\"),
            ParseError::MissingRedirectTarget => f.write_str("missing file name after >"),
            ParseError::SecondRedirect => f.write_str("the output can only be redirected once"),
        }
    }
}

enum Token {
    Word(String),
    Redirect { append: bool },
}

fn tokenize(line: &str) -> Result<Vec<Token>, ParseError> {
    let mut tokens = Vec::new();
    // `Some` while a word is being collected. A quoted empty string is a
    // word too, which is why this is not simply an empty `String`.
    let mut word: Option<String> = None;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            ' ' | '\t' => tokens.extend(word.take().map(Token::Word)),
            '\'' => {
                let text = word.get_or_insert_with(String::new);
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(other) => text.push(other),
                        None => return Err(ParseError::UnterminatedQuote('\'')),
                    }
                }
            }
            '"' => {
                let text = word.get_or_insert_with(String::new);
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') if matches!(chars.peek(), Some('"' | '\\')) => text.extend(chars.next()),
                        Some(other) => text.push(other),
                        None => return Err(ParseError::UnterminatedQuote('"')),
                    }
                }
            }
            '\\' => match chars.next() {
                Some(escaped) => word.get_or_insert_with(String::new).push(escaped),
                None => return Err(ParseError::TrailingBackslash),
            },
            '>' => {
                tokens.extend(word.take().map(Token::Word));
                let append = chars.next_if_eq(&'>').is_some();
                tokens.push(Token::Redirect { append });
            }
            other => word.get_or_insert_with(String::new).push(other),
        }
    }
    tokens.extend(word.map(Token::Word));
    Ok(tokens)
}

/// Takes a command line apart.
pub fn parse(line: &str) -> Result<CommandLine, ParseError> {
    let mut command = CommandLine::default();
    let mut tokens = tokenize(line)?.into_iter();
    while let Some(token) = tokens.next() {
        match token {
            Token::Word(word) => command.words.push(word),
            Token::Redirect { append } => {
                let Some(Token::Word(path)) = tokens.next() else {
                    return Err(ParseError::MissingRedirectTarget);
                };
                if command.redirect.is_some() {
                    return Err(ParseError::SecondRedirect);
                }
                command.redirect = Some(Redirect { path, append });
            }
        }
    }
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        let command = parse(line).unwrap();
        assert_eq!(command.redirect, None, "unexpected redirection in {line:?}");
        command.words
    }

    #[test]
    fn splits_on_blanks() {
        assert_eq!(words("ls"), ["ls"]);
        assert_eq!(words("  ls   /docs\t/tmp  "), ["ls", "/docs", "/tmp"]);
        assert!(words("").is_empty());
        assert!(words("  \t ").is_empty());
    }

    #[test]
    fn quotes_group_words() {
        assert_eq!(words(r#"mkdir "my folder""#), ["mkdir", "my folder"]);
        assert_eq!(words("echo 'a  b' c"), ["echo", "a  b", "c"]);
        // Quoted and unquoted parts join into one word.
        assert_eq!(words(r#"echo a"b c"d'e f'"#), ["echo", "ab cde f"]);
        // An empty quoted string is still a word.
        assert_eq!(words(r#"echo "" ''"#), ["echo", "", ""]);
    }

    #[test]
    fn escapes() {
        assert_eq!(words(r"echo a\ b \> \\ \'"), ["echo", "a b", ">", "\\", "'"]);
        assert_eq!(words(r#"echo "say \"hi\" \\ \n""#), ["echo", r#"say "hi" \ \n"#]);
        // Single quotes take everything literally.
        assert_eq!(words(r"echo 'a\b\'"), ["echo", r"a\b\"]);
    }

    #[test]
    fn redirection() {
        let command = parse("echo hello > note.txt").unwrap();
        assert_eq!(command.words, ["echo", "hello"]);
        assert_eq!(command.redirect, Some(Redirect { path: "note.txt".into(), append: false }));

        // No blanks needed, and the operator may come before the arguments.
        let command = parse("echo>>'my log.txt' again").unwrap();
        assert_eq!(command.words, ["echo", "again"]);
        assert_eq!(command.redirect, Some(Redirect { path: "my log.txt".into(), append: true }));

        // Quoted or escaped, `>` is an ordinary character.
        assert_eq!(words("echo 'a > b' \">\""), ["echo", "a > b", ">"]);
        // A redirection alone is valid: it creates or empties the file.
        let command = parse("> empty.txt").unwrap();
        assert!(command.words.is_empty());
        assert_eq!(command.redirect.unwrap().path, "empty.txt");
    }

    #[test]
    fn errors() {
        assert_eq!(parse("echo 'abc"), Err(ParseError::UnterminatedQuote('\'')));
        assert_eq!(parse("echo \"abc\\\""), Err(ParseError::UnterminatedQuote('"')));
        assert_eq!(parse("echo abc\\"), Err(ParseError::TrailingBackslash));
        assert_eq!(parse("echo >"), Err(ParseError::MissingRedirectTarget));
        assert_eq!(parse("echo > > a"), Err(ParseError::MissingRedirectTarget));
        assert_eq!(parse("echo >>>a"), Err(ParseError::MissingRedirectTarget));
        assert_eq!(parse("echo > a >> b"), Err(ParseError::SecondRedirect));
    }

    #[test]
    fn other_shell_characters_are_ordinary() {
        assert_eq!(words("echo a|b & c; $HOME *.txt < x"), ["echo", "a|b", "&", "c;", "$HOME", "*.txt", "<", "x"]);
    }
}
