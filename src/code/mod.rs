//! コードのコメントと静的な文言を、文章として検査するためのブロックにする (tree-sitter)。
//!
//! 言語ごとの文法でコメント (と Python の docstring) を取り出し、コメントの記号を外した本文を
//! ブロックにする。位置は原文 (コードのファイル) のバイト位置に戻す。コードのファイルの文書は
//! 互いに独立した断片の集まり ([`DocumentKind::Fragments`](crate::document::DocumentKind)) として
//! 扱い、文ごとに判定するルールだけを当てる。静的な文字列と JSX/HTML の文言も独立した断片として読む。
//!
//! 流れは次のとおり。
//!
//! 1. 文法でコメントのノードを取り出し、言語ごとの記号 (`//`・`#`・`/* */`・`<!-- -->` など) と、
//!    文書のコメント (`///`・`/** */`・docstring) かを決める ([`extract`])
//! 2. 記号・飾りを外した本文の行にし、shebang・ツールへの指示 (`eslint-disable` など)・抑制
//!    コメント (中身全体が `noslop-disable-next-line P01` の形のもの) を外す。同じ記号の行の
//!    コメントが隣り合う行に続けば 1 つにまとめ、著作権・ライセンスの表記を外す ([`body`])
//! 3. 日本語を含むまとまりをブロックにする。普通のコメントは段落に、文書のコメントと docstring は
//!    Markdown として、C# の XML ドキュメントコメントと Javadoc はタグを外して読む ([`build`])

mod body;
mod build;
mod extract;
mod static_text;

use crate::diagnostic::Span;
use crate::document::{Block, Directive, MarkKind, ParseOptions};

pub use crate::language::CodeLanguage;
pub(crate) use build::markdown_comment;

/// コードからコメントと静的な文言のブロック、抑制のコメントを取り出す。
///
/// ブロックの解析用テキストはコメントの記号を外した本文で、[`Block::to_source`] で原文
/// (`source`) のバイト位置に戻る。
pub fn parse(source: &str, language: CodeLanguage) -> (Vec<Block>, Vec<Directive>) {
    parse_with_options(source, language, &ParseOptions::default())
}

/// 設定を指定して、コメントと静的な文言を取り出す。
pub fn parse_with_options(
    source: &str,
    language: CodeLanguage,
    options: &ParseOptions,
) -> (Vec<Block>, Vec<Directive>) {
    let parsed = parse_code(source, language, options);
    (parsed.blocks, parsed.directives)
}

/// コードから取り出したもの。
pub(crate) struct Parsed {
    pub(crate) blocks: Vec<Block>,
    pub(crate) directives: Vec<Directive>,
    /// 名前から Markdown と分かる文字列の中で、Markdown として読むと役目の決まる `**`
    /// (太字になる記号と、コードの中の記号) の原文の範囲 (始まりの順で、重なりはない)。
    pub(crate) resolved_stars: Vec<Span>,
    /// リンクが残った Markdown コメントごとの本文の行。改稿の比較で行き先を解決する。
    pub(crate) markdown_comments: Vec<Vec<Span>>,
}

/// 文書として読むときの入口。ブロックと抑制のコメントに加えて、ブロックには載せない
/// 文字列の読み方 (Markdown として読むと役目の決まる記号) も返す。
pub(crate) fn parse_code(source: &str, language: CodeLanguage, options: &ParseOptions) -> Parsed {
    let Some(tree) = extract::tree(source, language) else {
        return Parsed {
            blocks: Vec::new(),
            directives: Vec::new(),
            resolved_stars: Vec::new(),
            markdown_comments: Vec::new(),
        };
    };
    let raws = extract::comments(source, language, &tree);
    let owned: Vec<_> = raws.iter().map(|c| c.span).collect();
    let (comments, mut directives) = body::prepare(source, language, raws);
    let mut blocks = Vec::new();
    let mut markdown_comments = Vec::new();
    for group in body::group(source, comments) {
        let start = blocks.len();
        build::build(source, &group, &mut blocks, &mut directives);
        if group.reading == extract::Reading::Markdown
            && blocks[start..]
                .iter()
                .flat_map(|b| &b.marks)
                .any(|m| m.kind == MarkKind::Link)
        {
            markdown_comments.push(group.lines);
        }
    }
    let mut stars = static_text::Stars::default();
    if options.static_text {
        blocks.extend(static_text::extract(
            source,
            language,
            tree.root_node(),
            &owned,
            &mut stars,
        ));
    }
    blocks.sort_by_key(|b| b.span.start);
    directives.sort_by_key(|d| d.span.start);
    directives.dedup_by_key(|d| d.span.start);
    Parsed {
        resolved_stars: stars.into_spans(&blocks),
        markdown_comments,
        blocks,
        directives,
    }
}

#[cfg(test)]
mod tests;
