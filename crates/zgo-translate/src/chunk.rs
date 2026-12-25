//! Splits long text into provider-sized pieces at paragraph and sentence boundaries.

/// Largest piece sent to a free web provider in one request, in characters.
pub const MAX_CHUNK_CHARS: usize = 4_500;

/// Splits `text` into `(piece, separator)` pairs; concatenating both restores `text` exactly.
pub fn split_chunks(text: &str, max_chars: usize) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((limit, _)) = rest.char_indices().nth(max_chars.max(1)) {
        let window = &rest[..limit];
        // Avoid tiny leading pieces: only accept boundaries in the second half.
        let half = window.len() / 2;
        let late = |cut: Option<usize>| cut.filter(|cut| *cut > half);
        let cut = late(window.rfind('\n'))
            .or_else(|| {
                late(
                    window
                        .rmatch_indices(['.', '!', '?', '…', '。', '！', '？'])
                        .map(|(i, m)| i + m.len())
                        .find(|end| window[*end..].starts_with(char::is_whitespace)),
                )
            })
            .or_else(|| late(window.rfind(char::is_whitespace)))
            .unwrap_or(limit);
        rest = push_piece(&mut out, rest, cut);
    }
    if !rest.is_empty() {
        push_piece(&mut out, rest, rest.len());
    }
    out
}

/// Pushes `rest[..cut]` with all whitespace around the cut moved to the separator, because
/// providers drop trailing line breaks. Returns the remaining text.
fn push_piece<'a>(out: &mut Vec<(String, String)>, rest: &'a str, cut: usize) -> &'a str {
    let trimmed = rest[..cut].trim_end().len();
    let end = if trimmed == 0 { cut } else { trimmed };
    let next = rest[cut..].trim_start();
    out.push((
        rest[..end].to_string(),
        rest[end..rest.len() - next.len()].to_string(),
    ));
    next
}

#[cfg(test)]
mod tests {
    use super::split_chunks;

    #[test]
    fn chunks_restore_the_text_and_respect_the_limit() {
        let para = "Câu thứ nhất khá dài. Câu thứ hai cũng vậy! Còn câu ba?\n\n";
        for text in [
            para.repeat(40),
            "không có dấu chấm nào cả ".repeat(60),
            "x".repeat(700),
            "ngắn".to_string(),
        ] {
            let parts = split_chunks(&text, 200);
            let joined: String = parts.iter().map(|(a, b)| format!("{a}{b}")).collect();
            assert_eq!(joined, text);
            assert!(parts.iter().all(|(a, _)| a.chars().count() <= 200));
        }
        let parts = split_chunks(&para.repeat(10), 200);
        assert!(parts.iter().all(|(a, _)| a.ends_with(['.', '!', '?'])));
    }
}
