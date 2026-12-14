//! ZynAddSubFX 2.4.4 `.xiz` presets: gzip (or plain) XML read into a generic JSON tree.
//!
//! The tree keeps every element as written: its tag, `id`, `name`, `value` (the `par*`/`string`
//! leaves), any other attribute under `attrs`, element text under `text`, and children in document
//! order. Values are kept as the exact strings of the file, never converted, so the JSON is a lossless
//! image of the XML. Nothing here interprets the synth; the engine summary below only reads the flags
//! that the inventory needs.

use std::collections::BTreeMap;
use std::io::Read;

use serde_json::{Map, Value, json};

/// Error while reading a preset: the file, a stage of reading, and the reason.
#[derive(Debug)]
pub enum XizError {
    Io(std::io::Error),
    Gzip(std::io::Error),
    Utf8(std::str::Utf8Error),
    Xml(roxmltree::Error),
    Root(String),
}

impl std::fmt::Display for XizError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "read failed: {e}"),
            Self::Gzip(e) => write!(f, "gzip decode failed: {e}"),
            Self::Utf8(e) => write!(f, "not UTF-8: {e}"),
            Self::Xml(e) => write!(f, "XML parse failed: {e}"),
            Self::Root(r) => write!(f, "unexpected root element: {r}"),
        }
    }
}

impl std::error::Error for XizError {}

/// Returns the XML text of a `.xiz` file's bytes: gzip-compressed or already plain.
pub fn xml_text(bytes: &[u8]) -> Result<String, XizError> {
    let plain: Vec<u8> = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(bytes)
            .read_to_end(&mut out)
            .map_err(XizError::Gzip)?;
        out
    } else {
        bytes.to_vec()
    };
    let text = std::str::from_utf8(&plain).map_err(XizError::Utf8)?;
    // Some files start with blank lines before `<?xml`, which the XML grammar does not allow; nothing else is touched.
    Ok(text.strip_prefix('\u{feff}').unwrap_or(text).trim_start().to_owned())
}

/// Parses `.xiz` bytes into the generic JSON document `{"format", "root"}`.
pub fn parse_xiz(bytes: &[u8]) -> Result<Value, XizError> {
    let text = xml_text(bytes)?;
    let doc = parse_doc(&text)?;
    let root = doc.root_element();
    if root.tag_name().name() != "ZynAddSubFX-data" {
        return Err(XizError::Root(root.tag_name().name().to_owned()));
    }
    Ok(json!({
        "format": "zyn-json",
        "version": 1,
        "root": node_to_json(root),
    }))
}

/// The files carry a bare `<!DOCTYPE ZynAddSubFX-data>` (no entities), which roxmltree accepts when allowed.
fn parse_doc(text: &str) -> Result<roxmltree::Document<'_>, XizError> {
    let opts = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    roxmltree::Document::parse_with_options(text, opts).map_err(XizError::Xml)
}

/// One element as JSON. Fields are omitted when empty so the tree stays compact.
fn node_to_json(el: roxmltree::Node<'_, '_>) -> Value {
    let mut obj = Map::new();
    obj.insert("tag".into(), json!(el.tag_name().name()));
    let mut attrs = Map::new();
    for a in el.attributes() {
        match a.name() {
            "id" | "name" | "value" => {
                obj.insert(a.name().into(), json!(a.value()));
            }
            other => {
                attrs.insert(other.into(), json!(a.value()));
            }
        }
    }
    if !attrs.is_empty() {
        obj.insert("attrs".into(), Value::Object(attrs));
    }
    // Element text: only the `string` leaves carry text in practice; whitespace between children is dropped.
    let text: String = el
        .children()
        .filter(|c| c.is_text())
        .filter_map(|c| c.text())
        .collect();
    if !text.trim().is_empty() {
        obj.insert("text".into(), json!(text));
    }
    let children: Vec<Value> = el.children().filter(|c| c.is_element()).map(node_to_json).collect();
    if !children.is_empty() {
        obj.insert("children".into(), Value::Array(children));
    }
    Value::Object(obj)
}

/// Flattened view of a tree: one line per element with its path, sorted attributes and text.
/// Used by the round-trip test to compare the XML and the JSON without sharing code.
pub fn flatten_xml(xml: &str) -> Result<Vec<String>, XizError> {
    let doc = parse_doc(xml)?;
    let mut out = Vec::new();
    flatten_el(doc.root_element(), "", &mut out);
    Ok(out)
}

fn flatten_el(el: roxmltree::Node<'_, '_>, parent: &str, out: &mut Vec<String>) {
    let path = format!("{parent}/{}", el.tag_name().name());
    let attrs: BTreeMap<&str, &str> = el.attributes().map(|a| (a.name(), a.value())).collect();
    let text: String = el.children().filter(|c| c.is_text()).filter_map(|c| c.text()).collect();
    let text = if text.trim().is_empty() { String::new() } else { text };
    out.push(format!("{path} {attrs:?} text={text:?}"));
    for c in el.children().filter(|c| c.is_element()) {
        flatten_el(c, &path, out);
    }
}

/// Flattened view of the JSON tree in the same format as [`flatten_xml`].
pub fn flatten_json(doc: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(root) = doc.get("root") {
        flatten_node(root, "", &mut out);
    }
    out
}

fn flatten_node(node: &Value, parent: &str, out: &mut Vec<String>) {
    let tag = node.get("tag").and_then(Value::as_str).unwrap_or("?");
    let path = format!("{parent}/{tag}");
    let mut attrs: BTreeMap<String, String> = BTreeMap::new();
    for key in ["id", "name", "value"] {
        if let Some(v) = node.get(key).and_then(Value::as_str) {
            attrs.insert(key.to_owned(), v.to_owned());
        }
    }
    if let Some(extra) = node.get("attrs").and_then(Value::as_object) {
        for (k, v) in extra {
            attrs.insert(k.clone(), v.as_str().unwrap_or_default().to_owned());
        }
    }
    let text = node.get("text").and_then(Value::as_str).unwrap_or("");
    let text = if text.trim().is_empty() { "" } else { text };
    let attrs_debug: BTreeMap<&str, &str> = attrs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    out.push(format!("{path} {attrs_debug:?} text={text:?}"));
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for c in children {
            flatten_node(c, &path, out);
        }
    }
}

/// Engines of one kit item, read from its `add_enabled`, `sub_enabled`, `pad_enabled` flags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KitItemSummary {
    pub enabled: bool,
    pub add: bool,
    pub sub: bool,
    pub pad: bool,
    /// Number of `VOICE` elements under the ADD block that are enabled.
    pub add_voices_enabled: usize,
}

/// Summary of one preset read from the JSON tree (no synthesis).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PresetSummary {
    pub name: String,
    pub author: String,
    pub comments: String,
    pub kit_items_total: usize,
    pub kit_items: Vec<KitItemSummary>,
    /// Non-zero instrument effect types, by name (`Reverb`, `Echo`, ...), in slot order.
    pub effects: Vec<&'static str>,
}

impl PresetSummary {
    /// Names of the engines enabled on at least one enabled kit item, e.g. `ADD+SUB`; empty if none.
    pub fn engines_used(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        let any = |f: fn(&KitItemSummary) -> bool| self.kit_items.iter().filter(|k| k.enabled).any(f);
        if any(|k| k.add) {
            out.push("ADD");
        }
        if any(|k| k.sub) {
            out.push("SUB");
        }
        if any(|k| k.pad) {
            out.push("PAD");
        }
        out
    }

    pub fn kit_items_enabled(&self) -> usize {
        self.kit_items.iter().filter(|k| k.enabled).count()
    }

    pub fn add_voices_enabled(&self) -> usize {
        self.kit_items.iter().filter(|k| k.enabled).map(|k| k.add_voices_enabled).sum()
    }
}

/// Instrument effect names by the `type` value used in the XML (`EffectMgr.cpp`, 2.4.4).
pub fn effect_name(kind: &str) -> &'static str {
    match kind {
        "0" => "None",
        "1" => "Reverb",
        "2" => "Echo",
        "3" => "Chorus",
        "4" => "Phaser",
        "5" => "Alienwah",
        "6" => "Distortion",
        "7" => "EQ",
        "8" => "DynamicFilter",
        _ => "Unknown",
    }
}

/// Reads the summary from a parsed `.xiz` JSON document (the output of [`parse_xiz`]).
pub fn summarize(doc: &Value) -> Result<PresetSummary, String> {
    let root = doc.get("root").ok_or("no root")?;
    let instrument = child(root, "INSTRUMENT").ok_or("no INSTRUMENT element")?;
    let info = child(instrument, "INFO").ok_or("no INFO element")?;
    let mut summary = PresetSummary {
        name: string_leaf(info, "name").unwrap_or_default(),
        author: string_leaf(info, "author").unwrap_or_default(),
        comments: string_leaf(info, "comments").unwrap_or_default(),
        ..PresetSummary::default()
    };
    let kit = child(instrument, "INSTRUMENT_KIT");
    for item in kit.map(|k| children(k, "INSTRUMENT_KIT_ITEM")).unwrap_or_default() {
        summary.kit_items_total += 1;
        let flag = |name: &str| bool_leaf(item, name).unwrap_or(false);
        let add_voices_enabled = child(item, "ADD_SYNTH_PARAMETERS")
            .map(|add| children(add, "VOICE").into_iter().filter(|v| bool_leaf(v, "enabled") == Some(true)).count())
            .unwrap_or(0);
        summary.kit_items.push(KitItemSummary {
            enabled: flag("enabled"),
            add: flag("add_enabled"),
            sub: flag("sub_enabled"),
            pad: flag("pad_enabled"),
            add_voices_enabled,
        });
    }
    if let Some(effects) = child(instrument, "INSTRUMENT_EFFECTS") {
        for slot in children(effects, "INSTRUMENT_EFFECT") {
            let kind = child(slot, "EFFECT").and_then(|e| par_value(e, "type")).unwrap_or("0");
            let name = effect_name(kind);
            if name != "None" {
                summary.effects.push(name);
            }
        }
    }
    Ok(summary)
}

fn children<'a>(node: &'a Value, tag: &str) -> Vec<&'a Value> {
    node.get("children")
        .and_then(Value::as_array)
        .map(|cs| cs.iter().filter(|c| c.get("tag").and_then(Value::as_str) == Some(tag)).collect())
        .unwrap_or_default()
}

fn child<'a>(node: &'a Value, tag: &str) -> Option<&'a Value> {
    children(node, tag).into_iter().next()
}

/// Value of the first direct `par`/`par_bool`/`par_real`/`string` leaf with this name.
fn leaf<'a>(node: &'a Value, name: &str) -> Option<&'a Value> {
    node.get("children")?
        .as_array()?
        .iter()
        .find(|c| c.get("name").and_then(Value::as_str) == Some(name))
}

fn par_value<'a>(node: &'a Value, name: &str) -> Option<&'a str> {
    leaf(node, name)?.get("value")?.as_str()
}

fn bool_leaf(node: &Value, name: &str) -> Option<bool> {
    match par_value(node, name)? {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

fn string_leaf(node: &Value, name: &str) -> Option<String> {
    let l = leaf(node, name)?;
    Some(l.get("text").and_then(Value::as_str).unwrap_or("").to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>

<!DOCTYPE ZynAddSubFX-data>
<ZynAddSubFX-data version-major="1" version-minor="1" ZynAddSubFX-author="Nasca Octavian Paul">
<INFORMATION>
<par_bool name="PADsynth_used" value="no"/>
</INFORMATION>
<BASE_PARAMETERS>
<par name="max_midi_parts" value="16"/>
</BASE_PARAMETERS>
<INSTRUMENT>
<INFO>
<string name="name">Test &amp; 1</string>
<string name="author">Someone</string>
<string name="comments">line one,
line two
</string>
<par name="type" value="0"/>
</INFO>
<INSTRUMENT_KIT>
<par name="kit_mode" value="0"/>
<INSTRUMENT_KIT_ITEM id="0">
<par_bool name="enabled" value="yes"/>
<string name="name"></string>
<par_bool name="add_enabled" value="yes"/>
<par_bool name="sub_enabled" value="no"/>
<par_bool name="pad_enabled" value="no"/>
<ADD_SYNTH_PARAMETERS>
<VOICE id="0">
<par_bool name="enabled" value="yes"/>
<OSCIL>
<par name="base_function" value="127"/>
</OSCIL>
</VOICE>
<VOICE id="1">
<par_bool name="enabled" value="no"/>
</VOICE>
</ADD_SYNTH_PARAMETERS>
</INSTRUMENT_KIT_ITEM>
<INSTRUMENT_KIT_ITEM id="1">
<par_bool name="enabled" value="no"/>
</INSTRUMENT_KIT_ITEM>
</INSTRUMENT_KIT>
<INSTRUMENT_EFFECTS>
<INSTRUMENT_EFFECT id="0">
<EFFECT>
<par name="type" value="2"/>
<par name="preset" value="0"/>
</EFFECT>
<par name="route" value="0"/>
</INSTRUMENT_EFFECT>
</INSTRUMENT_EFFECTS>
</INSTRUMENT>
</ZynAddSubFX-data>
"#;

    fn gz(text: &str) -> Vec<u8> {
        use std::io::Write;
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(text.as_bytes()).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn round_trip_keeps_every_element_and_value() {
        for bytes in [SAMPLE.as_bytes().to_vec(), gz(SAMPLE)] {
            let json = parse_xiz(&bytes).unwrap();
            // The JSON survives a serialise/parse cycle unchanged (no lossy number or key handling).
            let text = serde_json::to_string(&json).unwrap();
            let back: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(back, json);
            // Element for element, the JSON tree matches the XML: tags, ids, names, values, attributes, text.
            let xml_lines = flatten_xml(SAMPLE).unwrap();
            let json_lines = flatten_json(&json);
            assert_eq!(json_lines, xml_lines);
        }
    }

    #[test]
    fn keeps_exact_strings_and_ids() {
        let json = parse_xiz(SAMPLE.as_bytes()).unwrap();
        let info = child(child(json.get("root").unwrap(), "INSTRUMENT").unwrap(), "INFO").unwrap();
        assert_eq!(string_leaf(info, "name").unwrap(), "Test & 1");
        assert_eq!(string_leaf(info, "comments").unwrap(), "line one,\nline two\n");
        let items = children(child(child(json.get("root").unwrap(), "INSTRUMENT").unwrap(), "INSTRUMENT_KIT").unwrap(), "INSTRUMENT_KIT_ITEM");
        assert_eq!(items[0].get("id").unwrap(), "0");
    }

    #[test]
    fn summary_reads_engines_voices_and_effects() {
        let json = parse_xiz(SAMPLE.as_bytes()).unwrap();
        let s = summarize(&json).unwrap();
        assert_eq!(s.name, "Test & 1");
        assert_eq!(s.author, "Someone");
        assert_eq!(s.kit_items_total, 2);
        assert_eq!(s.kit_items_enabled(), 1);
        assert_eq!(s.engines_used(), vec!["ADD"]);
        assert_eq!(s.add_voices_enabled(), 1);
        assert_eq!(s.effects, vec!["Echo"]);
    }

    #[test]
    fn rejects_other_roots_and_garbage() {
        assert!(matches!(parse_xiz(b"<Other/>"), Err(XizError::Root(_))));
        assert!(matches!(parse_xiz(&[0x1f, 0x8b, 0x00]), Err(XizError::Gzip(_))));
        assert!(matches!(parse_xiz(b"<ZynAddSubFX-data>"), Err(XizError::Xml(_))));
    }
}
