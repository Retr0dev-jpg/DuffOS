//! Just enough of JSON to read what `cargo metadata` says: texts, lists and maps. A number, a yes and a
//! no are read over, because nobody here asks for one.

#[derive(Debug, PartialEq)]
pub enum Json {
    Text(String),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
    /// A number, `true`, `false` or `null`.
    Other,
}

impl Json {
    /// Reads a text that is one value and nothing else.
    pub fn parse(text: &str) -> Option<Self> {
        let mut reader = Reader { rest: text };
        let value = reader.value()?;
        reader.blanks();
        reader.rest.is_empty().then_some(value)
    }

    /// What a map has under this name.
    pub fn get(&self, name: &str) -> Option<&Json> {
        let Json::Map(entries) = self else { return None };
        entries.iter().find(|(key, _)| key == name).map(|(_, value)| value)
    }

    pub fn text(&self) -> Option<&str> {
        if let Json::Text(text) = self { Some(text) } else { None }
    }

    /// What is in a list; nothing in anything else.
    pub fn list(&self) -> &[Json] {
        if let Json::List(values) = self { values } else { &[] }
    }
}

struct Reader<'a> {
    rest: &'a str,
}

impl Reader<'_> {
    fn blanks(&mut self) {
        self.rest = self.rest.trim_start();
    }

    /// Takes this sign if it is the next one that is no blank.
    fn takes(&mut self, sign: char) -> bool {
        self.blanks();
        let rest = self.rest.strip_prefix(sign);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    fn value(&mut self) -> Option<Json> {
        if self.takes('{') {
            let mut entries = Vec::new();
            self.until('}', |reader| {
                reader.takes('"').then_some(())?;
                let name = reader.string()?;
                reader.takes(':').then_some(())?;
                entries.push((name, reader.value()?));
                Some(())
            })?;
            Some(Json::Map(entries))
        } else if self.takes('[') {
            let mut values = Vec::new();
            self.until(']', |reader| {
                values.push(reader.value()?);
                Some(())
            })?;
            Some(Json::List(values))
        } else if self.takes('"') {
            self.string().map(Json::Text)
        } else {
            let end = self.rest.find(|sign: char| !sign.is_ascii_alphanumeric() && !"+-.".contains(sign)).unwrap_or(self.rest.len());
            let (word, rest) = self.rest.split_at(end);
            self.rest = rest;
            (!word.is_empty()).then_some(Json::Other)
        }
    }

    /// Reads one after the other with commas between them, up to the sign that ends them.
    fn until(&mut self, end: char, mut one: impl FnMut(&mut Self) -> Option<()>) -> Option<()> {
        if self.takes(end) {
            return Some(());
        }
        loop {
            one(self)?;
            if self.takes(end) {
                return Some(());
            }
            self.takes(',').then_some(())?;
        }
    }

    /// Reads a text from behind its first quotation mark.
    fn string(&mut self) -> Option<String> {
        let mut text = String::new();
        loop {
            let at = self.rest.find(['"', '\\'])?;
            text.push_str(&self.rest[..at]);
            let sign = self.rest[at + 1..].chars().next();
            if self.rest[at..].starts_with('"') {
                self.rest = &self.rest[at + 1..];
                return Some(text);
            }
            self.rest = &self.rest[at + 1 + sign?.len_utf8()..];
            text.push(match sign? {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'b' => '\u{8}',
                'f' => '\u{c}',
                'u' => self.unicode()?,
                other => other,
            });
        }
    }

    /// Four digits, or eight in two such groups for a sign that is far behind the others.
    fn unicode(&mut self) -> Option<char> {
        let mut units = vec![self.four_digits()?];
        if (0xD800..0xDC00).contains(&units[0]) {
            self.rest = self.rest.strip_prefix("\\u")?;
            units.push(self.four_digits()?);
        }
        char::decode_utf16(units).next()?.ok()
    }

    fn four_digits(&mut self) -> Option<u16> {
        let digits = self.rest.get(..4)?;
        self.rest = &self.rest[4..];
        u16::from_str_radix(digits, 16).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cargo_says_is_read() {
        let said = r#" {"packages": [{"name":"a","version":"1.0.0","source":null, "yes": true, "n": -1.5e3,
            "manifest_path":"C:\\apps\\\"a\"\\Cargo.toml", "authors": ["J\u00f6rg \ud83d\ude00"]}, {}], "none": [] } "#;
        let json = Json::parse(said).unwrap();
        let packages = json.get("packages").unwrap().list();
        assert_eq!(packages.len(), 2);
        let text = |name| packages[0].get(name).and_then(Json::text);
        assert_eq!(text("name"), Some("a"));
        assert_eq!(text("manifest_path"), Some("C:\\apps\\\"a\"\\Cargo.toml"));
        assert_eq!(text("source"), None);
        assert_eq!(packages[0].get("yes"), Some(&Json::Other));
        assert_eq!(packages[0].get("authors").unwrap().list(), [Json::Text("J\u{f6}rg \u{1f600}".into())]);
        assert!(json.get("none").unwrap().list().is_empty());
        assert_eq!(json.get("name"), None);
    }

    #[test]
    fn what_is_cut_off_or_no_json_is_nothing() {
        for wrong in ["", "{", "[1,", "[1 2]", r#"{"a" 1}"#, r#"{"a":}"#, r#""a"#, r#""\u12"#, r#""\ud83d""#, "[1] 2", "{1:2}", "[,]"] {
            assert_eq!(Json::parse(wrong), None, "{wrong}");
        }
    }
}
