//! Just enough of JSON to read our files (docs/shokado/formats.md), a piece at a time and
//! without any memory of its own. What isn't wanted is skipped, whatever it is.

pub type Error = &'static str;
const DAMAGED: Error = "the file looks damaged";

/// Longer names of fields than this are none of ours.
const NAME: usize = 24;

pub struct Json<'a> {
    text: &'a [u8],
    at: usize,
}

impl<'a> Json<'a> {
    pub fn new(text: &'a str) -> Self {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        Self {
            text: text.as_bytes(),
            at: 0,
        }
    }

    /// The next character that isn't space.
    fn peek(&mut self) -> Result<u8, Error> {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
        self.text.get(self.at).copied().ok_or(DAMAGED)
    }

    fn take(&mut self, wanted: u8) -> Result<(), Error> {
        if self.peek()? != wanted {
            return Err(DAMAGED);
        }
        self.at += 1;
        Ok(())
    }

    /// The items between two brackets, with commas between them.
    fn list(
        &mut self,
        open: u8,
        close: u8,
        mut item: impl FnMut(&mut Self) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.take(open)?;
        if self.peek()? == close {
            return self.take(close);
        }
        loop {
            item(self)?;
            if self.peek()? != b',' {
                return self.take(close);
            }
            self.at += 1;
        }
    }

    /// Calls `field` with each name. It must read or skip the value.
    pub fn object(
        &mut self,
        mut field: impl FnMut(&mut Self, &str) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.list(b'{', b'}', |json| {
            let mut name = [0; NAME];
            // A name that doesn't fit is none that we know.
            let name = json.string(&mut name).unwrap_or("");
            json.take(b':')?;
            field(json, name)
        })
    }

    /// Calls `item` for each value. It must read or skip it.
    pub fn array(&mut self, item: impl FnMut(&mut Self) -> Result<(), Error>) -> Result<(), Error> {
        self.list(b'[', b']', item)
    }

    /// A string into `to`. If it doesn't fit, it is still read to its end.
    pub fn string<'b>(&mut self, to: &'b mut [u8]) -> Result<&'b str, Error> {
        self.take(b'"')?;
        let (mut len, mut fits) = (0, true);
        loop {
            let mut byte = *self.text.get(self.at).ok_or(DAMAGED)?;
            self.at += 1;
            if byte == b'"' {
                break;
            }
            let mut character = [0; 4];
            let mut bytes = 1;
            if byte == b'\\' {
                byte = *self.text.get(self.at).ok_or(DAMAGED)?;
                self.at += 1;
                match byte {
                    b'n' => byte = b'\n',
                    b't' => byte = b'\t',
                    b'r' => byte = b'\r',
                    b'b' | b'f' => byte = b' ',
                    b'u' => {
                        bytes = self.escaped()?.encode_utf8(&mut character).len();
                        byte = character[0];
                    }
                    _ => {}
                }
            }
            character[0] = byte;
            match to.get_mut(len..len + bytes) {
                Some(place) if fits => {
                    place.copy_from_slice(&character[..bytes]);
                    len += bytes;
                }
                _ => fits = false,
            }
        }
        if !fits {
            return Err("a name in the file is too long");
        }
        core::str::from_utf8(&to[..len]).map_err(|_| DAMAGED)
    }

    /// The character after `\u`. Those that take two of them aren't read.
    fn escaped(&mut self) -> Result<char, Error> {
        let digits = self.text.get(self.at..self.at + 4).ok_or(DAMAGED)?;
        self.at += 4;
        let digits = core::str::from_utf8(digits).map_err(|_| DAMAGED)?;
        let code = u32::from_str_radix(digits, 16).map_err(|_| DAMAGED)?;
        char::from_u32(code).ok_or(DAMAGED)
    }

    fn digit(&mut self) -> Option<u8> {
        let digit = self
            .text
            .get(self.at)
            .filter(|byte| byte.is_ascii_digit())?;
        self.at += 1;
        Some(digit - b'0')
    }

    /// A number, without the powers of ten that JSON also allows: we write none.
    pub fn number(&mut self) -> Result<f64, Error> {
        let negative = self.peek()? == b'-';
        self.at += usize::from(negative);
        let mut value = f64::from(self.digit().ok_or(DAMAGED)?);
        while let Some(digit) = self.digit() {
            value = value * 10.0 + f64::from(digit);
        }
        if self.text.get(self.at) == Some(&b'.') {
            self.at += 1;
            let mut part = 1.0;
            while let Some(digit) = self.digit() {
                part /= 10.0;
                value += part * f64::from(digit);
            }
        }
        Ok(if negative { -value } else { value })
    }

    /// `true` or `false`.
    pub fn boolean(&mut self) -> Result<bool, Error> {
        self.peek()?;
        for (word, value) in [("true", true), ("false", false)] {
            if self.text[self.at..].starts_with(word.as_bytes()) {
                self.at += word.len();
                return Ok(value);
            }
        }
        Err(DAMAGED)
    }

    /// Pass over a value of any kind.
    pub fn skip(&mut self) -> Result<(), Error> {
        let mut depth = 0u32;
        loop {
            match self.peek()? {
                b'"' => {
                    // Only the end of it matters.
                    let _ = self.string(&mut []);
                }
                b'{' | b'[' => {
                    depth += 1;
                    self.at += 1;
                }
                b'}' | b']' => {
                    depth = depth.checked_sub(1).ok_or(DAMAGED)?;
                    self.at += 1;
                }
                b',' | b':' if depth > 0 => self.at += 1,
                b',' | b':' => return Err(DAMAGED),
                // A number, true, false or null.
                _ => {
                    while self
                        .text
                        .get(self.at)
                        .is_some_and(|byte| !b",:]} \t\r\n".contains(byte))
                    {
                        self.at += 1;
                    }
                }
            }
            if depth == 0 {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_read_and_others_skipped() {
        let text = "\u{feff} { \"a\": [1, -2.5, 30], \"odd\": {\"x\": [\"]}\", null, true]},\n\
                    \"a name far too long for any field of ours\": 1, \"s\": \"\\\"é\\u00e9\\\\\" } ";
        let (mut numbers, mut word) = (Vec::new(), String::new());
        Json::new(text)
            .object(|json, name| match name {
                "a" => json.array(|json| {
                    numbers.push(json.number()?);
                    Ok(())
                }),
                "s" => {
                    word += json.string(&mut [0; 16])?;
                    Ok(())
                }
                _ => json.skip(),
            })
            .unwrap();
        assert_eq!(numbers, [1.0, -2.5, 30.0]);
        assert_eq!(word, "\"éé\\");
    }

    #[test]
    fn a_letter_may_be_written_as_its_number() {
        let mut word = [0; 16];
        let read = Json::new("\"\\u0041 \\u0026 \\u20ac \\u0075u\"").string(&mut word);
        assert_eq!(read, Ok("A & \u{20ac} uu"));
    }

    #[test]
    fn damage_is_noticed() {
        for bad in ["", "{", "{\"a\": }", "{\"a\" 1}", "[1]", "{\"a\": \"x}"] {
            let read = Json::new(bad).object(|json, _| json.skip());
            assert!(read.is_err(), "{bad:?}");
        }
    }
}
