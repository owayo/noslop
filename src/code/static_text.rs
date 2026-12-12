//! ソースで確定する文言だけを読む。式の評価は行わず、検査する断片はリテラルごとに分けたままにする
//! (つないで読むのは、名前から Markdown と分かる値の中で、強調の記号の役目を決めるときだけ)。

mod declared;
mod decode;
mod markup;
mod strings;

use tree_sitter::Node;

use super::CodeLanguage;
use crate::diagnostic::Span;
use crate::document::Block;
use crate::html::text::Builder;

pub(super) use declared::Stars;

/// 文字列、本文、表示属性のそれぞれを独立した断片として取り出す。
///
/// 名前から Markdown と分かる文字列の中で役目の決まる `**` (太字になる記号と、コードの中の
/// 記号) の原文の範囲を、`stars` に足す。
pub(super) fn extract(
    source: &str,
    language: CodeLanguage,
    root: Node<'_>,
    comments: &[Span],
    stars: &mut Stars,
) -> Vec<Block> {
    let mut out = Vec::new();
    if language == CodeLanguage::Html {
        markup::extract(source, language, root, comments, &mut out, stars);
    } else {
        walk(source, language, root, comments, &mut out, stars);
        declared::read_deferred(source, language, root, stars);
    }
    out
}

fn walk(
    source: &str,
    language: CodeLanguage,
    root: Node<'_>,
    comments: &[Span],
    out: &mut Vec<Block>,
    stars: &mut Stars,
) {
    let mut nodes = vec![root];
    while let Some(node) = nodes.pop() {
        if owned(node, comments) {
            continue;
        }
        if markup::is_element(node) {
            markup::extract(source, language, node, comments, out, stars);
            continue;
        }
        if matches!(
            node.kind(),
            "regex"
                | "regex_literal"
                | "regex_pattern"
                | "regular_expression"
                | "comment"
                | "line_comment"
                | "block_comment"
        ) {
            continue;
        }
        let before = out.len();
        if let Some(holes) = strings::extract(source, language, node, out) {
            // 記号のある断片だけ、値の行き先の名前を調べる (ほとんどの文字列は調べずに済む)
            if out[before..].iter().any(|block| block.text.contains("**")) {
                declared::read(source, language, node, stars);
            }
            nodes.extend(holes.into_iter().rev());
            continue;
        }
        let mut cursor = node.walk();
        nodes.extend(
            node.named_children(&mut cursor)
                .collect::<Vec<_>>()
                .into_iter()
                .rev(),
        );
    }
}

fn owned(node: Node<'_>, comments: &[Span]) -> bool {
    let at = comments.partition_point(|s| s.start <= node.start_byte());
    at > 0 && node.end_byte() <= comments[at - 1].end
}

#[cfg(test)]
mod tests;
