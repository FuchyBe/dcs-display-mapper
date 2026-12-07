//! Reader / writer for the Lua table files DCS writes in Config\Input
//! (`local diff = { ... } return diff`, `local modifiers = { ... } return modifiers`).
//! Only table literals are supported (strings, numbers, booleans, nil, nested tables),
//! which is all DCS puts in these files. Numbers are kept as written.

#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Str(String),
    Num(String),
    /// value without a key (`{ "a", "b" }`)
    Pos,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Nil,
    Bool(bool),
    Num(String),
    Str(String),
    Table(Vec<(Key, Value)>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LuaFile {
    /// name of the local variable (`diff`, `modifiers`…)
    pub var: String,
    pub root: Value,
}

impl Value {
    pub fn get(&self, k: &str) -> Option<&Value> {
        match self {
            Value::Table(v) => v.iter().find(|(kk, _)| matches!(kk, Key::Str(s) if s == k)).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn entries(&self) -> &[(Key, Value)] {
        match self {
            Value::Table(v) => v,
            _ => &[],
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
    /// Every string (keys and values) passes through `f`; returns how many changed.
    pub fn map_strings(&mut self, f: &dyn Fn(&str) -> Option<String>) -> usize {
        let mut n = 0;
        match self {
            Value::Str(s) => {
                if let Some(t) = f(s) {
                    *s = t;
                    n += 1;
                }
            }
            Value::Table(v) => {
                for (k, val) in v.iter_mut() {
                    if let Key::Str(s) = k {
                        if let Some(t) = f(s) {
                            *s = t;
                            n += 1;
                        }
                    }
                    n += val.map_strings(f);
                }
            }
            _ => {}
        }
        n
    }
}

struct P<'a> {
    s: &'a [u8],
    i: usize,
    depth: usize,
}

/// DCS files nest 6 levels deep; anything far deeper is not a DCS file (and would overflow the stack)
const MAX_DEPTH: usize = 64;

impl<'a> P<'a> {
    /// byte at j, or 0 past the end (a truncated file must give an error, never a crash)
    fn at(&self, j: usize) -> u8 {
        self.s.get(j).copied().unwrap_or(0)
    }
    fn err<T>(&self, m: &str) -> Result<T, String> {
        let line = self.s[..self.i.min(self.s.len())].iter().filter(|&&c| c == b'\n').count() + 1;
        Err(format!("{m} (ligne {line})"))
    }
    fn ws(&mut self) {
        loop {
            while self.i < self.s.len() && (self.at(self.i) as char).is_ascii_whitespace() {
                self.i += 1;
            }
            if self.s[self.i..].starts_with(b"--") {
                if self.s[self.i + 2..].starts_with(b"[[") {
                    match find(&self.s[self.i..], b"]]") {
                        Some(e) => self.i += e + 2,
                        None => self.i = self.s.len(),
                    }
                } else {
                    while self.i < self.s.len() && self.at(self.i) != b'\n' {
                        self.i += 1;
                    }
                }
                continue;
            }
            break;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        if self.i < self.s.len() && self.at(self.i) == c {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn ident(&mut self) -> Option<String> {
        self.ws();
        let st = self.i;
        while self.i < self.s.len() && (self.at(self.i).is_ascii_alphanumeric() || self.at(self.i) == b'_') {
            self.i += 1;
        }
        (self.i > st && !self.at(st).is_ascii_digit()).then(|| String::from_utf8_lossy(&self.s[st..self.i]).into_owned())
    }
    fn string(&mut self) -> Result<String, String> {
        let q = self.at(self.i);
        if q == b'[' {
            // long string [[...]]
            self.i += 2;
            let e = find(&self.s[self.i..], b"]]").ok_or("chaîne non terminée")?;
            let out = String::from_utf8_lossy(&self.s[self.i..self.i + e]).into_owned();
            self.i += e + 2;
            return Ok(out);
        }
        self.i += 1;
        let mut out: Vec<u8> = vec![];
        while self.i < self.s.len() {
            let c = self.at(self.i);
            if c == q {
                self.i += 1;
                return Ok(String::from_utf8_lossy(&out).into_owned());
            }
            if c == b'\\' && self.i + 1 < self.s.len() {
                self.i += 1;
                let e = self.at(self.i);
                match e {
                    b'n' => out.push(b'\n'),
                    b't' => out.push(b'\t'),
                    b'r' => out.push(b'\r'),
                    b'0'..=b'9' => {
                        let st = self.i;
                        while self.i < self.s.len() && self.i - st < 3 && self.at(self.i).is_ascii_digit() {
                            self.i += 1;
                        }
                        let v: u32 = std::str::from_utf8(&self.s[st..self.i]).unwrap().parse().unwrap_or(0);
                        out.push(v.min(255) as u8);
                        continue;
                    }
                    other => out.push(other),
                }
                self.i += 1;
                continue;
            }
            out.push(c);
            self.i += 1;
        }
        self.err("chaîne non terminée")
    }
    fn number(&mut self) -> String {
        let st = self.i;
        while self.i < self.s.len() && (self.at(self.i).is_ascii_alphanumeric() || matches!(self.at(self.i), b'.' | b'-' | b'+')) {
            // stop a "-" that is not an exponent sign
            if matches!(self.at(self.i), b'-' | b'+') && self.i > st && !matches!(self.at(self.i - 1), b'e' | b'E') {
                break;
            }
            self.i += 1;
        }
        String::from_utf8_lossy(&self.s[st..self.i]).into_owned()
    }
    fn value(&mut self) -> Result<Value, String> {
        self.ws();
        if self.i >= self.s.len() {
            return self.err("fin de fichier inattendue");
        }
        let c = self.at(self.i);
        match c {
            b'{' => self.table(),
            b'"' | b'\'' => Ok(Value::Str(self.string()?)),
            b'[' if self.s[self.i..].starts_with(b"[[") => Ok(Value::Str(self.string()?)),
            b'-' | b'0'..=b'9' | b'.' => Ok(Value::Num(self.number())),
            _ => match self.ident().as_deref() {
                Some("true") => Ok(Value::Bool(true)),
                Some("false") => Ok(Value::Bool(false)),
                Some("nil") => Ok(Value::Nil),
                _ => self.err("valeur inattendue"),
            },
        }
    }
    fn table(&mut self) -> Result<Value, String> {
        if !self.eat(b'{') {
            return self.err("« { » attendu");
        }
        if self.depth >= MAX_DEPTH {
            return self.err("imbrication trop profonde");
        }
        self.depth += 1;
        let r = self.table_body();
        self.depth -= 1;
        r
    }
    fn table_body(&mut self) -> Result<Value, String> {
        let mut v = vec![];
        loop {
            self.ws();
            if self.eat(b'}') {
                return Ok(Value::Table(v));
            }
            let key;
            if self.at(self.i) == b'[' && !self.s[self.i..].starts_with(b"[[") {
                self.i += 1;
                self.ws();
                key = match self.value()? {
                    Value::Str(s) => Key::Str(s),
                    Value::Num(n) => Key::Num(n),
                    _ => return self.err("clé invalide"),
                };
                if !self.eat(b']') || !self.eat(b'=') {
                    return self.err("« ] = » attendu");
                }
            } else {
                let save = self.i;
                match self.ident() {
                    Some(id) if !matches!(id.as_str(), "true" | "false" | "nil") && self.eat(b'=') => key = Key::Str(id),
                    _ => {
                        self.i = save;
                        key = Key::Pos;
                    }
                }
            }
            let val = self.value()?;
            v.push((key, val));
            if !self.eat(b',') && !self.eat(b';') {
                if self.eat(b'}') {
                    return Ok(Value::Table(v));
                }
                return self.err("« , » ou « } » attendu");
            }
        }
    }
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

/// `local NAME = { ... }` followed by `return NAME` (also accepts a bare `NAME = {...}` or `return {...}`).
pub fn parse(src: &str) -> Result<LuaFile, String> {
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let mut p = P { s: src.as_bytes(), i: 0, depth: 0 };
    p.ws();
    let save = p.i;
    let mut var = String::new();
    match p.ident().as_deref() {
        Some("local") => {
            var = p.ident().ok_or("nom de variable attendu")?;
            if !p.eat(b'=') {
                return p.err("« = » attendu");
            }
        }
        Some("return") => {}
        Some(id) => {
            var = id.to_string();
            if !p.eat(b'=') {
                return p.err("« = » attendu");
            }
        }
        None => p.i = save,
    }
    let root = p.table()?;
    p.ws();
    if p.i < p.s.len() {
        match p.ident().as_deref() {
            Some("return") => {
                let r = p.ident();
                if !var.is_empty() && r.as_deref() != Some(var.as_str()) {
                    return p.err("« return » inattendu");
                }
            }
            _ => return p.err("texte inattendu après la table"),
        }
        p.ws();
        if p.i < p.s.len() {
            return p.err("texte inattendu en fin de fichier");
        }
    }
    if var.is_empty() {
        var = "diff".into();
    }
    Ok(LuaFile { var, root })
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn write_val(v: &Value, depth: usize, out: &mut String) {
    match v {
        Value::Nil => out.push_str("nil"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Num(n) => out.push_str(n),
        Value::Str(s) => out.push_str(&esc(s)),
        Value::Table(t) => {
            out.push('{');
            out.push('\n');
            for (k, val) in t {
                for _ in 0..=depth {
                    out.push('\t');
                }
                match k {
                    Key::Str(s) => {
                        out.push('[');
                        out.push_str(&esc(s));
                        out.push_str("] = ");
                    }
                    Key::Num(n) => {
                        out.push('[');
                        out.push_str(n);
                        out.push_str("] = ");
                    }
                    Key::Pos => {}
                }
                write_val(val, depth + 1, out);
                out.push_str(",\n");
            }
            for _ in 0..depth {
                out.push('\t');
            }
            out.push('}');
        }
    }
}

/// Same layout as DCS: tabs, `["key"] = value,`, `return NAME`.
pub fn write(f: &LuaFile) -> String {
    let mut out = format!("local {} = ", f.var);
    write_val(&f.root, 0, &mut out);
    out.push_str(&format!("\nreturn {}\n", f.var));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const DIFF: &str = "local diff = {\n\t[\"axisDiffs\"] = {\n\t\t[\"a2001cdnil\"] = {\n\t\t\t[\"added\"] = {\n\t\t\t\t[1] = {\n\t\t\t\t\t[\"filter\"] = {\n\t\t\t\t\t\t[\"curvature\"] = {\n\t\t\t\t\t\t\t[1] = 0.1,\n\t\t\t\t\t\t},\n\t\t\t\t\t\t[\"deadzone\"] = 0.02,\n\t\t\t\t\t\t[\"invert\"] = false,\n\t\t\t\t\t\t[\"saturationX\"] = 1,\n\t\t\t\t\t\t[\"saturationY\"] = 1,\n\t\t\t\t\t\t[\"slider\"] = false,\n\t\t\t\t\t},\n\t\t\t\t\t[\"key\"] = \"JOY_Y\",\n\t\t\t\t},\n\t\t\t},\n\t\t\t[\"name\"] = \"Pitch\",\n\t\t},\n\t},\n\t[\"keyDiffs\"] = {\n\t\t[\"d3001pnilu3001cd17vd1vpnilvu0\"] = {\n\t\t\t[\"added\"] = {\n\t\t\t\t[1] = {\n\t\t\t\t\t[\"key\"] = \"JOY_BTN1\",\n\t\t\t\t\t[\"reformers\"] = {\n\t\t\t\t\t\t[1] = \"JOY_BTN5 - Throttle - HOTAS Warthog\",\n\t\t\t\t\t},\n\t\t\t\t},\n\t\t\t},\n\t\t\t[\"name\"] = \"Weapon \\\"release\\\"\",\n\t\t\t[\"removed\"] = {\n\t\t\t\t[1] = {\n\t\t\t\t\t[\"key\"] = \"JOY_BTN2\",\n\t\t\t\t},\n\t\t\t},\n\t\t},\n\t},\n}\nreturn diff\n";

    #[test]
    fn round_trip_is_byte_identical() {
        let f = parse(DIFF).unwrap();
        assert_eq!(f.var, "diff");
        assert_eq!(write(&f), DIFF);
        let k = f.root.get("keyDiffs").unwrap().entries();
        assert_eq!(k.len(), 1);
        assert_eq!(k[0].1.get("name").unwrap().as_str(), Some("Weapon \"release\""));
    }

    #[test]
    fn tolerant_reader() {
        let src = "-- comment\nlocal modifiers = {\n  [\"JOY_BTN5 - Throttle\"] = { device = 'Throttle {AAAA0000-0000-0000-0000-000000000000}', key = \"JOY_BTN5\", switch = false; },\n  {1, -2.5e-3, nil, true},\n}\nreturn modifiers";
        let f = parse(src).unwrap();
        assert_eq!(f.var, "modifiers");
        let m = f.root.get("JOY_BTN5 - Throttle").unwrap();
        assert!(m.get("device").unwrap().as_str().unwrap().contains("{AAAA"));
        assert_eq!(f.root.entries()[1].1.entries()[1].1, Value::Num("-2.5e-3".into()));
        let again = parse(&write(&f)).unwrap();
        assert_eq!(again, f);
        assert!(parse("local diff = { [\"a\"] = }").is_err());
        assert!(parse("local diff = { [\"a\"] = 1 } os.execute('x')").is_err());
    }
}
