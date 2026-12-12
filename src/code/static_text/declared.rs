//! 名前から Markdown と分かる文字列の値と、その中で役目の決まる強調の記号。
//!
//! 読むのは、値の全体がコードの字面から決まる文字列だけにする。文字列のリテラルから、それを含む
//! 式を外へたどり、値を作る式 (リテラル 1 つか、決まったつなぎ方で並べた式) と、値の行き先を求める。
//! 行き先が、名前に `md`・`mdx`・`markdown` の語がある束縛先 (変数・定数・フィールド・キー・名前付きの
//! 引数) か、その名前の呼び出し先 (関数・メソッド・マクロ・型・JSX の要素) に渡すただ 1 つの引数なら、
//! 書き手が Markdown として書いた値とみなす。
//!
//! 値は、リテラルを復号してつないだ全体を Markdown として 1 回だけ読む。断片ごとには読まない
//! (`concat!("案内は**", "**注意**です。")` のように、つないだ後で記号の役目が変わるため)。太字として
//! 解釈される `**` と、コード (インラインコード・コードブロック) の中に文字のまま書いた `**` の
//! 原文の範囲を控える。`$` を含む値は、数式を描く読み方と描かない読み方の、どちらでも役目が決まる
//! 記号だけを控える。ブロックは組み直さない (ほかのルールの読み方を変えないため)。
//!
//! 値が字面から決まらない文字列は読まない。補間や書式の穴のある文字列、文字列のリテラルでない項と
//! つないだ式、追記 (`+=`・`push_str`)、引数が 2 つ以上ある呼び出しに位置で渡す文字列、変換の
//! 分からない呼び出しやマクロを通る文字列、エスケープを含むタグ付きテンプレート、配列やオブジェクトの
//! 中の文字列、条件分岐の値がこれに当たる。穴に入る値やほかの値とのつながり方で、記号の役目が
//! 変わりうる。
//!
//! たどるのは、文法ごとに実物を読ませて確かめた構文だけで、挙げていない構文に出たところで打ち切る。
//! 囲む関数やファイルの名前、変数に入れた値の行き先は見ない。名前は字面どおりに読み、同じ名前の
//! 別の定義 (自作の `concat!` や、別の名前で取り込んだマクロ) は見分けない。Unicode エスケープで
//! 書いた名前は、字面と名前が同じとは限らないので読まない。JSX の要素は、コンポーネントの名前だけを
//! 読む (小文字で始まる単純な名前は、HTML の要素になる)。
//!
//! Rust のマクロの引数は、構文木では字句の並びになり、式か、パターンか、字句のまま使うのかが
//! マクロごとに違う。引数を式の並びとして評価すると確かめたマクロだけ、式として読み直して
//! ([`expand`])、ふつうの式と同じ読み方でたどる。ほかのマクロは、名前の当たるマクロにただ 1 つの
//! リテラルを渡す形 (`markdown!("…")`) だけを読む。どちらも、式か、ブロックの中の文として書いた
//! マクロに限る ([`evaluated`])。型・パターン・項目の場所のマクロと、属性の中の値は、引数を値として
//! 評価するとは限らない。マクロの中のマクロは、外側を読み直すまで場所が分からないので、外側から
//! 1 段ずつ読み直す。書式の名前付きの引数 (`println!("{md}", md = "…")`) は、書式の穴に入る値
//! なので、束縛として読まない。`concat!` の引数に書いたほかのマクロは、つないだ値の一部になるので、
//! その `concat!` ごと読まない ([`only_literals`])。
//!
//! 構文の誤りから回復した木では、呼び出しでないものが呼び出しに見えることがある。誤りのある文、
//! 読み飛ばした字句の隣の文、誤りから回復した構文に囲まれた文、開きタグと閉じタグの名前が違う
//! JSX の要素がある文や、その要素に囲まれた値は読まない ([`sound`])。
//!
//! リテラルの値は、実行時の値が 1 つに決まるものだけを読む (`strings::whole`)。検査する断片とは
//! 別に読み、断片の読み方は変えない。

use std::{collections::HashSet, ops::Range};

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use tree_sitter::Node;

use super::{CodeLanguage, strings};
use crate::{diagnostic::Span, document::Block};

/// 名前から Markdown と分かる文字列の中で、役目の決まった `**` の原文の範囲。
#[derive(Default)]
pub(in crate::code) struct Stars {
    spans: Vec<Span>,
    /// 読み終えた値の式。つないだ式は、どのリテラルから来ても 1 回だけ読む
    seen: HashSet<usize>,
    /// 項としてたどり終えた、つなぐ式 (`concat!` の引数の並び・`+` の式・隣り合うリテラル)。
    /// 同じ式のほかの項から、外側をたどり直さない
    walked: HashSet<usize>,
    /// Rust のマクロの引数の中にあって、読むのを後に回したリテラルの原文の範囲。マクロの引数を
    /// 式として読み直した木 ([`expand`]) でたどるので、ファイルを見終えてからまとめて読む
    /// ([`read_deferred`])
    deferred: Vec<Range<usize>>,
    /// 開きタグと閉じタグの名前が違う JSX の要素の、始まりの位置 (昇順)。初めて要るときに、
    /// ファイルの全体から 1 回だけ求める ([`sound`])
    mismatched: Option<Vec<usize>>,
}

impl Stars {
    /// 始まりの順に並べた範囲 (重なりはない)。
    pub(in crate::code) fn into_spans(mut self, blocks: &[Block]) -> Vec<Span> {
        if self.spans.is_empty() {
            return self.spans;
        }
        // つないだ値と検査用の断片では、エスケープの読み方や切れ目が違う。
        // P23 が実際に対にする、断片でちょうど 2 個の連なりだけを残す。
        self.spans
            .sort_unstable_by_key(|span| (span.start, span.end));
        let mut found = Vec::new();
        for block in blocks {
            for at in star_pairs(&block.text) {
                let span = block.to_source(at..at + 2);
                if self
                    .spans
                    .binary_search_by_key(&(span.start, span.end), |s| (s.start, s.end))
                    .is_ok()
                {
                    found.push(span);
                }
            }
        }
        found.sort_unstable_by_key(|span| span.start);
        found.dedup();
        found
    }
}

/// リテラル `literal` を含む値が、名前から Markdown と分かり、全体が字面から決まるなら、
/// Markdown として読んで役目の決まる `**` を控える。
///
/// Rust のマクロの引数の中のリテラルは、ここでは読まずに控える。ファイルを見終えてから
/// [`read_deferred`] で読む。
pub(super) fn read(source: &str, lang: CodeLanguage, literal: Node<'_>, stars: &mut Stars) {
    let in_macro = lang == CodeLanguage::Rust
        && literal
            .parent()
            .is_some_and(|parent| parent.kind() == "token_tree");
    if in_macro {
        stars.deferred.push(literal.byte_range());
    } else {
        read_value(source, lang, literal, stars);
    }
}

/// [`read`] が後に回した、Rust のマクロの引数の中のリテラルを読む (`root` はファイルの木の根)。
///
/// 引数を式として読み直した木 ([`expand`]) があれば、同じ位置のリテラルからたどる。書き換えた形が
/// 式として読めなければ (確かめたマクロの引数に、式にならない字句がある)、リテラルは別の種類の
/// ノードになるか、誤りのある文の中に入る (誤りは [`sound`] が見る)。
///
/// リテラルは、木を 1 回たどってまとめて探す (1 つずつ根から探すと、文の多いファイルで、探す
/// 手間がリテラルの数の 2 乗になる)。
pub(super) fn read_deferred(source: &str, lang: CodeLanguage, root: Node<'_>, stars: &mut Stars) {
    let mut wanted = std::mem::take(&mut stars.deferred);
    if wanted.is_empty() {
        return;
    }
    wanted.sort_by_key(|range| range.start);
    let expanded = expand(source, root);
    let (root, capped) = match &expanded {
        Some(expanded) => (expanded.tree.root_node(), expanded.capped.as_slice()),
        None => (root, [].as_slice()),
    };
    for literal in literals_at(root, &wanted) {
        // 読み直しの上限の段のマクロの中に、字句の並びのまま残ったマクロは、もう 1 段内側になる
        let beyond = literal
            .parent()
            .is_some_and(|parent| parent.kind() == "token_tree")
            && within(capped, literal.start_byte());
        if !beyond {
            read_value(source, lang, literal, stars);
        }
    }
}

/// 木の中の、`wanted` (始まりの昇順で、重ならない) の範囲をちょうど占める、Rust の文字列の
/// リテラル (始まりの順)。
fn literals_at<'t>(root: Node<'t>, wanted: &[Range<usize>]) -> Vec<Node<'t>> {
    let mut found = Vec::with_capacity(wanted.len());
    let mut nodes = vec![root];
    while let Some(node) = nodes.pop() {
        // 探す範囲を含まない部分木は、たどらない
        let next = wanted.partition_point(|range| range.start < node.start_byte());
        let Some(range) = wanted
            .get(next)
            .filter(|range| range.start < node.end_byte())
        else {
            continue;
        };
        if node.byte_range() == *range && strings::is_literal(CodeLanguage::Rust, node.kind()) {
            found.push(node);
            continue;
        }
        let mut c = node.walk();
        nodes.extend(
            node.named_children(&mut c)
                .collect::<Vec<_>>()
                .into_iter()
                .rev(),
        );
    }
    found
}

/// 位置 `at` が、`ranges` (始まりの昇順で、重ならない) のどれかの中にあるか。
fn within(ranges: &[Range<usize>], at: usize) -> bool {
    let after = ranges.partition_point(|range| range.start <= at);
    after > 0 && at < ranges[after - 1].end
}

fn read_value(source: &str, lang: CodeLanguage, literal: Node<'_>, stars: &mut Stars) {
    let Some(root) = value(source, lang, literal, &mut stars.walked) else {
        return;
    };
    if !stars.seen.insert(root.id())
        || !sound(lang, source, root, &mut stars.mismatched)
        || in_attribute(lang, root)
    {
        return;
    }
    let mut literals = Vec::new();
    if !flatten(source, lang, root, &mut literals) {
        return;
    }
    let mut blocks = Vec::with_capacity(literals.len());
    for node in literals {
        let Some(block) = strings::whole(source, lang, node) else {
            return;
        };
        blocks.push(block);
    }
    resolve(source, &blocks, &mut stars.spans);
}

/// JSX の要素の本文にじかに書いた文字列 (`block`) を、1 つの値として読む。
pub(super) fn read_text(source: &str, block: &Block, stars: &mut Stars) {
    resolve(source, std::slice::from_ref(block), &mut stars.spans);
}

/// JSX の要素が名前から Markdown と分かり、本文が、じかに書いた文字列 1 つだけか。
///
/// 単独の CR を含む本文は読まない。JSX は単独の CR も行の終わりとして読むが、検査する断片の
/// 取り出しは LF と CRLF だけを行の終わりにするので、断片の本文が実際の値と違う。
pub(super) fn jsx_text_body(
    lang: CodeLanguage,
    source: &str,
    element: Node<'_>,
    stars: &mut Stars,
) -> bool {
    use CodeLanguage::*;
    match lang {
        JavaScript | TypeScript | Tsx => {
            jsx_body(source, element).is_some_and(|body| {
                body.kind() == "jsx_text" && !strings::has_lone_cr(&source[body.byte_range()])
            }) && element_name(lang, source, element).is_some_and(names_markdown)
                && sound(lang, source, element, &mut stars.mismatched)
        }
        // JSX のない言語。HTML の要素は名前を見ない
        Rust | Python | Go | Java | C | Cpp | CSharp | Ruby | Php | Swift | Kotlin | Bash | Lua
        | Yaml | Toml | Html | Css => false,
    }
}

/// つないだ値 (`blocks` を順につないだもの) を Markdown として読み、役目の決まる `**` の原文の
/// 範囲を `out` に足す。
///
/// 役目が決まるのは、太字として解釈される記号と、コード (インラインコード・コードブロック) の中に
/// 文字のまま見せるために書いた記号。括弧に接して太字にならない記号のように、どちらでもないものは
/// 足さない。数式のほかは、Markdown の文書を読むときと同じ設定で読む (表・脚注などの拡張を含む)。
///
/// `$` を含む値は、数式 (`$…$`) を描く出力先と描かない出力先の、どちらの読み方でも役目が決まる
/// 記号だけを足す。`通常$10、…**「注意」**…特価$8` の金額は数式の区切りにも読めるが、数式を描かない
/// 出力先では、間の `**` が文字のまま残る。
///
/// 太字の端がリテラルをまたぐ場合も、対のもう一端が太字に使われたことは分かる。
/// 役目はつないだ値の上で求め、原文に連続して書かれた `**` だけを控える。
fn resolve(source: &str, blocks: &[Block], out: &mut Vec<Span>) {
    let mut text = String::new();
    for block in blocks {
        text.push_str(&block.text);
    }
    // 3 個以上の連なりの一部が、検査する断片ではちょうど 2 個になることもある。
    let starts: Vec<_> = text
        .as_bytes()
        .windows(2)
        .enumerate()
        .filter_map(|(at, pair)| (pair == b"**").then_some(at))
        .collect();
    if starts.is_empty() {
        return;
    }
    let options = crate::markdown::options();
    let plain = roles(&text, &starts, options.difference(Options::ENABLE_MATH));
    // 数式の区切りがなければ、数式の拡張の有無で読み方は変わらない
    let math = text.contains('$').then(|| roles(&text, &starts, options));
    let settled = |index: usize| {
        math.as_ref()
            .is_none_or(|math| math[index] != Role::Unsettled)
    };
    let mut blocks = blocks.iter();
    let mut block = blocks.next().expect("記号を含む値");
    let mut base = 0;
    for (index, role) in plain.iter().enumerate() {
        let resolved = match *role {
            Role::Unsettled => false,
            // 数式の有無で片方の役目が決まらなければ、対の両方を残す。
            Role::Strong(pair) => settled(index) && settled(pair),
            Role::Verbatim => settled(index),
        };
        if !resolved {
            continue;
        }
        let start = starts[index];
        while start >= base + block.text.len() {
            base += block.text.len();
            block = blocks.next().expect("記号の始まる断片");
        }
        let at = start - base;
        if at + 2 <= block.text.len() {
            let span = block.to_source(at..at + 2);
            if source.get(span.range()) == Some("**") {
                out.push(span);
            }
        }
    }
}

/// Markdown として読んだときの、記号の役目。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// 決まらない (括弧に接して太字にならない記号など。文字のまま残る)
    Unsettled,
    /// 太字の端。対になる記号の番号を持つ
    Strong(usize),
    /// コードや数式の中に、文字のまま見せるために書いた記号
    Verbatim,
}

/// `text` を `options` の設定の Markdown として読み、`starts` (昇順) で始まる `**` の役目を返す。
fn roles(text: &str, starts: &[usize], options: Options) -> Vec<Role> {
    let mut roles = vec![Role::Unsettled; starts.len()];
    let located = |at: usize| starts.binary_search(&at).ok();
    let mut code_block = false;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            // 太字の両端に、実際に使われた記号
            Event::Start(Tag::Strong) if range.len() >= 4 => {
                if let (Some(open), Some(close)) = (located(range.start), located(range.end - 2)) {
                    roles[open] = Role::Strong(close);
                    roles[close] = Role::Strong(open);
                }
            }
            Event::Start(Tag::CodeBlock(_)) => code_block = true,
            Event::End(TagEnd::CodeBlock) => code_block = false,
            // コードブロックは本文だけを見る (フェンスの後ろの言語の指定は見ない)
            Event::Text(_) if !code_block => {}
            Event::Code(_) | Event::InlineMath(_) | Event::DisplayMath(_) | Event::Text(_) => {
                let from = starts.partition_point(|&at| at < range.start);
                let inside = starts[from..]
                    .iter()
                    .take_while(|&&at| at + 2 <= range.end)
                    .count();
                roles[from..from + inside].fill(Role::Verbatim);
            }
            _ => {}
        }
    }
    roles
}

/// テキストの中の、ちょうど 2 個の `*` の連なりの始まり。
fn star_pairs(text: &str) -> impl Iterator<Item = usize> + '_ {
    let bytes = text.as_bytes();
    let mut at = 0;
    std::iter::from_fn(move || {
        while at < bytes.len() {
            if bytes[at] != b'*' {
                at += 1;
                continue;
            }
            let start = at;
            while at < bytes.len() && bytes[at] == b'*' {
                at += 1;
            }
            if at - start == 2 {
                return Some(start);
            }
        }
        None
    })
}

/// 名前に Markdown を指す語があるか。
///
/// 英字のほかの字 (数字と記号) と、小文字から大文字への切り替わりで語に分ける。語が `md`・`mdx` で
/// あるか、`markdown` を含むか、`mark`・`down` と続くときに当たる (大文字小文字は区別しない)。
/// `README_MD`・`readmeMd`・`md2html`・`renderMarkdown`・`MarkDown` は当たり、`cmd`・`mdns`・
/// `metadata`・`benchmark_download` は当たらない。ハッシュの `md5` は Markdown ではないので外す。
fn names_markdown(name: &str) -> bool {
    let chars: Vec<char> = name.chars().collect();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let boundary = !c.is_ascii_alphabetic()
            || i > 0 && c.is_ascii_uppercase() && {
                let prev = chars[i - 1];
                // `readmeMd` の `M` と、`MDText` の `T` (大文字の連なりの最後で、小文字が続く)
                prev.is_ascii_lowercase()
                    || prev.is_ascii_uppercase()
                        && chars.get(i + 1).is_some_and(char::is_ascii_lowercase)
            };
        if boundary && !word.is_empty() {
            // `md5` (`md` の直後がちょうど `5`) は、ハッシュの名前
            let hash =
                word == "md" && c == '5' && !chars.get(i + 1).is_some_and(char::is_ascii_digit);
            words.push(if hash {
                String::new()
            } else {
                std::mem::take(&mut word)
            });
            word.clear();
        }
        if c.is_ascii_alphabetic() {
            word.push(c.to_ascii_lowercase());
        }
    }
    words.push(word);
    words
        .iter()
        .any(|w| w == "md" || w == "mdx" || w.contains("markdown"))
        || words.windows(2).any(|w| w[0] == "mark" && w[1] == "down")
}

/// 文を並べる構文か (ブロックと、ファイル・モジュール・クラスの本体、`switch` の腕)。
fn holds_statements(lang: CodeLanguage, kind: &str) -> bool {
    use CodeLanguage::*;
    match lang {
        Rust => matches!(kind, "source_file" | "block" | "declaration_list"),
        JavaScript | TypeScript | Tsx => matches!(
            kind,
            "program" | "statement_block" | "class_body" | "switch_case" | "switch_default"
        ),
        Python => matches!(kind, "module" | "block"),
        Go | Java | C | Cpp | CSharp | Ruby | Php | Swift | Kotlin | Bash | Lua | Yaml | Toml
        | Html | Css => false,
    }
}

/// `node` を含む文と、その文を囲む構文に、構文の誤りがないか。
///
/// 文法が読めない構文に出ると、構文木は誤りから回復した形になり、呼び出しでないものが呼び出しに
/// 見えることがある (Rust の `u8!(render_markdown("…"))` は、`u8` の呼び出しとして回復し、引数が
/// 式になる)。次のどれかに当たれば、偽を返す。
///
/// - `node` を含むいちばん内側の文 (文を並べる構文の中になければ、木の全体) の中に、誤りがある
/// - その文を囲む構文 (呼び出し・関数・クラスなど) が、誤りのノードであるか、じかの子に誤りの
///   ノードや補われた字句を持つ (`u8!({ render_markdown("…"); })` の、外側の呼び出し)
/// - 文を並べる構文の中で、`node` の側の文の隣に、読み飛ばした字句がある (`u8! { … }` は、
///   読み飛ばした `u8` と、否定の式になる。読み飛ばした字句は、隣の文の続きかもしれない)
/// - `switch` の同じ腕の条件式に誤りがある
/// - 同じ文の中か `node` を囲む JSX の要素に、開きタグと閉じタグの名前が違うものがある
///   (`<div><Markdown>…</Markdown></span>`。文法はタグの名前の対応を確かめないので、誤りの
///   ノードにならない)
///
/// 文を並べる構文の中の、隣り合わない誤りと、ほかの文の中の誤りは、読み方を変えない。
fn sound(
    lang: CodeLanguage,
    source: &str,
    node: Node<'_>,
    mismatched: &mut Option<Vec<usize>>,
) -> bool {
    let mut at = node;
    let mut statement = None;
    while let Some(parent) = at.parent() {
        if parent.is_error() || parent.kind() == "jsx_element" && !tags_match(source, parent) {
            return false;
        }
        if parent.kind() == "switch_case"
            && parent
                .child_by_field_name("value")
                .is_none_or(|value| value.has_error())
        {
            return false;
        }
        if holds_statements(lang, parent.kind()) {
            if beside_skipped(at) {
                return false;
            }
            statement.get_or_insert(at);
        } else if statement.is_some() && recovered(parent) {
            return false;
        }
        at = parent;
    }
    let statement = statement.unwrap_or(at);
    if statement.has_error() {
        return false;
    }
    if !matches!(
        lang,
        CodeLanguage::JavaScript | CodeLanguage::Tsx | CodeLanguage::TypeScript
    ) {
        return true;
    }
    // 文法が通すタグの不一致も、同じ文の中の構文エラーとして扱う。
    let errors = mismatched.get_or_insert_with(|| mismatched_tags(source, at));
    let first = errors.partition_point(|&pos| pos < statement.start_byte());
    errors
        .get(first)
        .is_none_or(|&pos| pos >= statement.end_byte())
}

/// Rust の属性 (`#[…]`・`#![…]`) の中か。
///
/// 属性の値は、実行時に評価する式ではない。文法は `=` の右辺を式として読むので、呼び出しの形に
/// 見えるものも読まない (`#[doc = wrap(render_markdown("…"))]`)。
fn in_attribute(lang: CodeLanguage, node: Node<'_>) -> bool {
    if lang != CodeLanguage::Rust {
        return false;
    }
    let mut at = node;
    while let Some(parent) = at.parent() {
        if matches!(parent.kind(), "attribute_item" | "inner_attribute_item") {
            return true;
        }
        at = parent;
    }
    false
}

/// 隣 (コメントは飛ばす) が、読み飛ばした字句 (誤りのノード) か。
fn beside_skipped(node: Node<'_>) -> bool {
    fn skipped<'t>(first: Option<Node<'t>>, step: fn(Node<'t>) -> Option<Node<'t>>) -> bool {
        let mut next = first;
        while let Some(n) = next {
            if !n.kind().ends_with("comment") {
                return n.is_error();
            }
            next = step(n);
        }
        false
    }
    skipped(node.prev_sibling(), |n| n.prev_sibling())
        || skipped(node.next_sibling(), |n| n.next_sibling())
}

/// じかの子に、誤りのノードか、補われた字句があるか (誤りから回復した構文)。
fn recovered(node: Node<'_>) -> bool {
    // 誤りを含まない構文は、子を見ない
    node.has_error() && {
        let mut c = node.walk();
        node.children(&mut c)
            .any(|child| child.is_error() || child.is_missing())
    }
}

/// リテラルを含む値の式を返す。値の行き先が、名前から Markdown と分かるときだけ。
///
/// 項としてたどった、つなぐ式を `walked` に足す。ほかの項からたどり終えた式に出たら、そこで
/// 打ち切る (同じ式の項は、外側の読み方も、値の全体が読めるかも同じになる。先に来た項が、値の
/// 全体を読んでいる)。
fn value<'t>(
    source: &str,
    lang: CodeLanguage,
    literal: Node<'t>,
    walked: &mut HashSet<usize>,
) -> Option<Node<'t>> {
    let mut child = literal;
    let mut root = literal;
    // 変換 (参照・型の変換・`to_string()`) を通った値は、つなぐ式の項として読まない
    let mut converted = false;
    while let Some(parent) = child.parent() {
        let at = At {
            lang,
            source,
            parent,
            child,
        };
        match step(&at) {
            Step::Name(name) => return name.is_some_and(names_markdown).then_some(root),
            Step::Operand if converted => return None,
            Step::Operand => {
                if !walked.insert(parent.id()) {
                    return None;
                }
                root = parent;
            }
            Step::Converted => converted = true,
            Step::Group => {}
            Step::Stop => return None,
        }
        child = parent;
    }
    None
}

/// 値の式を、つなぐ順に並べたリテラルに分ける。文字列のリテラルでない項があれば `false` を返す
/// (値が字面から決まらない)。
fn flatten<'t>(source: &str, lang: CodeLanguage, root: Node<'t>, out: &mut Vec<Node<'t>>) -> bool {
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        if strings::is_literal(lang, node.kind()) {
            out.push(node);
            continue;
        }
        match node.kind() {
            // Rust の `concat!(…)` の引数 (読み直した木)。リテラルと、入れ子の `concat!` だけを取る
            "arguments" => {
                let mut c = node.walk();
                let mut items = Vec::new();
                for item in node.named_children(&mut c) {
                    if item.kind().ends_with("comment") {
                        continue;
                    }
                    if strings::is_literal(lang, item.kind()) {
                        items.push(item);
                    } else if let Some(inner) = concatenation(source, item) {
                        items.push(inner);
                    } else {
                        return false;
                    }
                }
                pending.extend(items.into_iter().rev());
            }
            "parenthesized_expression" | "concatenated_string" => {
                let mut c = node.walk();
                let children: Vec<_> = node
                    .named_children(&mut c)
                    .filter(|n| !n.kind().ends_with("comment"))
                    .collect();
                pending.extend(children.into_iter().rev());
            }
            "binary_expression" | "binary_operator" if plus(node) => {
                let (Some(left), Some(right)) = (
                    node.child_by_field_name("left"),
                    node.child_by_field_name("right"),
                ) else {
                    return false;
                };
                pending.extend([right, left]);
            }
            _ => return false,
        }
    }
    true
}

/// リテラルの側から外へ 1 段たどった先の読み方。
enum Step<'s> {
    /// 値の行き先 (束縛先か、ただ 1 つの引数として渡す呼び出し先) の名前。1 つの名前に
    /// 決まらなければ `None`。名前が当たっても当たらなくても、ここで終える
    Name(Option<&'s str>),
    /// つなぐ式 (`concat!`・`+`・隣り合うリテラル) の項。親が、値を作る式になる
    Operand,
    /// 同じ値を返す変換 (参照・型の変換・`to_string()`)
    Converted,
    /// 値をそのまま通す構文 (丸括弧と、読み終えた呼び出しの外枠)
    Group,
    /// 値が決まらない構文と、確かめていない構文
    Stop,
}

/// 親 `parent` と、リテラルの側の子 `child`。
struct At<'s, 't> {
    lang: CodeLanguage,
    source: &'s str,
    parent: Node<'t>,
    child: Node<'t>,
}

impl<'s, 't> At<'s, 't> {
    fn kind(&self) -> &'t str {
        self.parent.kind()
    }

    /// 子が、親の `field` のフィールドにあるか。
    fn is(&self, field: &str) -> bool {
        is_field(self.parent, field, self.child)
    }

    /// 親の `field` のフィールドを、束縛先として読む。
    fn target(&self, field: &str) -> Step<'s> {
        self.bound(self.parent, field)
    }

    /// `node` の `field` のフィールドを、束縛先として読む。
    fn bound(&self, node: Node<'_>, field: &str) -> Step<'s> {
        Step::Name(
            node.child_by_field_name(field)
                .and_then(|n| bound_name(self.lang, self.source, n)),
        )
    }

    /// `node` の `field` のフィールドを、呼び出し先として読む。
    fn callee(&self, node: Node<'_>, field: &str) -> Step<'s> {
        Step::Name(
            node.child_by_field_name(field)
                .and_then(|n| callee_name(self.lang, self.source, n)),
        )
    }

    /// 親 (配列) が、`kind` の繰り返しの `field` にあれば、その繰り返し。
    ///
    /// `for md in ["…", "…"]` の配列は、要素ごとに 1 つの値が束縛先に入る。
    fn iterated(&self, kind: &str, field: &str) -> Option<Node<'t>> {
        self.parent
            .parent()
            .filter(|each| each.kind() == kind && is_field(*each, field, self.parent))
    }

    /// 親 (引数の並び) の引数が子だけなら、`kinds` の呼び出し。
    fn sole_argument_of(&self, kinds: &[&str]) -> Option<Node<'t>> {
        self.parent
            .parent()
            .filter(|call| kinds.contains(&call.kind()) && operands(self.parent) == 1)
    }
}

/// `child` が、`parent` の `field` のフィールドにあるか。
fn is_field(parent: Node<'_>, field: &str, child: Node<'_>) -> bool {
    let mut c = parent.walk();
    parent
        .children_by_field_name(field, &mut c)
        .any(|n| n.id() == child.id())
}

/// 引数の並びや式にある、コメント以外の項の数。2 個以上を区別しない。
fn operands(node: Node<'_>) -> usize {
    let mut c = node.walk();
    node.named_children(&mut c)
        .filter(|n| !n.kind().ends_with("comment"))
        .take(2)
        .count()
}

/// 足し算 (`+`) の式か。
fn plus(node: Node<'_>) -> bool {
    node.child_by_field_name("operator")
        .is_some_and(|operator| operator.kind() == "+")
}

/// 名前のノードの字面。
///
/// Unicode エスケープで書いた名前 (JavaScript の `\u0063md` は `cmd`) は、字面と名前が同じとは
/// 限らないので読まない。Python は識別子を正規化するため、ASCII の識別子だけを読む
/// (`ｃmd` は `cmd`)。文字列で書いたキーは対象外。
fn written<'s>(lang: CodeLanguage, source: &'s str, node: Node<'_>) -> Option<&'s str> {
    let text = &source[node.byte_range()];
    (!text.contains('\\') && (lang != CodeLanguage::Python || text.is_ascii())).then_some(text)
}

/// 束縛先のノードが表す名前。
///
/// 修飾した名前 (`self.md`・`page.markdown`) は最後の部分、文字列のキーと文字列の添字
/// (`{"markdown": …}`・`out["markdown"]`) はその文字列を返す。分解パターンや、式で決まる
/// キー・添字 (`md[i]`・`out[key]`) のように、1 つの名前に決まらないものは `None`。
fn bound_name<'s>(lang: CodeLanguage, source: &'s str, node: Node<'_>) -> Option<&'s str> {
    let field = |name: &str| {
        node.child_by_field_name(name)
            .and_then(|n| bound_name(lang, source, n))
    };
    let string = |key: Option<Node<'_>>| {
        key.filter(|n| n.kind() == "string")
            .and_then(|n| bound_name(lang, source, n))
    };
    match node.kind() {
        "identifier"
        | "property_identifier"
        | "private_property_identifier"
        | "field_identifier" => written(lang, source, node),
        "scoped_identifier" => field("name"),
        "field_expression" => field("field"),
        "member_expression" => field("property"),
        "attribute" => field("attribute"),
        "string" => {
            let text = &source[node.byte_range()];
            let mut c = node.walk();
            // 補間のある文字列は、名前が決まらない。接頭辞のある文字列 (バイト列・raw・書式) と
            // エスケープのある文字列は、字面と値が同じとは限らないので読まない
            let plain = text.starts_with(['"', '\''])
                && !text.contains('\\')
                && !node
                    .named_children(&mut c)
                    .any(|n| matches!(n.kind(), "interpolation" | "template_substitution"));
            plain.then_some(text)
        }
        "subscript_expression" => string(node.child_by_field_name("index")),
        // Python の添字は、コンマで区切ると組がキーになる (`out["markdown", key]`・`out["markdown",]`)
        "subscript" => {
            let mut c = node.walk();
            let comma = node.children(&mut c).any(|n| n.kind() == ",");
            (!comma)
                .then(|| string(node.child_by_field_name("subscript")))
                .flatten()
        }
        _ => None,
    }
}

/// 呼び出し先のノードが表す名前 (最後の部分)。型引数と、受け手やモジュールの名前は見ない
/// (`md.push_str(…)` は、受け手に足す値かもしれない)。
///
/// Rust の `Type::new(…)`・`Type::from(…)` は、型の名前を返す。
fn callee_name<'s>(lang: CodeLanguage, source: &'s str, node: Node<'_>) -> Option<&'s str> {
    let field = |name: &str| {
        node.child_by_field_name(name)
            .and_then(|n| callee_name(lang, source, n))
    };
    match node.kind() {
        "identifier" | "property_identifier" | "field_identifier" | "type_identifier" => {
            written(lang, source, node)
        }
        "generic_function" => field("function"),
        "generic_type" => field("type"),
        "scoped_identifier" | "scoped_type_identifier" => {
            let name = field("name")?;
            if lang == CodeLanguage::Rust && matches!(name, "new" | "from") {
                node.child_by_field_name("path")
                    .and_then(|path| constructed(source, path))
            } else {
                Some(name)
            }
        }
        "field_expression" => field("field"),
        "member_expression" => field("property"),
        "attribute" => field("attribute"),
        "nested_identifier" => {
            let mut c = node.walk();
            node.named_children(&mut c)
                .last()
                .and_then(|n| callee_name(lang, source, n))
        }
        _ => None,
    }
}

/// Rust の `Type::new`・`Type::from` の、`::` の前に書いた型の名前 (最後の部分)。
///
/// 構文木では、型の名前とモジュールの名前が同じ形になる (`markdown::new(…)` は、モジュール
/// `markdown` の関数かもしれない)。大文字で始まる名前だけを、型の名前として読む (型の名前を
/// 大文字で始める、Rust の書き方に頼る)。型の名前は、ここで 1 回だけ取る。さらに前の部分は
/// 見ない (`markdown::Parser::new(…)` の `markdown` は、モジュールの名前)。
fn constructed<'s>(source: &'s str, path: Node<'_>) -> Option<&'s str> {
    let mut node = path;
    // 型引数 (`Markdown::<T>::new`)
    if node.kind() == "generic_type" {
        node = node.child_by_field_name("type")?;
    }
    if matches!(node.kind(), "scoped_identifier" | "scoped_type_identifier") {
        node = node.child_by_field_name("name")?;
    }
    matches!(node.kind(), "identifier" | "type_identifier")
        .then(|| written(CodeLanguage::Rust, source, node))
        .flatten()
        .filter(|name| name.starts_with(char::is_uppercase))
}

fn step<'s>(at: &At<'s, '_>) -> Step<'s> {
    use CodeLanguage::*;
    match at.lang {
        Rust => rust(at),
        JavaScript | TypeScript | Tsx => javascript(at),
        Python => python(at),
        // 束縛と呼び出しの構文を確かめていない言語と、束縛や呼び出しのない言語。どの文字列も
        // Markdown と分からないものとして扱う
        Go | Java | C | Cpp | CSharp | Ruby | Php | Swift | Kotlin | Bash | Lua | Yaml | Toml
        | Html | Css => Step::Stop,
    }
}

fn rust<'s>(at: &At<'s, '_>) -> Step<'s> {
    match at.kind() {
        "let_declaration" if at.is("value") => at.target("pattern"),
        "const_item" | "static_item" if at.is("value") => at.target("name"),
        "field_initializer" if at.is("value") => at.target("field"),
        // 書式のマクロの名前付きの引数 (`println!("{md}", md = "…")`) は、書式の穴に入る値に
        // なる。前後の文字列とのつながり方で記号の役目が変わりうるので、束縛として読まない
        "assignment_expression" if at.is("right") && named_argument(at.source, at.parent) => {
            Step::Stop
        }
        "assignment_expression" if at.is("right") => at.target("left"),
        "array_expression" => match at.iterated("for_expression", "value") {
            Some(each) => at.bound(each, "pattern"),
            None => Step::Stop,
        },
        "arguments" => {
            let call = at
                .parent
                .parent()
                .filter(|call| call.kind() == "call_expression");
            match call {
                // 読み直した木の `concat!(…)`。引数は、つなぐ式の項になる
                Some(call) if concatenation(at.source, call).is_some() => Step::Operand,
                Some(_) if operands(at.parent) != 1 => Step::Stop,
                Some(call) if rust_identity(at.source, call) => Step::Converted,
                Some(call) => at.callee(call, "function"),
                None => Step::Stop,
            }
        }
        // `"…".to_string()`・`"…".to_owned()` は、同じ値を返す
        "field_expression" if at.is("value") => {
            let method = at
                .parent
                .child_by_field_name("field")
                .map(|n| &at.source[n.byte_range()]);
            let called = at.parent.parent().is_some_and(|call| {
                call.kind() == "call_expression"
                    && is_field(call, "function", at.parent)
                    && call
                        .child_by_field_name("arguments")
                        .is_some_and(|arguments| operands(arguments) == 0)
            });
            if called && matches!(method, Some("to_string" | "to_owned")) {
                Step::Converted
            } else {
                Step::Stop
            }
        }
        "reference_expression" | "type_cast_expression" if at.is("value") => Step::Converted,
        // 式として読み直さないマクロの引数 (字句の並び)。式として書いたマクロに渡す、ただ 1 つの
        // リテラルだけを、マクロの名前を呼び出し先として読む (`markdown!("…")`)
        "token_tree" => match at.parent.parent() {
            Some(invocation)
                if invocation.kind() == "macro_invocation"
                    && sole_token(at.parent, at.child)
                    && evaluated(invocation) =>
            {
                // `Markdown::new!` の末尾はマクロ名で、型のコンストラクターではない。
                at.bound(invocation, "macro")
            }
            _ => Step::Stop,
        },
        // 変換の呼び出し (引数か、メソッドの受け手から来たもの) と `concat!` は、内側の段で読んである
        "call_expression" if matches!(at.child.kind(), "arguments" | "field_expression") => {
            Step::Group
        }
        "parenthesized_expression" => Step::Group,
        _ => Step::Stop,
    }
}

/// 同じ値を返す変換の呼び出しか (`String::from("…")`・`Some("…")`)。
fn rust_identity(source: &str, call: Node<'_>) -> bool {
    let text = |n: Node<'_>| &source[n.byte_range()];
    let Some(function) = call.child_by_field_name("function") else {
        return false;
    };
    match function.kind() {
        "identifier" => text(function) == "Some",
        "scoped_identifier" => {
            let named = |field: &str, name: &str| {
                function
                    .child_by_field_name(field)
                    .is_some_and(|n| n.kind() == "identifier" && text(n) == name)
            };
            named("path", "String") && named("name", "from")
        }
        _ => false,
    }
}

/// 読み直した木の、マクロを置き換えた呼び出しの引数の並びに、じかに書いた `名前 = 値` か
/// (書式の名前付きの引数)。
fn named_argument(source: &str, assignment: Node<'_>) -> bool {
    let Some(arguments) = assignment.parent().filter(|n| n.kind() == "arguments") else {
        return false;
    };
    arguments.parent().is_some_and(|call| {
        call.kind() == "call_expression"
            && call
                .child_by_field_name("function")
                .is_some_and(|function| was_macro(source, call, function, arguments))
    })
}

/// マクロの呼び出しが、式か、ブロックの中の文として書いてあるか。
///
/// マクロは、型・パターン・項目 (ファイルの直下と、モジュールや `impl` の中)・属性の値にも書ける。
/// そこに書いたマクロは、引数を値として評価するとは限らないので、式として読まない。
///
/// 親の構文とフィールドは、文法の定義で、マクロの呼び出しを式として持てる組み合わせだけを挙げる
/// (挙げていない組み合わせは読まない)。配列の型の長さ・列挙子の値・`let` をつないだ条件は、式の
/// 場所だが挙げていない。
fn evaluated(invocation: Node<'_>) -> bool {
    let Some(parent) = invocation.parent() else {
        return false;
    };
    let is = |field: &str| is_field(parent, field, invocation);
    match parent.kind() {
        // ファイルの直下の文は、項目の場所になる (式の文は書けない)
        "expression_statement" => parent.parent().is_some_and(|block| block.kind() == "block"),
        // どの子も式になる構文 (ブロックの終わりの式・呼び出しの引数・構造体の残りの
        // フィールド `..base`・配列・組・丸括弧・演算・添字・範囲・`?`・`.await`・`return` など)
        "block"
        | "arguments"
        | "base_field_initializer"
        | "array_expression"
        | "tuple_expression"
        | "parenthesized_expression"
        | "unary_expression"
        | "binary_expression"
        | "assignment_expression"
        | "compound_assignment_expr"
        | "index_expression"
        | "range_expression"
        | "try_expression"
        | "await_expression"
        | "return_expression"
        | "break_expression"
        | "yield_expression" => true,
        "call_expression" => is("function"),
        // 型の変換の型 (`x as m!(…)`) と、`for`・`let` のパターンは式ではない
        "let_declaration"
        | "const_item"
        | "static_item"
        | "field_initializer"
        | "match_arm"
        | "let_condition"
        | "match_expression"
        | "for_expression"
        | "field_expression"
        | "reference_expression"
        | "type_cast_expression" => is("value"),
        // `match` の腕の条件 (`pattern if 条件`) も、ここに入る
        "if_expression" | "while_expression" | "match_pattern" => is("condition"),
        // クロージャーの戻り値の型 (`|| -> m!(…) { … }`) は式ではない
        "closure_expression" => is("body"),
        _ => false,
    }
}

/// 字句の並び `tree` の中身が、字句 `token` だけか (後ろのコンマ 1 つとコメントは数えない)。
fn sole_token(tree: Node<'_>, token: Node<'_>) -> bool {
    let mut cursor = tree.walk();
    let mut items = tree.children(&mut cursor).filter(|&n| is_token(tree, n));
    items.next() == Some(token)
        && items
            .next()
            .is_none_or(|n| n.kind() == "," && items.next().is_none())
}

/// 読み直した木 ([`expand`]) の、`concat!(…)` を置き換えた呼び出しなら、その引数の並び。
fn concatenation<'t>(source: &str, call: Node<'t>) -> Option<Node<'t>> {
    if call.kind() != "call_expression" {
        return None;
    }
    let function = call.child_by_field_name("function")?;
    let arguments = call.child_by_field_name("arguments")?;
    let named = callee_name(CodeLanguage::Rust, source, function) == Some("concat");
    (named && was_macro(source, call, function, arguments)).then_some(arguments)
}

/// 呼び出しの名前と引数の間に、原文では `!` があるか (読み直した木で、マクロを置き換えた呼び出し)。
///
/// 関数の呼び出しの、名前と引数の間に書けるのは、空白とコメントだけ。コメントの中の `!` は見ない。
fn was_macro(source: &str, call: Node<'_>, function: Node<'_>, arguments: Node<'_>) -> bool {
    let mut at = function.end_byte();
    let mut c = call.walk();
    for between in call.children(&mut c) {
        if between.start_byte() < at || between.start_byte() >= arguments.start_byte() {
            continue;
        }
        if source[at..between.start_byte()].contains('!') {
            return true;
        }
        at = between.end_byte();
    }
    source[at..arguments.start_byte()].contains('!')
}

/// 引数を式の並びとして評価すると確かめた、標準のマクロ (`std` が公開しているもの)。引数の中の
/// 呼び出しは、実際に呼ばれる。`concat!` は式を取らないが、引数のリテラルと入れ子のマクロを、式の
/// 並びとして読める ([`only_literals`])。
///
/// `matches!` (2 つ目の引数はパターン)・`stringify!` (字句を文字列にするだけ) や、引数の読み方を
/// 確かめていないマクロは入れない。
const STD_MACROS: &[&str] = &[
    "concat",
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "dbg",
    "print",
    "println",
    "eprint",
    "eprintln",
    "format",
    "write",
    "writeln",
    "panic",
    "vec",
];

/// [`STD_MACROS`] のうち、`core` が公開しているもの (入出力と、ヒープを使うものはない)。
const CORE_MACROS: &[&str] = &[
    "concat",
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "write",
    "writeln",
    "panic",
];

/// [`STD_MACROS`] のうち、`alloc` が公開しているもの。
const ALLOC_MACROS: &[&str] = &["format", "vec"];

/// クレートの名前を付けて呼ぶ、確かめたマクロ。
const CRATE_MACROS: &[(&str, &[&str])] = &[
    ("std", STD_MACROS),
    ("core", CORE_MACROS),
    ("alloc", ALLOC_MACROS),
    (
        "pretty_assertions",
        &["assert_eq", "assert_ne", "assert_str_eq"],
    ),
];

/// `::` で区切ったマクロの名前が、引数を式の並びとして読めると確かめたものか。
///
/// 名前だけで書いたものは標準のマクロ、クレートの名前を付けたものは [`CRATE_MACROS`] のもの。
/// ほかのモジュールやクレートの同じ名前のマクロ (`tokens::assert!`) は、別の定義なので読まない。
fn known_macro(path: &[&str]) -> bool {
    match path {
        [name] => STD_MACROS.contains(name),
        [krate, name] => CRATE_MACROS
            .iter()
            .any(|(known, names)| known == krate && names.contains(name)),
        _ => false,
    }
}

/// 構文木のマクロの名前を、`::` で区切った部分に分ける。名前だけを並べたものでなければ `None`
/// (`crate::m!`・`::std::m!`)。
fn node_path<'s>(source: &'s str, name: Node<'_>) -> Option<Vec<&'s str>> {
    let mut path = Vec::new();
    let mut node = name;
    loop {
        match node.kind() {
            "identifier" => {
                path.push(&source[node.byte_range()]);
                break;
            }
            // 3 つ以上に分かれる名前は、確かめたものにない
            "scoped_identifier" if path.len() < 2 => {
                let last = node
                    .child_by_field_name("name")
                    .filter(|n| n.kind() == "identifier")?;
                path.push(&source[last.byte_range()]);
                node = node.child_by_field_name("path")?;
            }
            _ => return None,
        }
    }
    path.reverse();
    Some(path)
}

/// 字句の並びが、`::` で区切った名前だけなら、その部分 (`std::concat` は `["std", "concat"]`)。
fn path_tokens<'s>(source: &'s str, tokens: &[Node<'_>]) -> Option<Vec<&'s str>> {
    if tokens.len().is_multiple_of(2) {
        return None;
    }
    let mut path = Vec::with_capacity(tokens.len() / 2 + 1);
    for (i, token) in tokens.iter().enumerate() {
        match (i % 2, token.kind()) {
            (0, "identifier") => path.push(&source[token.byte_range()]),
            (1, "::") => {}
            _ => return None,
        }
    }
    Some(path)
}

/// 字句の並びの中身か (囲む括弧とコメントは除く)。
fn is_token(tree: Node<'_>, n: Node<'_>) -> bool {
    let bracket =
        !n.is_named() && (n.start_byte() == tree.start_byte() || n.end_byte() == tree.end_byte());
    !bracket && !n.kind().ends_with("comment")
}

/// `concat!` の引数 (字句の並び `group`) が、コンマで区切ったリテラルと、入れ子の `concat!` だけか。
///
/// 項は、リテラル 1 つ (負の数は、符号と数の 2 つの字句になる) か、確かめた `concat!` の
/// 呼び出し 1 つ。ほかの字句 (関数やほかのマクロの呼び出し・演算子・丸括弧) を書いた `concat!` は、
/// 式の並びとして読み直さない。呼び出しの形に書き換えると、書いていない呼び出しが式に見え、
/// 引数のマクロ (`concat!("案内は", markdown!("…"))` の `markdown!`) が、つないだ値の一部ではなく、
/// 1 つの値を受け取る呼び出しに見える。
///
/// 入れ子の `concat!` の引数は、ここでは見ない (読み直した木で、同じ検査を受ける)。
fn only_literals(source: &str, group: Node<'_>) -> bool {
    let mut cursor = group.walk();
    let tokens: Vec<_> = group
        .children(&mut cursor)
        .filter(|&n| is_token(group, n))
        .collect();
    let mut items = tokens.split(|token| token.kind() == ",").peekable();
    while let Some(item) = items.next() {
        let allowed = match item {
            // 空の並び (`concat!()`) と、終わりのコンマ
            [] => items.peek().is_none(),
            [literal] => matches!(
                literal.kind(),
                "string_literal"
                    | "raw_string_literal"
                    | "char_literal"
                    | "integer_literal"
                    | "float_literal"
                    | "boolean_literal"
            ),
            [minus, number] if minus.kind() == "-" => {
                matches!(number.kind(), "integer_literal" | "float_literal")
            }
            [name @ .., bang, inner] => {
                bang.kind() == "!"
                    && inner.kind() == "token_tree"
                    && path_tokens(source, name)
                        .is_some_and(|path| known_macro(&path) && path.last() == Some(&"concat"))
            }
        };
        if !allowed {
            return false;
        }
    }
    true
}

/// 確かめたマクロ (`path`) の引数 `group` を、式の並びとして読み直せるか。
fn reads_as_expressions(source: &str, path: &[&str], group: Node<'_>) -> bool {
    known_macro(path) && (path.last() != Some(&"concat") || only_literals(source, group))
}

/// 確かめたマクロの呼び出しを、引数を式として読める形に、同じ長さで書き換える。
///
/// `vec!` (`array`) は、名前と `!` を空白にして、配列の式の形にする (`vec![a, b]`・`vec![a; n]`)。
/// ほかのマクロは、`!` を空白にして、関数の呼び出しの形にする。引数を囲む丸括弧と角括弧は同じ
/// 意味なので、書き換える形の括弧に直す。波括弧は書き換えない。
fn rewrite(text: &mut [u8], start: usize, bang: usize, group: Node<'_>, array: bool) -> bool {
    let (open, close) = (group.start_byte(), group.end_byte().saturating_sub(1));
    let closed = matches!(
        (text.get(open), text.get(close)),
        (Some(b'('), Some(b')')) | (Some(b'['), Some(b']'))
    );
    if !closed {
        return false;
    }
    if array {
        text[start..=bang].fill(b' ');
        (text[open], text[close]) = (b'[', b']');
    } else {
        text[bang] = b' ';
        (text[open], text[close]) = (b'(', b')');
    }
    true
}

/// 確かめたマクロの入れ子を、外側から何段まで読み直すか。
///
/// 1 段ごとにファイルを読み直すので、深い入れ子で読み直しが増えすぎないように止める。これより
/// 内側のマクロは書き換えず、字句の並びのまま残す (中の値は読まない)。
const EXPAND_ROUNDS: usize = 8;

struct Expanded {
    tree: tree_sitter::Tree,
    /// 上限の段で書き換えたマクロの範囲。原文の順で、互いに重ならない。
    capped: Vec<Range<usize>>,
}

/// 確かめたマクロ ([`known_macro`]) の引数を式として読めるように書き換えて、ファイルを読み直した
/// 構文木を返す。書き換えるマクロがなければ `None`。
///
/// 書き換えは同じ長さで行うので、読み直した木のノードの位置で、原文をそのまま読める。マクロの
/// `!` は原文に残るので、書き換えた呼び出しは [`was_macro`] で見分けられる。
///
/// 書き換えるのは、式か、ブロックの中の文として書いたマクロ ([`evaluated`]) だけ。マクロの引数は
/// 字句の並びで、その中に書いたマクロの場所 (式か、型か、パターンか) は、外側を書き換えて読み直す
/// まで分からない。外側から 1 段ずつ書き換えて読み直し、現れたマクロの場所を確かめてから、次の段を
/// 書き換える (`dbg!({ let _: vec![…] = …; })` の `vec!` は、型の場所なので書き換えない)。
///
/// 型・パターン・項目の場所のマクロ、属性の中、マクロの定義の中は見ない。確かめていないマクロの
/// 引数も、中を見ない。その中に書いたマクロは書き換えないので、読み直した木でも字句の並びのまま
/// 残る (`stringify!(concat!("…"))`)。
fn expand(source: &str, root: Node<'_>) -> Option<Expanded> {
    let mut text = source.as_bytes().to_vec();
    let mut tree = None;
    let mut capped = Vec::new();
    for depth in 1..=EXPAND_ROUNDS {
        let root = tree.as_ref().map_or(root, tree_sitter::Tree::root_node);
        let last = (depth == EXPAND_ROUNDS).then_some(&mut capped);
        if !rewrite_macros(source, root, &mut text, last) {
            break;
        }
        // 書き換えるのは ASCII の字句だけなので、UTF-8 のまま読める
        let rewritten = std::str::from_utf8(&text).ok()?;
        tree = Some(crate::code::extract::tree(rewritten, CodeLanguage::Rust)?);
    }
    // rewrite_macros は同じ段のマクロを右から左にたどる。
    capped.reverse();
    tree.map(|tree| Expanded { tree, capped })
}

/// 木の中の、確かめたマクロの呼び出し (式か、ブロックの中の文として書いたもの) を、引数を式として
/// 読める形に `text` の上で書き換える。書き換えたものがあれば `true`。
///
/// マクロの引数の中 (字句の並び) は見ない。木が、前の段の書き換えを読み直したものでも、まだ
/// 書き換えていないマクロの名前・`!`・括弧は原文と同じなので、原文 `source` で読む。
fn rewrite_macros(
    source: &str,
    root: Node<'_>,
    text: &mut [u8],
    mut capped: Option<&mut Vec<Range<usize>>>,
) -> bool {
    let mut rewritten = false;
    // 深い入れ子でもスタックを使い切らないよう、再帰せずにたどる
    let mut nodes = vec![root];
    while let Some(node) = nodes.pop() {
        match node.kind() {
            "macro_invocation" => {
                let mut c = node.walk();
                let mut bang = None;
                let mut group = None;
                for child in node.children(&mut c) {
                    match child.kind() {
                        "!" => bang = Some(child.start_byte()),
                        "token_tree" => group = Some(child),
                        _ => {}
                    }
                }
                let name = node.child_by_field_name("macro");
                if let (Some(name), Some(bang), Some(group)) = (name, bang, group)
                    && evaluated(node)
                    && let Some(path) = node_path(source, name)
                    && reads_as_expressions(source, &path, group)
                    && rewrite(
                        text,
                        name.start_byte(),
                        bang,
                        group,
                        path.last() == Some(&"vec"),
                    )
                {
                    rewritten = true;
                    if let Some(ranges) = &mut capped {
                        ranges.push(group.byte_range());
                    }
                }
            }
            "token_tree" | "macro_definition" | "attribute_item" | "inner_attribute_item" => {}
            _ => {
                let mut c = node.walk();
                nodes.extend(node.named_children(&mut c));
            }
        }
    }
    rewritten
}

fn javascript<'s>(at: &At<'s, '_>) -> Step<'s> {
    match at.kind() {
        "variable_declarator" if at.is("value") => at.target("name"),
        "assignment_expression" | "assignment_pattern" if at.is("right") => at.target("left"),
        "pair" if at.is("value") => at.target("key"),
        // クラスのフィールド (JavaScript と TypeScript で、名前のフィールドが違う)
        "field_definition" if at.is("value") => at.target("property"),
        "public_field_definition" if at.is("value") => at.target("name"),
        // TypeScript の引数の既定値
        "required_parameter" | "optional_parameter" if at.is("value") => at.target("pattern"),
        "array" => match at.iterated("for_in_statement", "right") {
            // `for…in` が取り出すのは添字なので、`for…of` だけを読む
            Some(each)
                if each
                    .child_by_field_name("operator")
                    .is_some_and(|operator| operator.kind() == "of") =>
            {
                at.bound(each, "left")
            }
            _ => Step::Stop,
        },
        "arguments" => match at.sole_argument_of(&["call_expression", "new_expression"]) {
            Some(call) if call.kind() == "new_expression" => at.callee(call, "constructor"),
            Some(call) => at.callee(call, "function"),
            None => Step::Stop,
        },
        // タグ付きテンプレート (``md`…` ``) は、テンプレートそのものが引数になる。タグは、エスケープを
        // 復号する前の字面 (`raw`) も受け取れるので、どちらで読んでも同じ値になる、エスケープのない
        // テンプレートだけを読む
        "call_expression" if at.is("arguments") && at.child.kind() == "template_string" => {
            if at.source[at.child.byte_range()].contains('\\') {
                Step::Stop
            } else {
                at.callee(at.parent, "function")
            }
        }
        // JSX の要素の本文に、式で書いた文字列。本文がその式だけのとき、要素の名前を呼び出し先として読む
        "jsx_expression" => match at.parent.parent() {
            Some(element)
                if jsx_body(at.source, element).is_some_and(|body| body.id() == at.parent.id()) =>
            {
                Step::Name(element_name(at.lang, at.source, element))
            }
            _ => Step::Stop,
        },
        "binary_expression" if plus(at.parent) => Step::Operand,
        "as_expression" | "satisfies_expression" | "non_null_expression" => Step::Converted,
        "parenthesized_expression" => Step::Group,
        // 表示属性 (`title` など) は Markdown として描画されないので、`jsx_attribute` で打ち切る
        _ => Step::Stop,
    }
}

/// JSX の要素の名前 (最後の部分)。
///
/// 小文字で始まる単純な名前 (`<markdown>`) とハイフンを含む名前 (`<my-markdown>`) は、
/// コンポーネントではなく HTML の要素としてそのまま出るので読まない。修飾した名前
/// (`<docs.Markdown>`) は、コンポーネントになる。
fn element_name<'s>(lang: CodeLanguage, source: &'s str, element: Node<'_>) -> Option<&'s str> {
    let name = element
        .child_by_field_name("open_tag")?
        .child_by_field_name("name")?;
    let text = &source[name.byte_range()];
    let intrinsic = name.kind() == "identifier"
        && (text.starts_with(|c: char| c.is_ascii_lowercase()) || text.contains('-'));
    if intrinsic {
        return None;
    }
    callee_name(lang, source, name)
}

/// JSX の要素の本文が、ただ 1 つの子 (じかに書いた文字列か、式) なら、その子。
///
/// コメントだけの式 (`{/* … */}`) と、行の終わり (LF・CRLF・単独の CR) を含む空白だけの文字列
/// (JSX が捨てる) は数えない。
/// 入れ子の要素や複数の子のある本文は、1 つの文字列の値にならないので読まない。
///
/// 開きタグと閉じタグの名前が違う要素 (`<Markdown>…</div>`) も読まない ([`tags_match`])。
fn jsx_body<'t>(source: &str, element: Node<'t>) -> Option<Node<'t>> {
    if element.kind() != "jsx_element" || !tags_match(source, element) {
        return None;
    }
    let mut c = element.walk();
    let mut end = element.start_byte();
    let mut body = None;
    for child in element.named_children(&mut c) {
        // 文法が空白を jsx_text に含めない場合も、子の間の原文を確かめる。
        // 例えば Windows では、式と閉じタグの間の全角空白が木に残らないことがある。
        if !jsx_ignorable_space(&source[end..child.start_byte()]) {
            return None;
        }
        end = child.end_byte();
        match child.kind() {
            "jsx_opening_element" | "jsx_closing_element" | "comment" => continue,
            "jsx_text" if jsx_ignorable_space(&source[child.byte_range()]) => continue,
            "jsx_expression" if operands(child) == 0 => continue,
            _ => {}
        }
        if body.replace(child).is_some() {
            return None;
        }
    }
    body
}

/// JSX が行の端から外すのは半角空白とタブだけ。改行のない空白も本文に残る。
fn jsx_ignorable_space(text: &str) -> bool {
    text.is_empty()
        || (text.contains(['\n', '\r']) && text.trim_matches([' ', '\t', '\r', '\n']).is_empty())
}

/// タグ名の違う要素の開始位置を原文の順に集める。
fn mismatched_tags(source: &str, root: Node<'_>) -> Vec<usize> {
    let mut positions = Vec::new();
    let mut nodes = vec![root];
    while let Some(node) = nodes.pop() {
        if node.kind() == "jsx_element" && !tags_match(source, node) {
            positions.push(node.start_byte());
        }
        let start = nodes.len();
        let mut cursor = node.walk();
        nodes.extend(node.named_children(&mut cursor));
        nodes[start..].reverse();
    }
    positions
}

/// 修飾名はドットの前後の空白を除いて比べる。フラグメントは両方とも名前がない。
fn tags_match(source: &str, element: Node<'_>) -> bool {
    let tag_name = |field: &str| {
        element
            .child_by_field_name(field)
            .and_then(|tag| tag.child_by_field_name("name"))
    };
    let (mut left, mut right) = (tag_name("open_tag"), tag_name("close_tag"));
    while let (Some(a), Some(b)) = (left, right) {
        if a.kind() != b.kind() {
            return false;
        }
        if a.kind() != "member_expression" {
            return source[a.byte_range()] == source[b.byte_range()];
        }
        let property = |n: Node<'_>| {
            n.child_by_field_name("property")
                .map(|p| &source[p.byte_range()])
        };
        if property(a) != property(b) {
            return false;
        }
        left = a.child_by_field_name("object");
        right = b.child_by_field_name("object");
    }
    left.is_none() && right.is_none()
}

fn python<'s>(at: &At<'s, '_>) -> Step<'s> {
    match at.kind() {
        "assignment" if at.is("right") => at.target("left"),
        "default_parameter" | "typed_default_parameter" if at.is("value") => at.target("name"),
        // 名前付きの引数は、引数の名前で見る。当たらなければ、ただ 1 つの引数として渡す
        // 呼び出し先の名前で見る (`st.markdown(body="…")`)
        "keyword_argument" if at.is("value") => {
            let name = at
                .parent
                .child_by_field_name("name")
                .and_then(|n| bound_name(at.lang, at.source, n));
            let call = at.parent.parent().and_then(|arguments| {
                arguments
                    .parent()
                    .filter(|call| call.kind() == "call" && operands(arguments) == 1)
            });
            match call {
                Some(call) if !name.is_some_and(names_markdown) => at.callee(call, "function"),
                _ => Step::Name(name),
            }
        }
        "pair" if at.is("value") => at.target("key"),
        "list" | "tuple" => match at.iterated("for_statement", "right") {
            Some(each) => at.bound(each, "left"),
            None => Step::Stop,
        },
        "argument_list" => match at.sole_argument_of(&["call"]) {
            Some(call) => at.callee(call, "function"),
            None => Step::Stop,
        },
        "concatenated_string" => Step::Operand,
        "binary_operator" if plus(at.parent) => Step::Operand,
        "parenthesized_expression" => Step::Group,
        _ => Step::Stop,
    }
}

#[cfg(test)]
mod tests;
