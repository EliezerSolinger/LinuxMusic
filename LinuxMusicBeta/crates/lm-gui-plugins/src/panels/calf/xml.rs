//! Calf's GUI description language (`gui/gui/<unit>.xml`), read into a tree. The language is a small XML: elements with
//! attributes and no text. `<if cond="...">` is resolved while reading (the conditions Calf's host answers: a plugin
//! drawn by the host itself has its graphs, `directlink`; the JACK host's `configure` button is not here).

/// One element
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl Node {
    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    /// `control_base::get_int`: the attribute as an integer, `def` when absent or not a number
    pub fn int(&self, key: &str, def: i32) -> i32 {
        match self.attr(key) {
            Some(v) if !v.is_empty() && v.chars().all(|c| "-+0123456789".contains(c)) => v.parse().unwrap_or(def),
            _ => def,
        }
    }

    /// `control_base::get_float`
    pub fn float(&self, key: &str, def: f32) -> f32 {
        match self.attr(key) {
            Some(v) if !v.is_empty() && v.chars().all(|c| "-+0123456789.".contains(c)) => v.parse().unwrap_or(def),
            _ => def,
        }
    }

    /// `control_base::get_vector`: a list of numbers separated by spaces
    pub fn vector(&self, key: &str) -> Option<Vec<f64>> {
        self.attr(key).map(|v| v.split_whitespace().filter_map(|t| t.parse().ok()).collect())
    }
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// What the host answers to `<if cond=...>`: `directlink` (the host draws the unit's graphs) is true
fn condition(cond: &str) -> bool {
    matches!(cond, "directlink")
}

/// Reads a unit's XML. The root is the first element (`vbox`, `hbox`...)
pub fn parse(src: &str) -> Result<Node, String> {
    let b = src.as_bytes();
    let mut i = 0;
    // the open elements; `skip` counts the levels inside a false `<if>`
    let mut stack: Vec<Node> = Vec::new();
    let mut root: Option<Node> = None;
    let mut skip = 0usize;
    // an `<if>` that is true opens no node: its children go to the parent (a marker on the stack)
    let mut if_open: Vec<bool> = Vec::new();
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        if src[i..].starts_with("<!--") {
            let end = src[i..].find("-->").ok_or("comment not closed")?;
            i += end + 3;
            continue;
        }
        if src[i..].starts_with("<?") {
            let end = src[i..].find("?>").ok_or("declaration not closed")?;
            i += end + 2;
            continue;
        }
        // the tag's end, outside the quotes
        let mut j = i + 1;
        let mut quote = 0u8;
        while j < b.len() {
            match (quote, b[j]) {
                (0, b'"') | (0, b'\'') => quote = b[j],
                (q, c) if q != 0 && c == q => quote = 0,
                (0, b'>') => break,
                _ => {}
            }
            j += 1;
        }
        if j >= b.len() {
            return Err("tag not closed".into());
        }
        let inner = &src[i + 1..j];
        i = j + 1;
        if let Some(name) = inner.strip_prefix('/') {
            let name = name.trim();
            if skip > 0 {
                skip -= 1;
                continue;
            }
            if name == "if" {
                if_open.pop();
                continue;
            }
            let done = stack.pop().ok_or_else(|| format!("</{name}> with nothing open"))?;
            if done.tag != name {
                return Err(format!("</{name}> closes <{}>", done.tag));
            }
            match stack.last_mut() {
                Some(parent) => parent.children.push(done),
                None => root = Some(done),
            }
            continue;
        }
        let empty = inner.ends_with('/');
        let inner = inner.trim_end_matches('/');
        let (tag, rest) = match inner.find(char::is_whitespace) {
            Some(p) => (&inner[..p], &inner[p..]),
            None => (inner, ""),
        };
        if skip > 0 {
            if !empty {
                skip += 1;
            }
            continue;
        }
        let attrs = parse_attrs(rest)?;
        if tag == "if" {
            let cond = attrs.iter().find(|(k, _)| k == "cond").map(|(_, v)| v.as_str()).unwrap_or("");
            let (neg, name) = cond.strip_prefix('!').map_or((false, cond), |c| (true, c));
            if condition(name) != neg {
                if !empty {
                    if_open.push(true);
                }
            } else if !empty {
                skip = 1;
            }
            continue;
        }
        let node = Node { tag: tag.to_owned(), attrs, children: Vec::new() };
        if empty {
            match stack.last_mut() {
                Some(parent) => parent.children.push(node),
                None => root = Some(node),
            }
        } else {
            stack.push(node);
        }
    }
    if !stack.is_empty() {
        return Err(format!("<{}> not closed", stack.last().map_or("", |n| n.tag.as_str())));
    }
    root.ok_or_else(|| "no element".to_owned())
}

fn parse_attrs(s: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        let start = i;
        while i < b.len() && b[i] != b'=' && !b[i].is_ascii_whitespace() {
            i += 1;
        }
        let key = &s[start..i];
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'=' {
            return Err(format!("attribute {key:?} without a value"));
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let q = *b.get(i).ok_or("attribute without a value")?;
        if q != b'"' && q != b'\'' {
            return Err(format!("attribute {key:?}: the value is not quoted"));
        }
        i += 1;
        let vs = i;
        while i < b.len() && b[i] != q {
            i += 1;
        }
        out.push((key.to_owned(), unescape(&s[vs..i.min(b.len())])));
        i += 1;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nesting_comments_and_conditions() {
        let n = parse("<vbox a=\"1\"><!-- x --><if cond=\"directlink\"><label text=\"A\"/></if><if cond=\"!directlink\"><label text=\"B\"/></if><hbox/></vbox>").unwrap();
        assert_eq!(n.tag, "vbox");
        assert_eq!(n.children.len(), 2);
        assert_eq!(n.children[0].attr("text"), Some("A"));
        assert_eq!(n.children[1].tag, "hbox");
        assert_eq!(n.int("a", 0), 1);
    }
}
