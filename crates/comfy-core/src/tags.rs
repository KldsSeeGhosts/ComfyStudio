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
    /// Start of the tag being typed, after any separator and leading whitespace.
    pub start: usize,
    /// The caret. `query` is `text[start..caret]`.
    pub caret: usize,
    /// End of the word the caret sits in: the next whitespace, separator or colon.
    /// `insert_tag` replaces up to here only when the chosen tag holds that whole word.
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
    let trimmed = text.trim_matches(|c: char| c == '\\' || c.is_whitespace());
    let mut out = String::with_capacity(trimmed.len());
    let mut in_sep = false;
    if trimmed.is_ascii() {
        for &b in trimmed.as_bytes() {
            if b == b'\\' {
                continue;
            }
            if b.is_ascii_whitespace() || b == b'_' {
                if !in_sep {
                    out.push('_');
                    in_sep = true;
                }
            } else {
                out.push(b.to_ascii_lowercase() as char);
                in_sep = false;
            }
        }
        return out;
    }
    for raw in trimmed.chars() {
        if raw == '\\' {
            continue;
        }
        for ch in raw.to_lowercase() {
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
        let (name, category, count, aliases_raw): (String, u8, u64, Option<String>) =
            if !line.contains('"') {
                let mut cols = line.split(',');
                let Some(name) = cols.next().filter(|s| !s.is_empty()) else {
                    continue;
                };
                let category = cols
                    .next()
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(0);
                let Some(count) = cols.next().and_then(|s| s.parse::<u64>().ok()) else {
                    continue;
                };
                let aliases_raw = cols.next().map(ToOwned::to_owned);
                (name.to_owned(), category, count, aliases_raw)
            } else {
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
                (name.clone(), category, count, cols.get(3).cloned())
            };
        let aliases: Vec<String> = aliases_raw
            .as_deref()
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
            name,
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
    if limit == 0 {
        return Vec::new();
    }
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
    let substring = needle.chars().take(3).count() >= 3;
    let mut groups: [Vec<Suggestion>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for tag in tags {
        let need1 = limit.saturating_sub(groups[0].len());
        let need2 = need1.saturating_sub(groups[1].len());
        let need3 = need2.saturating_sub(groups[2].len());
        let mut group: Option<usize> = None;
        let mut alias = None;
        let mut start = 0usize;
        if tag.name.starts_with(&needle) {
            group = Some(0);
        } else if groups[1].len() < need1 {
            if let Some(pos) = tag.name.find(&word_needle) {
                group = Some(1);
                start = pos + 1;
            } else if groups[2].len() < need2
                && let Some(idx) = tag.alias_keys.iter().position(|item| item.starts_with(&needle))
            {
                group = Some(2);
                alias = Some(&tag.aliases[idx]);
            } else if substring
                && groups[3].len() < need3
                && let Some(pos) = tag.name.find(&needle)
            {
                group = Some(3);
                start = pos;
            }
        } else if groups[2].len() < need2 {
            if let Some(idx) = tag.alias_keys.iter().position(|item| item.starts_with(&needle)) {
                group = Some(2);
                alias = Some(&tag.aliases[idx]);
            } else if substring
                && groups[3].len() < need3
                && let Some(pos) = tag.name.find(&needle)
            {
                group = Some(3);
                start = pos;
            }
        } else if substring
            && groups[3].len() < need3
            && let Some(pos) = tag.name.find(&needle)
        {
            group = Some(3);
            start = pos;
        }
        let Some(g) = group else {
            continue;
        };
        groups[g].push(Suggestion {
            tag: tag.clone(),
            alias: alias.cloned(),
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
        caret,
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

/// True when `name` starts with `typed` or has a word that does, so replacing `typed`
/// through the end of the caret's word loses nothing the user wrote.
fn tag_holds_word(name: &str, typed: &str) -> bool {
    let tag = search_key(name);
    let key = search_key(typed);
    !key.is_empty() && (tag.starts_with(&key) || tag.contains(&format!("_{key}")))
}

/// Replaces the typed part of the tag with `name` and returns the new text and caret.
///
/// Only `text[token.start..token.caret]` is replaced, plus the rest of the word after the
/// caret when the tag holds that whole word (`lo|ng` becomes `long hair`, but `hat|smile`
/// keeps `smile`). Nothing after whitespace or a separator is ever removed. Weights and
/// closing parentheses stay attached; anything else that follows gets a `, ` separator.
/// Mirrors `TagIndex.insert` in the iPhone app.
pub fn insert_tag(text: &str, token: &TagToken, name: &str, style: TagStyle) -> (String, usize) {
    let mut label = String::new();
    for ch in tag_label(name, style).chars() {
        if matches!(ch, '(' | ')') {
            label.push('\\');
        }
        label.push(ch);
    }
    let caret = token.caret.clamp(token.start, text.len());
    let word_end = token.end.clamp(caret, text.len());
    let replace_end = if word_end > caret && tag_holds_word(name, &text[token.start..word_end]) {
        word_end
    } else {
        caret
    };
    let after = &text[replace_end..];
    let rest = after.trim_start_matches([' ', '\t']);
    let (separator, after) = if rest.is_empty() {
        (", ", rest)
    } else if rest.starts_with(',') {
        ("", rest)
    } else if rest.starts_with(['\n', '\r']) {
        (",", rest)
    } else if rest.starts_with([':', ')', '|']) {
        // A weight, a closing parenthesis or a pipe stays attached, spacing untouched.
        ("", after)
    } else {
        (", ", rest)
    };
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

/// Adjusts the `(tag:weight)` wrapper of the tag under `cursor_byte` by `delta`
/// (typically ±0.1). Returns the new text and the byte offset the caret should keep.
/// A weight of exactly 1.0 unwraps back to the bare tag, and weights clamp to 0.1..=2.0.
/// Bare tokens wrap as `(tag:1.1)` or `(tag:0.9)`. Safe on any UTF-8 boundary.
pub fn adjust_prompt_weight(text: &str, cursor_byte: usize, delta: f32) -> (String, usize) {
    let caret = cursor_byte.min(text.len());
    if !text.is_char_boundary(caret) || text.is_empty() {
        return (text.to_string(), caret);
    }

    // Find the comma/newline/pipe-delimited region around the caret. Parentheses do
    // not split here: the weighted group `(blue hair:1.2)` is one region.
    let bytes = text.as_bytes();
    let region_sep = |b: u8| matches!(b, b',' | b'\n' | b'|');
    // Walk left/right while tracking unescaped parenthesis depth so commas inside a
    // weighted group like `(red, blue:1.2)` keep the whole group together.
    let is_escaped = |pos: usize| -> bool {
        let mut bs = 0usize;
        let mut k = pos;
        while k > 0 && bytes[k - 1] == b'\\' {
            bs += 1;
            k -= 1;
        }
        bs % 2 == 1
    };
    let mut start = 0usize;
    let mut depth = 0i32;
    let mut i = 0usize;
    while i < caret {
        let Some(ch) = text[i..].chars().next() else {
            break;
        };
        let len = ch.len_utf8();
        if ch == '(' && !is_escaped(i) {
            depth += 1;
        } else if ch == ')' && !is_escaped(i) {
            depth = (depth - 1).max(0);
        } else if depth == 0 && ch.is_ascii() && region_sep(bytes[i]) {
            start = i + len;
        }
        i += len;
    }
    let mut end = caret;
    let mut end_depth = depth;
    while end < text.len() {
        let Some(ch) = text[end..].chars().next() else {
            break;
        };
        let len = ch.len_utf8();
        if ch == '(' && !is_escaped(end) {
            end_depth += 1;
        } else if ch == ')' && !is_escaped(end) {
            end_depth = (end_depth - 1).max(0);
        } else if end_depth == 0 && ch.is_ascii() && region_sep(bytes[end]) {
            break;
        }
        end += len;
    }

    let region = &text[start..end];
    let leading_ws = region.len() - region.trim_start().len();
    let trailing_ws = region.len() - region.trim_end().len();
    let inner_start = start + leading_ws;
    let inner_end = end - trailing_ws;
    if inner_start >= inner_end {
        return (text.to_string(), caret);
    }
    let inner = &text[inner_start..inner_end];

    // Parse `(phrase:weight)` or `(phrase)`. Unescaped parentheses only.
    let (phrase, weight) = parse_weighted(inner).unwrap_or((inner, 1.0_f32));

    let next = ((weight + delta) * 10.0).round() / 10.0;
    let next = next.clamp(0.1, 2.0);
    let replacement = if (next - 1.0).abs() < f32::EPSILON {
        phrase.to_string()
    } else {
        format!("({phrase}:{next:.1})")
    };

    let mut out = String::with_capacity(text.len() + 8);
    out.push_str(&text[..inner_start]);
    out.push_str(&replacement);
    out.push_str(&text[inner_end..]);
    // Keep the caret over the same tag: land it at the end of the replaced region.
    let new_caret = inner_start + replacement.len();
    (out, new_caret)
}

/// Parses `(phrase:weight)` or `(phrase)` with unescaped parens. A bare
/// parenthesized group gets weight 1.0 so it adjusts like any other tag.
fn parse_weighted(inner: &str) -> Option<(&str, f32)> {
    let stripped = inner.strip_prefix('(')?;
    if !stripped.ends_with(')') || inner.ends_with("\\)") {
        return None;
    }
    let body = &stripped[..stripped.len() - 1];
    if let Some(colon) = body.rfind(':') {
        let weight_str = &body[colon + 1..];
        if let Ok(w) = weight_str.parse::<f32>() {
            if !body[..colon].is_empty() {
                return Some((&body[..colon], w));
            }
        }
    }
    if !body.is_empty() {
        return Some((body, 1.0));
    }
    None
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

    /// The same table runs in the iPhone app's `TagCompletionTests`.
    #[test]
    fn shared_tag_completion_cases() {
        const MARK: char = '\u{2038}';
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../testdata/tag_completion_cases.json")).unwrap();
        let tags = parse_tag_csv(fixture["tags"].as_str().unwrap());
        let mut failures = Vec::new();
        for case in fixture["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let marked = case["text"].as_str().unwrap();
            let caret = marked.find(MARK).unwrap();
            let text = marked.replace(MARK, "");
            let pick = case["pick"].as_str().unwrap();
            let style = match case["style"].as_str() {
                Some("underscores") => TagStyle::Underscores,
                _ => TagStyle::Spaces,
            };
            let got = token_at(&text, caret).and_then(|tok| {
                let hits = search_tags(&tags, &tok.query, 12, &HashSet::new());
                hits.iter().any(|hit| hit.tag.name == pick).then(|| {
                    let (next, at) = insert_tag(&text, &tok, pick, style);
                    format!("{}{MARK}{}", &next[..at], &next[at..])
                })
            });
            let expect = case["expect"].as_str().map(str::to_owned);
            if got != expect {
                failures.push(format!("{name}: {marked:?} gave {got:?}, expected {expect:?}"));
            }
        }
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }

    #[test]
    fn adjust_prompt_weight_wraps_unwraps_and_clamps() {
        // Bare token: wraps up and down.
        let (up, caret) = adjust_prompt_weight("lantern light", 3, 0.1);
        assert_eq!(up, "(lantern light:1.1)");
        assert_eq!(caret, up.len());
        let (down, _) = adjust_prompt_weight("lantern light", 3, -0.1);
        assert_eq!(down, "(lantern light:0.9)");

        // Weighted token adjusts in both directions.
        let (up, _) = adjust_prompt_weight("1girl, (blue hair:1.2), rain", 12, 0.1);
        assert_eq!(up, "1girl, (blue hair:1.3), rain");
        let (down, _) = adjust_prompt_weight("1girl, (blue hair:1.2), rain", 12, -0.3);
        assert_eq!(down, "1girl, (blue hair:0.9), rain");

        // Landing on 1.0 unwraps.
        let (plain, _) = adjust_prompt_weight("(solo:1.1)", 4, -0.1);
        assert_eq!(plain, "solo");

        // Clamps at both ends.
        let (max, _) = adjust_prompt_weight("(solo:2.0)", 4, 0.5);
        assert_eq!(max, "(solo:2.0)");
        let (min, _) = adjust_prompt_weight("(solo:0.1)", 4, -0.5);
        assert_eq!(min, "(solo:0.1)");

        // UTF-8: cursor in the middle of a multibyte tag stays safe.
        let text = "雪景色, (猫:1.0), ok";
        let byte_at_cat = text.find('猫').unwrap();
        let (out, _) = adjust_prompt_weight(text, byte_at_cat, 0.1);
        assert_eq!(out, "雪景色, (猫:1.1), ok");

        // A caret that is not on a char boundary leaves the text unchanged.
        let (out, _) = adjust_prompt_weight(text, byte_at_cat + 1, 0.1);
        assert_eq!(out, text);

        // Cursor past the end clamps to the text length.
        let (out, _) = adjust_prompt_weight(text, text.len() + 10, 0.1);
        assert_eq!(out, "雪景色, (猫:1.0), (ok:1.1)");

        // A bare parenthesized phrase adjusts from 1.0.
        let (out, _) = adjust_prompt_weight("(flying whales)", 5, 0.1);
        assert_eq!(out, "(flying whales:1.1)");

        // Commas inside a parenthesized weighted group stay together as one group.
        let (out, _) = adjust_prompt_weight("1girl, (red, blue:1.2), sky", 12, 0.1);
        assert_eq!(out, "1girl, (red, blue:1.3), sky");
        let (out, _) = adjust_prompt_weight("1girl, (red, blue:1.1), sky", 17, -0.1);
        assert_eq!(out, "1girl, red, blue, sky");
    }

    #[test]
    fn search_key_and_search_tags_edge_cases() {
        assert_eq!(search_key("  \\  Foo__Bar  \\ "), "foo_bar");
        assert_eq!(search_key(" _foo_ "), "_foo_");
        assert_eq!(search_key("foo\\ "), "foo");
        assert_eq!(search_key("foo_ "), "foo_");
        assert_eq!(search_key("   \\   "), "");
        assert_eq!(search_key("Étoile  Noire"), "étoile_noire");

        let csv = "\
            alpha_one,0,500,alt_alpha\n\
            beta_alpha,0,400,\n\
            gamma,0,300,\"alpha_alias,other\"\n\
            xxalphaxx,0,200,\n\
            alpha_two,0,100,\n";
        let tags = parse_tag_csv(csv);
        assert!(search_tags(&tags, "alpha", 0, &HashSet::new()).is_empty());
        let top2 = search_tags(&tags, "alpha", 2, &HashSet::new());
        let names2: Vec<&str> = top2.iter().map(|s| s.tag.name.as_str()).collect();
        assert_eq!(names2, vec!["alpha_one", "alpha_two"]);
        let top4 = search_tags(&tags, "alpha", 4, &HashSet::new());
        let names4: Vec<&str> = top4.iter().map(|s| s.tag.name.as_str()).collect();
        assert_eq!(names4, vec!["alpha_one", "alpha_two", "beta_alpha", "gamma"]);
    }
}
