use serde::{Deserialize, Serialize};

/// Result of pressing `Enter` at the end of a line in a smart-editing context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SmartEnterResult {
    /// Leave `Enter` untouched.
    None,
    /// Delete `backspaces` characters before the caret and insert `text`.
    Replace { backspaces: usize, text: String },
}

/// Action returned by [`BackspaceAccelerator`] on a Backspace keystroke.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BackspaceAction {
    /// Perform a normal single-character Backspace.
    Normal,
    /// Delete `count` Unicode scalar values before the caret.
    DeleteChars { count: usize },
    /// Shadow buffer is empty during an accelerated streak; host should send native word-delete.
    DeleteWordFallback,
}

enum ListMatch<'a> {
    Task {
        indent: &'a str,
        bullet: char,
        body: &'a str,
    },
    Bullet {
        indent: &'a str,
        bullet: char,
        body: &'a str,
    },
    Numbered {
        indent: &'a str,
        number: u64,
        delim: char,
        body: &'a str,
    },
}

fn split_leading_whitespace(s: &str) -> (&str, &str) {
    let idx = s
        .char_indices()
        .find(|(_, c)| !c.is_whitespace())
        .map(|(i, _)| i)
        .unwrap_or(s.len());
    (&s[..idx], &s[idx..])
}

fn parse_list_prefix(line: &str) -> Option<ListMatch<'_>> {
    let (indent, rest) = split_leading_whitespace(line);
    let mut chars = rest.chars();
    let first = chars.next()?;

    // 1) Task: `^(\s*)([-*])\s+\[([ xX])\]\s+(.*)$`
    if matches!(first, '-' | '*') {
        let after_bullet = &rest[first.len_utf8()..];
        let (ws1, after_ws1) = split_leading_whitespace(after_bullet);
        if !ws1.is_empty() && after_ws1.starts_with('[') && after_ws1.len() >= 3 {
            let mut inner = after_ws1[1..].chars();
            if let (Some(mark), Some(']')) = (inner.next(), inner.next())
                && matches!(mark, ' ' | 'x' | 'X')
            {
                let after_bracket = &after_ws1[1 + mark.len_utf8() + 1..];
                let (ws2, body) = split_leading_whitespace(after_bracket);
                if !ws2.is_empty() {
                    return Some(ListMatch::Task {
                        indent,
                        bullet: first,
                        body,
                    });
                }
            }
        }
    }

    // 2) Bullet: `^(\s*)([-*+•])\s+(.*)$`
    if matches!(first, '-' | '*' | '+' | '•') {
        let after_bullet = &rest[first.len_utf8()..];
        let (ws, body) = split_leading_whitespace(after_bullet);
        if !ws.is_empty() {
            return Some(ListMatch::Bullet {
                indent,
                bullet: first,
                body,
            });
        }
    }

    // 3) Numbering: `^(\s*)(\d+)([.)])\s+(.*)$`
    let digit_end = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_end > 0 {
        let after_digits = &rest[digit_end..];
        let mut d_chars = after_digits.chars();
        if let Some(delim) = d_chars.next()
            && matches!(delim, '.' | ')')
        {
            let (ws, body) = split_leading_whitespace(&after_digits[delim.len_utf8()..]);
            if !ws.is_empty()
                && let Ok(number) = rest[..digit_end].parse::<u64>()
            {
                return Some(ListMatch::Numbered {
                    indent,
                    number,
                    delim,
                    body,
                });
            }
        }
    }

    None
}

/// Maps an opening bracket or quote character to its matching closer.
pub const fn smart_bracket_pair(ch: char) -> Option<char> {
    match ch {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        '`' => Some('`'),
        _ => None,
    }
}

/// Returns `true` if `ch` is a closing bracket or symmetric quote eligible for overtype/exit.
pub const fn is_smart_bracket_closer(ch: char) -> bool {
    matches!(ch, ')' | ']' | '}' | '"' | '\'' | '`')
}

/// Returns `true` if `ch` triggers automatic trailing space insertion.
pub const fn is_auto_space_punct(ch: char) -> bool {
    matches!(ch, '.' | ',' | ';' | ':' | '!' | '?')
}

/// Determines whether auto-spacing after `punct` should be suppressed based on context before it.
pub fn should_suppress_auto_space(
    punct: char,
    line_before: &str,
    is_browser_omnibox: bool,
    code_token_bypass: bool,
) -> bool {
    if code_token_bypass {
        return true;
    }
    let Some(prev) = line_before.chars().next_back() else {
        return true;
    };
    if prev.is_whitespace() {
        return true;
    }
    // Avoid doubling punctuation like `..`, `?!`, `!!` or opening brackets like `(.`.
    if is_auto_space_punct(prev) || matches!(prev, '(' | '[' | '{' | '/' | '\\') {
        return true;
    }
    // Preserve decimals (`3.14`), thousands (`1,000`), and versions (`v0.0.19`).
    if matches!(punct, '.' | ',') && prev.is_ascii_digit() {
        return true;
    }
    if matches!(punct, '.' | ':') {
        let token = line_before.rsplit(char::is_whitespace).next().unwrap_or("");
        if token.contains('@')
            || token.contains("://")
            || token.contains('/')
            || token.contains('\\')
            || token.to_ascii_lowercase().starts_with("www.")
        {
            return true;
        }
        // In a browser address bar, avoid turning `google.com` into `google. com`.
        if is_browser_omnibox && !line_before.contains(char::is_whitespace) {
            return true;
        }
    }
    false
}

/// Computes smart continuation, outdent, or list-exit action when pressing `Enter`.
pub fn compute_smart_enter(line_before_cursor: &str) -> SmartEnterResult {
    let line = line_before_cursor
        .rsplit('\n')
        .next()
        .unwrap_or(line_before_cursor);

    if let Some(list) = parse_list_prefix(line) {
        let (indent, body, marker) = match list {
            ListMatch::Task {
                indent,
                bullet,
                body,
            } => (indent, body, format!("{bullet} [ ] ")),
            ListMatch::Bullet {
                indent,
                bullet,
                body,
            } => (indent, body, format!("{bullet} ")),
            ListMatch::Numbered {
                indent,
                number,
                delim,
                body,
            } => {
                if body.trim().is_empty() {
                    (indent, body, format!("{number}{delim} "))
                } else {
                    (
                        indent,
                        body,
                        format!("{}{delim} ", number.saturating_add(1)),
                    )
                }
            }
        };

        if body.trim().is_empty() {
            let line_chars = line.chars().count();
            let indent_chars = indent.chars().count();
            if indent_chars >= 2 {
                let new_indent: String = indent.chars().take(indent_chars - 2).collect();
                return SmartEnterResult::Replace {
                    backspaces: line_chars,
                    text: format!("{new_indent}{marker}"),
                };
            }
            return SmartEnterResult::Replace {
                backspaces: line_chars,
                text: String::new(),
            };
        }

        return SmartEnterResult::Replace {
            backspaces: 0,
            text: format!("\n{indent}{marker}"),
        };
    }

    let (indent, _) = split_leading_whitespace(line);
    if !indent.is_empty() {
        return SmartEnterResult::Replace {
            backspaces: 0,
            text: format!("\n{indent}"),
        };
    }

    SmartEnterResult::None
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_hspace(c: char) -> bool {
    c == ' ' || c == '\t'
}

fn is_clause_boundary(c: char) -> bool {
    matches!(c, ',' | ';' | ':' | '—' | '(' | ')' | '\n')
}

fn is_sentence_boundary(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '\n')
}

fn delete_word_count(line: &str) -> usize {
    let chars: Vec<char> = line.chars().collect();
    let total = chars.len();
    let mut i = total;
    while i > 0 && is_hspace(chars[i - 1]) {
        i -= 1;
    }
    if i == 0 {
        return total;
    }
    if chars[i - 1] == '\n' {
        return total - (i - 1);
    }
    if is_word_char(chars[i - 1]) {
        while i > 0 && is_word_char(chars[i - 1]) {
            i -= 1;
        }
    } else {
        while i > 0 && !chars[i - 1].is_whitespace() && !is_word_char(chars[i - 1]) {
            i -= 1;
        }
    }
    (total - i).max(1)
}

fn delete_boundary_count(line: &str, is_boundary: fn(char) -> bool) -> usize {
    let chars: Vec<char> = line.chars().collect();
    let total = chars.len();
    if total == 0 {
        return 0;
    }
    let mut i = total;
    while i > 0 && is_hspace(chars[i - 1]) {
        i -= 1;
    }
    if i == 0 {
        return total;
    }
    if is_boundary(chars[i - 1]) {
        return total - (i - 1);
    }
    while i > 0 && !is_boundary(chars[i - 1]) {
        i -= 1;
    }
    (total - i).max(1)
}

fn speed_thresholds(speed: u8) -> (u64, u32, u32, u32) {
    match speed.clamp(1, 5) {
        1 => (300, 9, 18, 26),
        2 => (380, 7, 15, 22),
        3 => (450, 5, 12, 18),
        4 => (550, 4, 9, 15),
        _ => (650, 3, 7, 12),
    }
}

/// Tracks Backspace repeat streaks to escalate deletion from char -> word -> clause -> sentence.
#[derive(Debug, Clone)]
pub struct BackspaceAccelerator {
    speed: u8,
    streak: u32,
    last_press_ms: Option<u64>,
}

impl Default for BackspaceAccelerator {
    fn default() -> Self {
        Self::new(3)
    }
}

impl BackspaceAccelerator {
    /// Creates an accelerator with `speed` clamped to `1..=5` (`3` is balanced default).
    pub fn new(speed: u8) -> Self {
        Self {
            speed: speed.clamp(1, 5),
            streak: 0,
            last_press_ms: None,
        }
    }

    /// Updates speed (`1..=5`).
    pub fn set_speed(&mut self, speed: u8) {
        self.speed = speed.clamp(1, 5);
    }

    /// Current speed (`1..=5`).
    pub fn speed(&self) -> u8 {
        self.speed
    }

    /// Current consecutive Backspace streak count.
    pub fn streak(&self) -> u32 {
        self.streak
    }

    /// Resets streak state (call on non-Backspace keys, focus loss, or marker deletions).
    pub fn reset(&mut self) {
        self.streak = 0;
        self.last_press_ms = None;
    }

    /// Processes a Backspace event against `line_before_cursor`.
    pub fn on_backspace(
        &mut self,
        line_before_cursor: &str,
        now_ms: u64,
        is_repeat: bool,
    ) -> BackspaceAction {
        let line = line_before_cursor
            .rsplit('\n')
            .next()
            .unwrap_or(line_before_cursor);

        // Empty list marker before cursor -> delete the whole marker in one beat.
        if let Some(list) = parse_list_prefix(line) {
            let body = match list {
                ListMatch::Task { body, .. }
                | ListMatch::Bullet { body, .. }
                | ListMatch::Numbered { body, .. } => body,
            };
            if body.is_empty() {
                self.reset();
                return BackspaceAction::DeleteChars {
                    count: line.chars().count(),
                };
            }
        }

        let (window_ms, word_streak, clause_streak, sentence_streak) = speed_thresholds(self.speed);
        let continuing = is_repeat
            || self
                .last_press_ms
                .is_some_and(|prev| now_ms.saturating_sub(prev) < window_ms);
        self.streak = if continuing {
            self.streak.saturating_add(1)
        } else {
            1
        };
        self.last_press_ms = Some(now_ms);

        if self.streak <= word_streak {
            return BackspaceAction::Normal;
        }

        if line.is_empty() {
            return BackspaceAction::DeleteWordFallback;
        }

        let count = if self.streak <= clause_streak {
            delete_word_count(line)
        } else if self.streak <= sentence_streak {
            delete_boundary_count(line, is_clause_boundary)
        } else {
            delete_boundary_count(line, is_sentence_boundary)
        };

        if count == 0 {
            BackspaceAction::DeleteWordFallback
        } else {
            BackspaceAction::DeleteChars { count }
        }
    }
}
