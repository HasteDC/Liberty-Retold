use std::rc::Rc;

use liberty_files::profile::try_parse_double;

use crate::thn_script::get_global;
use crate::{ThnKind, ThnTable, ThnValue};

/** Reads a script that is still Lua text. The game compiles such a script when it loads it, and mods leave theirs like
this. A script only describes data, so this knows assignments, tables, strings, numbers and sums, and no more. */
pub(crate) struct ThnText<'a> {
    text: &'a [u8],
    position: usize,
    globals: Rc<ThnTable>,
}

impl<'a> ThnText<'a> {
    pub(crate) fn load(text: &'a [u8]) -> Result<Rc<ThnTable>, String> {
        let mut reader = ThnText {
            text,
            position: 0,
            globals: Rc::new(ThnTable::new(0)),
        };
        reader.read_script().map_err(|message| {
            let read = &text[..reader.position];
            let line = read.iter().filter(|&&byte| byte == b'\n').count() + 1;
            format!("line {line}: {message}")
        })?;
        Ok(reader.globals)
    }

    fn read_script(&mut self) -> Result<(), String> {
        while self.peek().is_some() {
            let name = self.read_name()?;
            self.expect(b'=')?;
            let value = self.read_value()?;
            self.globals.set(ThnValue::from(name), value);
            self.take(b';');
        }
        Ok(())
    }

    fn read_value(&mut self) -> Result<ThnValue, String> {
        let mut value = self.read_term()?;
        while self.take(b'+') {
            let right = self.read_term()?;
            if value.kind() != ThnKind::Number || right.kind() != ThnKind::Number {
                return Err("'+' of something that is not a number".to_string());
            }
            value = ThnValue::from(value.number() + right.number());
        }
        Ok(value)
    }

    fn read_term(&mut self) -> Result<ThnValue, String> {
        match self.peek() {
            Some(b'{') => self.read_table(),
            Some(quote @ (b'"' | b'\'')) => self.read_string(quote),
            Some(b'0'..=b'9' | b'.' | b'-') => self.read_number(),
            _ => {
                let name = self.read_name()?;
                get_global(&self.globals, &name)
            }
        }
    }

    fn read_table(&mut self) -> Result<ThnValue, String> {
        self.expect(b'{')?;
        let table = Rc::new(ThnTable::new(0));
        let mut listed = 0;
        while !self.take(b'}') {
            let (key, value) = match self.take_key() {
                Some(key) => (ThnValue::from(key), self.read_value()?),
                None => {
                    listed += 1;
                    (ThnValue::from(listed as f64), self.read_value()?)
                }
            };
            table.set(key, value);
            if !self.take(b',') && !self.take(b';') && self.peek() != Some(b'}') {
                return Err("a table without its '}'".to_string());
            }
        }
        Ok(ThnValue::from(table))
    }

    /** Takes a name and the '=' after it. Without the '=', the name is a value and stays. */
    fn take_key(&mut self) -> Option<String> {
        self.peek();
        let start = self.position;
        if let Ok(name) = self.read_name()
            && self.take(b'=')
        {
            return Some(name);
        }
        self.position = start;
        None
    }

    fn read_string(&mut self, quote: u8) -> Result<ThnValue, String> {
        self.expect(quote)?;
        let mut string = String::new();
        loop {
            let mut byte = self.next_in_string()?;
            if byte == quote {
                return Ok(ThnValue::from(string));
            }
            if byte == b'\\' {
                byte = match self.next_in_string()? {
                    b'n' => b'\n',
                    b't' => b'\t',
                    b'r' => b'\r',
                    other => other,
                };
            }
            string.push(byte as char);
        }
    }

    fn next_in_string(&mut self) -> Result<u8, String> {
        match self.text.get(self.position) {
            None | Some(b'\n') => Err("a string without its end".to_string()),
            Some(&byte) => {
                self.position += 1;
                Ok(byte)
            }
        }
    }

    fn read_number(&mut self) -> Result<ThnValue, String> {
        let negative = self.take(b'-');
        self.peek();
        let start = self.position;
        while let Some(&byte) = self.text.get(self.position) {
            let of_exponent = matches!(byte, b'+' | b'-')
                && self.position > start
                && matches!(self.text[self.position - 1], b'e' | b'E');
            if !byte.is_ascii_alphanumeric() && byte != b'.' && !of_exponent {
                break;
            }
            self.position += 1;
        }
        let digits = String::from_utf8_lossy(&self.text[start..self.position]);
        let number =
            try_parse_double(&digits).ok_or_else(|| format!("'{digits}' is not a number"))?;
        Ok(ThnValue::from(if negative { -number } else { number }))
    }

    fn read_name(&mut self) -> Result<String, String> {
        self.peek();
        let rest = &self.text[self.position..];
        let length = rest
            .iter()
            .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
            .count();
        if length == 0 || rest[0].is_ascii_digit() {
            return Err(match rest.first() {
                Some(&byte) => format!("'{}' where a name should be", byte as char),
                None => "the script ends too early".to_string(),
            });
        }
        self.position += length;
        Ok(String::from_utf8_lossy(&rest[..length]).into_owned())
    }

    /** The next byte that is neither space nor comment. */
    fn peek(&mut self) -> Option<u8> {
        loop {
            let rest = &self.text[self.position..];
            if rest.starts_with(b"--") {
                let end = rest.iter().position(|&byte| byte == b'\n');
                self.position += end.unwrap_or(rest.len());
            } else if rest.first()?.is_ascii_whitespace() {
                self.position += 1;
            } else {
                return rest.first().copied();
            }
        }
    }

    fn take(&mut self, sign: u8) -> bool {
        let found = self.peek() == Some(sign);
        if found {
            self.position += 1;
        }
        found
    }

    fn expect(&mut self, sign: u8) -> Result<(), String> {
        if self.take(sign) {
            return Ok(());
        }
        Err(format!("'{}' is missing", sign as char))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(table: &ThnTable, name: &str) -> ThnValue {
        table.get(&ThnValue::from(name))
    }

    #[test]
    fn data_is_read() {
        let script = b"duration = 3.5;\r\n-- a comment\r\nentities =\r\n{\r\n\t{\r\n\t\tentity_name = \"Camera_1\",\r\n\t\ttype = CAMERA,\r\n\t\tflags = LIT_AMBIENT + LIT_DYNAMIC,\r\n\t\tatten = { 1, -2.5, 4e-006 }\r\n\t},\r\n}\r\n";
        let globals = ThnText::load(script).unwrap();
        assert_eq!(value(&globals, "duration").number(), 3.5);
        let entities = value(&globals, "entities");
        let entity = entities.table().unwrap().get(&ThnValue::from(1.0));
        let entity = entity.table().unwrap();
        assert_eq!(value(entity, "entity_name").string(), Some("Camera_1"));
        assert_eq!(value(entity, "type").number(), 3.0);
        assert_eq!(value(entity, "flags").number(), 6.0);
        let atten = value(entity, "atten");
        let atten = atten.table().unwrap().entries();
        let atten: Vec<f64> = atten.iter().map(|(_, value)| value.number()).collect();
        assert_eq!(atten, [1.0, -2.5, 4e-006]);
    }

    #[test]
    fn mistakes_name_their_line() {
        let error = |script: &[u8]| ThnText::load(script).err().unwrap();
        assert!(error(b"duration = 3\nentities = { { type = LIHGT } }").starts_with("line 2: "));
        assert!(error(b"entities = { { 1, 2 }\nevents = {}").starts_with("line 2: "));
        assert!(error(b"\n\nname = \"no end\n").starts_with("line 3: "));
        assert!(error(b"entities = {").starts_with("line 1: "));
    }
}
