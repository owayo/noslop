//! エスケープと HTML 実体参照を一件ずつ復号し、原文の範囲を保つ。

use super::{Builder, CodeLanguage};
use crate::diagnostic::Span;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Raw,
    Escaped(CodeLanguage),
    BashDouble,
    SwiftRaw(usize),
    YamlSingle,
    Single(char, char),
    Verbatim,
    Html,
    Css,
}

pub(super) fn append(
    source: &str,
    span: Span,
    mode: Mode,
    builder: &mut Builder,
    out: &mut Vec<crate::document::Block>,
) {
    let s = &source[span.range()];
    let mut at = 0;
    let mut plain = 0;
    let swift_prefix = match mode {
        Mode::SwiftRaw(hash) => format!("\\{}", "#".repeat(hash)),
        _ => String::new(),
    };
    while at < s.len() {
        let c = s[at..].chars().next().unwrap();
        // 値をそのまま読むときは、原文の行の終わり (CRLF と単独の CR) を、値に入る LF に直す。
        // Rust・Python は原文の CRLF を LF として読み、JavaScript のテンプレートは CRLF と CR を
        // LF にする。行継続の後ろの行の終わりは、下のエスケープの側で除く
        if builder.keep_all && c == '\r' {
            builder.exact(source, Span::new(span.start + plain, span.start + at));
            let len = if s[at..].starts_with("\r\n") { 2 } else { 1 };
            builder.opaque("\n", Span::new(span.start + at, span.start + at + len));
            at += len;
            plain = at;
            continue;
        }
        let special = match mode {
            Mode::Raw => false,
            Mode::Html => c == '&',
            Mode::Verbatim => s[at..].starts_with("\"\""),
            Mode::YamlSingle => s[at..].starts_with("''"),
            Mode::SwiftRaw(_) => s[at..].starts_with(&swift_prefix),
            _ => c == '\\',
        };
        if !special {
            at += c.len_utf8();
            continue;
        }
        builder.exact(source, Span::new(span.start + plain, span.start + at));
        if mode == Mode::Escaped(CodeLanguage::Go) && byte_escape(&s[at..]).is_some() {
            let mut bytes = Vec::new();
            let mut spans = Vec::new();
            while let Some((len, byte)) = byte_escape(&s[at..]) {
                bytes.push(byte);
                spans.push(Span::new(span.start + at, span.start + at + len));
                at += len;
            }
            append_bytes(&bytes, &spans, builder, out);
            plain = at;
            continue;
        }
        let decoded = match mode {
            Mode::Html => crate::html::text::entity(&s[at..]),
            Mode::Verbatim => Some((2, "\"".to_string())),
            Mode::YamlSingle => Some((2, "'".to_string())),
            Mode::SwiftRaw(_) => escape(&s[at..], CodeLanguage::Swift, swift_prefix.len()),
            Mode::BashDouble => s[at + 1..]
                .chars()
                .next()
                .filter(|c| matches!(c, '$' | '`' | '"' | '\\' | '\n'))
                .map(|c| {
                    (
                        1 + c.len_utf8(),
                        if c == '\n' {
                            String::new()
                        } else {
                            c.to_string()
                        },
                    )
                }),
            Mode::Single(open, close) => {
                let next = s[at + 1..].chars().next();
                next.filter(|c| *c == '\\' || *c == open || *c == close)
                    .map(|c| (1 + c.len_utf8(), c.to_string()))
            }
            Mode::Css => css_escape(&s[at..]),
            // 値をそのまま読むときは、実行時の値が 1 つに決まるエスケープだけを読む
            Mode::Escaped(lang) if builder.keep_all => settled(&s[at..], lang),
            Mode::Escaped(lang) => escape(&s[at..], lang, 1),
            Mode::Raw => None,
        };
        if let Some((len, value)) = decoded {
            builder.opaque(&value, Span::new(span.start + at, span.start + at + len));
            at += len;
        } else if matches!(mode, Mode::Html | Mode::Single(_, _) | Mode::BashDouble) {
            builder.exact(
                source,
                Span::new(span.start + at, span.start + at + c.len_utf8()),
            );
            at += c.len_utf8();
        } else {
            // 不明なエスケープを越えて語句を作らない。
            builder.finish(out);
            at += c.len_utf8();
            if let Some(next) = s[at..].chars().next() {
                at += next.len_utf8();
            }
        }
        plain = at;
    }
    builder.exact(source, Span::new(span.start + plain, span.end));
}

fn hex(s: &str, n: usize) -> Option<u32> {
    let value = s.get(..n)?;
    value
        .chars()
        .all(|c| c.is_ascii_hexdigit())
        .then(|| u32::from_str_radix(value, 16).ok())
        .flatten()
}

fn escape(s: &str, lang: CodeLanguage, prefix_len: usize) -> Option<(usize, String)> {
    use CodeLanguage::*;
    let tail = s.get(prefix_len..)?;
    if let Some(len) = continuation(tail, lang) {
        return Some((prefix_len + len, String::new()));
    }
    let c = tail.chars().next()?;
    let basic = match c {
        'n' => Some('\n'),
        'r' => Some('\r'),
        't' => Some('\t'),
        'b' => Some('\u{8}'),
        'f' => Some('\u{c}'),
        'v' => Some('\u{b}'),
        'a' => Some('\u{7}'),
        'e' => Some('\u{1b}'),
        // Java の \s は空白。YAML の \_ \N \L \P は、改行しない空白・次行・行区切り・段落区切り
        's' => Some(' '),
        '_' => Some('\u{a0}'),
        'N' => Some('\u{85}'),
        'L' => Some('\u{2028}'),
        'P' => Some('\u{2029}'),
        '\\' | '\'' | '"' | '`' | '/' | '$' | ' ' | '\t' => Some(c),
        _ => None,
    };
    // 言語の仕様にある 1 字のエスケープ。ここにない字は不明なエスケープとして文言を切る。
    let allowed = match lang {
        Rust => "nrt0\\\"'",
        Java => "nrtbfs\\\"'",
        CSharp => "nrtbfave\\\"'",
        Kotlin => "nrtbf\\\"'$",
        Toml => "nrtbf\\\"",
        Go => "abfnrtv\\\"'",
        Swift => "nrt0\\\"'",
        Php => "nrtvef\\\"$",
        Python => "abfnrtv\\\"'",
        Yaml => "abefnrtv\\\"/ \t_NLP",
        _ => "abefnrtv\\\"'`/$",
    };
    if let Some(value) = basic.filter(|_| allowed.contains(c)) {
        return Some((prefix_len + 1, value.to_string()));
    }
    if c == '0'
        && matches!(
            lang,
            Rust | Swift | JavaScript | TypeScript | Tsx | CSharp | Yaml
        )
    {
        return Some((prefix_len + 1, "\0".to_string()));
    }
    if c == '\n' {
        return Some((prefix_len + 1, String::new()));
    }
    if c == '\r' && tail.starts_with("\r\n") {
        return Some((prefix_len + 2, String::new()));
    }
    if c == 'u'
        && tail.starts_with("u{")
        && matches!(
            lang,
            Rust | JavaScript | TypeScript | Tsx | Ruby | Php | Swift | Lua
        )
    {
        if lang == Ruby {
            return ruby_unicode(s);
        }
        // 数字以外が現れたら打ち切る。不正なエスケープごとに遠くの閉じ括弧を探さない。
        let digits = &tail[2..];
        let len = digits.bytes().take_while(u8::is_ascii_hexdigit).count();
        if digits.as_bytes().get(len) != Some(&b'}') {
            return None;
        }
        let value = u32::from_str_radix(&digits[..len], 16).ok()?;
        return Some((prefix_len + 3 + len, char::from_u32(value)?.to_string()));
    }
    let (digits, start) = match c {
        'u' if !matches!(lang, Rust | Php | Swift | Lua) => (4, prefix_len + 1),
        'U' if matches!(
            lang,
            Python | Go | C | Cpp | CSharp | Ruby | Bash | Yaml | Toml
        ) =>
        {
            (8, prefix_len + 1)
        }
        'x' if matches!(
            lang,
            Rust | JavaScript
                | TypeScript
                | Tsx
                | Python
                | Go
                | C
                | Cpp
                | CSharp
                | Ruby
                | Php
                | Bash
                | Yaml
                | Lua
        ) =>
        {
            (2, prefix_len + 1)
        }
        _ => (0, 0),
    };
    if digits > 0 {
        let digits = if c == 'x' && matches!(lang, CSharp | C | Cpp | Php | Ruby | Bash) {
            let max = if lang == CSharp {
                4
            } else if matches!(lang, C | Cpp) {
                usize::MAX
            } else {
                2
            };
            let n = s[start..]
                .bytes()
                .take(max)
                .take_while(u8::is_ascii_hexdigit)
                .count();
            if n == 0 {
                return None;
            }
            n
        } else {
            digits
        };
        let value = hex(s.get(start..)?, digits)?;
        let mut len = digits + start;
        let value = if (0xD800..=0xDBFF).contains(&value)
            && matches!(lang, JavaScript | TypeScript | Tsx | Java | CSharp)
            && s.get(len..)?.starts_with("\\u")
        {
            let low = hex(s.get(len + 2..)?, 4)?;
            if !(0xDC00..=0xDFFF).contains(&low) {
                return None;
            }
            len += 6;
            0x10000 + ((value - 0xD800) << 10) + low - 0xDC00
        } else {
            value
        };
        return Some((len, char::from_u32(value)?.to_string()));
    }
    if matches!(c, '0'..='7') && matches!(lang, Python | C | Cpp | Java | Ruby | Php | Bash) {
        let digits = tail
            .bytes()
            .take(3)
            .take_while(|b| matches!(b, b'0'..=b'7'))
            .count();
        let value = u32::from_str_radix(&tail[..digits], 8).ok()?;
        return Some((prefix_len + digits, char::from_u32(value)?.to_string()));
    }
    None
}

/// 値をそのまま読むとき (`keep_all`) のエスケープ (`s` はバックスラッシュから)。
///
/// 通常の取り出しは、読めないエスケープで断片を切れば済む。値の全体を読むときは、実行時の値が
/// 1 つに決まるエスケープだけを読み、ほかは `None` を返す (その値は読まない)。通常の取り出しの
/// 読み方 ([`escape`]) は変えない。
///
/// - JavaScript・TypeScript・TSX: 文字列とテンプレートに共通で、厳格モードでも同じ値になるもの
///   だけを読む。行の終わり (LF・CRLF・単独の CR・U+2028・U+2029) の前のバックスラッシュは、
///   行継続として消える。数字のエスケープは、数字の続かない `\0` (NUL) だけ (古い 8 進の
///   エスケープと `\8`・`\9` は、厳格モードとテンプレートでは構文の誤りになる)。意味の決まって
///   いない字のエスケープは、その字そのもの (`\a` は `a`)。書き損じた `\x`・`\u` は読まない
/// - Python: 原文の行の終わりを LF にそろえてから読むので、単独の CR の前のバックスラッシュも
///   行継続になる
/// - Rust: `\x` は `7F` まで、`\u{…}` は 6 桁まで (文法はそれより広く受け付けるが、文字列には
///   書けない)
fn settled(s: &str, lang: CodeLanguage) -> Option<(usize, String)> {
    use CodeLanguage::*;
    let tail = s.get(1..)?;
    let c = tail.chars().next()?;
    let lone_cr = c == '\r' && !tail.starts_with("\r\n");
    match lang {
        JavaScript | TypeScript | Tsx => match c {
            _ if lone_cr => Some((2, String::new())),
            '\u{2028}' | '\u{2029}' => Some((1 + c.len_utf8(), String::new())),
            '0'..='9' => {
                let followed = tail.as_bytes().get(1).is_some_and(u8::is_ascii_digit);
                (c == '0' && !followed).then(|| (2, "\0".to_string()))
            }
            // 制御文字になる字、数値のエスケープ、LF・CRLF の行継続は、通常の読み方と同じ
            'b' | 'f' | 'n' | 'r' | 't' | 'v' | 'x' | 'u' | '\n' | '\r' => escape(s, lang, 1),
            _ => Some((1 + c.len_utf8(), c.to_string())),
        },
        Python if lone_cr => Some((2, String::new())),
        Rust if c == 'x' => escape(s, lang, 1).filter(|(_, value)| value.is_ascii()),
        Rust if c == 'u' => {
            let digits = tail.get(2..)?;
            let len = digits.bytes().take_while(u8::is_ascii_hexdigit).count();
            (len <= 6).then(|| escape(s, lang, 1)).flatten()
        }
        _ => escape(s, lang, 1),
    }
}

/// Ruby は一つの波括弧に複数の符号位置を書ける。空の波括弧は空文字列になる。
fn ruby_unicode(s: &str) -> Option<(usize, String)> {
    let mut at = 3;
    let mut value = String::new();
    loop {
        // LF は許されない。VT は Rust の is_ascii_whitespace には含まれない。
        let whitespace = |b: &u8| matches!(b, b' ' | b'\t' | b'\r' | 0x0b | 0x0c);
        at += s.get(at..)?.bytes().take_while(whitespace).count();
        if s.as_bytes().get(at) == Some(&b'}') {
            return Some((at + 1, value));
        }
        let digits = s
            .get(at..)?
            .bytes()
            .take_while(u8::is_ascii_hexdigit)
            .count();
        if !(1..=6).contains(&digits) {
            return None;
        }
        value.push(char::from_u32(hex(&s[at..], digits)?)?);
        at += digits;
        let next = s.as_bytes().get(at)?;
        if *next != b'}' && !whitespace(next) {
            return None;
        }
    }
}

/// Rust・TOML の行継続は字下げと後続の空行も除く。Unicode の空白は本文に残す。
fn continuation(tail: &str, lang: CodeLanguage) -> Option<usize> {
    let next = match lang {
        CodeLanguage::Rust => tail,
        // TOML はバックスラッシュと改行の間の空白・タブも許す。
        CodeLanguage::Toml => tail.trim_start_matches([' ', '\t']),
        _ => return None,
    };
    if !next.starts_with('\n') && !next.starts_with("\r\n") {
        return None;
    }
    Some(tail.len() - tail.trim_start_matches([' ', '\t', '\n', '\r']).len())
}

fn css_escape(s: &str) -> Option<(usize, String)> {
    let digits = s[1..]
        .bytes()
        .take(6)
        .take_while(u8::is_ascii_hexdigit)
        .count();
    if digits > 0 {
        let value = u32::from_str_radix(&s[1..1 + digits], 16).ok()?;
        let mut len = 1 + digits;
        // CSS の空白だけを終端として消費する。入力の CRLF は一つの改行に相当する。
        if s[len..].starts_with("\r\n") {
            len += 2;
        } else if matches!(
            s.as_bytes().get(len),
            Some(b' ' | b'\t' | b'\n' | b'\r' | 12)
        ) {
            len += 1;
        }
        let c = if value == 0 {
            '\u{fffd}'
        } else {
            char::from_u32(value).unwrap_or('\u{fffd}')
        };
        return Some((len, c.to_string()));
    }
    let c = s[1..].chars().next()?;
    if c == '\r' && s.starts_with("\\\r\n") {
        return Some((3, String::new()));
    }
    if matches!(c, '\n' | '\r' | '\u{c}') {
        return Some((2, String::new()));
    }
    Some((1 + c.len_utf8(), c.to_string()))
}

/// HTML は ASCII の空白を折り畳む。JSX は行ごとの字下げと空行を外す。
pub(super) fn markup(
    source: &str,
    span: Span,
    jsx: bool,
    builder: &mut Builder,
    out: &mut Vec<crate::document::Block>,
) {
    if !jsx {
        crate::html::text::markup(source, span, builder);
        return;
    }
    let s = &source[span.range()];
    let lines: Vec<_> = s.split('\n').collect();
    let last_nonempty = lines
        .iter()
        .rposition(|l| !l.trim_matches([' ', '\t', '\r']).is_empty());
    let mut offset = span.start;
    for (i, line) in lines.iter().enumerate() {
        let line = line.trim_end_matches('\r');
        let left = if i == 0 {
            0
        } else {
            line.len() - line.trim_start_matches([' ', '\t']).len()
        };
        let right = if i + 1 == lines.len() {
            line.len()
        } else {
            line.trim_end_matches([' ', '\t']).len()
        };
        if left < right {
            let mut at = offset + left;
            for (j, c) in source[at..offset + right].char_indices() {
                if c == '\t' {
                    let end = offset + left + j;
                    append(source, Span::new(at, end), Mode::Html, builder, out);
                    builder.opaque(" ", Span::new(end, end + 1));
                    at = end + 1;
                }
            }
            append(
                source,
                Span::new(at, offset + right),
                Mode::Html,
                builder,
                out,
            );
            if Some(i) != last_nonempty {
                builder.opaque(
                    " ",
                    Span::new(offset + right, (offset + line.len() + 1).min(span.end)),
                );
            }
        }
        offset += lines[i].len() + 1;
    }
}

/// Go の数値エスケープは Unicode 符号位置ではなく文字列のバイトを指定する。
fn byte_escape(s: &str) -> Option<(usize, u8)> {
    if s.starts_with("\\x") {
        return Some((4, hex(s.get(2..)?, 2)?.try_into().ok()?));
    }
    if s.starts_with('\\') {
        let digits = s.get(1..4)?;
        if digits.bytes().all(|b| matches!(b, b'0'..=b'7')) {
            return Some((4, u8::from_str_radix(digits, 8).ok()?));
        }
    }
    None
}

fn append_bytes(
    bytes: &[u8],
    spans: &[Span],
    b: &mut Builder,
    out: &mut Vec<crate::document::Block>,
) {
    let mut at = 0;
    while at < bytes.len() {
        let (valid, skip) = match std::str::from_utf8(&bytes[at..]) {
            Ok(s) => (s, 0),
            Err(e) => (
                std::str::from_utf8(&bytes[at..at + e.valid_up_to()]).unwrap(),
                e.error_len().unwrap_or(bytes.len() - at - e.valid_up_to()),
            ),
        };
        for (i, c) in valid.char_indices() {
            b.opaque(
                &c.to_string(),
                Span::new(spans[at + i].start, spans[at + i + c.len_utf8() - 1].end),
            );
        }
        at += valid.len();
        if skip > 0 {
            b.finish(out);
            at += skip;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ruby_braced_unicode_checks_each_codepoint_and_separator() {
        for separator in [" ", "\t", "\r", "\u{b}", "\u{c}"] {
            let source = format!("\\u{{{separator}4fdd{separator}5b58{separator}}}");
            assert_eq!(
                escape(&source, CodeLanguage::Ruby, 1),
                Some((source.len(), "保存".to_string())),
                "{source:?}"
            );
        }
        for (source, expected) in [
            (r"\u{4fdd 5b58}", "保存"),
            (r"\u{}", ""),
            (r"\u{ }", ""),
            (r"\u{0 10ffff}", "\0\u{10ffff}"),
        ] {
            assert_eq!(
                escape(source, CodeLanguage::Ruby, 1),
                Some((source.len(), expected.to_string())),
                "{source}"
            );
        }
        for source in [
            r"\u{4fdd +5b58}",
            r"\u{4fdd D800}",
            r"\u{4fdd 110000}",
            r"\u{0004fdd}",
            r"\u{4_fdd}",
            r"\u{4fdd 5b58",
            "\\u{4fdd\n5b58}",
            "\\u{4fdd\u{a0}5b58}",
            "\\u{4fdd\u{3000}5b58}",
        ] {
            assert_eq!(escape(source, CodeLanguage::Ruby, 1), None, "{source}");
        }
        for lang in [
            CodeLanguage::Rust,
            CodeLanguage::JavaScript,
            CodeLanguage::Swift,
        ] {
            assert_eq!(escape(r"\u{4fdd 5b58}", lang, 1), None, "{lang:?}");
        }
    }

    #[test]
    fn braced_unicode_requires_hex_digits_before_the_closing_brace() {
        for (source, lang, prefix, expected) in [
            (r"\u{672c}", CodeLanguage::Rust, 1, Some((8, "本".into()))),
            (
                r"\##u{672c}",
                CodeLanguage::Swift,
                3,
                Some((10, "本".into())),
            ),
            (r"\u{+672c}", CodeLanguage::Rust, 1, None),
            (r"\#u{+672c}", CodeLanguage::Swift, 2, None),
            (r"\u{}", CodeLanguage::Rust, 1, None),
            (r"\u{D800}", CodeLanguage::Rust, 1, None),
            (r"\u{110000}", CodeLanguage::Rust, 1, None),
            (r"\u{67x}", CodeLanguage::JavaScript, 1, None),
            (r"\##u{672c", CodeLanguage::Swift, 3, None),
        ] {
            assert_eq!(escape(source, lang, prefix), expected, "{source}");
        }
        let source = format!("\\#u{{{}}}", r"\#u{".repeat(16_384));
        assert_eq!(escape(&source, CodeLanguage::Swift, 2), None);
    }
}
