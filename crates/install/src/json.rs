//! 小さなJSONの読み取り (GitHubのReleaseの一覧を読むため)。

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

const MAX_DEPTH: usize = 128;

pub fn parse(s: &str) -> Option<Json> {
    let s = s.strip_prefix('\u{feff}').unwrap_or(s);
    let mut p = Parser { b: s.as_bytes(), i: 0, depth: 0 };
    p.skip_ws();
    let v = p.value()?;
    p.skip_ws();
    if p.i != p.b.len() {
        return None;
    }
    Some(v)
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let c = self.peek()?;
        self.i += 1;
        Some(c)
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            match c {
                b' ' | b'\t' | b'\n' | b'\r' => self.i += 1,
                _ => break,
            }
        }
    }

    fn value(&mut self) -> Option<Json> {
        self.skip_ws();
        match self.peek()? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => self.string().map(Json::Str),
            b't' => {
                self.lit(b"true")?;
                Some(Json::Bool(true))
            }
            b'f' => {
                self.lit(b"false")?;
                Some(Json::Bool(false))
            }
            b'n' => {
                self.lit(b"null")?;
                Some(Json::Null)
            }
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }

    fn lit(&mut self, w: &[u8]) -> Option<()> {
        if self.b.get(self.i..self.i + w.len()) == Some(w) {
            self.i += w.len();
            Some(())
        } else {
            None
        }
    }

    fn object(&mut self) -> Option<Json> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        self.i += 1;
        self.skip_ws();
        let mut out = Vec::new();
        if self.peek() == Some(b'}') {
            self.i += 1;
            self.depth -= 1;
            return Some(Json::Obj(out));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return None;
            }
            let k = self.string()?;
            self.skip_ws();
            if self.next()? != b':' {
                return None;
            }
            let v = self.value()?;
            out.push((k, v));
            self.skip_ws();
            match self.next()? {
                b',' => continue,
                b'}' => break,
                _ => return None,
            }
        }
        self.depth -= 1;
        Some(Json::Obj(out))
    }

    fn array(&mut self) -> Option<Json> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        self.i += 1;
        self.skip_ws();
        let mut out = Vec::new();
        if self.peek() == Some(b']') {
            self.i += 1;
            self.depth -= 1;
            return Some(Json::Arr(out));
        }
        loop {
            let v = self.value()?;
            out.push(v);
            self.skip_ws();
            match self.next()? {
                b',' => continue,
                b']' => break,
                _ => return None,
            }
        }
        self.depth -= 1;
        Some(Json::Arr(out))
    }

    fn string(&mut self) -> Option<String> {
        if self.next()? != b'"' {
            return None;
        }
        let mut out = String::new();
        loop {
            let c = self.peek()?;
            match c {
                b'"' => {
                    self.i += 1;
                    return Some(out);
                }
                b'\\' => {
                    self.i += 1;
                    self.escape(&mut out)?;
                }
                0x00..=0x1f => return None,
                _ => {
                    let start = self.i;
                    while let Some(c) = self.peek() {
                        if c == b'"' || c == b'\\' || c < 0x20 {
                            break;
                        }
                        self.i += 1;
                    }
                    let seg = std::str::from_utf8(&self.b[start..self.i]).ok()?;
                    out.push_str(seg);
                }
            }
        }
    }

    fn escape(&mut self, out: &mut String) -> Option<()> {
        match self.next()? {
            b'"' => out.push('"'),
            b'\\' => out.push('\\'),
            b'/' => out.push('/'),
            b'b' => out.push('\u{8}'),
            b'f' => out.push('\u{c}'),
            b'n' => out.push('\n'),
            b'r' => out.push('\r'),
            b't' => out.push('\t'),
            b'u' => {
                let h = self.hex4()?;
                if (0xd800..=0xdbff).contains(&h) {
                    let save = self.i;
                    if self.b.get(self.i..self.i + 2) == Some(b"\\u") {
                        self.i += 2;
                        if let Some(l) = self.hex4() {
                            if (0xdc00..=0xdfff).contains(&l) {
                                let cp = 0x10000 + (((h as u32) - 0xd800) << 10) + ((l as u32) - 0xdc00);
                                if let Some(ch) = char::from_u32(cp) {
                                    out.push(ch);
                                    return Some(());
                                }
                            }
                        }
                    }
                    self.i = save;
                    out.push('\u{fffd}');
                } else if (0xdc00..=0xdfff).contains(&h) {
                    out.push('\u{fffd}');
                } else {
                    out.push(char::from_u32(h as u32)?);
                }
            }
            _ => return None,
        }
        Some(())
    }

    fn hex4(&mut self) -> Option<u16> {
        let mut n: u16 = 0;
        for _ in 0..4 {
            let c = self.next()?;
            let d = match c {
                b'0'..=b'9' => c - b'0',
                b'a'..=b'f' => c - b'a' + 10,
                b'A'..=b'F' => c - b'A' + 10,
                _ => return None,
            };
            n = (n << 4) | d as u16;
        }
        Some(n)
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        match self.peek()? {
            b'0' => {
                self.i += 1;
            }
            b'1'..=b'9' => {
                self.i += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.i += 1;
                }
            }
            _ => return None,
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        let text = std::str::from_utf8(&self.b[start..self.i]).ok()?;
        let n: f64 = text.parse().ok()?;
        Some(Json::Num(n))
    }
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Json::Num(n) if n.is_finite() && *n >= 0.0 && n.fract() == 0.0 && *n < 18446744073709551616.0 => Some(*n as u64),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_example() {
        let j = parse("{\"a\":[1,2.5,-3e2,true,false,null],\"b\":\"x\\u3042\\ud83d\\ude00\\n\"}").unwrap();
        let a = j.get("a").and_then(Json::as_arr).unwrap();
        assert_eq!(a[0], Json::Num(1.0));
        assert_eq!(a[1], Json::Num(2.5));
        assert_eq!(a[2], Json::Num(-300.0));
        assert_eq!(a[3], Json::Bool(true));
        assert_eq!(a[4], Json::Bool(false));
        assert_eq!(a[5], Json::Null);
        let b = j.get("b").and_then(Json::as_str).unwrap();
        assert_eq!(b, "x\u{3042}\u{1f600}\n");
    }

    #[test]
    fn rejects_invalid() {
        assert_eq!(parse("{\"a\":1,}"), None);
        assert_eq!(parse("[1 2]"), None);
        assert_eq!(parse("\"abc"), None);
        assert_eq!(parse("{} x"), None);
    }

    #[test]
    fn u64_conversion() {
        assert_eq!(parse("12").unwrap().as_u64(), Some(12));
        assert_eq!(parse("1.5").unwrap().as_u64(), None);
        assert_eq!(parse("-1").unwrap().as_u64(), None);
    }

    #[test]
    fn missing_key() {
        let j = parse("{\"a\":1}").unwrap();
        assert_eq!(j.get("b"), None);
    }

    #[test]
    fn depth_limit() {
        let s = format!("{}{}", "[".repeat(200), "]".repeat(200));
        assert_eq!(parse(&s), None);
    }
}
