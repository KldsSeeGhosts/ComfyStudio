//! A prompt in two parts: the workflow's head (its trigger, quality and rating tags, such
//! as "masterpiece, best quality," or "@sl0p, score_7,") and the subject the
//! person wrote after it. Switching workflows keeps the subject and swaps the head, so a
//! subject written for one model runs on another with that model's own tags.
//!
//! Two rules read a head:
//! - A workflow's own stored prompt (its template, as loaded from the server) is read with
//!   [`template_head`]. Besides the fixed quality and rating tags it accepts style triggers
//!   (tags ending in " style" and the known Krea 2 triggers), because a template's head is
//!   the workflow author's text, never the person's.
//! - A draft is read with [`split_head_known`]: only the fixed quality and rating tags and
//!   tags that appear in some workflow's own head count. A tag the person wrote, such as
//!   "watercolor style", is never taken for a head unless a workflow opens with it.
//!
//! Tags split only at top-level commas. A weighted group such as "(masterpiece, red
//! hair:1.2)" is one tag, and it is head text only when every tag inside it is. Nothing is
//! translated: the subject carries over as written.

use std::collections::HashSet;

/// Quality, aesthetic and rating tags that open Danbooru style prompts.
const HEAD_TAGS: &[&str] = &[
    "masterpiece",
    "best quality",
    "high quality",
    "good quality",
    "normal quality",
    "amazing quality",
    "great quality",
    "very aesthetic",
    "aesthetic",
    "displeasing",
    "very displeasing",
    "absurdres",
    "highres",
    "ultra detailed",
    "ultra-detailed",
    "highly detailed",
    "newest",
    "recent",
    "mid",
    "early",
    "old",
    "oldest",
    "safe",
    "general",
    "sensitive",
    "questionable",
    "explicit",
    "nsfw",
    "sfw",
];

/// Style triggers a workflow's own prompt may open with. Read only in templates.
const TEMPLATE_TRIGGERS: &[&str] = &["manga_sketch", "full color illustration", "vibrant colors"];

/// The text split at top-level commas, each piece with its comma (if any). Commas inside
/// (), [] or {} and escaped characters (`\(`) don't split.
fn pieces(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = (depth - 1).max(0),
            ',' if depth == 0 => {
                out.push(&text[start..=i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

/// The tag with outer brackets and a prompt weight removed, lowercased:
/// "(Masterpiece:1.2)" reads as "masterpiece". A group keeps its inner commas.
fn bare(tag: &str) -> String {
    let mut t = tag.trim();
    // Strip matching outer brackets only, so "a (b) c" keeps its own.
    loop {
        let stripped = ["()", "[]", "{}"].iter().find_map(|p| {
            let (o, c) = (p.chars().next().unwrap(), p.chars().nth(1).unwrap());
            t.strip_prefix(o).map(|r| r.strip_suffix(c).unwrap_or(r))
        });
        match stripped {
            Some(s) => t = s.trim(),
            None => break,
        }
    }
    let t = match t.rsplit_once(':') {
        Some((name, weight)) if weight.trim().parse::<f32>().is_ok() => name,
        _ => t,
    };
    t.trim().to_lowercase()
}

/// Head tags read from workflows' own prompts, used when reading a draft's head.
#[derive(Clone, Debug, Default)]
pub struct KnownHeads {
    tags: HashSet<String>,
}

impl KnownHeads {
    /// The tags of each head given (heads as [`template_head`] returns them).
    pub fn new<'a>(heads: impl IntoIterator<Item = &'a str>) -> Self {
        let mut tags = HashSet::new();
        for head in heads {
            for piece in pieces(head) {
                let tag = bare(piece.strip_suffix(',').unwrap_or(piece));
                if !tag.is_empty() {
                    tags.insert(tag);
                }
            }
        }
        Self { tags }
    }

    pub fn contains(&self, tag: &str) -> bool {
        self.tags.contains(&bare(tag))
    }
}

/// Whether a bare tag is one of the fixed head tags or forms.
fn fixed_head_tag(t: &str) -> bool {
    if t.starts_with('@')
        || t.starts_with("score_")
        || t.starts_with("rating:")
        || t.starts_with("rating_")
        || t.starts_with("source_")
    {
        return true;
    }
    if let Some(year) = t.strip_prefix("year ") {
        return year.len() == 4 && year.chars().all(|c| c.is_ascii_digit());
    }
    HEAD_TAGS.contains(&t)
}

/// Whether one top-level tag belongs to a head. `extra` accepts tags beyond the fixed list.
fn head_tag_with(tag: &str, extra: &dyn Fn(&str) -> bool) -> bool {
    let t = bare(tag);
    if t.is_empty() {
        return false;
    }
    if fixed_head_tag(&t) || extra(&t) {
        return true;
    }
    // A weighted group is head text only when every tag inside it is.
    let inner = pieces(&t);
    inner.len() > 1
        && inner.iter().all(|p| {
            let p = bare(p.strip_suffix(',').unwrap_or(p));
            !p.is_empty() && (fixed_head_tag(&p) || extra(&p))
        })
}

/// Whether one comma separated tag is a fixed head tag (quality, rating, score, source,
/// year or an `@` trigger).
pub fn is_head_tag(tag: &str) -> bool {
    head_tag_with(tag, &|_| false)
}

fn head_end_with(text: &str, is_head: &dyn Fn(&str) -> bool) -> usize {
    let mut end = 0;
    let mut at = 0;
    for piece in pieces(text) {
        let tag = piece.strip_suffix(',').unwrap_or(piece);
        if !is_head(tag) {
            break;
        }
        at += piece.len();
        // Swallow the spaces after the comma too.
        let rest = &text[at..];
        end = at + (rest.len() - rest.trim_start().len());
        // A head tag with no comma after it ends the text.
        if !piece.ends_with(',') {
            break;
        }
    }
    end
}

/// Byte offset where a draft's head ends: the leading run of fixed head tags and tags from
/// `known`. The head takes its trailing comma and whitespace with it.
pub fn head_end_known(text: &str, known: &KnownHeads) -> usize {
    head_end_with(text, &|tag| head_tag_with(tag, &|t| known.tags.contains(t)))
}

/// [`head_end_known`] with no workflow heads known.
pub fn head_end(text: &str) -> usize {
    head_end_known(text, &KnownHeads::default())
}

fn split_at(text: &str, end: usize) -> (&str, &str) {
    let head = text[..end].trim_end_matches(|c: char| c == ',' || c.is_whitespace()).trim();
    (head, text[end..].trim())
}

/// A draft's head (trimmed, without its trailing comma) and subject (trimmed).
pub fn split_head_known<'a>(text: &'a str, known: &KnownHeads) -> (&'a str, &'a str) {
    split_at(text, head_end_known(text, known))
}

/// [`split_head_known`] with no workflow heads known.
pub fn split_head(text: &str) -> (&str, &str) {
    split_head_known(text, &KnownHeads::default())
}

/// The head of a workflow's own stored prompt: fixed head tags plus style triggers.
pub fn template_head(prompt: &str) -> &str {
    let end = head_end_with(prompt, &|tag| {
        head_tag_with(tag, &|t| t.ends_with(" style") || TEMPLATE_TRIGGERS.contains(&t))
    });
    split_at(prompt, end).0
}

/// Format an effective workflow head for a fresh, editable prompt. Keep the
/// separator ready for typing and omit the standalone rating only here.
pub fn prompt_starter(head: &str) -> String {
    let mut starter = String::new();
    for piece in pieces(head) {
        let tag = piece.strip_suffix(',').unwrap_or(piece).trim();
        if !tag.is_empty() && bare(tag) != "safe" {
            starter.push_str(tag);
            starter.push_str(", ");
        }
    }
    starter
}

/// Join a head and a subject the way prompts are written: "head, subject".
pub fn join_head(head: &str, subject: &str) -> String {
    match (head.trim().is_empty(), subject.trim().is_empty()) {
        (true, _) => subject.trim().to_string(),
        (false, true) => head.trim().to_string(),
        (false, false) => format!("{}, {}", head.trim(), subject.trim()),
    }
}

/// What the prompt reads after switching from `draft` to a workflow whose own head is
/// `target_head` (from [`template_head`] of its stored prompt): that head, then the draft's
/// subject. An empty draft gets the head alone. `known` should hold every workflow's head,
/// so the old workflow's head is recognised and dropped.
pub fn carry_prompt(draft: &str, target_head: &str, known: &KnownHeads) -> String {
    let (_, subject) = split_head_known(draft, known);
    join_head(target_head, subject)
}

/// Where a caret at byte `caret` in `draft` lands in [`carry_prompt`]'s result `carried`:
/// inside the subject it keeps its place relative to the subject, inside the old head it
/// goes to the start of the subject.
pub fn carry_caret(draft: &str, carried: &str, caret: usize, known: &KnownHeads) -> usize {
    let caret = caret.min(draft.len());
    let old_start = draft.len() - draft[head_end_known(draft, known)..].trim_start().len();
    let new_start = carried.len() - carried[head_end_known(carried, known)..].trim_start().len();
    let into = caret.saturating_sub(old_start);
    let pos = (new_start + into).min(carried.len());
    // Never split a character.
    (0..=pos).rev().find(|&i| carried.is_char_boundary(i)).unwrap_or(0)
}

/// Trigger words of LoRAs the app knows, by a piece of the LoRA file name (lowercase).
/// ComfyUI keeps no trigger metadata the app can read, so this short table is the source.
/// Add a row when a LoRA's head trigger should follow its switch.
const LORA_TRIGGERS: &[(&str, &str)] = &[("bunnyslop", "@sl0p")];

/// The head trigger a LoRA file brings, if the app knows one: "BunnySlop_v2.safetensors"
/// gives "@sl0p".
pub fn lora_trigger(file: &str) -> Option<&'static str> {
    let name = file.rsplit(['/', '\\']).next().unwrap_or(file).to_lowercase();
    LORA_TRIGGERS.iter().find(|(part, _)| name.contains(part)).map(|(_, t)| *t)
}

/// `text` with `tag` taken out of its head (the tag with its comma and the spaces after
/// it). A tag only in the subject is the person's text and stays.
pub fn remove_head_tag(text: &str, tag: &str, known: &KnownHeads) -> String {
    let want = bare(tag);
    let end = head_end_with(text, &|t| {
        bare(t) == want || head_tag_with(t, &|b| known.tags.contains(b))
    });
    let mut at = 0;
    for piece in pieces(text) {
        if at >= end {
            break;
        }
        let start = at + (piece.len() - piece.trim_start().len());
        at += piece.len();
        if bare(piece.strip_suffix(',').unwrap_or(piece)) == want {
            // Drop the spaces after the comma too; the last tag of a head-only prompt
            // takes the comma and spaces before it instead.
            let rest = &text[at..];
            let stop = at + (rest.len() - rest.trim_start().len());
            let mut out = String::with_capacity(text.len());
            if piece.ends_with(',') || text[..start].trim().is_empty() {
                out.push_str(&text[..start]);
            } else {
                out.push_str(text[..start].trim_end().trim_end_matches(','));
            }
            out.push_str(&text[stop..]);
            return out;
        }
    }
    text.to_string()
}

/// `text` with `tag` opening its head, unless the head has it already.
pub fn add_head_tag(text: &str, tag: &str, known: &KnownHeads) -> String {
    let want = bare(tag);
    let end = head_end_known(text, known);
    let present = pieces(&text[..end])
        .iter()
        .any(|p| bare(p.strip_suffix(',').unwrap_or(p)) == want);
    if present {
        return text.to_string();
    }
    let rest = text.trim_start();
    if rest.is_empty() { tag.to_string() } else { format!("{tag}, {rest}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// The case table the iPhone tests read too (`ios/Tests`).
    const CASES: &str = include_str!("../testdata/prompt_head_cases.json");

    fn strings(v: &Value) -> Vec<&str> {
        v.as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default()
    }

    #[test]
    fn the_shared_case_table_passes() {
        let cases: Value = serde_json::from_str(CASES).unwrap();
        let mut n = 0;
        for case in cases["split"].as_array().unwrap() {
            let known = KnownHeads::new(strings(&case["known"]));
            let text = case["text"].as_str().unwrap();
            let (head, subject) = split_head_known(text, &known);
            assert_eq!(head, case["head"].as_str().unwrap(), "head of {text:?}");
            assert_eq!(subject, case["subject"].as_str().unwrap(), "subject of {text:?}");
            n += 1;
        }
        for case in cases["template"].as_array().unwrap() {
            let text = case["text"].as_str().unwrap();
            assert_eq!(template_head(text), case["head"].as_str().unwrap(), "template {text:?}");
            n += 1;
        }
        for case in cases["carry"].as_array().unwrap() {
            let known = KnownHeads::new(strings(&case["known"]));
            let draft = case["draft"].as_str().unwrap();
            let got = carry_prompt(draft, case["target_head"].as_str().unwrap(), &known);
            assert_eq!(got, case["result"].as_str().unwrap(), "carry {draft:?}");
            n += 1;
        }
        for case in cases["is_head_tag"].as_array().unwrap() {
            let tag = case["tag"].as_str().unwrap();
            assert_eq!(is_head_tag(tag), case["head"].as_bool().unwrap(), "tag {tag:?}");
            n += 1;
        }
        for case in cases["head_tag"].as_array().unwrap() {
            let known = KnownHeads::new(strings(&case["known"]));
            let (text, tag) = (case["text"].as_str().unwrap(), case["tag"].as_str().unwrap());
            assert_eq!(remove_head_tag(text, tag, &known), case["remove"].as_str().unwrap(), "remove from {text:?}");
            assert_eq!(add_head_tag(text, tag, &known), case["add"].as_str().unwrap(), "add to {text:?}");
            n += 1;
        }
        for case in cases["lora_trigger"].as_array().unwrap() {
            let file = case["file"].as_str().unwrap();
            assert_eq!(lora_trigger(file), case["trigger"].as_str(), "trigger of {file:?}");
            n += 1;
        }
        assert!(n >= 40, "{n} cases");
    }

    const ANIMA: &str = "masterpiece, best quality, amazing quality, very aesthetic, absurdres, newest, safe";
    const KREA: &str = "manga_sketch, full color illustration, vibrant colors";
    const JANIMA: &str = "@sl0p, masterpiece, best quality, score_7, safe";

    fn known() -> KnownHeads {
        KnownHeads::new([ANIMA, KREA, JANIMA])
    }

    #[test]
    fn prompt_starter_omits_only_the_safe_tag_and_leaves_room_to_type() {
        let head = template_head("SAFE, (masterpiece, best quality:1.2), safe, manga_sketch, safe harbor");
        assert_eq!(prompt_starter(head), "(masterpiece, best quality:1.2), manga_sketch, ");
        assert_eq!(prompt_starter("safe harbor style, safety style, safe"), "safe harbor style, safety style, ");
        assert_eq!(prompt_starter("best quality, "), "best quality, ");
        assert_eq!(prompt_starter("safe"), "");
        assert_eq!(prompt_starter(""), "");
    }

    #[test]
    fn switching_keeps_the_subject_and_takes_the_new_heads_tags() {
        let k = known();
        let draft = format!("{ANIMA}, makima, 1girl, red hair");
        let on_krea = carry_prompt(&draft, KREA, &k);
        assert_eq!(on_krea, "manga_sketch, full color illustration, vibrant colors, makima, 1girl, red hair");
        let on_janima = carry_prompt(&on_krea, JANIMA, &k);
        assert_eq!(on_janima, "@sl0p, masterpiece, best quality, score_7, safe, makima, 1girl, red hair");
        assert_eq!(carry_prompt(&on_janima, ANIMA, &k), draft);
    }

    #[test]
    fn a_weighted_group_is_never_cut() {
        let k = known();
        let draft = "(masterpiece, red hair:1.2), lighthouse";
        assert_eq!(carry_prompt(draft, KREA, &k), format!("{KREA}, (masterpiece, red hair:1.2), lighthouse"));
        // A group of head tags only is head text.
        assert_eq!(carry_prompt("(masterpiece, best quality:1.2), lighthouse", KREA, &k), format!("{KREA}, lighthouse"));
    }

    #[test]
    fn the_caret_keeps_its_place_in_the_subject() {
        let k = known();
        let draft = format!("{ANIMA}, makima, 1girl");
        let carried = carry_prompt(&draft, KREA, &k);
        let in_subject = draft.find("1girl").unwrap();
        assert_eq!(carry_caret(&draft, &carried, in_subject, &k), carried.find("1girl").unwrap());
        assert_eq!(carry_caret(&draft, &carried, draft.len(), &k), carried.len());
        // In the old head it moves to where the subject starts.
        assert_eq!(carry_caret(&draft, &carried, 3, &k), carried.find("makima").unwrap());
        // Multibyte subjects never split a character.
        let d = "safe, 日本";
        let c = carry_prompt(d, "", &k);
        assert!(c.is_char_boundary(carry_caret(d, &c, d.len(), &k)));
    }

    #[test]
    fn a_loras_trigger_follows_its_switch() {
        assert_eq!(lora_trigger("loras/BunnySlop_anima_v1.safetensors"), Some("@sl0p"));
        assert_eq!(lora_trigger("detail_tweaker.safetensors"), None);
        let k = known();
        let on = "@sl0p, masterpiece, best quality, makima, red hair";
        let off = remove_head_tag(on, "@sl0p", &k);
        assert_eq!(off, "masterpiece, best quality, makima, red hair");
        assert_eq!(add_head_tag(&off, "@sl0p", &k), on);
        // Adding twice changes nothing; removing what isn't there changes nothing.
        assert_eq!(add_head_tag(on, "@sl0p", &k), on);
        assert_eq!(remove_head_tag(&off, "@sl0p", &k), off);
        // In the middle of the head, at its end, alone, or with an empty prompt.
        assert_eq!(remove_head_tag("masterpiece, @sl0p, makima", "@sl0p", &k), "masterpiece, makima");
        assert_eq!(remove_head_tag("masterpiece, @sl0p", "@sl0p", &k), "masterpiece");
        assert_eq!(remove_head_tag("@sl0p", "@sl0p", &k), "");
        assert_eq!(add_head_tag("", "@sl0p", &k), "@sl0p");
        // The person's own mention in the subject stays.
        assert_eq!(remove_head_tag("makima, @sl0p", "@sl0p", &k), "makima, @sl0p");
    }
}
