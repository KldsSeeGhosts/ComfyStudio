//! A prompt in two parts: the workflow's head (its trigger, quality and rating tags, such
//! as "masterpiece, best quality, ..., safe," or "@sl0p, score_7,") and the subject the
//! person wrote after it. Switching workflows keeps the subject and swaps the head, so a
//! subject written for one model runs on another with that model's own tags.
//!
//! The head is the leading run of tags that read as head tags. Nothing is translated:
//! the subject carries over as written.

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
    // Style triggers the Krea 2 manga workflows open with.
    "manga_sketch",
    "full color illustration",
    "vibrant colors",
];

/// The tag with any prompt weight removed: "(masterpiece:1.2)" reads as "masterpiece".
fn bare(tag: &str) -> String {
    let t = tag.trim().trim_matches(|c| matches!(c, '(' | ')' | '[' | ']' | '{' | '}'));
    let t = match t.rsplit_once(':') {
        Some((name, weight)) if weight.trim().parse::<f32>().is_ok() => name,
        _ => t,
    };
    t.trim().to_lowercase()
}

/// Whether one comma separated tag belongs to a workflow's head.
pub fn is_head_tag(tag: &str) -> bool {
    let t = bare(tag);
    if t.is_empty() {
        return false;
    }
    if t.starts_with('@') || t.starts_with("score_") || t.starts_with("rating:") || t.starts_with("rating_") || t.starts_with("source_") {
        return true;
    }
    // Style triggers such as "purple retro anime style".
    if t.ends_with(" style") {
        return true;
    }
    if let Some(year) = t.strip_prefix("year ") {
        return year.len() == 4 && year.chars().all(|c| c.is_ascii_digit());
    }
    HEAD_TAGS.contains(&t.as_str())
}

/// Byte offset where the head ends and the subject begins. The head takes its trailing
/// comma and spaces with it, so `text[..end]` is the head as written.
pub fn head_end(text: &str) -> usize {
    let mut end = 0;
    let mut at = 0;
    for piece in text.split_inclusive(',') {
        let tag = piece.strip_suffix(',').unwrap_or(piece);
        if !is_head_tag(tag) {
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

/// The head (trimmed, without its trailing comma) and the subject (trimmed).
pub fn split_head(text: &str) -> (&str, &str) {
    let end = head_end(text);
    let head = text[..end].trim_end().trim_end_matches(',').trim_end();
    (head, text[end..].trim())
}

/// Join a head and a subject the way prompts are written: "head, subject".
pub fn join_head(head: &str, subject: &str) -> String {
    match (head.trim().is_empty(), subject.trim().is_empty()) {
        (true, _) => subject.trim().to_string(),
        (false, true) => head.trim().to_string(),
        (false, false) => format!("{}, {}", head.trim(), subject.trim()),
    }
}

/// What the prompt should read after switching from a draft to a workflow whose own prompt
/// is `target`: the target's head, then the draft's subject. An empty draft stays empty.
pub fn carry_prompt(draft: &str, target: &str) -> String {
    if draft.trim().is_empty() {
        return draft.to_string();
    }
    let (_, subject) = split_head(draft);
    let (head, _) = split_head(target);
    join_head(head, subject)
}

/// Where a caret at byte `caret` in `draft` lands in [`carry_prompt`]'s result `carried`:
/// inside the subject it keeps its place relative to the subject, inside the old head it
/// goes to the start of the subject.
pub fn carry_caret(draft: &str, carried: &str, caret: usize) -> usize {
    let caret = caret.min(draft.len());
    let old_start = draft.len() - draft[head_end(draft)..].trim_start().len();
    let new_start = carried.len() - carried[head_end(carried)..].trim_start().len();
    let into = caret.saturating_sub(old_start);
    let pos = (new_start + into).min(carried.len());
    // Never split a character.
    (0..=pos).rev().find(|&i| carried.is_char_boundary(i)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANIMA: &str = "masterpiece, best quality, amazing quality, very aesthetic, absurdres, newest, safe, ";
    const KREA: &str = "manga_sketch, full color illustration, vibrant colors, ";
    const JANIMA: &str = "@sl0p, masterpiece, best quality, score_7, safe, ";

    #[test]
    fn the_head_is_the_leading_trigger_and_quality_tags() {
        let p = format!("{ANIMA}makima, 1girl, red hair, office");
        assert_eq!(
            split_head(&p),
            ("masterpiece, best quality, amazing quality, very aesthetic, absurdres, newest, safe", "makima, 1girl, red hair, office")
        );
        assert_eq!(split_head(&format!("{KREA}a woman in a suit")).1, "a woman in a suit");
        assert_eq!(
            split_head("purple retro anime style, full color illustration, Makima, red hair"),
            ("purple retro anime style, full color illustration", "Makima, red hair")
        );
        assert_eq!(split_head(&format!("{JANIMA}makima")).0, "@sl0p, masterpiece, best quality, score_7, safe");
        // Weights and case don't hide a head tag.
        assert_eq!(split_head("(Masterpiece:1.2), Best Quality, makima").1, "makima");
        // A subject tag stops the head, even when head tags follow it.
        assert_eq!(split_head("makima, masterpiece").0, "");
        assert_eq!(split_head("no head here"), ("", "no head here"));
        assert_eq!(split_head(""), ("", ""));
        assert_eq!(split_head("masterpiece, safe"), ("masterpiece, safe", ""));
        assert_eq!(split_head("masterpiece, safe, "), ("masterpiece, safe", ""));
    }

    #[test]
    fn switching_keeps_the_subject_and_takes_the_new_heads_tags() {
        let draft = format!("{ANIMA}makima, 1girl, red hair");
        let on_krea = carry_prompt(&draft, &format!("{KREA}a placeholder subject"));
        assert_eq!(on_krea, "manga_sketch, full color illustration, vibrant colors, makima, 1girl, red hair");
        let on_janima = carry_prompt(&on_krea, JANIMA);
        assert_eq!(on_janima, "@sl0p, masterpiece, best quality, score_7, safe, makima, 1girl, red hair");
        // And back to where it started.
        assert_eq!(carry_prompt(&on_janima, ANIMA), draft);
    }

    #[test]
    fn heads_come_and_go_with_the_workflow() {
        // A workflow with no head of its own drops the old one.
        assert_eq!(carry_prompt(&format!("{ANIMA}makima"), "a castle"), "makima");
        // A draft with no head gains the target's.
        assert_eq!(carry_prompt("makima", ANIMA), format!("{ANIMA}makima"));
        // An empty draft stays empty, a head only draft becomes the new head.
        assert_eq!(carry_prompt("", ANIMA), "");
        assert_eq!(carry_prompt("  ", ANIMA), "  ");
        assert_eq!(carry_prompt("masterpiece, safe", KREA), "manga_sketch, full color illustration, vibrant colors");
        // Nothing is translated, the subject is kept word for word.
        assert_eq!(carry_prompt("Makima,  (red hair:1.1)", ""), "Makima,  (red hair:1.1)");
    }

    #[test]
    fn the_caret_keeps_its_place_in_the_subject() {
        let draft = format!("{ANIMA}makima, 1girl");
        let carried = carry_prompt(&draft, KREA);
        let in_subject = draft.find("1girl").unwrap();
        assert_eq!(carry_caret(&draft, &carried, in_subject), carried.find("1girl").unwrap());
        assert_eq!(carry_caret(&draft, &carried, draft.len()), carried.len());
        // In the old head it moves to where the subject starts.
        assert_eq!(carry_caret(&draft, &carried, 3), carried.find("makima").unwrap());
        // Multibyte subjects never split a character.
        let d = "safe, 日本";
        let c = carry_prompt(d, "");
        assert!(c.is_char_boundary(carry_caret(d, &c, d.len())));
    }

    #[test]
    fn head_tags_are_recognised() {
        for tag in ["score_9", "score_7_up", "rating:general", "source_anime", "year 2024", "@sl0p", " safe "] {
            assert!(is_head_tag(tag), "{tag}");
        }
        for tag in ["1girl", "makima", "year twenty", "a safe place", ""] {
            assert!(!is_head_tag(tag), "{tag}");
        }
    }
}
