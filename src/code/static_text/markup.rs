//! HTML・JSX の本文と表示属性。項目の境界を保ち、インライン要素だけをつなぐ。

use super::{
    Builder, CodeLanguage, Stars, declared,
    decode::{self, Mode},
};
use crate::{diagnostic::Span, document::Block};
use tree_sitter::Node;

const DISPLAY_ATTRIBUTES: &[&str] = &[
    "title",
    "placeholder",
    "aria-label",
    "aria-description",
    "alt",
    "label",
];
const INLINE: &[&str] = &[
    "span", "strong", "em", "a", "b", "i", "u", "s", "small", "mark", "abbr", "time", "sup", "sub",
    "wbr",
];
const EXCLUDED: &[&str] = &["script", "style", "code", "pre", "template"];

pub(super) fn is_element(n: Node<'_>) -> bool {
    matches!(
        n.kind(),
        "element"
            | "self_closing_tag"
            | "script_element"
            | "style_element"
            | "jsx_element"
            | "jsx_self_closing_element"
    )
}

enum Task<'t> {
    Node(Node<'t>),
    /// 要素の終わり。本文を区切り、Markdown の本文を読んでいるかを、入る前の状態に戻す。
    Boundary(bool),
    Whitespace(Span),
}

/// 本文を区切る。名前から Markdown と分かる JSX の要素の、じかに書いた文字列だけの本文
/// (`markdown`) なら、その文字列を 1 つの値として読み、役目の決まる `**` を控える。
fn flush(source: &str, b: &mut Builder, out: &mut Vec<Block>, markdown: bool, stars: &mut Stars) {
    let before = out.len();
    b.finish(out);
    if markdown && let [block] = &out[before..] {
        declared::read_text(source, block, stars);
    }
}

pub(super) fn extract(
    source: &str,
    lang: CodeLanguage,
    root: Node<'_>,
    comments: &[Span],
    out: &mut Vec<Block>,
    stars: &mut Stars,
) {
    extract_with_attributes(source, lang, root, comments, out, stars, true);
}

fn extract_with_attributes(
    source: &str,
    lang: CodeLanguage,
    root: Node<'_>,
    comments: &[Span],
    out: &mut Vec<Block>,
    stars: &mut Stars,
    display_attributes: bool,
) {
    let mut tasks = vec![Task::Node(root)];
    let mut b = Builder {
        keep_non_japanese: !display_attributes,
        ..Builder::default()
    };
    // 名前から Markdown と分かる JSX の要素の、じかに書いた文字列だけの本文を読んでいるか
    let mut markdown = false;
    while let Some(task) = tasks.pop() {
        let n = match task {
            Task::Node(n) => n,
            Task::Boundary(outer) => {
                flush(source, &mut b, out, markdown, stars);
                markdown = outer;
                continue;
            }
            Task::Whitespace(span) => {
                decode::markup(source, span, false, &mut b, out);
                continue;
            }
        };
        if super::owned(n, comments) {
            continue;
        }
        match n.kind() {
            "document" if lang == CodeLanguage::Html => {
                tasks.extend(html_children(source, n, false).into_iter().rev());
            }
            "text" | "jsx_text" | "entity" => {
                decode::markup(
                    source,
                    Span::new(n.start_byte(), n.end_byte()),
                    n.kind() == "jsx_text",
                    &mut b,
                    out,
                );
            }
            "jsx_expression" => {
                flush(source, &mut b, out, markdown, stars);
                super::walk(source, lang, n, comments, out, stars);
            }
            _ if is_element(n) => {
                let Some(open) = opening(n) else {
                    flush(source, &mut b, out, markdown, stars);
                    continue;
                };
                let tag = tag_name(open, source);
                let lower = tag.to_ascii_lowercase();
                let intrinsic = lang == CodeLanguage::Html || tag == lower;
                let line_break = intrinsic && lower == "br";
                let is_hidden = hidden(open, source);
                if intrinsic
                    && (EXCLUDED.contains(&lower.as_str())
                        || !display_attributes && lower == "textarea")
                    || is_hidden && !line_break
                {
                    flush(source, &mut b, out, markdown, stars);
                    continue;
                }
                if intrinsic && lower == "head" {
                    flush(source, &mut b, out, markdown, stars);
                    // head のメタデータは読まず、title 要素だけを独立して読む。
                    let mut c = n.walk();
                    let titles: Vec<_> = n
                        .named_children(&mut c)
                        .filter(|child| {
                            is_element(*child)
                                && opening(*child).is_some_and(|o| {
                                    tag_name(o, source).eq_ignore_ascii_case("title")
                                })
                        })
                        .collect();
                    tasks.extend(titles.into_iter().rev().map(Task::Node));
                    continue;
                }
                if display_attributes && !is_hidden {
                    attributes(source, lang, open, comments, out, stars);
                }
                if line_break {
                    if is_hidden {
                        flush(source, &mut b, out, markdown, stars);
                    } else {
                        let at = b.text.len();
                        b.opaque("\n", Span::new(open.start_byte(), open.end_byte()));
                        b.sentence_breaks.push(at);
                    }
                    // HTML 文法は br の後の本文を子にするため、改行を足した後も読み進める。
                }
                let boundary = !line_break && (!intrinsic || !INLINE.contains(&lower.as_str()));
                if boundary {
                    flush(source, &mut b, out, markdown, stars);
                    tasks.push(Task::Boundary(markdown));
                    // 入れ子の要素や式の並ぶ本文は、1 つの文字列の値にならないので読まない
                    markdown = declared::jsx_text_body(lang, source, n, stars);
                }
                let mut c = n.walk();
                let children: Vec<_> = n
                    .named_children(&mut c)
                    .filter(|child| {
                        !matches!(
                            child.kind(),
                            "start_tag"
                                | "end_tag"
                                | "self_closing_tag"
                                | "jsx_opening_element"
                                | "jsx_closing_element"
                                | "jsx_attribute"
                                | "identifier"
                                | "member_expression"
                                | "nested_identifier"
                        )
                    })
                    .collect();
                if lang == CodeLanguage::Html {
                    tasks.extend(html_children(source, n, line_break).into_iter().rev());
                } else {
                    tasks.extend(children.into_iter().rev().map(Task::Node));
                }
            }
            "start_tag"
            | "end_tag"
            | "self_closing_tag"
            | "jsx_opening_element"
            | "jsx_closing_element"
            | "comment"
            | "tag_name"
            | "attribute_name" => {}
            _ => {
                flush(source, &mut b, out, markdown, stars);
                if display_attributes {
                    super::walk(source, lang, n, comments, out, stars);
                } else {
                    let mut c = n.walk();
                    tasks.extend(
                        n.named_children(&mut c)
                            .collect::<Vec<_>>()
                            .into_iter()
                            .rev()
                            .map(Task::Node),
                    );
                }
            }
        }
    }
    flush(source, &mut b, out, markdown, stars);
}

/// HTML 文法がノードの外に置く空白を補い、本文を原文の順に並べる。
fn html_children<'t>(source: &str, n: Node<'t>, line_break: bool) -> Vec<Task<'t>> {
    let mut c = n.walk();
    let all: Vec<_> = n.named_children(&mut c).collect();
    let mut ordered = Vec::new();
    for (i, child) in all.iter().enumerate() {
        if i > 0 {
            let span = Span::new(all[i - 1].end_byte(), child.start_byte());
            if span.start < span.end
                && source[span.range()]
                    .bytes()
                    .all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 12))
            {
                ordered.push(Task::Whitespace(span));
            }
        }
        // 要素のタグは処理済み。文書直下の自己終了タグは独立した要素として読む。
        if !matches!(child.kind(), "start_tag" | "end_tag")
            && !(is_element(n) && child.kind() == "self_closing_tag")
        {
            ordered.push(Task::Node(*child));
        }
    }
    // br の暗黙の終端までの空白は、最後の子にも親の隙間にも含まれない。
    if line_break && let Some(last) = all.last() {
        let span = Span::new(last.end_byte(), n.end_byte());
        if span.start < span.end
            && source[span.range()]
                .bytes()
                .all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 12))
        {
            ordered.push(Task::Whitespace(span));
        }
    }
    ordered
}

fn opening(n: Node<'_>) -> Option<Node<'_>> {
    if matches!(n.kind(), "jsx_self_closing_element" | "self_closing_tag") {
        return Some(n);
    }
    let mut c = n.walk();
    n.named_children(&mut c).find(|n| {
        matches!(
            n.kind(),
            "start_tag" | "self_closing_tag" | "jsx_opening_element"
        )
    })
}

fn tag_name<'s>(n: Node<'_>, source: &'s str) -> &'s str {
    let mut c = n.walk();
    n.named_children(&mut c)
        .find(|n| {
            matches!(
                n.kind(),
                "tag_name" | "identifier" | "member_expression" | "nested_identifier"
            )
        })
        .map_or("", |n| &source[n.byte_range()])
}

fn attribute_name<'s>(n: Node<'_>, source: &'s str) -> &'s str {
    n.named_child(0).map_or("", |n| &source[n.byte_range()])
}

fn hidden(open: Node<'_>, source: &str) -> bool {
    let mut c = open.walk();
    open.named_children(&mut c)
        .filter(|n| matches!(n.kind(), "attribute" | "jsx_attribute"))
        .any(|a| {
            if !attribute_name(a, source).eq_ignore_ascii_case("hidden") {
                return false;
            }
            if a.kind() == "attribute" {
                return true;
            } // HTML の真偽属性は値にかかわらず有効。
            let value = a.named_child(1);
            value.is_none_or(|v| {
                if v.kind() == "string" {
                    return true;
                }
                if v.kind() != "jsx_expression" {
                    return false;
                }
                let mut c = v.walk();
                let mut children = v.named_children(&mut c).filter(|n| n.kind() != "comment");
                children.next().is_some_and(|n| n.kind() == "true") && children.next().is_none()
            })
        })
}

fn attributes(
    source: &str,
    lang: CodeLanguage,
    open: Node<'_>,
    comments: &[Span],
    out: &mut Vec<Block>,
    stars: &mut Stars,
) {
    let mut c = open.walk();
    for a in open
        .named_children(&mut c)
        .filter(|n| matches!(n.kind(), "attribute" | "jsx_attribute"))
    {
        if !DISPLAY_ATTRIBUTES.contains(&attribute_name(a, source).to_ascii_lowercase().as_str()) {
            continue;
        }
        let Some(value) = a.named_child(1) else {
            continue;
        };
        if value.kind() == "jsx_expression" {
            super::walk(source, lang, value, comments, out, stars);
        } else {
            let span = match value.kind() {
                "string" | "quoted_attribute_value" => {
                    let s = &source[value.byte_range()];
                    let close =
                        usize::from(s.len() >= 2 && s.as_bytes().first() == s.as_bytes().last());
                    Span::new(
                        value.start_byte() + 1,
                        value.end_byte().saturating_sub(close),
                    )
                }
                "attribute_value" => Span::new(value.start_byte(), value.end_byte()),
                _ => continue,
            };
            if span.start > span.end {
                continue;
            }
            let mut b = Builder::default();
            decode::append(source, span, Mode::Html, &mut b, out);
            b.finish(out);
        }
    }
}
