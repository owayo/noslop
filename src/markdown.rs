//! Markdown をブロックの列に変換する。
//!
//! 解析用テキストには地の文として読まれる文字だけを残す。
//!
//! - コードブロック・数式ブロックと、文書の先頭の front matter は捨てる
//!   (front matter は先頭にあるものだけ。途中の `---` は区切り線か見出しの下線として読む)
//! - インラインコード・数式・画像・自動リンクはプレースホルダ 1 字に畳む
//! - 太字・リンクなどの装飾記号は取り除き、装飾の範囲は [`InlineMark`] に残す
//! - ソフト改行は日本語どうしの間なら何も入れず、英数字が隣り合うなら空白 1 つにする
//! - HTML ブロックはタグとコード・非表示要素を除いた本文だけを読む
//!
//! 抑制コメントは HTML ブロックとインライン HTML からだけ読む (コードブロック内の
//! 記法例を誤って抑制として扱わないため)。

use std::ops::Range;
use std::sync::LazyLock;

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd};
use regex::Regex;

use crate::diagnostic::Span;
use crate::directive;
use crate::document::{Block, BlockKind, Directive, InlineMark, MarkKind, TextMap};
use crate::text::{self, PLACEHOLDER};

/// pulldown-cmark の拡張記法。
///
/// メタデータブロック (`ENABLE_YAML_STYLE_METADATA_BLOCKS` など) は有効にしない。
/// pulldown-cmark はこれを文書の途中にも当てるため、段落の直後でない `---` の行から
/// 次の `---` か `...` の行までの本文がメタデータとして捨てられてしまう。先頭の
/// front matter は [`front_matter_len`] で見つけて解析から外す。
pub(crate) fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_MATH
        | Options::ENABLE_GFM
}

/// Markdown の記法にない箇条書きの記号か番号で始まる行 (1 行 1 項目の箇条書き)。
///
/// 番号は「1.」「(1)」「１．」の形で、直後が数字なら小数 (「3.5 倍」) とみなして外す。
static ITEM_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:[・･•●○◯◉◦▪■□◆◇♦※★☆◎▲△▼▽▶▷►➤➡➔→⇒✓✔✅☑☐✗✕]|[①-⑳]|[⑴-⒇]|[（(]\d{1,3}[)）]|\d{1,3}[.)．）](?:[^\d.．]|$)|[０-９]{1,3}[．）](?:[^０-９]|$))",
    )
    .expect("item line regex")
});

/// 短い見出しと全角のコロンで始まる行 (「特長（Advantage）：〜」)。
static LABEL_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[^\s。、，．：:]{1,20}：").expect("label line regex"));

/// 丁寧体の文末 (句点を打たずに 1 行 1 文で書いた文の終わり)。
static POLITE_END: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:です|ます|ました|でした|ません|ましょう|でしょう|ください)$")
        .expect("polite end regex")
});

/// 段落の中の改行が、書式から文の区切りと分かるか (1 行 1 項目で書いた箇条書きとラベルの行)。
///
/// 次のどれかなら、改行の扱いの設定によらず文を切る。本文の折り返しで文の途中に改行を置く
/// 書き方は、これらに当たらないのでつないだままにする。
///
/// - 次の行が、Markdown の記法にない箇条書きの記号か番号で始まる (「・項目」「①項目」)
/// - 次の行が、短い見出しと全角のコロンで始まる (「特長：〜」)
/// - 直前の行がコロンで終わる (「目的:」)
/// - 直前の行が【】で囲んだ見出し風の行か、太字だけの行である
/// - 直前の行が日本語を含まない英文で `.` `!` `?` で終わり、次の行が日本語で始まる
/// - ハード改行 (行末の空白 2 つ・バックスラッシュ) の直前が、文末記号・読点・ひらがなのどれでも
///   ない (見出し風の行の後の改行。ひらがなや読点で終わる行は、文の途中の折り返しとみなす)
/// - 直前の行が丁寧体の文末 (「です」「ます」「ください」など) で終わり、次の行が括弧で始まらない
///   (句点を打たずに 1 行 1 文で書いた文)
fn breaks_sentence(source: &str, range: &Range<usize>, hard: bool) -> bool {
    let before = &source[..range.start];
    let after = &source[range.end..];
    lines_break_sentence(
        &before[before.rfind('\n').map_or(0, |i| i + 1)..],
        &after[..after.find('\n').unwrap_or(after.len())],
        hard,
    )
}

/// 前の行 `prev_line` から次の行 `next_line` へ移る改行が、書式から文の区切りと分かるか
/// (判定は [`breaks_sentence`] と同じ)。行は引用の記号・字下げを含んだままでよい。
///
/// コードのコメント ([`crate::code`]) でも、コメントの記号を外した行どうしで同じ判定を使う。
pub(crate) fn lines_break_sentence(prev_line: &str, next_line: &str, hard: bool) -> bool {
    /// 引用の記号・字下げを外した行。
    fn unquoted(line: &str) -> &str {
        line.trim_start_matches(|c: char| c == '>' || c.is_whitespace())
            .trim_end_matches(|c: char| c == '\\' || c.is_whitespace())
    }
    /// 太字の記号も外した行。
    fn bare(line: &str) -> &str {
        unquoted(line).trim_matches(|c: char| c == '*' || c == '_' || c.is_whitespace())
    }
    let prev_line = unquoted(prev_line);
    let prev = bare(prev_line);
    let next = bare(next_line);
    let bold_line = ["**", "__"].iter().any(|m| {
        prev_line.len() > 2 * m.len() && prev_line.starts_with(m) && prev_line.ends_with(m)
    });
    let english_line = prev.ends_with(['.', '!', '?'])
        && !prev.chars().any(text::is_japanese)
        && next.chars().next().is_some_and(text::is_japanese);
    // 長音符はカタカナ語の終わり (「サーバー」) にも付くので、ひらがなとみなさない
    let hard_after_label = hard
        && prev.chars().next_back().is_some_and(|c| {
            !(text::is_sentence_ender(c)
                || matches!(c, '\u{3041}'..='\u{309F}' | '、' | '，' | ','))
        });
    // 次の行が括弧で始まるなら、同じ文の補足 (「〜します\n(既定は〜)。」) とみなしてつなぐ
    let polite_end = POLITE_END.is_match(prev)
        && !next
            .chars()
            .next()
            .is_some_and(|c| text::closing_bracket(c).is_some());
    ITEM_LINE.is_match(next)
        || LABEL_LINE.is_match(next)
        || prev.ends_with([':', '：'])
        || (prev.starts_with('【') && prev.ends_with('】'))
        || bold_line
        || english_line
        || hard_after_label
        || polite_end
}

/// Markdown の原文をブロックと抑制コメントに分ける。
///
/// `source` は先頭の BOM を除いた原文 ([`crate::document::Document::parse`] が除く)。
/// 先頭の front matter の後ろだけを解析し、位置は原文上のバイト位置に戻す。
/// コードのドキュメントコメントのように、文書の一部を Markdown として読むときに使う。
/// 本文全体を包むフェンスを本文として読むのは [`parse_document`] だけ。
pub fn parse(source: &str) -> (Vec<Block>, Vec<Directive>) {
    parse_range(source, front_matter_len(source)..source.len())
}

/// Markdown の文書 (ファイル・標準入力) をブロックと抑制コメントに分け、本文の範囲も返す。
///
/// [`body`] の範囲を解析する。本文全体が Markdown を包むフェンスなら、その中身を本文として
/// 読む。本文の範囲は文書 ([`crate::document::Document::body`]) に残し、構造の解析・字数・S13 が
/// 同じ範囲を使う。
pub(crate) fn parse_document(source: &str) -> (Vec<Block>, Vec<Directive>, Body) {
    let body = body(source);
    let (blocks, directives) = parse_range(source, body.range.clone());
    (blocks, directives, body)
}

fn parse_range(source: &str, range: Range<usize>) -> (Vec<Block>, Vec<Directive>) {
    let mut builder = Builder::new(source);
    let start = range.start;
    for (event, r) in Parser::new_ext(&source[range], options()).into_offset_iter() {
        builder.event(event, r.start + start..r.end + start);
    }
    builder.finish()
}

/// 文書の本文として読む範囲 ([`body`] が求める)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Body {
    /// 本文として解析する原文上の範囲。
    pub range: Range<usize>,
    /// 本文全体を包んでいたフェンス。包んでいなければ `None`。
    pub wrapper: Option<Wrapper>,
}

impl Body {
    /// 原文の全体を本文とする (テキスト・コード・断片の集まりの文書)。
    pub(crate) fn whole(source: &str) -> Self {
        Self {
            range: 0..source.len(),
            wrapper: None,
        }
    }
}

/// 本文全体を包むコードフェンス (```` ```markdown ```` から閉じのフェンスまで)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Wrapper {
    /// 言語の指定がなく、中の段落から本文と判断したか。
    pub inferred: bool,
    /// 開きのフェンスの行 (改行を除く)。
    pub opening: Span,
    /// 閉じのフェンスの行 (改行を除く)。閉じがなく文書の終わりまで続くときは `None`。
    pub closing: Option<Span>,
}

/// 文書の本文として読む範囲を求める。
///
/// 先頭の front matter ([`front_matter_len`]) の後ろが本文。本文が、前後の空行を除いて
/// 1 つのフェンスだけでできていて、開きのフェンスが行頭から始まり、情報文字列の最初の語が
/// `markdown` か `md` (大文字小文字を問わない) なら、フェンスの中身を本文とする。チャットの
/// 応答をそのまま貼ると本文全体がフェンスに入り、コードとして読み飛ばされるため。
///
/// - 閉じは CommonMark の判定に従う (pulldown-cmark が閉じとみなす行だけ)。閉じがなければ
///   文書の終わりまでを中身とし、行の末尾に付いた閉じらしい記号も中身のまま読む
/// - 外側と同じ長さのフェンスでコードブロックを入れ子にして、内側の閉じで外側も閉じてしまう
///   形は、最後の行が外側を閉じるフェンスで、間の中身のフェンスがすべて対になるときだけ包んだ
///   文書とみなす ([`nested_content`])
/// - 展開は 1 段だけ。中身にあるフェンスはコードのまま読み飛ばす
/// - フェンスの後ろに空白以外の原文 (段落・見出し・HTML・参照リンクの定義) があれば対象にしない
/// - 字下げしたフェンスは対象にしない (中身の行の字下げが外れ、原文のひと続きの範囲にならない)
/// - 言語の指定がなければ、閉じた単一のフェンスの中に和文の段落が続く場合だけ読む
/// - 中身の先頭の front matter は、文書の先頭と同じように外す
pub(crate) fn body(source: &str) -> Body {
    let start = front_matter_len(source);
    let Some((content, wrapper)) = wrapped_content(source, start) else {
        return Body {
            range: start..source.len(),
            wrapper: None,
        };
    };
    let inner = content.start + front_matter_len(&source[content.clone()]);
    Body {
        range: inner..content.end,
        wrapper: Some(wrapper),
    }
}

/// `start` から後ろが本文全体を包むフェンスなら、中身の範囲とフェンスを返す。
fn wrapped_content(source: &str, start: usize) -> Option<(Range<usize>, Wrapper)> {
    let rest = &source[start..];
    // フェンスで始まらない文書 (ほとんどの文書) は解析しない
    let first = rest.trim_start_matches(['\n', '\r', ' ', '\t']);
    if !(first.starts_with("```") || first.starts_with("~~~")) {
        return None;
    }
    let mut events = Parser::new_ext(rest, options()).into_offset_iter();
    let (Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))), block) = events.next()? else {
        return None;
    };
    let open = block.start;
    if !rest[open..].starts_with(['`', '~']) || (open > 0 && !rest[..open].ends_with('\n')) {
        return None;
    }
    let language = info.split_whitespace().next().unwrap_or_default();
    let inferred = info.is_empty();
    if !inferred
        && !language.eq_ignore_ascii_case("markdown")
        && !language.eq_ignore_ascii_case("md")
    {
        return None;
    }
    let line = |r: Range<usize>| {
        let text = rest[r.clone()].trim_end_matches(['\n', '\r']);
        Span::new(start + r.start, start + r.start + text.len())
    };
    let mut content: Option<Range<usize>> = None;
    for (event, range) in events.by_ref() {
        match event {
            Event::Text(_) => {
                content = Some(content.map_or(range.clone(), |c| c.start..range.end));
            }
            Event::End(TagEnd::CodeBlock) => break,
            _ => return None,
        }
    }
    // フェンスの後ろに別のブロックや、イベントを出さない原文 (参照リンクの定義) があれば、
    // 1 つのフェンスが本文全体を包んでいるとはいえない。内側のフェンスで外側が閉じた形だけを
    // 確かめ直す
    if events.next().is_some() || !is_blank(&rest[block.end..]) {
        if inferred {
            return None;
        }
        let (content, closing) = nested_content(rest, open)?;
        return Some((
            start + content.start..start + content.end,
            Wrapper {
                inferred: false,
                opening: line(open..content.start),
                closing: Some(line(closing)),
            },
        ));
    }
    let content = content?;
    let opening = line(open..content.start);
    let closing = (content.end < block.end).then(|| line(content.end..block.end));
    if inferred && (closing.is_none() || !unlabelled_article(&rest[content.clone()])) {
        return None;
    }
    Some((
        start + content.start..start + content.end,
        Wrapper {
            inferred,
            opening,
            closing,
        },
    ))
}

/// 無指定のフェンスはコード例やログにも使う。和文の段落と行頭の見出しだけを許し、
/// ひらがなを含む文が 2 文以上ある段落を 2 つ以上求める。見出しは数えない。
fn unlabelled_article(markdown: &str) -> bool {
    if !markdown.contains('。') {
        return false;
    }
    let mut paragraphs = 0;
    let mut end = 0;
    for (event, range) in Parser::new_ext(markdown, options()).into_offset_iter() {
        let heading = match event {
            Event::Start(Tag::Heading { .. }) => true,
            Event::Start(Tag::Paragraph) => false,
            Event::Text(_) | Event::SoftBreak | Event::HardBreak | Event::End(_) => continue,
            _ => return false,
        };
        // 参照リンクの定義や行頭の字下げはイベントの範囲から外れる。
        if !is_blank(&markdown[end..range.start])
            || (range.start != 0 && !markdown[..range.start].ends_with('\n'))
        {
            return false;
        }
        end = range.end;
        let block = markdown[range].trim_end();
        if heading {
            if !block.starts_with('#') || !block.chars().any(text::is_japanese) {
                return false;
            }
            continue;
        }
        // ログの時刻・ラベルや代入を含む行、字下げした行は対象外。
        if !block.ends_with('。')
            || block.contains([':', '：', '=', '{', '}', '<', '>', '`', '\t'])
            || !block
                .lines()
                .all(|line| line.starts_with(|c| text::is_japanese(c) || matches!(c, '「' | '『')))
        {
            return false;
        }
        let sentences = block
            .split_terminator('。')
            .filter(|s| s.chars().any(text::is_hiragana))
            .take(2)
            .count();
        match sentences {
            0 => return false,
            1 => {}
            _ => paragraphs += 1,
        }
    }
    paragraphs >= 2 && is_blank(&markdown[end..])
}

/// 空白と改行だけか。
fn is_blank(text: &str) -> bool {
    text.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n'))
}

/// 外側と同じ長さのフェンスでコードブロックを入れ子にして、内側の閉じで外側も閉じてしまった
/// 形なら、中身の範囲と、外側を閉じる最後の行の範囲を返す (どちらも `rest` 上の位置)。
///
/// `open` は開きのフェンスの位置。次の条件をすべて満たすときだけ、包んだ文書とみなす。
///
/// - 最後の空でない行が、開きと同じ記号を開き以上の数だけ並べた裸のフェンス (字下げは 3 字まで)
/// - 間の中身を単独の Markdown として読むと、フェンスのコードブロックがすべて閉じる
/// - 間の中身に、言語を指定したコードブロックが 1 つ以上ある
///
/// 生成した応答では、```` ```markdown ```` の中に ```` ```bash ```` のようなコードブロックを
/// 入れ子にして、最後の行で外側を閉じる。先頭に Markdown の見本を置き、本文とコードを続けた
/// 文書では、見本の閉じのフェンスが中身の側に残るので、中身のフェンスが対にならない。
fn nested_content(rest: &str, open: usize) -> Option<(Range<usize>, Range<usize>)> {
    let fence = rest[open..].chars().next()?;
    let fence_len = rest[open..].chars().take_while(|&c| c == fence).count();
    let content_start = open + rest[open..].find('\n')? + 1;
    let end = rest.trim_end_matches([' ', '\t', '\r', '\n']).len();
    let close_start = rest[..end].rfind('\n').map_or(0, |i| i + 1);
    if close_start <= content_start {
        return None;
    }
    let close_line = &rest[close_start..end];
    let marks = close_line.trim_start_matches(' ');
    if close_line.len() - marks.len() > 3
        || marks.chars().count() < fence_len
        || !marks.chars().all(|c| c == fence)
    {
        return None;
    }
    let content = content_start..close_start;
    if is_blank(&rest[content.clone()]) || !fences_pair_up(&rest[content.clone()]) {
        return None;
    }
    Some((content, close_start..end))
}

/// Markdown として読んだとき、フェンスのコードブロックがすべて閉じ、言語を指定したものを含むか。
///
/// 閉じたかどうかは pulldown-cmark の判定で決める。閉じのフェンスの行はコードの本文
/// (`Event::Text`) に入らないので、ブロックの原文の範囲が本文の後ろまで続いていれば閉じている。
/// 閉じないブロックは文書やコンテナの終わりまで続き、最後の行まで本文になる (字下げが 4 字以上の
/// フェンスの行など、閉じに見えても閉じにならない行を含む)。本文のないブロックは、開きの行だけ
/// なら閉じていない。
fn fences_pair_up(markdown: &str) -> bool {
    let mut with_language = false;
    // 開いているフェンスのブロックの原文の範囲と、その本文の末尾
    let mut open: Option<(Range<usize>, Option<usize>)> = None;
    for (event, range) in Parser::new_ext(markdown, options()).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                with_language |= !info.trim().is_empty();
                open = Some((range, None));
            }
            Event::Text(_) => {
                if let Some((_, text_end)) = open.as_mut() {
                    *text_end = Some(range.end);
                }
            }
            // 字下げのコードブロックの終わりでは、開いているフェンスのブロックがない
            Event::End(TagEnd::CodeBlock) => {
                let Some((block, text_end)) = open.take() else {
                    continue;
                };
                let closed = match text_end {
                    Some(end) => end < block.end,
                    None => markdown[block]
                        .trim_end_matches(['\n', '\r'])
                        .contains('\n'),
                };
                if !closed {
                    return false;
                }
            }
            _ => {}
        }
    }
    with_language
}

/// 文書の先頭にある front matter の長さ (閉じの行の改行まで含むバイト数)。なければ 0。
///
/// 開き・閉じの判定は pulldown-cmark のメタデータブロックと同じにして、先頭の
/// front matter の扱いを変えない。違うのは、文書の 1 行目から始まるものだけを
/// front matter とみなす点。
///
/// - 開きは 1 行目の `---` (YAML) か `+++` (TOML)。ちょうど 3 字で、後ろは空白だけ
/// - 閉じは行頭の `---` か `...` (TOML は `+++`)。ちょうど 3 字で、後ろはスペースだけ
/// - 開きの次の行が空行か閉じの行なら front matter ではない (区切り線として読む)
/// - 閉じの行がなければ front matter ではない (全体を本文として読む)
/// - YAML は、開きと閉じの間に地の文の行 ([`prose_line`]) があれば front matter ではない。
///   文字列とフロー (`[` `{`) の続きの行とコメントは地の文とみなさない ([`YamlLines`])。
///   文書の先頭と途中に区切り線 (`---`) を引いた文書で、その間の本文を front matter として
///   捨てないため
/// - TOML は、開きと閉じの間が TOML の表として読めなければ front matter ではない
pub(crate) fn front_matter_len(source: &str) -> usize {
    let bytes = source.as_bytes();
    let fence = match bytes.first() {
        Some(&c @ (b'-' | b'+')) => c,
        _ => return 0,
    };
    let opening_end = next_line_start(bytes, 0);
    let opening = &bytes[..opening_end];
    if run_of(opening, fence) != 3 || !opening[3..].iter().all(u8::is_ascii_whitespace) {
        return 0;
    }
    let mut pos = opening_end;
    let mut first = true;
    let mut yaml = YamlLines::default();
    while pos < bytes.len() {
        let line = &bytes[pos..];
        if let Some(len) = closing_line_len(line, fence) {
            if first {
                return 0;
            }
            if fence == b'+' && toml::from_str::<toml::Table>(&source[opening_end..pos]).is_err() {
                return 0;
            }
            return pos + len;
        }
        if first && line_end_len(skip_blanks(line)).is_some() {
            return 0;
        }
        let next = next_line_start(bytes, pos);
        if fence == b'-' {
            let text = String::from_utf8_lossy(&bytes[pos..next]);
            if yaml.prose(text.trim_end_matches(['\n', '\r'])) {
                return 0;
            }
        }
        first = false;
        pos = next;
    }
    0
}

/// YAML の front matter の行としては書かない、日本語の地の文の行か。
///
/// YAML の値は `キー: 値` の形か、字下げした続きの行に書く。字下げがなく、コメント・リスト・
/// 表の見出しでもなく、キーの区切りを持たない日本語の行は、区切り線で挟んだ本文の行とみなす。
fn prose_line(line: &str) -> bool {
    if line.starts_with([' ', '\t']) || !line.chars().any(text::is_japanese) {
        return false;
    }
    let first = line.chars().next().unwrap_or_default();
    if matches!(
        first,
        '#' | '-' | '[' | '{' | '?' | '!' | '&' | '*' | '|' | '>' | '"' | '\''
    ) {
        return false;
    }
    !(line.contains(": ") || line.ends_with(':'))
}

/// YAML の front matter を行ごとに読み、引用符の文字列・フロー (`[` `{`)・ブロックスカラー
/// (`|` `>`) の内側かを追う。
///
/// 値の書き方を完全には解釈しない。地の文の行の判定 ([`prose_line`]) を、複数行にわたる値の
/// 続きの行に当てないためだけに使う。
///
/// - 引用符・開き括弧・ブロックスカラーの記号は、値の書き始め (行頭、後ろに空白が続く `-`・`:`・
///   `?` の後、フローの中の開き括弧と `,` の後) にあるときだけ数える。`Bob's`・`foo-[bar` の
///   ような値の途中の記号は、文字列やフローの始まりにしない
/// - 値の前のアンカー (`&名前`) とタグ (`!!str` など) は読み飛ばし、その後ろも値の書き始めとする
/// - 二重引用符の中は `\` でエスケープし、単一引用符の中は `''` を 1 字の `'` として読む
/// - ブロックスカラーの本文 (始めた行より深く字下げした行と空行) は、記号を解釈しない
/// - 文字列の外で、行頭か空白の後にある `#` から行末までをコメントとして読み飛ばす
#[derive(Debug, Default)]
struct YamlLines {
    /// 開いている引用符 (`"` か `'`)。
    quote: Option<char>,
    /// 開いているフローの括弧の深さ。
    flow: usize,
    /// ブロックスカラーの本文の中なら、それを始めた行の字下げ。
    block: Option<usize>,
}

impl YamlLines {
    /// 1 行を読み、地の文の行 ([`prose_line`]) なら真を返す。状態を行末の時点に進める。
    fn prose(&mut self, line: &str) -> bool {
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        if let Some(parent) = self.block {
            if line.trim().is_empty() || indent > parent {
                return false;
            }
            self.block = None;
        }
        if self.quote.is_none() && self.flow == 0 && prose_line(line) {
            return true;
        }
        self.read(line, indent);
        false
    }

    /// 1 行の記号を読んで、行末の時点の状態に進める。
    fn read(&mut self, line: &str, indent: usize) {
        let mut chars = line.char_indices().peekable();
        let mut value_start = true;
        let mut after_space = true;
        while let Some((i, c)) = chars.next() {
            match self.quote {
                Some('"') => {
                    match c {
                        '\\' => {
                            chars.next();
                        }
                        '"' => self.quote = None,
                        _ => {}
                    }
                    after_space = false;
                    continue;
                }
                Some(_) => {
                    if c == '\'' && chars.next_if(|&(_, n)| n == '\'').is_none() {
                        self.quote = None;
                    }
                    after_space = false;
                    continue;
                }
                None => {}
            }
            let indicator = chars.peek().is_none_or(|&(_, n)| matches!(n, ' ' | '\t'));
            match c {
                ' ' | '\t' => {
                    after_space = true;
                    continue;
                }
                '#' if after_space => return,
                '"' | '\'' if value_start => {
                    self.quote = Some(c);
                    value_start = false;
                }
                '[' | '{' if value_start => self.flow += 1,
                ']' | '}' if self.flow > 0 => {
                    self.flow -= 1;
                    value_start = false;
                }
                ',' if self.flow > 0 => value_start = true,
                '-' | '?' | ':' if indicator => value_start = true,
                // アンカーとタグの名前を読み飛ばす。後ろの値はまだ書き始め
                '&' | '!' if value_start => {
                    while chars.next_if(|&(_, n)| !matches!(n, ' ' | '\t')).is_some() {}
                }
                // ブロックスカラー (`|`・`>`・`|-`・`>+2` など。後ろはコメントだけ)
                '|' | '>' if value_start => {
                    let rest = line[i + c.len_utf8()..]
                        .trim_start_matches(|n: char| matches!(n, '-' | '+') || n.is_ascii_digit())
                        .trim_start();
                    if rest.is_empty() || rest.starts_with('#') {
                        self.block = Some(indent);
                        return;
                    }
                    value_start = false;
                }
                _ => value_start = false,
            }
            after_space = false;
        }
    }
}

/// front matter を閉じる行なら、その長さ (改行を含む)。
fn closing_line_len(line: &[u8], fence: u8) -> Option<usize> {
    let marker = if run_of(line, fence) == 3 || (fence == b'-' && run_of(line, b'.') == 3) {
        3
    } else {
        return None;
    };
    let spaces = run_of(&line[marker..], b' ');
    let eol = line_end_len(&line[marker + spaces..])?;
    Some(marker + spaces + eol)
}

/// 先頭から `c` が続く字数。
fn run_of(bytes: &[u8], c: u8) -> usize {
    bytes.iter().take_while(|&&b| b == c).count()
}

/// 行頭の空白 (スペース・タブ・垂直タブ・改ページ) を飛ばした残り。
fn skip_blanks(line: &[u8]) -> &[u8] {
    let n = line
        .iter()
        .take_while(|&&b| matches!(b, b' ' | b'\t' | 0x0b | 0x0c))
        .count();
    &line[n..]
}

/// `bytes` が行末 (改行か文書の終わり) で始まるなら、改行の長さ。
fn line_end_len(bytes: &[u8]) -> Option<usize> {
    match bytes {
        [] => Some(0),
        [b'\r', b'\n', ..] => Some(2),
        [b'\n' | b'\r', ..] => Some(1),
        _ => None,
    }
}

/// `pos` から始まる行の次の行の先頭 (最後の行なら文書の終わり)。
fn next_line_start(bytes: &[u8], pos: usize) -> usize {
    bytes[pos..]
        .iter()
        .position(|&b| b == b'\n')
        .map_or(bytes.len(), |i| pos + i + 1)
}

/// 行内の HTML が改行のタグ (`<br>`・`<br/>`・`<br />`・属性付き。大文字小文字を問わない) か。
fn is_br_tag(html: &str) -> bool {
    html.strip_prefix('<').is_some_and(|rest| {
        rest.get(..2)
            .is_some_and(|name| name.eq_ignore_ascii_case("br"))
            && rest[2..].starts_with(|c: char| c == '>' || c == '/' || c.is_ascii_whitespace())
    })
}

/// 組み立て途中のブロック。
struct Current {
    kind: BlockKind,
    text: String,
    map: TextMap,
    span: Span,
    in_quote: bool,
    in_footnote: bool,
    line_breaks: Vec<usize>,
    sentence_breaks: Vec<usize>,
    marks: Vec<InlineMark>,
    /// 直前にあった改行の原文範囲 (次の文字を足すときに区切りの空白を入れるか決める)。
    pending_break: Option<Span>,
}

impl Current {
    fn extend_span(&mut self, range: &Range<usize>) {
        self.span.start = self.span.start.min(range.start);
        self.span.end = self.span.end.max(range.end);
    }

    /// 改行の直後に文字を足すとき、英数字どうしが連結しないよう空白を補う。
    fn apply_pending_break(&mut self, next: char) {
        if let Some(src) = self.pending_break.take()
            && let Some(prev) = self.text.chars().next_back()
            && !(text::is_cjk_like(prev) && text::is_cjk_like(next))
            && !prev.is_whitespace()
            && !next.is_whitespace()
        {
            let at = self.text.len();
            self.text.push(' ');
            self.map.push_opaque(at, 1, src);
        }
    }

    fn push_text(&mut self, source: &str, t: &str, range: Range<usize>) {
        let Some(first) = t.chars().next() else {
            return;
        };
        self.apply_pending_break(first);
        let at = self.text.len();
        self.text.push_str(t);
        if source.get(range.clone()) == Some(t) {
            self.map.push_exact(at, range.start, t.len());
        } else {
            self.map
                .push_opaque(at, t.len(), Span::new(range.start, range.end));
        }
        self.extend_span(&range);
    }

    fn push_placeholder(&mut self, range: Range<usize>, kind: MarkKind) {
        self.apply_pending_break(PLACEHOLDER);
        let at = self.text.len();
        self.text.push(PLACEHOLDER);
        let span = Span::new(range.start, range.end);
        self.map.push_opaque(at, PLACEHOLDER.len_utf8(), span);
        self.marks.push(InlineMark {
            kind,
            range: at..self.text.len(),
            span,
        });
        self.extend_span(&range);
    }

    /// 改行を記録する。`sentence` は、書式から文の区切りと分かる改行か ([`breaks_sentence`])。
    fn line_break(&mut self, range: Range<usize>, sentence: bool) {
        self.line_breaks.push(self.text.len());
        if sentence {
            self.sentence_breaks.push(self.text.len());
        }
        self.pending_break = Some(Span::new(range.start, range.end));
    }
}

struct Builder<'a> {
    source: &'a str,
    blocks: Vec<Block>,
    html_spans: Vec<Span>,
    html_text: String,
    html_map: TextMap,
    html_body: crate::html::HtmlBody,
    inline_html_body: crate::html::HtmlBody,
    /// HTML ブロックの内側か。
    in_html_block: bool,
    current: Option<Current>,
    quote_depth: usize,
    footnote_depth: usize,
    item_depth: usize,
    /// 開いているリスト項目ごとの、項目の始まりの行内の HTML の状態。項目の終わりで戻す。
    item_html_stack: Vec<crate::html::HtmlBody>,
    /// コードブロックの内側 (テキストを捨てる)。
    skip_depth: usize,
    /// 画像・自動リンクの内側 (プレースホルダに畳んだので中身を捨てる)。
    inline_skip: usize,
    /// 開いている装飾 (種類, 解析用テキスト上の開始位置, 原文範囲)。
    mark_stack: Vec<(MarkKind, usize, Span)>,
    /// 開いているリンクが自動リンク (中身を捨てる) か。
    link_stack: Vec<bool>,
}

impl<'a> Builder<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            blocks: Vec::new(),
            html_spans: Vec::new(),
            html_text: String::new(),
            html_map: TextMap::default(),
            html_body: crate::html::HtmlBody::default(),
            inline_html_body: crate::html::HtmlBody::default(),
            in_html_block: false,
            current: None,
            quote_depth: 0,
            footnote_depth: 0,
            item_depth: 0,
            item_html_stack: Vec::new(),
            skip_depth: 0,
            inline_skip: 0,
            mark_stack: Vec::new(),
            link_stack: Vec::new(),
        }
    }

    fn start_block(&mut self, kind: BlockKind, range: &Range<usize>) {
        self.flush();
        self.current = Some(Current {
            kind,
            text: String::new(),
            map: TextMap::default(),
            span: Span::new(range.start, range.end),
            in_quote: self.quote_depth > 0,
            in_footnote: self.footnote_depth > 0,
            line_breaks: Vec::new(),
            sentence_breaks: Vec::new(),
            marks: Vec::new(),
            pending_break: None,
        });
    }

    /// 段落タグのないテキスト (詰まったリストの項目など) のためにブロックを用意する。
    fn ensure_block(&mut self, range: &Range<usize>) -> &mut Current {
        if self.current.is_none() {
            let kind = if self.item_depth > 0 {
                BlockKind::ListItem
            } else {
                BlockKind::Paragraph
            };
            self.start_block(kind, range);
        }
        self.current.as_mut().expect("current block")
    }

    fn flush(&mut self) {
        self.mark_stack.clear();
        let Some(cur) = self.current.take() else {
            return;
        };
        if cur.text.trim().is_empty() {
            return;
        }
        self.blocks.push(Block {
            kind: cur.kind,
            text: cur.text,
            map: cur.map,
            span: cur.span,
            in_quote: cur.in_quote,
            in_footnote: cur.in_footnote,
            line_breaks: cur.line_breaks,
            sentence_breaks: cur.sentence_breaks,
            marks: cur.marks,
            sentences: 0..0,
        });
    }

    fn skipping(&self) -> bool {
        self.skip_depth > 0
            || self.inline_skip > 0
            || self.html_body.skipping()
            || self.inline_html_body.skipping()
    }

    fn event(&mut self, event: Event<'_>, range: Range<usize>) {
        match event {
            Event::Start(tag) => self.start(tag, range),
            Event::End(tag) => self.end(tag, range),
            // リスト項目の中身より深く字下げした HTML ブロックでは、字下げの余りが原文の範囲を
            // 持たない空白の Text として HTML ブロックの中に来る。本文として扱うと、HTML ブロックの
            // 後ろの行までそのブロックに足され、ブロックが原文の順に並ばなくなる
            Event::Text(t) if self.in_html_block && t.trim().is_empty() => {}
            Event::Text(t) => {
                if !self.skipping() {
                    let source = self.source;
                    self.ensure_block(&range).push_text(source, &t, range);
                }
            }
            Event::Code(_) => {
                if !self.skipping() {
                    self.ensure_block(&range)
                        .push_placeholder(range, MarkKind::Code);
                }
            }
            Event::InlineMath(_) | Event::DisplayMath(_) => {
                if !self.skipping() {
                    self.ensure_block(&range)
                        .push_placeholder(range, MarkKind::Math);
                }
            }
            Event::Html(t) => {
                let at = self.html_text.len();
                self.html_text.push_str(&t);
                self.html_map.push_exact(at, range.start, t.len());
            }
            Event::InlineHtml(t) => {
                self.html_spans.push(Span::new(range.start, range.end));
                let was_skipping = self.skipping();
                let in_excluded_block = self.html_body.skipping();
                if in_excluded_block || t.starts_with("</") {
                    self.html_body.read(&t);
                }
                if !in_excluded_block {
                    self.inline_html_body.read(&t);
                }
                if !was_skipping && self.skipping() && self.skip_depth == 0 && self.inline_skip == 0
                {
                    self.ensure_block(&range)
                        .push_placeholder(range.clone(), MarkKind::Code);
                }
                // 段落・表のセルの中の <br> は、HTML ブロックの <br> と同じく改行と文の区切りにする
                // (区切らないと、前後の行が空白もなくつながる)
                if !self.skipping()
                    && is_br_tag(&t)
                    && let Some(cur) = self.current.as_mut()
                {
                    cur.line_break(range, true);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if !self.skipping()
                    && let Some(cur) = self.current.as_mut()
                {
                    let hard = matches!(event, Event::HardBreak);
                    let sentence = breaks_sentence(self.source, &range, hard);
                    cur.line_break(range, sentence);
                }
            }
            Event::Rule => self.flush(),
            Event::FootnoteReference(_) | Event::TaskListMarker(_) => {}
        }
    }

    fn start(&mut self, tag: Tag<'_>, range: Range<usize>) {
        match tag {
            Tag::Paragraph => {
                let kind = if self.item_depth > 0 {
                    BlockKind::ListItem
                } else {
                    BlockKind::Paragraph
                };
                self.start_block(kind, &range);
            }
            Tag::Heading { level, .. } => {
                self.start_block(BlockKind::Heading(heading_level(level)), &range);
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.quote_depth += 1;
            }
            // メタデータブロックの記法は有効にしていないので来ないが、来ても中身は捨てる
            Tag::CodeBlock(_) | Tag::MetadataBlock(_) => {
                self.flush();
                self.skip_depth += 1;
            }
            Tag::HtmlBlock => {
                self.flush();
                self.in_html_block = true;
                self.html_spans.push(Span::new(range.start, range.end));
                self.html_text.clear();
                self.html_map = TextMap::default();
            }
            Tag::List(_) => self.flush(),
            Tag::Item => {
                self.flush();
                self.item_depth += 1;
                self.item_html_stack.push(self.inline_html_body.clone());
            }
            Tag::FootnoteDefinition(_) => {
                self.flush();
                self.footnote_depth += 1;
            }
            Tag::Table(_) | Tag::TableHead | Tag::TableRow => self.flush(),
            Tag::TableCell => self.start_block(BlockKind::TableCell, &range),
            Tag::Emphasis | Tag::Strong | Tag::Strikethrough => {
                if self.skipping() {
                    return;
                }
                let kind = match tag {
                    Tag::Emphasis => MarkKind::Emphasis,
                    Tag::Strong => MarkKind::Strong,
                    _ => MarkKind::Strikethrough,
                };
                let at = self.ensure_block(&range).text.len();
                self.mark_stack
                    .push((kind, at, Span::new(range.start, range.end)));
            }
            Tag::Link { link_type, .. } => {
                if self.skipping() {
                    self.link_stack.push(false);
                    return;
                }
                let autolink = matches!(link_type, LinkType::Autolink | LinkType::Email);
                self.link_stack.push(autolink);
                if autolink {
                    self.ensure_block(&range)
                        .push_placeholder(range, MarkKind::Link);
                    self.inline_skip += 1;
                } else {
                    let at = self.ensure_block(&range).text.len();
                    self.mark_stack
                        .push((MarkKind::Link, at, Span::new(range.start, range.end)));
                }
            }
            Tag::Image { .. } => {
                if !self.skipping() {
                    self.ensure_block(&range)
                        .push_placeholder(range, MarkKind::Image);
                }
                self.inline_skip += 1;
            }
            Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Superscript
            | Tag::Subscript => {}
        }
    }

    fn end(&mut self, tag: TagEnd, _range: Range<usize>) {
        match tag {
            TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::TableCell => {
                self.flush();
                self.inline_html_body = crate::html::HtmlBody::default();
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.quote_depth = self.quote_depth.saturating_sub(1);
            }
            TagEnd::CodeBlock | TagEnd::MetadataBlock(_) => {
                self.skip_depth = self.skip_depth.saturating_sub(1);
            }
            TagEnd::HtmlBlock => {
                self.in_html_block = false;
                for mut block in self.html_body.read(&self.html_text) {
                    block.map = block.map.compose(&self.html_map);
                    block.span = self.html_map.to_source(block.span.range());
                    block.in_quote |= self.quote_depth > 0;
                    block.in_footnote = self.footnote_depth > 0;
                    if self.item_depth > 0 && block.kind == BlockKind::Paragraph {
                        block.kind = BlockKind::ListItem;
                    }
                    self.blocks.push(block);
                }
            }
            TagEnd::List(_) => self.flush(),
            TagEnd::Item => {
                self.flush();
                self.item_depth = self.item_depth.saturating_sub(1);
                // 詰まったリストの項目には段落の終わりが来ない。項目の中で開いて閉じていない行内の要素
                // (hidden など) は、ブラウザと同じく項目の終わりで閉じ、次の項目と後ろの本文に持ち越さない。
                // 戻すのは項目の始まりの状態なので、親の項目で開いた要素は、入れ子の子の項目が終わっても
                // 続き、親の項目の終わりで閉じる
                self.inline_html_body = self.item_html_stack.pop().unwrap_or_default();
            }
            TagEnd::FootnoteDefinition => {
                self.flush();
                self.footnote_depth = self.footnote_depth.saturating_sub(1);
            }
            TagEnd::Table | TagEnd::TableHead | TagEnd::TableRow => self.flush(),
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => {
                let kind = match tag {
                    TagEnd::Emphasis => MarkKind::Emphasis,
                    TagEnd::Strong => MarkKind::Strong,
                    _ => MarkKind::Strikethrough,
                };
                self.close_mark(kind);
            }
            TagEnd::Link => {
                if self.link_stack.pop() == Some(true) {
                    self.inline_skip = self.inline_skip.saturating_sub(1);
                } else {
                    self.close_mark(MarkKind::Link);
                }
            }
            TagEnd::Image => {
                self.inline_skip = self.inline_skip.saturating_sub(1);
            }
            TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::Superscript
            | TagEnd::Subscript => {}
        }
    }

    fn close_mark(&mut self, kind: MarkKind) {
        let Some(pos) = self.mark_stack.iter().rposition(|(k, _, _)| *k == kind) else {
            return;
        };
        let (kind, start, span) = self.mark_stack.remove(pos);
        if let Some(cur) = self.current.as_mut() {
            let end = cur.text.len();
            cur.marks.push(InlineMark {
                kind,
                range: start..end,
                span,
            });
        }
    }

    fn finish(mut self) -> (Vec<Block>, Vec<Directive>) {
        self.flush();
        let mut directives = Vec::new();
        self.html_spans.sort();
        self.html_spans.dedup();
        for span in &self.html_spans {
            directive::scan(self.source, *span, &mut directives);
        }
        directives.sort_by_key(|d| d.span.start);
        directives.dedup_by_key(|d| d.span.start);
        for block in &mut self.blocks {
            block.marks.sort_by_key(|m| (m.range.start, m.range.end));
        }
        (self.blocks, directives)
    }
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::DirectiveKind;

    fn blocks(src: &str) -> Vec<Block> {
        parse(src).0
    }

    /// 段落・表のセルの中の `<br>` は、HTML ブロックの `<br>` と同じく改行と文の区切りにする。
    #[test]
    fn inline_br_tags_break_lines_like_html_blocks() {
        let b = blocks("前の行<br>この案は重要です。\n\n| 列 |\n|---|\n| Run A<BR/>Run B |\n");
        assert_eq!(b[0].text, "前の行この案は重要です。");
        assert_eq!(b[0].line_breaks, ["前の行".len()]);
        assert_eq!(b[0].sentence_breaks, ["前の行".len()]);
        assert_eq!(b[2].text, "Run A Run B");
        // 改行のタグでないもの (<b>・<bra>) は区切らない
        let b = blocks("太字の<b>語</b>と<bra>の行\n");
        assert!(b[0].line_breaks.is_empty(), "{:?}", b[0].line_breaks);
        assert!(is_br_tag("<br>") && is_br_tag("<br />") && is_br_tag("<BR class=\"x\">"));
        assert!(!is_br_tag("<b>") && !is_br_tag("<bra>") && !is_br_tag("</br>"));
    }

    #[test]
    fn separates_block_kinds() {
        let src = "# 見出し\n\n本文の段落です。\n\n- 項目一\n- 項目二\n\n> 引用です。\n\n| 列 |\n|---|\n| セル |\n";
        let b = blocks(src);
        let kinds: Vec<_> = b.iter().map(|b| (b.kind, b.in_quote)).collect();
        assert_eq!(
            kinds,
            vec![
                (BlockKind::Heading(1), false),
                (BlockKind::Paragraph, false),
                (BlockKind::ListItem, false),
                (BlockKind::ListItem, false),
                (BlockKind::Paragraph, true),
                (BlockKind::TableCell, false),
                (BlockKind::TableCell, false),
            ]
        );
        assert_eq!(b[0].text, "見出し");
        assert_eq!(b[2].text, "項目一");
    }

    #[test]
    fn drops_code_and_keeps_offsets_exact() {
        let src = "前文です。\n\n```rust\nlet x = \"と言えるでしょう\";\n```\n\n`code`を実行すると言えるでしょう。\n";
        let b = blocks(src);
        assert_eq!(b.len(), 2);
        assert_eq!(b[1].text, "\u{FFFC}を実行すると言えるでしょう。");
        let pos = b[1].text.find("と言える").unwrap();
        let span = b[1].to_source(pos..pos + "と言える".len());
        assert_eq!(&src[span.range()], "と言える");
        let code = b[1].to_source(0..PLACEHOLDER.len_utf8());
        assert_eq!(&src[code.range()], "`code`");
    }

    #[test]
    fn strips_emphasis_and_records_marks() {
        let src = "これは**重要なポイント**です。[リンク](https://example.com)も読む。\n";
        let b = blocks(src);
        assert_eq!(b[0].text, "これは重要なポイントです。リンクも読む。");
        let strong = b[0]
            .marks
            .iter()
            .find(|m| m.kind == MarkKind::Strong)
            .unwrap();
        assert_eq!(&b[0].text[strong.range.clone()], "重要なポイント");
        assert_eq!(&src[strong.span.range()], "**重要なポイント**");
        assert!(b[0].marks.iter().any(|m| m.kind == MarkKind::Link));
    }

    #[test]
    fn joins_soft_breaks_between_japanese_and_spaces_between_words() {
        let src = "日本語の文が\n折り返される。English words\nwrap here.\n";
        let b = blocks(src);
        assert_eq!(
            b[0].text,
            "日本語の文が折り返される。English words wrap here."
        );
        assert_eq!(b[0].line_breaks.len(), 2);
        // 本文の折り返しは、文の区切りにしない
        assert!(b[0].sentence_breaks.is_empty());
    }

    /// 段落の中で、書式から文の区切りと分かる改行 (の直後の行の頭)。
    fn sentence_break_heads(src: &str) -> Vec<String> {
        let b = blocks(src);
        b[0].sentence_breaks
            .iter()
            .map(|&at| b[0].text[at..].trim_start().chars().take(3).collect())
            .collect()
    }

    #[test]
    fn item_lines_and_labels_break_sentences() {
        // Markdown の記法にない箇条書きの記号と番号
        let src = "機能は次の 3 つ\n・通知を減らす\n• 画面を速くする\n①設定を簡単にする\n(2) 共有する\n3. 保存する\n";
        assert_eq!(
            sentence_break_heads(src),
            ["・通知", "• 画", "①設定", "(2)", "3. "]
        );
        // コロンで終わるラベル (太字の記号は外して見る) と、【】で囲んだ見出し風の行
        let src = "**目的**：\n通知を減らす\n【背景】\n問い合わせが多い\n";
        assert_eq!(sentence_break_heads(src), ["通知を", "問い合"]);
        // 引用の中でも同じ
        let src = "> 手順:\n> ・保存する\n";
        assert_eq!(sentence_break_heads(src), ["・保存"]);
    }

    #[test]
    fn more_item_markers_and_label_lines_break_sentences() {
        // 大きな丸などの記号、短い見出しと全角コロンで始まる行
        let src =
            "振り返り\n◯計画どおりに進んだ\n▲見積もりが甘かった\n特長（速さ）：待たずに済む\n";
        assert_eq!(sentence_break_heads(src), ["◯計画", "▲見積", "特長（"]);
        // 太字だけの行のあと
        let src = "**確かめる質問**\n何を優先するかを聞く。\n";
        assert_eq!(sentence_break_heads(src), ["何を優"]);
    }

    #[test]
    fn english_lines_and_hard_breaks_after_labels_break_sentences() {
        // 英文の行の文末と、次の行の日本語
        let src = "Released under the MIT License.\nこの節は利用条件を述べる。\n";
        assert_eq!(sentence_break_heads(src), ["この節"]);
        // 見出し風の行のあとのハード改行 (行末の空白 2 つ、バックスラッシュ)
        let src = "**手順の概要（初回だけ）**  \n設定を開いて保存する。\n";
        assert_eq!(sentence_break_heads(src), ["設定を"]);
        let src = "作業の記録 ref-12\\\n次の作業に移る。\n";
        assert_eq!(sentence_break_heads(src), ["次の作"]);
        let src = "対象のサーバー  \n夜間に止める。\n";
        assert_eq!(sentence_break_heads(src), ["夜間に"]);
    }

    #[test]
    fn polite_sentence_ends_without_periods_break_sentences() {
        // 句点を打たずに 1 行 1 文で書いたメモ
        let src = "画面の説明を書いてください\n手順は短くまとめます\n図も入れたいです\n";
        assert_eq!(sentence_break_heads(src), ["手順は", "図も入"]);
        // 次の行が括弧で始まるなら、同じ文の補足としてつなぐ
        let src = "設定は起動時に読みます\n(既定は現在のディレクトリ)。\n";
        assert!(sentence_break_heads(src).is_empty());
    }

    #[test]
    fn hard_breaks_inside_sentences_and_mixed_lines_keep_sentences() {
        // ひらがな・読点で終わる行のハード改行は、文の途中の折り返し
        let src = "結果を利用者に  \n知らせるための表示で、  \nすぐ消える。\n";
        assert!(sentence_break_heads(src).is_empty());
        // 日本語を含む行の末尾の英字の略語や、英文どうしの折り返しでは切らない
        let src = "提供元は Example Inc.\nの子会社だ。\nIt runs fast.\nIt is small.\n";
        assert!(sentence_break_heads(src).is_empty());
    }

    #[test]
    fn wrapped_prose_and_decimals_do_not_break_sentences() {
        // 読点・助詞で折り返した本文と、小数で始まる行
        let src = "測った結果は、\n平均して\n3.5 倍に速くなった。値は\n１２．５ だった。\n";
        assert!(sentence_break_heads(src).is_empty());
    }

    #[test]
    fn images_and_autolinks_become_placeholders() {
        let src = "図は![代替テキスト](a.png)の通り。<https://example.com/?a=1>を見る。\n";
        let b = blocks(src);
        assert_eq!(b[0].text, "図は\u{FFFC}の通り。\u{FFFC}を見る。");
    }

    /// ブロックを「種類:解析用テキスト」で並べる (P は段落、L はリスト項目、H2 は見出し 2)。
    fn outline(src: &str) -> Vec<String> {
        blocks(src)
            .iter()
            .map(|b| {
                let kind = match b.kind {
                    BlockKind::Paragraph => "P".to_string(),
                    BlockKind::ListItem => "L".to_string(),
                    BlockKind::TableCell => "T".to_string(),
                    BlockKind::Heading(level) => format!("H{level}"),
                };
                format!("{kind}:{}", b.text)
            })
            .collect()
    }

    #[test]
    fn skips_front_matter() {
        let src = "---\ntitle: と言えるでしょう\n---\n\n本文。\n";
        let b = blocks(src);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].text, "本文。");
    }

    #[test]
    fn front_matter_at_the_top_is_skipped_in_every_form() {
        // YAML は --- か ... で閉じ、TOML は +++ で閉じる。CRLF でも、区切りの行の後ろに
        // 空白があっても同じ。本文の位置は原文上の位置のまま
        for src in [
            "---\ntitle: と言えるでしょう\n---\n本文と言えるでしょう。\n",
            "---\ntitle: と言えるでしょう\n...\n本文と言えるでしょう。\n",
            "+++\ntitle = \"と言えるでしょう\"\n+++\n本文と言えるでしょう。\n",
            "---\r\ntitle: と言えるでしょう\r\n---\r\n本文と言えるでしょう。\r\n",
            "--- \t\ntitle: と言えるでしょう\n---  \n\n本文と言えるでしょう。\n",
        ] {
            let b = blocks(src);
            assert_eq!(b.len(), 1, "{src:?}");
            assert_eq!(b[0].text, "本文と言えるでしょう。", "{src:?}");
            let pos = b[0].text.find("と言える").unwrap();
            let span = b[0].to_source(pos..pos + "と言える".len());
            assert_eq!(span.start, src.rfind("と言える").unwrap(), "{src:?}");
            assert_eq!(&src[span.range()], "と言える");
        }
        // 閉じの行で文書が終わってもよい
        assert!(blocks("---\ntitle: 表題\n---").is_empty());
    }

    /// 以前の解析 (pulldown-cmark のメタデータブロックの記法で front matter を飛ばす)。
    fn parse_with_metadata_blocks(source: &str) -> (Vec<Block>, Vec<Directive>) {
        let options = options()
            | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
            | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS;
        let mut builder = Builder::new(source);
        for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
            builder.event(event, range);
        }
        builder.finish()
    }

    #[test]
    fn front_matter_at_the_top_is_read_as_pulldown_cmark_did() {
        // 1 行目から始まる front matter の判定と、その後ろの本文の読み方 (ブロック・位置・
        // 抑制コメント) は、以前の pulldown-cmark のメタデータブロックと変わらない
        for src in [
            // front matter になる形とならない形
            "---\ntitle: x\n---\n本文。\n",
            "---\ntitle: x\n...\n本文。\n",
            "+++\ntitle = 1\n+++\n本文。\n",
            "+++\ntitle = 1\n...\n本文。\n",
            "---\t \ntitle: x\n---   \n本文。\n",
            "---\ntitle: x\n---\t\n本文。\n",
            "---\ntitle: x\n----\n本文。\n",
            "----\ntitle: x\n----\n本文。\n",
            "--- x\ntitle: x\n---\n本文。\n",
            " ---\ntitle: x\n---\n本文。\n",
            "---\n---\n本文。\n",
            "---\n\ntitle: x\n---\n本文。\n",
            "---\n \t\ntitle: x\n---\n本文。\n",
            "---\ntitle: x\n\n本文。\n",
            "---\ntitle: x\n---",
            "---\n",
            "---",
            // 改行が CRLF・CR だけ・閉じの行だけ CR
            "---\r\ntitle: x\r\n---\r\n本文。\r\n",
            "---\rtitle: x\r---\r本文。\r",
            "---\ntitle: x\n---\r本文。\n",
            // front matter の直後の Markdown
            "---\na: b\n---\n[ref]: /url\n\n[ref]と言えるでしょう。\n",
            "---\na: b\n---\n    code\n\n本文。\n",
            "---\na: b\n---\n| A | B |\n|---|---|\n| 文 | 字 |\n",
            "---\na: b\n---\n<!-- noslop-disable-next-line P01 -->\n本文と言えるでしょう。\n",
            "---\na: b\n---\n本文[^1]。\n\n[^1]: 注の文。\n",
            "---\na: b\n---\n- 項目。\n  続き。\n",
        ] {
            assert_eq!(
                format!("{:#?}", parse(src)),
                format!("{:#?}", parse_with_metadata_blocks(src)),
                "{src:?}"
            );
        }
    }

    #[test]
    fn body_after_front_matter_keeps_lines_and_columns() {
        // BOM は Document が取り除くので、front matter は BOM の直後から始まる
        let src =
            "\u{FEFF}---\ntitle: 表題\ntags: [メモ]\n---\n\n# 見出し\n\n本文と言えるでしょう。\n";
        let doc = crate::document::Document::markdown(src);
        let texts: Vec<_> = doc.sentences.iter().map(|s| doc.sentence_text(s)).collect();
        assert_eq!(texts, ["見出し", "本文と言えるでしょう。"]);
        assert_eq!(doc.line_col(doc.sentences[0].span.start), (6, 3));
        assert_eq!(doc.line_col(doc.sentences[1].span.start), (8, 1));
        assert_eq!(
            doc.file_offset(doc.sentences[1].span.start),
            src.find("本文").unwrap()
        );
    }

    #[test]
    fn marker_lines_that_do_not_form_front_matter_are_read_as_markdown() {
        // 閉じの行がない: 区切り線として読み、後ろは本文 (捨てない)
        assert_eq!(
            outline("---\ntitle: 表題\n\n本文。\n"),
            ["P:title: 表題", "P:本文。"]
        );
        // 開きの次の行が空行: 区切り線。閉じのつもりの行は見出しの下線になる
        assert_eq!(
            outline("---\n\ntitle: 表題\n---\n\n本文。\n"),
            ["H2:title: 表題", "P:本文。"]
        );
        // 1 行目から始まらない
        assert_eq!(
            outline("\n---\ntitle: 表題\n---\n\n本文。\n"),
            ["H2:title: 表題", "P:本文。"]
        );
        // 中身がない、区切りが 4 字
        assert_eq!(outline("---\n---\n本文。\n"), ["P:本文。"]);
        assert_eq!(
            outline("----\ntitle: 表題\n----\n\n本文。\n"),
            ["H2:title: 表題", "P:本文。"]
        );
    }

    #[test]
    fn marker_lines_in_the_middle_do_not_swallow_the_body() {
        // 以前は段落の直後でない --- の行から、次の --- か ... の行までをメタデータとして
        // 捨てていた。閉じのつもりの --- の直前の行は、CommonMark のとおり見出しになる
        let cases = [
            (
                "さて、一。\n\n---\nさて、二。\n\nさて、三。\n---\n\nさて、四。\n",
                [
                    "P:さて、一。",
                    "P:さて、二。",
                    "H2:さて、三。",
                    "P:さて、四。",
                ],
            ),
            // 1 つ目の --- の後に空行がある (以前から区切り線)
            (
                "さて、一。\n\n---\n\nさて、二。\n\nさて、三。\n---\n\nさて、四。\n",
                [
                    "P:さて、一。",
                    "P:さて、二。",
                    "H2:さて、三。",
                    "P:さて、四。",
                ],
            ),
            // 閉じの行がない
            (
                "さて、一。\n\n---\nさて、二。\n\nさて、三。\n\nさて、四。\n",
                [
                    "P:さて、一。",
                    "P:さて、二。",
                    "P:さて、三。",
                    "P:さて、四。",
                ],
            ),
            // ... の行で閉じる形 (... は段落の続き)
            (
                "さて、一。\n\n---\nさて、二。\n\nさて、三。\n...\n\nさて、四。\n",
                [
                    "P:さて、一。",
                    "P:さて、二。",
                    "P:さて、三。 ...",
                    "P:さて、四。",
                ],
            ),
            // リスト項目や見出しの直後の ---、TOML の +++ も同じ
            (
                "- 項目。\n---\nさて、二。\n\nさて、三。\n---\n\nさて、四。\n",
                ["L:項目。", "P:さて、二。", "H2:さて、三。", "P:さて、四。"],
            ),
            (
                "# 見出し\n---\nさて、二。\n\nさて、三。\n---\n\nさて、四。\n",
                ["H1:見出し", "P:さて、二。", "H2:さて、三。", "P:さて、四。"],
            ),
            (
                "さて、一。\n\n+++\nさて、二。\n\nさて、三。\n+++\n\nさて、四。\n",
                [
                    "P:さて、一。",
                    "P:+++ さて、二。",
                    "P:さて、三。 +++",
                    "P:さて、四。",
                ],
            ),
        ];
        for (src, expected) in cases {
            assert_eq!(outline(src), expected, "{src:?}");
            let b = blocks(src);
            let last = b.last().unwrap();
            assert_eq!(
                &src[last.to_source(0..last.text.len()).range()],
                "さて、四。"
            );
        }
    }

    #[test]
    fn front_matter_is_skipped_only_at_the_top() {
        let src =
            "---\ntitle: さて、零。\n---\n\nさて、一。\n\n---\nさて、二。\n---\n\nさて、三。\n";
        assert_eq!(
            outline(src),
            ["P:さて、一。", "H2:さて、二。", "P:さて、三。"]
        );
        let b = blocks(src);
        assert_eq!(
            &src[b[1].to_source(0..b[1].text.len()).range()],
            "さて、二。"
        );
    }

    #[test]
    fn prose_between_marker_lines_at_the_top_is_not_front_matter() {
        // 文書の先頭と途中に区切り線を引いた文書。間に地の文の行があれば front matter ではなく、
        // 本文として読む (以前はその間の本文全体を捨てていた)
        let src = "---\n# 報告\n\n皆様、こんにちは。今日は報告です。\n\n---\n\n以上です。\n";
        assert_eq!(front_matter_len(src), 0);
        assert_eq!(
            outline(src),
            [
                "H1:報告",
                "P:皆様、こんにちは。今日は報告です。",
                "P:以上です。"
            ]
        );
        // キーと値・コメント・リスト・字下げした続き・複数行の文字列は front matter の行
        for src in [
            "---\ntitle: 題\n# コメント\ntags:\n  - メモ\n- 一覧\n---\n本文。\n",
            "---\ndescription: \"一行目\nそのまま続く二行目\"\n---\n本文。\n",
            "+++\ndescription = \"\"\"\n説明の本文です。\n\"\"\"\n+++\n本文。\n",
            "---\n題名: 表題\nまとめ:\n---\n本文。\n",
            // 単一引用符の文字列 ('' は 1 字の ') とフローの配列の続きの行
            "---\ndescription: '一行目\n本文と言えるでしょう。\n最後の行''s'\n\n---\n本文。\n",
            "---\ntags: [\n本文と言えるでしょう。\n]\n---\n本文。\n",
            "---\nmeta: {note: \"一行目\n本文と言えるでしょう。\"}\n---\n本文。\n",
            // コメントの中の引用符は文字列を始めない
            "---\n# \"\ndescription: \"一行目\n本文と言えるでしょう。\n最後の行\"\n---\n本文。\n",
            "+++\n# \"\"\"\ndescription = \"\"\"\n本文と言えるでしょう。\n\"\"\"\n+++\n本文。\n",
            // 値の途中の引用符 (Bob's) は文字列を始めない
            "---\ntitle: Bob's メモ\n---\n本文。\n",
            // ブロックスカラーの本文の記号は解釈しない。アンカーとタグの後ろの引用符は文字列の始まり
            "---\ndescription: |\n  \"引用の開始\ntitle: \"一行目\n二行目\"\n---\n本文。\n",
            "---\ndescription: &desc \"一行目\n二行目\"\n---\n本文。\n",
            "---\ndescription: !!str \"一行目\n二行目\"\n---\n本文。\n",
        ] {
            assert_eq!(outline(src), ["P:本文。"], "{src:?}");
        }
        // 値の途中の引用符の後ろでも、地の文の行を見落とさない。TOML は表として読めなければ
        // front matter ではない
        for src in [
            "---\ntitle: Bob's メモ\nこれは本文です。\n---\n本文。\n",
            // 値の途中の -[ はフローを始めない
            "---\n値: foo-[bar\n\nこれは検査対象の本文です。\n---\n本文。\n",
            "+++\nこれは本文です。\n+++\n本文。\n",
            "+++\ntitle = \"題\"\nこれは本文です。\n+++\n本文。\n",
        ] {
            assert_eq!(front_matter_len(src), 0, "{src:?}");
        }
    }

    /// 文書として読んだブロック ([`parse_document`]) を [`outline`] と同じ形で並べる。
    fn document_outline(src: &str) -> Vec<String> {
        parse_document(src)
            .0
            .iter()
            .map(|b| match b.kind {
                BlockKind::Heading(level) => format!("H{level}:{}", b.text),
                BlockKind::Paragraph => format!("P:{}", b.text),
                BlockKind::ListItem => format!("L:{}", b.text),
                BlockKind::TableCell => format!("T:{}", b.text),
            })
            .collect()
    }

    #[test]
    fn a_fence_wrapping_the_whole_document_is_read_as_the_body() {
        // 外側のフェンスだけを外し、中のコードブロックは読み飛ばす
        let src = "\n````markdown\n# 題\n\n本文と言えるでしょう。\n\n```sh\nls\n```\n````\n\n";
        assert_eq!(document_outline(src), ["H1:題", "P:本文と言えるでしょう。"]);
        // ドキュメントコメントなどの読み方 (parse) では外さない
        assert!(blocks(src).is_empty());
        let doc = crate::document::Document::markdown(src);
        let sentence = doc
            .sentences
            .iter()
            .find(|s| doc.sentence_text(s) == "本文と言えるでしょう。")
            .unwrap();
        assert_eq!(sentence.span.start, src.find("本文").unwrap());
        assert_eq!(doc.line_col(sentence.span.start), (5, 1));
        let b = body(src);
        let wrapper = b.wrapper.unwrap();
        assert_eq!(&src[wrapper.opening.range()], "````markdown");
        assert_eq!(&src[wrapper.closing.unwrap().range()], "````");
        assert_eq!(
            &src[b.range],
            "# 題\n\n本文と言えるでしょう。\n\n```sh\nls\n```\n"
        );
        // 構造の解析も同じ範囲を読む
        let tree = crate::structure::Structure::parse(&doc);
        assert!(
            tree.nodes
                .iter()
                .any(|n| n.kind == crate::structure::NodeKind::Heading(1))
        );
        assert_eq!(tree.nodes[0].span.start, src.find("# 題").unwrap());
    }

    #[test]
    fn an_unlabelled_fence_needs_multiple_prose_paragraphs() {
        let article = "# 近況\r\n\r\n朝は晴れた。\r\n歩いて駅へ向かった。\r\n\r\n## 夕方\r\n\r\n雨が降った。傘を借りた。\r\n\r\n家に着いた。\r\n";
        let src = format!("---\ntitle: 日記\n---\n\n~~~  \r\n{article}~~~~\r\n");
        let (blocks, _, body) = parse_document(&src);
        assert_eq!(&src[body.range], article);
        assert_eq!(blocks.len(), 5);
        assert_eq!(blocks[1].text, "朝は晴れた。歩いて駅へ向かった。");
        let doc = crate::document::Document::markdown(&src);
        assert_eq!(doc.line_col(doc.sentences[1].span.start), (8, 1));
        // 文書コメントなど、断片のフェンスは展開しない。
        assert!(parse(&src).0.is_empty());
    }

    #[test]
    fn unlabelled_code_and_short_examples_stay_code() {
        let paragraph = "風が強い。船は出なかった。";
        let prose = format!("{paragraph}\n\n{paragraph}");
        for other in [
            "echo 完了",
            "#!/bin/sh",
            " 設定を保存した。",
            "    設定を保存した。",
            "// 保存した。終了した。",
            "2026-10-01 12:00 処理が終わった。",
            "警告：入力に誤りがあります。訂正してください。",
            "値=改行を含む。",
            "設定: 書き込みます。\n  詳細: 保存します。",
            "> ここを引用する。",
            "- 買い物に行く。",
            "~~~sh\nls\n~~~",
            "<!-- noslop-disable -->",
            "[link]: https://example.com",
        ] {
            let src = format!("```\n{prose}\n\n{other}\n```");
            assert!(document_outline(&src).is_empty(), "{other:?}");
        }
        for src in [
            format!("```\n{paragraph}\n{paragraph}\n```"),
            format!("```\n{paragraph}\n\n明日は晴れる。\n```"),
            format!("```\n{paragraph}\n\n晴れた。。\n```"),
            format!("```\n{prose}"),
            format!("```text\n{prose}\n```"),
            format!(" ```\n{prose}\n ```"),
            format!("```\n{prose}\n```\n\n[x]: https://example.com"),
            format!("```\n{prose}\n\n```sh\nls\n```\n\n続き。\n```"),
        ] {
            assert!(body(&src).wrapper.is_none(), "{src:?}");
        }
    }

    #[test]
    fn wrapping_fences_in_other_forms() {
        // 閉じがなければ文書の終わりまで。末尾に付いた閉じらしい記号は中身のまま読む
        let unclosed = "```markdown\n# 題\n\nまとめると、こうです。```";
        assert_eq!(
            document_outline(unclosed),
            ["H1:題", "P:まとめると、こうです。```"]
        );
        assert_eq!(body(unclosed).wrapper.unwrap().closing, None);
        // 大文字・チルダ・情報文字列の続き・CRLF
        for src in [
            "```Markdown\n本文です。\n```\n",
            "~~~md title=\"記事\"\n本文です。\n~~~\n",
            "```md\r\n本文です。\r\n```\r\n",
        ] {
            assert_eq!(document_outline(src), ["P:本文です。"], "{src:?}");
        }
        // 外側と内側の front matter をどちらも外す
        let src = "---\ntitle: x\n---\n```markdown\n---\ntitle: y\n---\n本文です。\n```\n";
        assert_eq!(document_outline(src), ["P:本文です。"]);
        assert_eq!(&src[body(src).range], "本文です。\n");
    }

    #[test]
    fn nested_fences_that_close_the_wrapper_early_are_unwrapped() {
        // 外側と同じ長さの ```sh の閉じで、CommonMark では外側も閉じる。最後の行を外側の閉じと
        // みなし、間を本文として読む (中のコードブロックは読み飛ばす)
        let src = "```markdown\n# 題\n\n本文です。\n\n```sh\nls\n```\n\n続きです。\n```\n";
        assert_eq!(
            document_outline(src),
            ["H1:題", "P:本文です。", "P:続きです。"]
        );
        let b = body(src);
        assert_eq!(
            &src[b.range],
            "# 題\n\n本文です。\n\n```sh\nls\n```\n\n続きです。\n"
        );
        let wrapper = b.wrapper.unwrap();
        assert_eq!(&src[wrapper.opening.range()], "```markdown");
        let closing = wrapper.closing.unwrap();
        assert_eq!(closing.start, src.rfind("```").unwrap());
        // リストの中で字下げしたコードブロックと、CRLF・末尾の空白
        let src =
            "```markdown\r\n1. 手順\r\n   ```bash\r\n   make\r\n   ```\r\n2. 次\r\n```  \r\n\r\n";
        assert_eq!(document_outline(src), ["L:手順", "L:次"]);
        assert_eq!(
            &src[body(src).wrapper.unwrap().closing.unwrap().range()],
            "```"
        );
    }

    #[test]
    fn fences_that_do_not_wrap_the_whole_document_stay_code() {
        for src in [
            "```\n本文です。\n```\n",
            "```text\n本文です。\n```\n",
            "  ```markdown\n  本文です。\n  ```\n",
            "以下が記事です。\n\n```markdown\n本文です。\n```\n",
            "```markdown\n本文です。\n```\n\n以上です。\n",
            // 参照リンクの定義はイベントを出さないが、フェンスの後ろの原文
            "```markdown\n本文です。\n```\n\n[x]: https://example.com\n",
            // 先頭に見本を置き、本文とコードが続く (間のフェンスが対にならない)
            "```markdown\n# 見本\n```\n\n本文です。\n\n```sh\nls\n```\n",
            "```markdown\n# 見本\n```\n\n本文です。\n\n```sh\nls\n```\n\n続きです。\n\n```py\nx\n```\n",
            // 間のフェンスは対になるが、言語を指定したコードブロックがない
            "```markdown\n# 見本\n```\nコード\n```\n本文です。\n```\n",
            // 閉じに見えても閉じにならない行 (字下げ 4 字・タブ) で終わる、閉じないブロックがある
            "```markdown\n~~~sh\necho ok\n~~~\n```\n\nこれは本文です。\n\n```text\n    ```\n```\n",
            "```markdown\n~~~sh\necho ok\n~~~\n```\n\nこれは本文です。\n\n```text\n\t```\n```\n",
            // 最後の行が短すぎてフェンスにならない
            "```markdown\n本文。\n```sh\nls\n```\n続き。\n``\n",
            // 最後の行が外側と別の記号のフェンス
            "```markdown\n本文です。\n\n```sh\nls\n```\n\n続きです。\n~~~\n",
            "```markdown\n```\n",
        ] {
            assert_eq!(body(src).wrapper, None, "{src:?}");
            let (blocks, directives, _) = parse_document(src);
            assert_eq!(
                format!("{:#?}", (blocks, directives)),
                format!("{:#?}", parse(src)),
                "{src:?}"
            );
        }
    }

    #[test]
    fn reads_directives_from_html_but_not_code() {
        let src = "<!-- noslop-disable-next-line P01 -- 引用 -->\n本文と言えるでしょう。\n\n```\n<!-- noslop-disable-file -->\n```\n\n文中<!-- noslop-disable-line R03 -->です。\n";
        let (_, d) = parse(src);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].kind, DirectiveKind::DisableNextLine);
        assert_eq!(d[0].rules, vec!["P01"]);
        assert_eq!(d[1].kind, DirectiveKind::DisableLine);
    }

    #[test]
    fn loose_list_paragraphs_and_nested_lists_are_list_items() {
        let src = "- 親の項目\n  - 子の項目\n\n- 段落のある項目\n\n  二段落目。\n";
        let b = blocks(src);
        assert!(b.iter().all(|b| b.kind == BlockKind::ListItem));
        let texts: Vec<_> = b.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(
            texts,
            vec!["親の項目", "子の項目", "段落のある項目", "二段落目。"]
        );
    }

    #[test]
    fn entities_map_to_their_source_range() {
        let src = "A&amp;Bと言えるでしょう。\n";
        let b = blocks(src);
        assert_eq!(b[0].text, "A&Bと言えるでしょう。");
        let pos = b[0].text.find('&').unwrap();
        let span = b[0].to_source(pos..pos + 1);
        assert_eq!(&src[span.range()], "&amp;");
        let pos = b[0].text.find("と言える").unwrap();
        let span = b[0].to_source(pos..pos + "と言える".len());
        assert_eq!(&src[span.range()], "と言える");
    }

    #[test]
    fn html_blocks_read_visible_text_and_preserve_source_offsets() {
        for html in [
            "<p>保存先を分けると言えるでしょう。</p>",
            "<div class=\"note\">保存先を分けると言えるでしょう。</div>",
            "前置き。<span>保存先を分けると言えるでしょう。</span>",
            "<p class=\"lead\">\n保存先を分けると言えるでしょう。\n</p>",
            "<p class=\"lead\">\n\n保存先を分けると言えるでしょう。\n\n</p>",
        ] {
            let src = format!("---\ntitle: メモ\n---\n\n{html}\n");
            let b = blocks(&src);
            let block = b.iter().find(|b| b.text.contains("と言える")).unwrap();
            let at = block.text.find("と言える").unwrap();
            let span = block.to_source(at..at + "と言える".len());
            assert_eq!(&src[span.range()], "と言える", "{html}");
            assert_eq!(span.start, src.find("と言える").unwrap(), "{html}");
        }
    }

    #[test]
    fn html_blocks_exclude_code_comments_and_attributes() {
        let src = "<div title=\"属性と言えるでしょう\">\n<p>表示する本文。</p>\n<pre>コードと言えるでしょう。</pre>\n<code>例と言えるでしょう。</code>\n<script>const x = '設定と言えるでしょう';</script>\n<style>/* 装飾と言えるでしょう */</style>\n<!-- コメントと言えるでしょう -->\n<p hidden>非表示と言えるでしょう。</p>\n</div>\n";
        let b = blocks(src);
        assert_eq!(b.len(), 1, "{b:?}");
        assert_eq!(b[0].text.trim(), "表示する本文。");
    }

    #[test]
    fn html_blocks_keep_inline_text_entities_and_element_boundaries() {
        let src = "<div><p>保存<strong>先</strong>を&amp;分ける。</p><p>次の文。</p></div>\n";
        let b = blocks(src);
        assert_eq!(b.len(), 2, "{b:?}");
        assert_eq!(b[0].text, "保存先を&分ける。");
        assert_eq!(b[1].text, "次の文。");
        let at = b[0].text.find('&').unwrap();
        assert_eq!(&src[b[0].to_source(at..at + 1).range()], "&amp;");
        let at = b[0].text.find('先').unwrap();
        assert_eq!(&src[b[0].to_source(at..at + "先".len()).range()], "先");
    }

    #[test]
    fn html_blocks_keep_markdown_quote_list_and_footnote_context() {
        for (src, quote, footnote, kind) in [
            (
                "> <div>\n> 本文。\n> </div>\n",
                true,
                false,
                BlockKind::Paragraph,
            ),
            (
                "- <div>\n  本文。\n  </div>\n",
                false,
                false,
                BlockKind::ListItem,
            ),
            (
                "[^x]: <div>\n    本文。\n    </div>\n",
                false,
                true,
                BlockKind::Paragraph,
            ),
        ] {
            let b = blocks(src);
            assert_eq!(b.len(), 1, "{src}: {b:?}");
            assert_eq!(b[0].text.trim(), "本文。", "{src}");
            assert_eq!(b[0].in_quote, quote);
            assert_eq!(b[0].in_footnote, footnote);
            assert_eq!(b[0].kind, kind);
            let at = b[0].text.find("本文").unwrap();
            assert_eq!(&src[b[0].to_source(at..at + "本文".len()).range()], "本文");
        }
    }

    #[test]
    fn html_blocks_keep_element_kinds_and_english_paragraphs() {
        let src = "<div><h2>見出し</h2><ul><li>項目</li></ul><table><tr><td>表の値</td></tr></table><blockquote><p>引用。</p></blockquote><p>First paragraph.</p><p>Second paragraph.</p></div>\n";
        let b = blocks(src);
        assert_eq!(b.len(), 6, "{b:?}");
        assert_eq!(b[0].kind, BlockKind::Heading(2));
        assert_eq!(b[1].kind, BlockKind::ListItem);
        assert_eq!(b[2].kind, BlockKind::TableCell);
        assert!(b[3].in_quote);
        assert_eq!(b[4].text, "First paragraph.");
        assert_eq!(b[5].text, "Second paragraph.");
    }

    #[test]
    fn html_blocks_keep_exclusions_across_blank_lines_and_inline_tags() {
        for src in [
            "<div>\n<code>\n\n除く本文。\n\n</code>\n<p>残す本文。</p>\n</div>\n",
            "<div hidden>\n<p>除く本文。</p>\n\n除く本文。\n\n</div>\n\n残す本文。\n",
            "<div>\n<pre>\n\n除く本文。\n</pre>\n<p>残す本文。</p>\n</div>\n",
            "前文<code>除く本文。</code>残す本文。\n",
        ] {
            let b = blocks(src);
            assert!(
                b.iter().any(|b| b.text.contains("残す本文")),
                "{src}: {b:?}"
            );
            assert!(
                b.iter().all(|b| !b.text.contains("除く本文")),
                "{src}: {b:?}"
            );
        }
    }

    #[test]
    fn unclosed_inline_html_does_not_hide_later_markdown_blocks() {
        for tag in ["code", "pre", "span hidden", "template"] {
            let src = format!("前文<{tag}>除く本文。\n\n残す本文。\n");
            let b = blocks(&src);
            assert!(
                b.iter().any(|b| b.text.contains("残す本文")),
                "{src}: {b:?}"
            );
            assert!(
                b.iter().all(|b| !b.text.contains("除く本文")),
                "{src}: {b:?}"
            );
        }
    }

    /// 詰まったリストの項目には段落の終わりが来ないので、閉じていない行内の要素は項目の終わりで閉じる
    /// (ブラウザも `</li>` で閉じる)。次の項目と、リストの後ろの段落は表示される本文。
    #[test]
    fn unclosed_inline_html_in_a_tight_list_item_ends_with_the_item() {
        for tag in ["code", "span hidden", "template"] {
            let src = format!("- 前文<{tag}>除く本文。\n- 次の項目の本文。\n\n後の段落の本文。\n");
            let b = blocks(&src);
            assert!(
                b.iter().all(|b| !b.text.contains("除く本文")),
                "{src}: {b:?}"
            );
            for kept in ["前文", "次の項目の本文", "後の段落の本文"] {
                assert!(
                    b.iter().any(|b| b.text.contains(kept)),
                    "{kept}: {src}: {b:?}"
                );
            }
        }
    }

    /// 親の項目で閉じていない行内の要素は、入れ子の子の項目にも続き、親の項目の終わりで閉じる
    /// (子の項目の終わりで親の状態を消さない)。子の項目で開いた要素は、その子の項目の終わりで閉じる。
    #[test]
    fn unclosed_inline_html_in_a_parent_item_covers_every_nested_item() {
        for tag in ["code", "span hidden", "template"] {
            let src = format!(
                "- 前文<{tag}>除く本文。\n  - 子の一つ目。\n  - 子の二つ目。\n- 次の項目の本文。\n"
            );
            let b = blocks(&src);
            for hidden in ["除く本文", "子の一つ目", "子の二つ目"] {
                assert!(
                    b.iter().all(|b| !b.text.contains(hidden)),
                    "{hidden}: {src}: {b:?}"
                );
            }
            for kept in ["前文", "次の項目の本文"] {
                assert!(
                    b.iter().any(|b| b.text.contains(kept)),
                    "{kept}: {src}: {b:?}"
                );
            }

            let src = format!("- 親の本文。\n  - 子の前<{tag}>除く本文。\n  - 子の二つ目。\n");
            let b = blocks(&src);
            assert!(
                b.iter().all(|b| !b.text.contains("除く本文")),
                "{src}: {b:?}"
            );
            for kept in ["親の本文", "子の前", "子の二つ目"] {
                assert!(
                    b.iter().any(|b| b.text.contains(kept)),
                    "{kept}: {src}: {b:?}"
                );
            }
        }
    }

    /// 項目の中身より深く字下げした HTML ブロックでは、字下げの余りが原文の範囲を持たない空白として
    /// HTML ブロックの中に来る。本文にしないので、ブロックは原文の順に重ならずに並ぶ (並びが崩れると、
    /// ブロックの間の原文を切り出すルールが落ちていた)。
    #[test]
    fn indented_html_block_in_a_list_item_keeps_blocks_in_source_order() {
        for indent in ["   ", "\t"] {
            let src =
                format!("- 項目の本文です。\n{indent}<!-- メモ -->補足です。\n  続きの文です。\n");
            let b = blocks(&src);
            for pair in b.windows(2) {
                assert!(pair[0].span.end <= pair[1].span.start, "{src:?}: {b:?}");
            }
            for kept in ["項目の本文です", "補足です", "続きの文です"] {
                assert!(
                    b.iter().any(|b| b.text.contains(kept)),
                    "{kept}: {src:?}: {b:?}"
                );
            }
        }
    }

    #[test]
    fn html_blocks_link_heading_and_body_to_the_html_structure_node() {
        let doc = crate::document::Document::markdown(
            "# 案内\n\n<h1 align=\"center\">製品名</h1>\n<p>説明の本文。</p>\n\n## 次の節\n",
        );
        let structure = crate::structure::Structure::parse(&doc);
        let html = structure
            .nodes
            .iter()
            .find(|n| n.kind == crate::structure::NodeKind::Html)
            .unwrap();
        assert_eq!(html.block_ids, vec![1, 2]);
        assert_eq!(doc.blocks[1].kind, BlockKind::Heading(1));
        assert_eq!(doc.blocks[2].kind, BlockKind::Paragraph);
    }
}
