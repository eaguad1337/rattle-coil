//! The small subset of TOML that Coil's files use: tables, arrays of tables,
//! and keys whose values are strings, booleans or inline tables of those.

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Str(String),
    Bool(bool),
    Table(Vec<(String, Value)>),
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(text) => Some(text.as_str()),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Table {
    /// The header's name, or `""` for keys above the first header.
    pub name: String,
    pub is_array: bool,
    pub entries: Vec<(String, Value)>,
}

impl Table {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries.iter().find(|(name, _)| name == key).map(|(_, value)| value)
    }

    pub fn string(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(|value| value.as_str())
    }
}

struct Cursor {
    chars: Vec<char>,
    position: usize,
    line: usize,
}

impl Cursor {
    fn fail<T>(&self, message: &str) -> Result<T, String> {
        Err(format!("line {}: {}", self.line, message))
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.position).copied()
    }

    fn skip_spaces(&mut self) {
        while matches!(self.peek(), Some(' ') | Some('\t')) {
            self.position += 1;
        }
    }

    fn at_end(&mut self) -> bool {
        self.skip_spaces();
        matches!(self.peek(), None | Some('#'))
    }

    fn key(&mut self) -> Result<String, String> {
        let start = self.position;
        while let Some(character) = self.peek() {
            if character.is_ascii_alphanumeric() || character == '_' || character == '-' {
                self.position += 1;
            } else {
                break;
            }
        }
        if self.position == start {
            return self.fail("expected a key");
        }
        Ok(self.chars[start..self.position].iter().collect())
    }

    fn string(&mut self) -> Result<String, String> {
        self.position += 1;
        let mut out = String::new();
        loop {
            let character = match self.peek() {
                Some(character) => character,
                None => return self.fail("a string is missing its closing quote"),
            };
            self.position += 1;
            match character {
                '"' => return Ok(out),
                '\\' => {
                    let escaped = match self.peek() {
                        Some('"') => '"',
                        Some('\\') => '\\',
                        Some('n') => '\n',
                        Some('t') => '\t',
                        _ => return self.fail("unsupported escape in a string"),
                    };
                    self.position += 1;
                    out.push(escaped);
                }
                other => out.push(other),
            }
        }
    }

    fn value(&mut self) -> Result<Value, String> {
        self.skip_spaces();
        match self.peek() {
            Some('"') => Ok(Value::Str(self.string()?)),
            Some('{') => {
                self.position += 1;
                let mut entries = Vec::new();
                self.skip_spaces();
                if self.peek() == Some('}') {
                    self.position += 1;
                    return Ok(Value::Table(entries));
                }
                loop {
                    self.skip_spaces();
                    let key = self.key()?;
                    self.skip_spaces();
                    if self.peek() != Some('=') {
                        return self.fail("expected `=` in an inline table");
                    }
                    self.position += 1;
                    let value = self.value()?;
                    if entries.iter().any(|(name, _)| *name == key) {
                        return self.fail("a key is repeated in an inline table");
                    }
                    entries.push((key, value));
                    self.skip_spaces();
                    match self.peek() {
                        Some(',') => self.position += 1,
                        Some('}') => {
                            self.position += 1;
                            return Ok(Value::Table(entries));
                        }
                        _ => return self.fail("expected `,` or `}` in an inline table"),
                    }
                }
            }
            _ => {
                let rest: String = self.chars[self.position..].iter().collect();
                for (word, value) in [("true", true), ("false", false)] {
                    if rest.starts_with(word) {
                        self.position += word.len();
                        return Ok(Value::Bool(value));
                    }
                }
                self.fail("expected a string, a boolean or an inline table")
            }
        }
    }
}

pub fn parse(text: &str) -> Result<Vec<Table>, String> {
    let mut tables = vec![Table { name: String::new(), is_array: false, entries: Vec::new() }];
    for (index, line) in text.lines().enumerate() {
        let mut cursor = Cursor { chars: line.chars().collect(), position: 0, line: index + 1 };
        if cursor.at_end() {
            continue;
        }
        if cursor.peek() == Some('[') {
            cursor.position += 1;
            let is_array = cursor.peek() == Some('[');
            if is_array {
                cursor.position += 1;
            }
            cursor.skip_spaces();
            let name = cursor.key()?;
            cursor.skip_spaces();
            let closing = if is_array { 2 } else { 1 };
            for _ in 0..closing {
                if cursor.peek() != Some(']') {
                    return cursor.fail("a table header is missing its `]`");
                }
                cursor.position += 1;
            }
            if !cursor.at_end() {
                return cursor.fail("unexpected text after a table header");
            }
            if !is_array && tables.iter().any(|table| table.name == name) {
                return cursor.fail("a table is defined twice");
            }
            tables.push(Table { name, is_array, entries: Vec::new() });
            continue;
        }
        let key = cursor.key()?;
        cursor.skip_spaces();
        if cursor.peek() != Some('=') {
            return cursor.fail("expected `=` after a key");
        }
        cursor.position += 1;
        let value = cursor.value()?;
        if !cursor.at_end() {
            return cursor.fail("unexpected text after a value");
        }
        let table = tables.last_mut().unwrap();
        if table.entries.iter().any(|(name, _)| *name == key) {
            return cursor.fail("a key is defined twice");
        }
        table.entries.push((key, value));
    }
    Ok(tables)
}

/// A string as a TOML literal.
pub fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_manifest() {
        let tables = parse(
            "# a comment\n[package]\nname = \"demo\" # trailing\nproved = false\n\n[dependencies]\n\
             web = { git = \"https://example.com/a#b\", tag = \"v1\" }\nlocal = { path = \"../local\" }\n",
        )
        .unwrap();
        assert_eq!(tables[1].name, "package");
        assert_eq!(tables[1].string("name"), Some("demo"));
        assert_eq!(tables[1].get("proved"), Some(&Value::Bool(false)));
        match tables[2].get("web").unwrap() {
            Value::Table(entries) => {
                assert_eq!(entries[0], (String::from("git"), Value::Str(String::from("https://example.com/a#b"))));
                assert_eq!(entries[1].1.as_str(), Some("v1"));
            }
            other => panic!("{:?}", other),
        }
    }

    #[test]
    fn parses_arrays_of_tables_and_escapes() {
        let tables = parse("[[source]]\ngit = \"a\\\\b\\\"c\"\n[[source]]\ngit = \"d\"\n").unwrap();
        assert_eq!(tables.len(), 3);
        assert!(tables[1].is_array);
        assert_eq!(tables[1].string("git"), Some("a\\b\"c"));
        assert_eq!(quote("a\\b\"c"), "\"a\\\\b\\\"c\"");
    }

    #[test]
    fn reports_the_line() {
        for (text, line) in [
            ("[package]\nname = demo\n", 2),
            ("[package\n", 1),
            ("a = \"1\"\na = \"2\"\n", 2),
            ("[a]\n[a]\n", 2),
            ("a = { b = \"c\" \n", 1),
            ("a = \"unterminated\n", 1),
            ("a = \"x\" y\n", 1),
        ] {
            let error = parse(text).unwrap_err();
            assert!(error.starts_with(&format!("line {}:", line)), "{}: {}", text, error);
        }
    }
}
