use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub category: u8,
    pub count: u64,
    pub aliases: Vec<String>,
    pub alias_keys: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagStyle {
    Spaces,
    Underscores,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub tag: Tag,
    pub alias: Option<String>,
    pub start: usize,
    pub length: usize,
    pub used: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagToken {
    pub start: usize,
    pub end: usize,
    pub query: String,
}

pub const MIN_QUERY: usize = 2;

pub fn category_name(category: u8) -> &'static str {
    match category {
        1 => "artist",
        3 => "copyright",
        4 => "character",
        5 => "meta",
        _ => "general",
    }
}

pub fn search_key(text: &str) -> String {
    let stripped: String = text.to_lowercase().chars().filter(|c| *c != '\\').collect();
    let trimmed = stripped.trim();
    let mut out = String::with_capacity(trimmed.len());
    let mut in_sep = false;
    for ch in trimmed.chars() {
        if ch.is_whitespace() || ch == '_' {
            if !in_sep {
                out.push('_');
                in_sep = true;
            }
        } else {
            out.push(ch);
            in_sep = false;
        }
    }
    out
}

fn split_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '"' && chars.peek() == Some(&'"') {
                field.push('"');
                chars.next();
            } else if ch == '"' {
                quoted = false;
            } else {
                field.push(ch);
            }
        } else if ch == '"' {
            quoted = true;
        } else if ch == ',' {
            fields.push(std::mem::take(&mut field));
        } else {
            field.push(ch);
        }
    }
    fields.push(field);
    fields
}

pub fn parse_tag_csv(text: &str) -> Vec<Tag> {
    let mut tags = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let cols = split_csv_line(line);
        let Some(name) = cols.first().filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(count) = cols.get(2).and_then(|s| s.parse::<u64>().ok()) else {
            continue;
        };
        let category = cols
            .get(1)
            .and_then(|s| s.parse::<u8>().ok())
            .unwrap_or(0);
        let aliases: Vec<String> = cols
            .get(3)
            .map(|raw| {
                raw.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let alias_keys = aliases.iter().map(|a| search_key(a)).collect();
        tags.push(Tag {
            name: name.clone(),
            category,
            count,
            aliases,
            alias_keys,
        });
    }
    tags.sort_by(|a, b| b.count.cmp(&a.count));
    tags
}

pub fn search_tags(tags: &[Tag], query: &str, limit: usize, used: &HashSet<String>) -> Vec<Suggestion> {
    let key = search_key(query);
    if key.chars().filter(|c| *c != '_').count() < MIN_QUERY {
        return Vec::new();
    }
    let needle = if query.chars().last().is_some_and(char::is_whitespace) && !key.ends_with('_') {
        format!("{key}_")
    } else {
        key.clone()
    };
    let word_needle = format!("_{needle}");
    let mut groups: [Vec<Suggestion>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for tag in tags {
        let mut group: Option<usize> = None;
        let mut alias: Option<String> = None;
        let mut start = 0usize;
        if tag.name.starts_with(&needle) {
            group = Some(0);
        } else if let Some(pos) = tag.name.find(&word_needle) {
            group = Some(1);
            start = pos + 1;
        } else if let Some(idx) = tag.alias_keys.iter().position(|item| item.starts_with(&needle)) {
            group = Some(2);
            alias = Some(tag.aliases[idx].clone());
        } else if needle.chars().count() >= 3 {
            if let Some(pos) = tag.name.find(&needle) {
                group = Some(3);
                start = pos;
            }
        }
        let Some(g) = group else {
            continue;
        };
        if groups[g].len() >= limit {
            continue;
        }
        groups[g].push(Suggestion {
            tag: tag.clone(),
            alias,
            start,
            length: key.len(),
            used: used.contains(&tag.name),
        });
        if g == 0 && groups[0].len() >= limit {
            break;
        }
    }
    groups
        .into_iter()
        .flatten()
        .take(limit)
        .collect()
}

fn is_separator(bytes: &[u8], index: usize) -> bool {
    let ch = bytes[index];
    if matches!(ch, b',' | b'\n' | b'|') {
        return true;
    }
    if matches!(ch, b'(' | b')') {
        return index == 0 || bytes[index - 1] != b'\\';
    }
    false
}

pub fn token_at(text: &str, caret_byte: usize) -> Option<TagToken> {
    let caret = caret_byte.min(text.len());
    if !text.is_char_boundary(caret) {
        return None;
    }
    let bytes = text.as_bytes();
    let mut start = caret;
    while start > 0 {
        let prev = text[..start].char_indices().next_back()?.0;
        if prev < bytes.len() && is_separator(bytes, prev) && text.as_bytes()[prev].is_ascii() {
            break;
        }
        start = prev;
    }
    while start < caret {
        let ch = text[start..].chars().next()?;
        if ch.is_whitespace() {
            start += ch.len_utf8();
        } else {
            break;
        }
    }
    let mut end = caret;
    while end < text.len() {
        let ch = text[end..].chars().next()?;
        if ch.is_whitespace() || ch == ':' || (ch.is_ascii() && is_separator(bytes, end)) {
            break;
        }
        end += ch.len_utf8();
    }
    let query = &text[start..caret];
    if query.trim_start().starts_with('<') || query.trim().is_empty() {
        return None;
    }
    Some(TagToken {
        start,
        end,
        query: query.to_string(),
    })
}

pub fn used_tags(text: &str) -> HashSet<String> {
    let mut names = HashSet::new();
    for part in text.split([',', '\n', '|']) {
        let mut bare = String::with_capacity(part.len());
        let chars: Vec<char> = part.chars().collect();
        for (idx, &ch) in chars.iter().enumerate() {
            if matches!(ch, '(' | ')') && (idx == 0 || chars[idx - 1] != '\\') {
                continue;
            }
            bare.push(ch);
        }
        let trimmed = bare.trim_end();
        let without_weight = if let Some(colon) = trimmed.rfind(':') {
            let weight = &trimmed[colon + 1..];
            if !weight.is_empty() && weight.parse::<f64>().is_ok() {
                &trimmed[..colon]
            } else {
                trimmed
            }
        } else {
            trimmed
        };
        let unescaped = without_weight.replace("\\(", "(").replace("\\)", ")");
        let key = search_key(&unescaped);
        if !key.is_empty() {
            names.insert(key);
        }
    }
    names
}

pub fn tag_label(name: &str, style: TagStyle) -> String {
    if style == TagStyle::Spaces && name.chars().count() > 3 {
        name.replace('_', " ")
    } else {
        name.to_string()
    }
}

pub fn insert_tag(text: &str, token: &TagToken, name: &str, style: TagStyle) -> (String, usize) {
    let mut label = String::new();
    for ch in tag_label(name, style).chars() {
        if matches!(ch, '(' | ')') {
            label.push('\\');
        }
        label.push(ch);
    }
    let mut after = &text[token.end..];
    let separator = if after.is_empty() {
        ", "
    } else if after.starts_with('\n') {
        ","
    } else if after.starts_with([' ', '\t']) {
        ", "
    } else {
        ""
    };
    if separator == ", " {
        after = after.trim_start_matches([' ', '\t']);
    }
    let existing = if let Some(rest) = after.strip_prefix(',') {
        if rest.starts_with([' ', '\t']) {
            2
        } else {
            1
        }
    } else {
        0
    };
    let mut out = String::with_capacity(token.start + label.len() + separator.len() + after.len());
    out.push_str(&text[..token.start]);
    out.push_str(&label);
    out.push_str(separator);
    out.push_str(after);
    let caret = token.start + label.len() + separator.len() + existing;
    (out, caret)
}

pub fn format_count(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 10_000 {
        format!("{}k", (count as f64 / 1_000.0).round() as u64)
    } else if count >= 1_000 {
        format!("{:.1}k", count as f64 / 1_000.0)
    } else {
        count.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ranks_and_inserts_danbooru_tags() {
        let csv = "tag,category,count,alias\n1girl,0,5200000,\"girl,solo_female\"\nhakurei_reimu,4,140000,\"reimu\"\nlong_hair,0,3800000,\"\"\n";
        let tags = parse_tag_csv(csv);
        assert_eq!(tags.len(), 3);
        assert_eq!(tags[0].name, "1girl");

        let used = used_tags("1girl, (long hair:1.2)");
        assert!(used.contains("1girl"));
        assert!(used.contains("long_hair"));

        let hits = search_tags(&tags, "reim", 5, &used);
        assert_eq!(hits[0].tag.name, "hakurei_reimu");

        let prompt = "1girl, lon";
        let tok = token_at(prompt, prompt.len()).unwrap();
        let (next, caret) = insert_tag(prompt, &tok, "long_hair", TagStyle::Spaces);
        assert_eq!(next, "1girl, long hair, ");
        assert_eq!(caret, next.len());
    }
}
