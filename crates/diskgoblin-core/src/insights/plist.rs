//! Conservative XML 1.0 plist subset for optional simulator metadata.
//! No DTD/entity expansion, external resources, or binary plist interpretation.
use super::ClassificationContext;
use std::path::Path;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DeviceMetadata {
    pub name: Option<String>,
    pub device_type: Option<String>,
    pub runtime: Option<String>,
    pub last_booted_at: Option<String>,
    pub udid: Option<String>,
}

pub fn read_device_plist(ctx: &ClassificationContext, plist_path: &Path) -> Option<DeviceMetadata> {
    let bytes = ctx.read_bounded_metadata_file(plist_path, 64 * 1024).ok()?;
    parse(std::str::from_utf8(&bytes).ok()?)
}

fn xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}
fn decode(text: &str) -> Option<String> {
    if text.contains('<') || text.contains("]]>") || !text.chars().all(xml_char) {
        return None;
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some((prefix, entity)) = rest.split_once('&') {
        out.push_str(prefix);
        let (entity, suffix) = entity.split_once(';')?;
        out.push(match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => return None,
        });
        rest = suffix;
    }
    out.push_str(rest);
    Some(out)
}

struct Reader<'a>(&'a str);
impl<'a> Reader<'a> {
    fn space(&mut self) -> Option<()> {
        loop {
            self.0 = self.0.trim_start_matches([' ', '\t', '\r', '\n']);
            if let Some(rest) = self.0.strip_prefix("<!--") {
                let (comment, tail) = rest.split_once("-->")?;
                if comment.contains("--") || comment.ends_with('-') {
                    return None;
                }
                self.0 = tail;
            } else {
                return Some(());
            }
        }
    }
    fn take(&mut self, text: &str) -> Option<()> {
        self.space()?;
        self.0 = self.0.strip_prefix(text)?;
        Some(())
    }
    fn opening(&mut self) -> Option<(&'a str, bool)> {
        self.space()?;
        let (tag, rest) = self.0.strip_prefix('<')?.split_once('>')?;
        let empty = tag.ends_with('/');
        let tag = tag.strip_suffix('/').unwrap_or(tag).trim_end();
        if ![
            "dict", "array", "string", "date", "key", "integer", "real", "data", "true", "false",
        ]
        .contains(&tag)
        {
            return None;
        }
        self.0 = rest;
        Some((tag, empty))
    }
    fn text(&mut self, tag: &str, empty: bool) -> Option<String> {
        if empty {
            return Some(String::new());
        }
        let (text, tail) = self.0.split_once('<')?;
        let decoded = decode(text)?;
        self.0 = tail.strip_prefix(&format!("/{tag}>"))?;
        Some(decoded)
    }
    // Both input bytes and nesting are bounded; deeply nested metadata is unknown.
    fn value(&mut self, depth: usize) -> Option<Option<String>> {
        if depth > 32 {
            return None;
        }
        let (tag, empty) = self.opening()?;
        match tag {
            "dict" => {
                self.dict(depth + 1, empty, None)?;
                Some(None)
            }
            "array" => {
                if !empty {
                    loop {
                        self.space()?;
                        if self.0.starts_with("</array>") {
                            self.take("</array>")?;
                            break;
                        }
                        self.value(depth + 1)?;
                    }
                }
                Some(None)
            }
            "key" => None,
            _ => {
                let text = self.text(tag, empty)?;
                if matches!(tag, "true" | "false") && !text.is_empty() {
                    return None;
                }
                Some(matches!(tag, "string" | "date").then_some(text))
            }
        }
    }
    fn dict(
        &mut self,
        depth: usize,
        empty: bool,
        mut metadata: Option<&mut DeviceMetadata>,
    ) -> Option<()> {
        if empty {
            return Some(());
        }
        let mut keys = std::collections::HashSet::new();
        loop {
            self.space()?;
            if self.0.starts_with("</dict>") {
                return self.take("</dict>");
            }
            let (tag, empty) = self.opening()?;
            if tag != "key" {
                return None;
            }
            let key = self.text(tag, empty)?;
            if !keys.insert(key.clone()) {
                return None;
            }
            let value = self.value(depth)?;
            if let Some(m) = metadata.as_deref_mut() {
                let field = match key.as_str() {
                    "name" => &mut m.name,
                    "deviceType" => &mut m.device_type,
                    "runtime" => &mut m.runtime,
                    "lastBootedAt" => &mut m.last_booted_at,
                    "UDID" => &mut m.udid,
                    _ => continue,
                };
                *field = value.filter(|v| !v.trim().is_empty());
            }
        }
    }
}
fn parse(xml: &str) -> Option<DeviceMetadata> {
    if xml.len() > 64 * 1024 || !xml.chars().all(xml_char) {
        return None;
    }
    let mut r = Reader(xml.trim_start_matches('\u{feff}'));
    r.space()?;
    if r.0.starts_with("<?xml ") {
        let (declaration, tail) = r.0.split_once("?>")?;
        // Only the standard XML 1.0 UTF-8 declarations used by device.plist.
        if !matches!(
            declaration,
            "<?xml version=\"1.0\""
                | "<?xml version=\"1.0\" encoding=\"UTF-8\""
                | "<?xml version='1.0'"
                | "<?xml version='1.0' encoding='UTF-8'"
        ) {
            return None;
        }
        r.0 = tail;
    }
    r.space()?;
    if r.0.starts_with("<!DOCTYPE") {
        // Recognize Apple's declaration as inert text, never load its URL.
        r.take("<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">")?;
    }
    r.space()?;
    if r.0.starts_with("<plist>") {
        r.take("<plist>")?;
    } else {
        r.take("<plist version=\"1.0\">")?;
    }
    let (tag, empty) = r.opening()?;
    if tag != "dict" {
        return None;
    }
    let mut metadata = DeviceMetadata::default();
    r.dict(0, empty, Some(&mut metadata))?;
    r.take("</plist>")?;
    r.space()?;
    r.0.is_empty().then_some(metadata)
}
