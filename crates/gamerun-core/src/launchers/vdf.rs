use std::ops::Range;

use crate::error::{GamerunError, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VdfValue {
    Str {
        value: String,
        /// Byte span in the original source covering the entire value token (including quotes if quoted).
        raw_span: Range<usize>,
    },
    Obj(VdfObject),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VdfEntry {
    pub key: String,
    pub key_span: Range<usize>,
    pub value: VdfValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VdfObject {
    pub entries: Vec<VdfEntry>,
    /// Byte index of the opening `{` (or 0 for synthetic root).
    pub open_brace: usize,
    /// Byte index of the closing `}` (or input length for synthetic root).
    pub close_brace: usize,
}

impl VdfObject {
    pub fn get_ci(&self, key: &str) -> Option<&VdfEntry> {
        self.entries
            .iter()
            .find(|e| e.key.eq_ignore_ascii_case(key))
    }

    pub fn get_str_ci(&self, key: &str) -> Option<&str> {
        match &self.get_ci(key)?.value {
            VdfValue::Str { value, .. } => Some(value.as_str()),
            VdfValue::Obj(_) => None,
        }
    }

    pub fn get_obj_ci(&self, key: &str) -> Option<&VdfObject> {
        match &self.get_ci(key)?.value {
            VdfValue::Obj(obj) => Some(obj),
            VdfValue::Str { .. } => None,
        }
    }

    pub fn get_path_obj_ci(&self, path: &[&str]) -> Option<&VdfObject> {
        let mut cur = self;
        for seg in path {
            cur = cur.get_obj_ci(seg)?;
        }
        Some(cur)
    }
}

#[derive(Debug, Clone)]
enum TokenKind {
    Str(String),
    LBrace,
    RBrace,
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    span: Range<usize>,
}

fn tokenize(input: &str) -> Result<Vec<Token>> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut tokens = Vec::new();

    // Skip UTF-8 BOM if present.
    if input.starts_with('\u{feff}') {
        i = 3;
    }

    while i < len {
        let b = bytes[i];
        // Whitespace
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Line comment `// ...`
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'{' {
            tokens.push(Token {
                kind: TokenKind::LBrace,
                span: i..i + 1,
            });
            i += 1;
            continue;
        }
        if b == b'}' {
            tokens.push(Token {
                kind: TokenKind::RBrace,
                span: i..i + 1,
            });
            i += 1;
            continue;
        }
        if b == b'"' {
            let start = i;
            i += 1;
            let mut val = String::new();
            let mut closed = false;
            while i < len {
                let ch = input[i..].chars().next().unwrap();
                let ch_len = ch.len_utf8();
                if ch == '"' {
                    i += 1;
                    closed = true;
                    break;
                }
                if ch == '\\' && i + 1 < len {
                    let next_ch = input[i + 1..].chars().next().unwrap();
                    let next_len = next_ch.len_utf8();
                    match next_ch {
                        '"' => val.push('"'),
                        '\\' => val.push('\\'),
                        'n' => val.push('\n'),
                        't' => val.push('\t'),
                        'r' => val.push('\r'),
                        other => {
                            val.push('\\');
                            val.push(other);
                        }
                    }
                    i += 1 + next_len;
                    continue;
                }
                val.push(ch);
                i += ch_len;
            }
            if !closed {
                return Err(GamerunError::VdfParse(format!(
                    "Unterminated string literal starting at byte {start}"
                )));
            }
            tokens.push(Token {
                kind: TokenKind::Str(val),
                span: start..i,
            });
            continue;
        }

        // Unquoted token (rare, e.g., conditional tags like [$WIN32] or bare identifiers)
        let start = i;
        while i < len
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'{'
            && bytes[i] != b'}'
            && bytes[i] != b'"'
        {
            i += 1;
        }
        let s = input[start..i].to_string();
        tokens.push(Token {
            kind: TokenKind::Str(s),
            span: start..i,
        });
    }

    Ok(tokens)
}

pub fn parse_vdf(input: &str) -> Result<VdfObject> {
    let tokens = tokenize(input)?;
    let mut pos = 0;
    let entries = parse_entries(&tokens, &mut pos, false)?;
    Ok(VdfObject {
        entries,
        open_brace: 0,
        close_brace: input.len(),
    })
}

fn parse_entries(tokens: &[Token], pos: &mut usize, expect_rbrace: bool) -> Result<Vec<VdfEntry>> {
    let mut entries = Vec::new();
    while *pos < tokens.len() {
        match &tokens[*pos].kind {
            TokenKind::RBrace => {
                if expect_rbrace {
                    return Ok(entries);
                }
                return Err(GamerunError::VdfParse(format!(
                    "Unexpected '}}' at byte {}",
                    tokens[*pos].span.start
                )));
            }
            TokenKind::Str(key) => {
                let key = key.clone();
                let key_span = tokens[*pos].span.clone();
                *pos += 1;
                if *pos >= tokens.len() {
                    return Err(GamerunError::VdfParse(format!(
                        "Unexpected EOF after key '{key}'"
                    )));
                }
                let value = match &tokens[*pos].kind {
                    TokenKind::Str(s) => {
                        let v = VdfValue::Str {
                            value: s.clone(),
                            raw_span: tokens[*pos].span.clone(),
                        };
                        *pos += 1;
                        // Skip optional Valve conditional tag like `[$WIN32]` after a string value.
                        if *pos < tokens.len()
                            && let TokenKind::Str(cond) = &tokens[*pos].kind
                            && cond.starts_with('[')
                            && cond.ends_with(']')
                        {
                            *pos += 1;
                        }
                        v
                    }
                    TokenKind::LBrace => {
                        let open_brace = tokens[*pos].span.start;
                        *pos += 1;
                        let sub_entries = parse_entries(tokens, pos, true)?;
                        if *pos >= tokens.len() {
                            return Err(GamerunError::VdfParse(format!(
                                "Unterminated object for key '{key}'"
                            )));
                        }
                        let close_brace = tokens[*pos].span.start;
                        *pos += 1; // consume '}'
                        VdfValue::Obj(VdfObject {
                            entries: sub_entries,
                            open_brace,
                            close_brace,
                        })
                    }
                    TokenKind::RBrace => {
                        return Err(GamerunError::VdfParse(format!(
                            "Unexpected '}}' after key '{key}'"
                        )));
                    }
                };
                entries.push(VdfEntry {
                    key,
                    key_span,
                    value,
                });
            }
            TokenKind::LBrace => {
                return Err(GamerunError::VdfParse(format!(
                    "Unexpected '{{' at byte {}",
                    tokens[*pos].span.start
                )));
            }
        }
    }

    if expect_rbrace {
        return Err(GamerunError::VdfParse(
            "Unexpected EOF while expecting '}'".to_string(),
        ));
    }

    Ok(entries)
}

pub fn escape_vdf_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

/// Surgically patches `LaunchOptions` for one or more Steam app IDs inside `localconfig.vdf`
/// without altering unrelated keys, comments, ordering, or formatting.
pub fn patch_localconfig_launch_options(
    vdf_text: &str,
    updates: &[(String, String)],
) -> Result<String> {
    let mut current = vdf_text.to_string();
    let newline = if current.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };

    for (app_id, launch_options) in updates {
        let root = parse_vdf(&current)?;
        let apps_obj = find_steam_apps_obj(&root).ok_or_else(|| {
            GamerunError::VdfParse(
                "Could not locate UserLocalConfigStore -> Software -> Valve -> Steam -> apps in localconfig.vdf"
                    .to_string(),
            )
        })?;

        let escaped = escape_vdf_string(launch_options);
        if let Some(app_obj) = apps_obj.get_obj_ci(app_id) {
            if let Some(lo_entry) = app_obj.get_ci("LaunchOptions") {
                match &lo_entry.value {
                    VdfValue::Str { raw_span, .. } => {
                        let replacement = format!("\"{escaped}\"");
                        current.replace_range(raw_span.clone(), &replacement);
                    }
                    VdfValue::Obj(_) => {
                        return Err(GamerunError::VdfParse(format!(
                            "LaunchOptions for app {app_id} is an object, expected string"
                        )));
                    }
                }
            } else {
                // Insert LaunchOptions right before the closing brace of the app object.
                let indent = detect_line_indent(&current, app_obj.close_brace);
                let child_indent = format!("{indent}\t");
                let insert_pos = line_start_of(&current, app_obj.close_brace);
                let line = format!("{child_indent}\"LaunchOptions\"\t\t\"{escaped}\"{newline}");
                current.insert_str(insert_pos, &line);
            }
        } else {
            // Insert a new app block right before the closing brace of `apps`.
            let apps_indent = detect_line_indent(&current, apps_obj.close_brace);
            let app_indent = format!("{apps_indent}\t");
            let child_indent = format!("{app_indent}\t");
            let insert_pos = line_start_of(&current, apps_obj.close_brace);
            let block = format!(
                "{app_indent}\"{app_id}\"{newline}{app_indent}{{{newline}{child_indent}\"LaunchOptions\"\t\t\"{escaped}\"{newline}{app_indent}}}{newline}"
            );
            current.insert_str(insert_pos, &block);
        }
    }

    // Verify the patched VDF still parses cleanly.
    let _ = parse_vdf(&current)?;
    Ok(current)
}

pub fn find_steam_apps_obj(root: &VdfObject) -> Option<&VdfObject> {
    root.get_path_obj_ci(&["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"])
}

fn line_start_of(text: &str, byte_idx: usize) -> usize {
    match text[..byte_idx].rfind('\n') {
        Some(pos) => pos + 1,
        None => 0,
    }
}

fn detect_line_indent(text: &str, byte_idx: usize) -> String {
    let start = line_start_of(text, byte_idx);
    text[start..byte_idx]
        .chars()
        .take_while(|c| *c == '\t' || *c == ' ')
        .collect()
}
