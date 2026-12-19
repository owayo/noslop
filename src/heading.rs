//! 見出しの形 (コロン型・問い型・番号型) の分類。
//!
//! 生成された文書は、見出しを 1 つの型に流し込みがちになる (「背景: 〜」「課題: 〜」、
//! 「〜とは？」の連続など)。S07 は文書の中での型の偏りを、`noslop diff` は改稿で型が
//! 1 つにそろったかを見るので、分類はここに 1 つだけ置く。

use std::sync::LazyLock;

use regex::Regex;

use crate::text;

/// 番号型の見出し: 「1.」「1.2 」「第1」「第三章」「ステップ1」「①」「(1)」で始まる。
///
/// 「第三者」のような語を拾わないよう、漢数字の「第〜」は章・節などが続くときだけにする。
static NUMBERED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)^(?:",
        r"[0-9０-９]+(?:[.．\-－][0-9０-９]+)*[.．)）、:：]",
        r"|[0-9０-９]+(?:[.．\-－][0-9０-９]+)+(?:\s|$)",
        r"|第\s*[0-9０-９]+",
        r"|第\s*[一二三四五六七八九十百]+\s*[章節部回条項段歩]",
        r"|(?:step|phase|ステップ|フェーズ|ステージ)\s*[0-9０-９一二三四五六七八九十]",
        r"|[①-⑳]",
        r"|[(（][0-9０-９]+[)）]",
        r")"
    ))
    .expect("numbered heading regex")
});

/// 「X: Y」「X：Y」のうち、ラベルが 1〜30 文字で、説明がスラッシュで始まらないもの。
fn has_colon_label(heading: &str) -> bool {
    for (i, c) in heading.char_indices().take(31) {
        if !matches!(c, ':' | '：') {
            continue;
        }
        let rest = &heading[i + c.len_utf8()..];
        // 「10:00 開場: 正面玄関」のように、時刻や比の後にも区切りがありうる。
        if heading[..i].ends_with(text::is_digit) && rest.starts_with(text::is_digit) {
            continue;
        }
        let body = rest.trim_start();
        return i > 0 && !body.is_empty() && !body.starts_with('/');
    }
    false
}

/// 問い型の見出しの終わり方。
static QUESTION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:[？?]|とは|のか|何か|でしょうか)$").expect("question heading regex")
});

/// 見出しの形。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeadingShape {
    /// 「背景: 電話が〜」のようにコロンでラベルと本文を分ける。
    Colon,
    /// 「〜とは？」「なぜ〜のか」のような問い。
    Question,
    /// 「1. 〜」「第 2 章」「ステップ 3」のような番号つき。
    Numbered,
    /// どの型でもない見出し。
    Plain,
}

impl HeadingShape {
    /// 偏りを数える型 (どの型でもない見出しは除く)。
    pub const TEMPLATES: [HeadingShape; 3] = [Self::Colon, Self::Question, Self::Numbered];

    /// 見出しの本文を分類する。番号型・コロン型・問い型の順に当てる。
    pub fn of(heading: &str) -> Self {
        let heading = heading.trim();
        // 番号の直後のコロンに数字が続くときは、時刻や比の一部とみなす。
        if let Some(m) = NUMBERED_RE.find(heading)
            && !(m.as_str().ends_with([':', '：'])
                && heading[m.end()..].starts_with(text::is_digit))
        {
            return Self::Numbered;
        }
        if has_colon_label(heading) {
            return Self::Colon;
        }
        let body =
            heading.trim_end_matches(|c: char| c.is_whitespace() || text::is_closing_bracket(c));
        if QUESTION_RE.is_match(body) {
            return Self::Question;
        }
        Self::Plain
    }

    /// JSON などに出す識別子。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Colon => "colon",
            Self::Question => "question",
            Self::Numbered => "numbered",
            Self::Plain => "plain",
        }
    }

    /// 利用者向けの名前。
    pub fn label(self) -> &'static str {
        match self {
            Self::Colon => "「X: Y」のコロン型",
            Self::Question => "「〜とは」「〜？」の問い型",
            Self::Numbered => "「1.」「ステップ1」の番号型",
            Self::Plain => "型のない見出し",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_colons_still_count_toward_the_label_length() {
        for (n, shape) in [(25, HeadingShape::Colon), (26, HeadingShape::Plain)] {
            let heading = format!("10:00{}: 説明", "あ".repeat(n));
            assert_eq!(HeadingShape::of(&heading), shape);
        }
    }

    #[test]
    fn classifies_heading_shapes() {
        use HeadingShape as H;
        for (heading, shape) in [
            ("1. 概要", H::Numbered),
            ("1: 準備", H::Numbered),
            ("1: 2030年の計画", H::Numbered),
            ("1:2030年の計画", H::Plain),
            ("２：手順", H::Numbered),
            ("1.2: 設定", H::Numbered),
            ("1. 10:00 開場", H::Numbered),
            ("1.2 詳しい手順", H::Numbered),
            ("第1章 背景", H::Numbered),
            ("第 2 章 設計", H::Numbered),
            ("第三章 課題", H::Numbered),
            ("ステップ2: 設定", H::Numbered),
            ("Phase 1 準備", H::Numbered),
            ("①準備", H::Numbered),
            ("(3) 注意", H::Numbered),
            ("背景: なぜ今なのか", H::Colon),
            ("設定：環境変数", H::Colon),
            ("C#: 入門", H::Colon),
            ("10:00 背景: なぜ今なのか", H::Colon),
            ("１０：００〜１１:３０　配合：水と粉は 2:1", H::Colon),
            ("開始: 10:00", H::Colon),
            ("10:00 開場", H::Plain),
            ("１０：００ 開場", H::Plain),
            ("開場（10:00-10:05）", H::Plain),
            ("開場（10：00〜10：05）", H::Plain),
            ("水と粉を 2:1 で混ぜる", H::Plain),
            ("１６:9 の画面", H::Plain),
            ("10:00 に何が始まる？", H::Question),
            ("10:00 https://example.com", H::Plain),
            ("RAGとは", H::Question),
            ("なぜ遅いのか", H::Question),
            ("何が変わる？", H::Question),
            ("「なぜ手入力が残るのか」", H::Question),
            ("2024年の振り返り", H::Plain),
            ("3 つの理由", H::Plain),
            ("第三者の視点", H::Plain),
            ("https://example.com の使い方", H::Plain),
            ("導入", H::Plain),
        ] {
            assert_eq!(HeadingShape::of(heading), shape, "{heading}");
        }
    }
}
