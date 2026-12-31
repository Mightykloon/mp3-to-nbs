//! Reads JSON, as much of it as Minecraft's lists need.

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Text(String),
    Number(f64),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
    /// true, false and null.
    Other,
}

impl Json {
    pub fn read(text: &str) -> Option<Self> {
        let mut rest = text.trim_start_matches('\u{feff}');
        let value = value(&mut rest, 0)?;
        rest.trim_start().is_empty().then_some(value)
    }

    pub fn get(&self, name: &str) -> Option<&Json> {
        match self {
            Json::Object(all) => all.iter().find(|e| e.0 == name).map(|e| &e.1),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        if let Json::Text(t) = self { Some(t) } else { None }
    }

    pub fn number(&self) -> Option<f64> {
        if let Json::Number(n) = self { Some(*n) } else { None }
    }
}

/// A text as JSON writes it.
pub fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out + "\""
}

fn next(rest: &mut &str, what: char) -> bool {
    *rest = rest.trim_start();
    let there = rest.strip_prefix(what);
    *rest = there.unwrap_or(rest);
    there.is_some()
}

fn value(rest: &mut &str, deep: usize) -> Option<Json> {
    if deep > 50 {
        return None;
    }
    if next(rest, '"') {
        return text(rest).map(Json::Text);
    }
    if next(rest, '[') {
        let mut all = Vec::new();
        while !next(rest, ']') {
            if !all.is_empty() && !next(rest, ',') {
                return None;
            }
            all.push(value(rest, deep + 1)?);
        }
        return Some(Json::List(all));
    }
    if next(rest, '{') {
        let mut all = Vec::new();
        while !next(rest, '}') {
            if !all.is_empty() && !next(rest, ',') {
                return None;
            }
            let name = next(rest, '"').then(|| text(rest))??;
            all.push((name, next(rest, ':').then(|| value(rest, deep + 1))??));
        }
        return Some(Json::Object(all));
    }
    let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && !"+-.".contains(c)).unwrap_or(rest.len());
    let (word, after) = rest.split_at(end);
    *rest = after;
    match word {
        "true" | "false" | "null" => Some(Json::Other),
        _ => word.parse().ok().map(Json::Number),
    }
}

/// What stands up to the closing quotation mark.
fn text(rest: &mut &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => {
                *rest = &rest[i + 1..];
                return Some(out);
            }
            '\\' => match chars.next()?.1 {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'u' => {
                    let code: String = (0..4).filter_map(|_| chars.next()).map(|c| c.1).collect();
                    out.push(char::from_u32(u32::from_str_radix(&code, 16).ok()?).unwrap_or('\u{fffd}'));
                }
                c => out.push(c),
            },
            c => out.push(c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_read_and_nonsense_is_not() {
        let read = Json::read(r#" {"a.b": {"sounds": ["x/y1", {"name": "x/y2", "pitch": 0.8, "stream": true}], "replace": null}, "e": []} "#).unwrap();
        let Some(Json::List(sounds)) = read.get("a.b").and_then(|e| e.get("sounds")) else { panic!("{read:?}") };
        assert_eq!((sounds[0].text(), sounds[1].get("pitch").and_then(Json::number)), (Some("x/y1"), Some(0.8)));
        assert_eq!(read.get("e"), Some(&Json::List(vec![])));
        for wrong in ["", "{", "[1 2]", "{\"a\" 1}", "\"open", "[1] x", &"[".repeat(500)] {
            assert_eq!(Json::read(wrong), None, "{wrong}");
        }
        assert_eq!(Json::read(&quoted("a\"b\\c\n")), Some(Json::Text("a\"b\\c\n".into())));
    }
}
