use std::{borrow::Cow, ops::Range};

#[derive(Clone)]
pub(super) struct Entry {
    pub name: Cow<'static, str>,
    pub function: bool,
}

pub(super) struct Completion {
    pub range: Range<usize>,
    pub items: Vec<Entry>,
    pub selected: usize,
}

const FUNCTIONS: &[&str] = &[
    "action",
    "appx_install_location",
    "append_file",
    "click",
    "clipboard_get",
    "clipboard_set",
    "current_app",
    "current_title",
    "file_exists",
    "focus",
    "focus_window",
    "key",
    "launch",
    "mouse_move",
    "open_url",
    "read_file",
    "scroll",
    "text",
    "wait",
    "window_exists",
    "windows",
    "write_file",
    "regex.captures",
    "regex.find",
    "regex.is_match",
    "regex.replace",
    "discord.status",
    "discord.toggle_mute",
    "discord.toggle_deafen",
    "discord.set_mute",
    "discord.set_deafen",
    "discord.answer_call",
    "discord.disconnect_call",
    "komorebi.set_path",
    "komorebi.focus",
    "komorebi.move",
    "komorebi.cycle_focus",
    "komorebi.cycle_workspace",
    "komorebi.workspace",
    "komorebi.move_to_workspace",
    "komorebi.send_to_workspace",
    "komorebi.named_workspace",
    "komorebi.state",
    "komorebi.query",
    "komorebi.toggle_monocle",
    "komorebi.focus_monitor",
    "komorebi.stack",
    "komorebi.cycle_stack",
    "komorebi.unstack",
    "komorebi.promote",
    "komorebi.toggle_float",
    "komorebi.resize_axis",
    "komorebi.retile",
    "os.clock",
    "os.date",
    "os.difftime",
    "os.getenv",
    "os.time",
    "string.byte",
    "string.char",
    "string.find",
    "string.format",
    "string.gmatch",
    "string.gsub",
    "string.len",
    "string.lower",
    "string.match",
    "string.rep",
    "string.reverse",
    "string.sub",
    "string.upper",
    "table.concat",
    "table.insert",
    "table.move",
    "table.pack",
    "table.remove",
    "table.sort",
    "table.unpack",
    "math.abs",
    "math.ceil",
    "math.floor",
    "math.max",
    "math.min",
    "math.random",
    "math.sqrt",
    "utf8.char",
    "utf8.codes",
    "utf8.codepoint",
    "utf8.len",
    "assert",
    "ipairs",
    "next",
    "pairs",
    "select",
    "tonumber",
    "tostring",
    "type",
];
const WORDS: &[&str] = &[
    "and",
    "app",
    "brightness",
    "break",
    "count",
    "do",
    "else",
    "elseif",
    "end",
    "false",
    "for",
    "function",
    "if",
    "in",
    "local",
    "nil",
    "not",
    "or",
    "profile",
    "repeat",
    "return",
    "slot",
    "then",
    "true",
    "until",
    "while",
];

fn identifier(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn long_delimiter(bytes: &[u8], start: usize) -> Option<(usize, Vec<u8>)> {
    if bytes.get(start) != Some(&b'[') {
        return None;
    }
    let mut i = start + 1;
    while bytes.get(i) == Some(&b'=') {
        i += 1;
    }
    if bytes.get(i) != Some(&b'[') {
        return None;
    }
    let mut closing = vec![b']'];
    closing.extend_from_slice(&bytes[start + 1..i]);
    closing.push(b']');
    Some((i + 1, closing))
}

// Ignore comments and strings while collecting names before the caret.
fn identifiers(text: &str) -> (Vec<&str>, bool) {
    let bytes = text.as_bytes();
    let mut words = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 39 || bytes[i] == b'"' {
            let quote = bytes[i];
            i += 1;
            let mut closed = false;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(bytes.len());
                } else if bytes[i] == quote {
                    i += 1;
                    closed = true;
                    break;
                } else if bytes[i] == b'\n' {
                    break;
                } else {
                    i += 1;
                }
            }
            if !closed && i == bytes.len() {
                return (words, true);
            }
        } else if bytes[i..].starts_with(b"--") {
            i += 2;
            if let Some((body, closing)) = long_delimiter(bytes, i) {
                let Some(n) = bytes[body..]
                    .windows(closing.len())
                    .position(|w| w == closing)
                else {
                    return (words, true);
                };
                i = body + n + closing.len();
            } else if let Some(n) = bytes[i..].iter().position(|&b| b == b'\n') {
                i += n + 1;
            } else {
                return (words, true);
            }
        } else if let Some((body, closing)) = long_delimiter(bytes, i) {
            let Some(n) = bytes[body..]
                .windows(closing.len())
                .position(|w| w == closing)
            else {
                return (words, true);
            };
            i = body + n + closing.len();
        } else if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            words.push(&text[start..i]);
        } else {
            i += 1;
        }
    }
    (words, false)
}

pub(super) fn candidates(text: &str, caret: usize, force: bool) -> Option<Completion> {
    let start = text[..caret]
        .char_indices()
        .rev()
        .take_while(|(_, c)| identifier(*c) || *c == '.')
        .last()
        .map_or(caret, |(i, _)| i);
    let prefix = &text[start..caret];
    if (!force && prefix.len() < 2) || prefix.starts_with('.') || prefix.contains("..") {
        return None;
    }
    let (words, in_literal) = identifiers(&text[..caret]);
    if in_literal {
        return None;
    }
    let mut end = caret;
    while end < text.len() {
        let c = text.as_bytes()[end];
        if c.is_ascii_alphanumeric()
            || c == b'_'
            || (c == b'.'
                && text
                    .as_bytes()
                    .get(end + 1)
                    .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_'))
        {
            end += 1;
        } else {
            break;
        }
    }
    let mut items: Vec<_> = FUNCTIONS
        .iter()
        .map(|&name| Entry {
            name: Cow::Borrowed(name),
            function: true,
        })
        .chain(WORDS.iter().map(|&name| Entry {
            name: Cow::Borrowed(name),
            function: false,
        }))
        .filter(|entry| entry.name.starts_with(prefix))
        .collect();
    if !prefix.is_empty() && !prefix.contains('.') {
        for (i, word) in words.iter().enumerate() {
            if *word != "local" {
                continue;
            }
            let Some(&next) = words.get(i + 1) else {
                continue;
            };
            let function = next == "function";
            let name = if function {
                words.get(i + 2).copied()
            } else {
                Some(next)
            };
            if let Some(name) = name
                && name.starts_with(prefix)
            {
                items.push(Entry {
                    name: Cow::Owned(name.to_owned()),
                    function,
                });
            }
        }
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    items.dedup_by(|a, b| a.name == b.name);
    if items.is_empty() || (!force && items.len() == 1 && items[0].name == text[start..end]) {
        return None;
    }
    Some(Completion {
        range: start..end,
        items,
        selected: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "manual timing benchmark"]
    fn timing_completion_and_syntax() {
        use std::{hint::black_box, time::Instant};
        let source = format!("{}return regex", "local value = 1\n".repeat(950));
        let started = Instant::now();
        for _ in 0..100 {
            black_box(candidates(black_box(&source), source.len(), false));
        }
        let completion = started.elapsed();
        let started = Instant::now();
        for _ in 0..100 {
            let _ = black_box(dock::script::check(black_box(&source)));
        }
        eprintln!(
            "100 completions: {completion:?}; 100 Lua checks: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn completes_members_and_replaces_suffix() {
        let c = candidates("日本 regex.is_matched()", "日本 regex.is_ma".len(), false).unwrap();
        assert_eq!(&"日本 regex.is_matched()"[c.range], "regex.is_matched");
        assert_eq!(c.items[0].name, "regex.is_match");
    }

    #[test]
    fn handles_empty_unknown_and_exact_prefixes() {
        assert!(candidates("", 0, false).is_none());
        assert!(candidates("", 0, true).is_some());
        assert!(candidates("unknown", 7, true).is_none());
        assert!(candidates("wait", 4, false).is_none());
        assert!(candidates("regex.", 6, false).unwrap().items.len() >= 4);
    }

    #[test]
    fn ignores_literals_and_completes_locals() {
        for s in ["-- key", "text('key", "--[=[ key", "local s = [[key"] {
            assert!(candidates(s, s.len(), true).is_none(), "{s}");
        }
        let s = "local function myrun() end\nmyr";
        assert_eq!(
            candidates(s, s.len(), false).unwrap().items[0].name,
            "myrun"
        );
    }
}
