//! Ultra-fast compile-time PHF English word / prefix detection (`VNEngineEnglishDetection.swift` parity).

use phf::phf_set;

use crate::types::InputMethod;

static VALID_TELEX_STARTING_PATTERNS: phf::Set<&'static str> = phf_set! {
    "dd", "cc", "gg", "kk", "nn", "qq", "pp", "tt"
};

static VALID_VNI_STARTING_PATTERNS: phf::Set<&'static str> = phf_set! {
    "d9"
};

static CONSONANT_W_CLUSTERS: phf::Set<&'static str> = phf_set! {
    "bw", "cw", "dw", "gw", "hw", "kw", "lw", "mw", "nw", "pw",
    "qw", "rw", "sw", "tw", "vw", "xw", "yw"
};

static DIGRAPH_W_CLUSTERS: phf::Set<&'static str> = phf_set! {
    "thw", "chw", "khw", "phw", "trw", "nhw", "ngw"
};

static IMPOSSIBLE_2_LETTER_PREFIXES: phf::Set<&'static str> = phf_set! {
    // L-clusters
    "bl", "cl", "dl", "fl", "gl", "hl", "jl", "kl", "ml", "nl",
    "pl", "rl", "sl", "tl", "vl", "wl", "xl", "yl", "zl",
    // R-clusters (tr and kr excluded per XKey)
    "br", "cr", "dr", "fr", "gr", "hr", "jr", "lr", "mr", "nr",
    "pr", "rr", "sr", "vr", "wr", "xr", "zr",
    // S-clusters
    "sb", "sc", "sd", "sf", "sg", "sh", "sj", "sk", "sm",
    "sn", "sp", "sq", "ss", "st", "sv", "sw", "sx", "sz",
    // W-clusters
    "wa", "wb", "wc", "wd", "we", "wf", "wg", "wh", "wi", "wj",
    "wk", "wm", "wn", "wo", "wp", "wq", "ws", "wt",
    "wu", "wv", "ww", "wx", "wy", "wz",
    // F-clusters
    "fa", "fb", "fc", "fd", "fe", "ff", "fg", "fh", "fi", "fj",
    "fk", "fm", "fn", "fo", "fp", "fq", "fs", "ft",
    "fu", "fv", "fw", "fx", "fy", "fz",
    // J-clusters
    "ja", "jb", "jc", "jd", "je", "jf", "jg", "jh", "ji", "jj",
    "jk", "jm", "jn", "jo", "jp", "jq", "js", "jt",
    "ju", "jv", "jw", "jx", "jy", "jz",
    // Z-clusters
    "za", "zb", "zc", "zd", "ze", "zf", "zg", "zh", "zi", "zj",
    "zk", "zm", "zn", "zo", "zp", "zq", "zs", "zt",
    "zu", "zv", "zw", "zx", "zy", "zz",
    // Other consonant + W clusters (sw already in S-clusters)
    "bw", "cw", "dw", "gw", "hw", "kw", "lw", "mw", "nw", "pw",
    "rw", "tw", "vw", "xw", "yw",
    // Silent letter patterns
    "gn", "kn", "pn", "ps", "pt", "pf", "ks", "ts", "tz",
    // Double consonants (Telex doubles excluded in raw mode via VALID_TELEX_STARTING_PATTERNS)
    "bb", "hh", "mm", "vv", "xx",
    // Other invalid consonant combinations
    "bc", "bd", "bf", "bg", "bh", "bj", "bk", "bm", "bn", "bp", "bq", "bs", "bt", "bv", "bx", "by", "bz",
    "cb", "cd", "cf", "cg", "cj", "ck", "cm", "cn", "cp", "cq", "cs", "ct", "cv", "cx", "cy", "cz",
    "db", "dc", "df", "dg", "dh", "dj", "dk", "dm", "dn", "dp", "dq", "ds", "dt", "dv", "dx", "dy", "dz",
    "gb", "gc", "gd", "gf", "gj", "gk", "gm", "gp", "gq", "gs", "gt", "gv", "gx", "gy", "gz",
    "hb", "hc", "hd", "hf", "hg", "hj", "hk", "hm", "hn", "hp", "hq", "hs", "ht", "hv", "hx", "hz",
    "kb", "kc", "kd", "kf", "kg", "kj", "kk", "km", "kp", "kq", "kt", "kv", "kx", "kz",
    "lb", "lc", "ld", "lf", "lg", "lh", "lj", "lk", "lm", "ln", "lp", "lq", "ls", "lt", "lv", "lx", "lz",
    "mb", "mc", "md", "mf", "mg", "mh", "mj", "mk", "mn", "mp", "mq", "ms", "mt", "mv", "mx", "mz",
    "nb", "nc", "nd", "nf", "nj", "nk", "nm", "np", "nq", "ns", "nt", "nv", "nx", "nz",
    "pb", "pc", "pd", "pg", "pj", "pk", "pm", "pp", "pq", "pv", "px", "py", "pz",
    "rb", "rc", "rd", "rf", "rg", "rh", "rj", "rk", "rm", "rn", "rp", "rq", "rs", "rt", "rv", "rx", "rz",
    "tb", "tc", "td", "tf", "tg", "tj", "tk", "tm", "tn", "tp", "tq", "tv", "tx",
    "vb", "vc", "vd", "vf", "vg", "vh", "vj", "vk", "vm", "vn", "vp", "vq", "vs", "vt", "vx", "vz",
    "xb", "xc", "xd", "xf", "xg", "xh", "xj", "xk", "xm", "xn", "xp", "xq", "xs", "xt", "xv", "xz",
    // Impossible vowel starts
    "yo", "ya", "yi", "yu", "ou", "ea"
};

static IMPOSSIBLE_3_LETTER_PREFIXES: phf::Set<&'static str> = phf_set! {
    "str", "spr", "spl", "scr", "shr", "squ", "stw", "swr",
    "sch", "scl", "skr", "skw", "sph", "sth",
    "thr", "chr", "phr",
    "dge", "dgi", "kni", "pne", "psy", "gho", "ghu", "wri", "wro", "wra",
    "ght", "ghr", "ghl", "ghw",
    "ntr", "mpr", "xtr",
    "gra", "gre", "gri", "gro", "gru", "gry",
    "gla", "gle", "gli", "glo", "glu", "gly",
    "bra", "bre", "bri", "bro", "bru", "bry",
    "bla", "ble", "bli", "blo", "blu", "bly",
    "dra", "dre", "dri", "dro", "dru", "dry",
    "cra", "cre", "cri", "cro", "cru", "cry",
    "cla", "cle", "cli", "clo", "clu", "cly",
    "pra", "pre", "pri", "pro", "pru", "pry",
    "pla", "ple", "pli", "plo", "plu", "ply",
    "fra", "fre", "fri", "fro", "fru", "fry",
    "fla", "fle", "fli", "flo", "flu", "fly",
    "wre", "wru", "yea"
};

static IMPOSSIBLE_4_LETTER_PREFIXES: phf::Set<&'static str> = phf_set! {
    "schr", "schw", "schn", "schm", "schl",
    "stra", "stre", "stri", "stro", "stru", "stry",
    "spra", "spre", "spri", "spro", "spru", "spry",
    "scra", "scre", "scri", "scro", "scru", "scry",
    "spla", "sple", "spli", "splo", "splu",
    "squa", "sque", "squi", "squo",
    "thra", "thre", "thri", "thro", "thru", "thry",
    "chra", "chre", "chri", "chro", "chru",
    "phra", "phre", "phri", "phro",
    "shra", "shre", "shri", "shro", "shru",
    "psyc", "pneu", "ghri", "thei"
};

/// Lowercases an ASCII word into a stack buffer and returns the UTF-8 slice (or None if non-ASCII/too long).
#[inline]
fn ascii_lower_stack<'a>(s: &str, buf: &'a mut [u8; 64]) -> Option<&'a str> {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.len() > buf.len() || !trimmed.is_ascii() {
        return None;
    }
    for (i, b) in trimmed.bytes().enumerate() {
        buf[i] = b.to_ascii_lowercase();
    }
    std::str::from_utf8(&buf[..trimmed.len()]).ok()
}

#[inline]
pub fn is_custom_or_impossible_char(ch: char) -> bool {
    matches!(ch.to_ascii_lowercase(), 'f' | 'j' | 'w' | 'z')
}

#[inline]
fn is_custom_consonant(ch: u8, allow_zfwj: bool) -> bool {
    allow_zfwj && matches!(ch, b'z' | b'f' | b'w' | b'j')
}

pub fn starts_with_impossible_vietnamese_cluster(word: &str, allow_zfwj: bool) -> bool {
    let mut buf = [0u8; 64];
    let lower = if let Some(s) = ascii_lower_stack(word, &mut buf) {
        s
    } else {
        // Fallback for non-ASCII Vietnamese output words (which already have Vietnamese chars).
        let trimmed = word.trim();
        let Some(first) = trimmed.chars().next() else {
            return false;
        };
        let lower_first = first.to_ascii_lowercase();
        if matches!(lower_first, 'f' | 'j' | 'w' | 'z') && !(allow_zfwj && first.is_ascii()) {
            return true;
        }
        return false;
    };

    let bytes = lower.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let first = bytes[0];
    if matches!(first, b'f' | b'j' | b'w' | b'z') && !is_custom_consonant(first, allow_zfwj) {
        return true;
    }
    if bytes.len() < 2 {
        return false;
    }

    let skip_prefix = is_custom_consonant(first, allow_zfwj);
    if !skip_prefix && IMPOSSIBLE_2_LETTER_PREFIXES.contains(&lower[..2]) {
        return true;
    }
    if bytes.len() >= 3 && !skip_prefix && IMPOSSIBLE_3_LETTER_PREFIXES.contains(&lower[..3]) {
        return true;
    }
    if bytes.len() >= 4 && !skip_prefix && IMPOSSIBLE_4_LETTER_PREFIXES.contains(&lower[..4]) {
        return true;
    }
    false
}

/// Checks if raw ASCII input starts with a valid Telex/VNI double pattern (`dd`, `d9`, `cc`...).
#[inline]
pub fn is_valid_vietnamese_input_sequence(input: &str, method: InputMethod) -> bool {
    let mut buf = [0u8; 64];
    let Some(lower) = ascii_lower_stack(input, &mut buf) else {
        return false;
    };
    if lower.len() < 2 {
        return false;
    }
    let prefix2 = &lower[..2];
    match method {
        InputMethod::Telex
        | InputMethod::SimpleTelex1
        | InputMethod::SimpleTelex2
        | InputMethod::Adaptive => VALID_TELEX_STARTING_PATTERNS.contains(prefix2),
        InputMethod::Vni => VALID_VNI_STARTING_PATTERNS.contains(prefix2),
    }
}

/// Returns `true` if raw keystroke input starts with a pattern that cannot start any valid Vietnamese word.
pub fn is_definitely_not_vietnamese_for_raw_input(
    raw: &str,
    method: InputMethod,
    allow_zfwj: bool,
) -> bool {
    if is_valid_vietnamese_input_sequence(raw, method) {
        return false;
    }
    let mut buf = [0u8; 64];
    let Some(lower) = ascii_lower_stack(raw, &mut buf) else {
        return starts_with_impossible_vietnamese_cluster(raw, allow_zfwj);
    };

    let supports_standalone_w = matches!(
        method,
        InputMethod::Telex | InputMethod::SimpleTelex2 | InputMethod::Adaptive
    );
    if supports_standalone_w {
        if lower.starts_with('w') {
            return false;
        }
        if lower.len() >= 2 && CONSONANT_W_CLUSTERS.contains(&lower[..2]) {
            return false;
        }
        if lower.len() >= 3 && DIGRAPH_W_CLUSTERS.contains(&lower[..3]) {
            return false;
        }
    }

    starts_with_impossible_vietnamese_cluster(lower, allow_zfwj)
}

/// Fast mid-word check used when `instant_restore_on_wrong_spelling` is active.
pub fn has_english_start_pattern(word: &str) -> bool {
    let trimmed = word.trim();
    if trimmed.chars().count() < 2 {
        return false;
    }
    let lower = trimmed.to_lowercase();
    let chars: Vec<char> = lower.chars().collect();
    if chars[..chars.len() - 1]
        .iter()
        .any(|c| matches!(c, 'f' | 'j' | 'z'))
    {
        return true;
    }
    if starts_with_impossible_vietnamese_cluster(&lower, false) {
        return true;
    }
    false
}

/// Complete final-word check matching XKey `isDefinitelyEnglish`.
pub fn is_definitely_english(word: &str) -> bool {
    let trimmed = word.trim();
    if trimmed.chars().count() < 2 {
        return false;
    }
    let lower = trimmed.to_lowercase();

    if starts_with_impossible_vietnamese_cluster(&lower, false) {
        return true;
    }
    if lower.contains(['f', 'j', 'z']) {
        return true;
    }
    let char_len = lower.chars().count();
    if char_len > 2 && lower.ends_with('s') {
        return true;
    }
    if let Some(last) = lower.chars().last() {
        if matches!(last, 'b' | 'd' | 'g' | 'k' | 'l' | 'r' | 'v' | 'x') {
            return true;
        }
    }
    if char_len >= 3 {
        const FINAL_CLUSTERS: &[&str] = &[
            "ck", "sk", "nk", "lk", "rk", "ct", "ft", "pt", "xt", "lt", "st", "lp", "mp", "sp",
            "nd", "ld", "rd", "nt", "lf", "lm", "lb", "rb", "rm",
        ];
        if FINAL_CLUSTERS.iter().any(|c| lower.ends_with(c)) {
            return true;
        }
    }
    if char_len >= 3 {
        const DOUBLES: &[&str] = &["bb", "ff", "hh", "jj", "ll", "mm", "rr", "ss", "vv", "zz"];
        if DOUBLES.iter().any(|d| lower.contains(d)) {
            return true;
        }
    }
    if char_len >= 4 {
        const SUFFIXES: &[&str] = &[
            "tion", "sion", "ing", "ed", "ness", "ment", "able", "ible", "ful", "less", "ity",
            "ous", "ive", "or",
        ];
        if SUFFIXES.iter().any(|s| lower.ends_with(s)) {
            return true;
        }
    }
    // Silent end patterns & mid-word 'x' & 'q' without 'u'
    if ["mb", "lm", "gn", "bt"].iter().any(|s| lower.ends_with(s)) {
        return true;
    }
    if ["kn", "wr", "ps", "pn"]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        return true;
    }
    if char_len > 3 {
        const COMBOS: &[&str] = &["ough", "eigh", "augh", "eau", "iew", "ow", "aw", "ies"];
        if COMBOS.iter().any(|c| lower.contains(c)) {
            return true;
        }
    }
    let chars: Vec<char> = lower.chars().collect();
    if chars.len() >= 3 && chars[1..chars.len() - 1].contains(&'x') {
        return true;
    }
    for (idx, &ch) in chars.iter().enumerate() {
        if ch == 'q' && chars.get(idx + 1) != Some(&'u') {
            return true;
        }
    }
    if chars.len() >= 3 && lower.contains("io") && !lower.contains("iô") && !lower.contains("iơ")
    {
        return true;
    }

    // Rule 8: 3+ consecutive ASCII consonants after collapsing Vietnamese digraphs
    let collapsed = lower
        .replace("ngh", "_")
        .replace("ng", "_")
        .replace("nh", "_")
        .replace("ch", "_")
        .replace("th", "_")
        .replace("kh", "_")
        .replace("ph", "_")
        .replace("tr", "_")
        .replace("gi", "_")
        .replace("qu", "_");
    let mut run = 0usize;
    for ch in collapsed.chars() {
        if matches!(
            ch,
            'b' | 'c'
                | 'd'
                | 'f'
                | 'g'
                | 'h'
                | 'j'
                | 'k'
                | 'l'
                | 'm'
                | 'n'
                | 'p'
                | 'q'
                | 'r'
                | 's'
                | 't'
                | 'v'
                | 'w'
                | 'x'
                | 'y'
                | 'z'
        ) {
            // Match exact Swift regex `[bcdfghjklmnpqrstvwxyz]{3,}` (excluding 'y' so check non-y)
            let _ = ch;
        }
        if matches!(
            ch,
            'b' | 'c'
                | 'd'
                | 'f'
                | 'g'
                | 'h'
                | 'j'
                | 'k'
                | 'l'
                | 'm'
                | 'n'
                | 'p'
                | 'q'
                | 'r'
                | 's'
                | 't'
                | 'v'
                | 'w'
                | 'x'
                | 'z'
        ) {
            run += 1;
            if run >= 3 {
                return true;
            }
        } else {
            run = 0;
        }
    }

    false
}
