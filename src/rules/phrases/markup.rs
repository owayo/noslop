//! P23: 太字にならずに記号のまま残った Markdown の強調記法。
//!
//! Markdown の文書では、描画される強調の記号は解析用テキストから外れるので、解析用テキストに
//! 残った `**` の対は描画されなかったもの (括弧に接した `**「語句」**に` など) になる。テキスト・
//! コードの普通のコメント・gws で書き込む値は Markdown として読まないので、記号はすべて残る。
//! コードの静的な文字列も記号を残すが、名前から Markdown と分かる文字列の中で、太字として
//! 解釈される記号と、コードの中の記号は、読み込みの側が原文の範囲で控えている
//! (`Document::resolved_stars`)。その記号は外す。

use std::collections::HashSet;
use std::ops::Range;

use crate::diagnostic::{Diagnostic, Lane, Severity, Signal};
use crate::document::{Document, SourceFormat};
use crate::rules::{Rule, RuleContext, RuleMeta, RuleUnit, quote};
use crate::text;

use super::engine::diagnostic;
use super::location::{line_offsets, sentence_context, single_line_span};

static P23_META: RuleMeta = RuleMeta {
    id: "P23",
    name: "MARKUP_RESIDUE",
    title: "記法の残骸",
    lane: Lane::Slop,
    signal: Some(Signal::Weak),
    default_severity: Severity::Warning,
    summary: "Markdown の強調の記号「**」が、太字にならずに記号のまま残っている箇所を指摘する",
    explanation: r#"### 何を見るか

Markdown の強調記法 `**…**` が、太字にならずに記号のまま残っている箇所を探します。同じ行の中で、ちょうど 2 個の `*` が対になり、そのあいだに日本語を含む 60 字以内の語句があって、語句の両端が空白でないものに限ります。

- Markdown の文書では、描画されずに残った記号だけが対象です。`**` の内側の端に括弧や句読点が来て、外側に文字が続くと、CommonMark では強調になりません (`予定は**「来週の水曜」**に決めた` の `**` は、そのまま表示されます)。重大度は警告です。
- テキスト、コードの普通のコメントと静的な文字列、gws で書き込む値は Markdown として描画されないので、`**語句**` は記号のまま残ります。書き込み先や貼り付け先が Markdown を描画するかは分からないため、重大度は情報です。
- コードの静的な文字列のうち、名前から Markdown と分かり、値の全体が字面から決まるものは、Markdown として読みます。太字になる `**` と、インラインコード・コードブロックの中の `**` は指摘しません。括弧に接して太字にならない `**` は、情報のまま指摘します。対象の言語は Rust・JavaScript・TypeScript・TSX・Python です。

名前から Markdown と分かるのは、次のどちらかに当たる値です。名前は、`md`・`mdx`・`markdown` の語を含むかで見ます (`README_MD`・`bodyMarkdown`・`render_markdown` は当たり、`cmd`・`md5`・`metadata` は当たりません)。

- その名前の変数・定数・フィールド・キー・名前付きの引数に入れる値 (`let md = "…"`、`{ markdown: "…" }`)。`for md in ["…", "…"]` の配列は、要素の 1 つずつが値です。
- その名前の関数・メソッド・マクロ・型・JSX の要素に、ただ 1 つの引数として渡す値 (`render_markdown("…")`、`st.markdown("…")`、`<Markdown>…</Markdown>`)。名前は最後の部分で見ます。受け手やモジュールにだけ語がある `md.push_str("…")`・`markdown::to_html("…")` は当たりません。Rust の `Type::new("…")`・`Type::from("…")` は型の名前で見ます。マクロの `Type::new!("…")`・`Type::from!("…")` は末尾のマクロ名で見ます。型の名前として読むのは、大文字で始まる名前だけです (`markdown::new("…")` の `markdown` は、モジュールかもしれません)。

次の名前は、語を含んでいても読みません。

- JSX の、小文字で始まる単純な名前の要素と、ハイフンを含む名前の要素 (`<markdown>`・`<my-markdown>`)。コンポーネントではなく、HTML の要素としてそのまま出ます。修飾した名前 (`<docs.Markdown>`) は読みます。
- 接頭辞やエスケープのある文字列で書いたキーと添字 (`out[b"markdown"]`・`out["m\x64"]`) と、Unicode エスケープで書いた名前 (JavaScript の `\u0063md` は `cmd` です)。字面と名前が同じとは限りません。
- Python の ASCII 以外の字を含む識別子。たとえば `ｃmd` は Python が `cmd` に正規化します。文字列で書いたキーは正規化されないので、この制限はありません。
- Rust のマクロの引数に書いた束縛と呼び出しのうち、囲むマクロが引数を式として評価すると確かめていないもの。確かめたのは、`assert!`・`assert_eq!`・`dbg!`・`format!`・`println!`・`vec!` などの標準のマクロ (名前だけで書くか、`std::` を付けたもの。`core::`・`alloc::` を付けたものは、そのクレートにあるマクロだけ) と、`pretty_assertions::` を付けた `assert_eq!` などです。丸括弧か角括弧で書いた引数を、式として読みます (`assert_eq!(render_markdown("…"), expected)`)。`stringify!(render_markdown("…"))`、`matches!` に書いたパターン、ほかのモジュールの同じ名前のマクロ (`tokens::assert!`) の中は読みません。挙げていないマクロは、ただ 1 つの文字列を渡す形 (`markdown!("…")`) だけを、マクロの名前で見ます。確かめたマクロの中に書いたマクロは、外側から 8 段まで読みます。
- Rust のマクロのうち、式でもブロックの中の文でもない場所に書いたもの (型・パターン・属性の値と、ファイルやモジュールの直下)。引数を値として評価するとは限りません。確かめたマクロの中に書いたマクロも、同じ条件で見ます。属性 (`#[doc = …]`) の中は、マクロでなくても読みません。
- 呼び出しの形に読み替えるマクロの引数に、じかに書いた `名前 = 値` (`println!("{md}", md = "…")`)。書式の名前付きの引数は、書式の穴に入る値で、前後の文字列とつながります。`dbg!(md = "…")` のような代入も、同じ形なので区別せずに読みません。配列として読む `vec![md = "…"]` の代入は読みます。引数の中のブロックに書いた代入 (`assert!({ md = "…"; true })`) は読みます。

値は、文字列のリテラル 1 つか、リテラルだけをつないだ式です。つなぐ式は、Rust の `concat!` (引数が、リテラルと入れ子の `concat!` だけのもの)、Python の隣り合うリテラル、JavaScript・TypeScript・Python の `+` を読みます。つないだ全体を 1 回だけ読むので、`concat!("案内は", "**「注意」**", "です。")` の `**` は、括弧と前後の字に挟まれて太字にならない記号として指摘します。丸括弧、参照、型の変換 (`as`・`satisfies`)、Rust の `.to_string()`・`.to_owned()`・`String::from(…)`・`Some(…)` は、値をそのまま通します。字下げは値の一部として読みます。JSX の要素は、本文がじかに書いた文字列 1 つか、式で書いた値 1 つのときに読みます。

値が字面から決まらない文字列は読まず、指摘を残します。穴に入る値やつなぐ相手によって、記号の役目が変わるためです。

- 補間のある文字列と、書式の文字列 (`${…}` のあるテンプレート、f-string、`format!`)
- 文字列のリテラルでない項とつないだ式と、追記 (`+=`・`push_str`)
- 引数が 2 つ以上ある呼び出しに、位置で渡す文字列 (名前付きの引数は、ほかに引数があっても、引数の名前で見ます)
- ほかの関数・メソッド・マクロを通した文字列 (`.replace(…)`・`.trim()`・`dedent(…)`・`indoc!`)。`concat!` の引数に書いたマクロの中の文字列 (`concat!("案内は", markdown!("…"))`) も、つないだ値の一部なので読みません
- エスケープを含むタグ付きテンプレート (``md`…` ``)。タグは、エスケープを復号する前の字面も受け取れます
- 値が 1 つに決まらないエスケープを含む文字列。JavaScript・TypeScript の、古い 8 進のエスケープと `\8`・`\9` (`"\012"`) は、厳格モードでは構文の誤りになり、ファイルが厳格モードかどうかは文字列から分かりません。Rust の `\x80`〜`\xFF` は、文字列には書けません
- 配列・オブジェクト・組の中の文字列 (キーやフィールドの名前で分かるものを除く) と、条件分岐の値
- JSX の表示属性 (`title` など) と、子が 2 つ以上ある本文 (入れ子の要素や、`&amp;` のような実体参照を含む本文)。外側の要素の名前は内側の要素に引き継がず、内側の要素はその要素自身の名前と本文で見ます。開きタグと閉じタグの名前が違う要素を含む文と、その要素に囲まれた値も読みません。じかに書いた本文に、LF の続かない CR があるときも読みません

囲む関数やファイルの名前、変数に入れた後の行き先 (`let src = "…"; render_markdown(src)`、束縛した後の追記や加工) は見ません。名前は字面で読むので、同じ名前の別の定義 (自作の `concat!` や、`use` で取り込んだ別のクレートの `assert!`) は見分けません。構文の誤りがある文の中の文字列は読みません。誤りから回復した構文木では、呼び出しでないものが呼び出しに見えることがあるためです。文の隣に読み飛ばした字句があるときと、文を囲む構文が誤りから回復した形のときも読みません。同じ `case` の条件式の誤りも確かめます。

`$` を含む値は、数式 (`$…$`) を描く出力先と描かない出力先の、どちらの読み方でも役目が決まる記号だけを外します。`通常$10、予定は**「注意」**です。特価$8です。` の金額は数式の区切りにも読めますが、数式を描かない出力先では `**` が文字のまま残るので、指摘します。

見出し・箇条書き・表のセル・引用も、語句ルールのスコープの設定に関わらず見ます。3 個以上続く `*`、対にならない `**`、行をまたぐ対、`__…__`、エスケープした `\*\*` は対象にしません。Markdown の文書では、コードと URL の中の記号も対象にしません。コードの静的な文字列では、コードの中の記号を外すのは、上の条件で Markdown として読めた値に限ります。

### なぜ問題か

記号が残ると、読み手には意味のない `**` が並んで見えます。チャットの画面やエディタのプレビューは `**` を太字にして見せるので、書き手は記号が残ったことに気づきにくく、出力を確かめずに貼り付けた跡として目立ちます。Markdown でも、括弧に接した `**` は太字にならず、書き手が確かめた画面と読み手の画面とで見え方が変わることがあります。

### 直し方

Markdown では、`**` を括弧の内側へ移す (「**語句**」) か、太字をやめます。テキストや書き込む値では記号を外し、太字が要るなら出力先の書式 (ワープロやドキュメントの太字) で付けます。記法そのものを説明している箇所なら、コードとして囲むか、抑制コメントで理由を残してください。コードの文字列が Markdown として描画する入力なら、名前でそれと分かるようにします (「何を見るか」の条件)。

### 例

- 直す前: `申請の締め切りは**「月末の3営業日前」**です。`
- 直した後: `申請の締め切りは「**月末の3営業日前**」です。`

### 根拠

人の文書 171 本 (Markdown 159 本・テキスト 12 本) では指摘がなく、生成文書 390 本 (すべて Markdown) では 27 本 (6.9%) で 62 件を指摘しました。どれも括弧や句読点に接して描画されなかった記号です。対にならない `**` と行をまたぐ対は拾わないので、生成文書のうち記号がそのような形で残った 4 本は数に入っていません。テキストとして読む文書の型は、生成文書に該当するものがなかったため、測定の対象外です。記号が残るのは出力の記法と表示先の食い違いで、書き手が AI かどうかの判定には使えません。

手掛かりの強さは「弱い」です。人の文書 440 本と生成文書 390 本で測ると、警告の指摘が出た文書は人 37 本・生成 27 本で、人の文書にも同じくらい出ました。テキストなどで出る情報の指摘は、件数が少なく強さを測れないため、中程度としています。

コードの文字列を名前で読み分ける条件は、人と生成の対照になるコードがコーパスにないので、反応率では測っていません。Rust を中心とするコード 11 リポジトリ (2,529 ファイル) で確かめると、情報の指摘は 554 件から 496 件になりました。57 件は、名前から Markdown と分かる値の中で太字になる記号で、指摘が消えました。残りの差は、同じ行の 2 件が 1 件にまとまったものです (内側の記号が太字になり、外側の記号だけが残る行)。変わった指摘は、どれも Markdown を入力にするテストの文字列でした。括弧に接して太字にならない記号、名前から Markdown と分からない文字列 (テストの期待値など) の記号、値が字面から決まらない文字列 (`format!`・`push_str` など) の記号は、指摘のまま残りました。束縛と呼び出しの構文を確かめたのは上の 5 言語で、ほかの言語の文字列では名前を見ません。"#,
};

/// 対の中身の字数の上限。対にならない記号どうしを遠くで結ばないための範囲の制限で、
/// 校正した値ではない。
const MAX_INNER_CHARS: usize = 60;

/// 項目 (metrics の `item`): Markdown の文書で、強調として描画されずに残った記号。
const UNRENDERED_ITEM: &str = "描画されない強調の記号";
/// 項目: Markdown として描画しない形式 (テキスト・コメント・書き込む値) に残った強調の記法。
const LITERAL_ITEM: &str = "文字のまま残った強調の記法";

pub(super) struct MarkupResidue;

impl MarkupResidue {
    /// 1 行のテキストから、ちょうど 2 個の `*` の対で挟まれた範囲 (記号を含む) を、`accept` が
    /// 返した値と組にして返す。
    ///
    /// `resolved` が真を返した `*` の連なり (Markdown として読むと役目の決まる記号) は、対を組む
    /// 前に外す。指摘を作った後で消すのでは、太字の閉じが隣の残骸の開きと先に対になり、残すべき
    /// 指摘の範囲がずれる。
    ///
    /// `*` の連なりを左から見て、2 個の連なりと、その次の 2 個の連なりを対にする。次の連なりが
    /// 2 個でないか、中身が条件に合わないか、`accept` が対の範囲を受け付けない (`None` を返す)
    /// なら、その開きだけを捨て、次の連なりを開きにして続ける (`***` のような 3 個以上の連なりは
    /// 開きにも閉じにもならない)。受け付けなかった対の閉じを消費すると、同じ行の後ろの本物の対を
    /// 組めなくなるため、原文での確かめも対を組む段階で行う。
    fn find_pairs<T>(
        line: &str,
        resolved: impl Fn(&Range<usize>) -> bool,
        mut accept: impl FnMut(Range<usize>) -> Option<T>,
    ) -> Vec<(Range<usize>, T)> {
        let mut runs: Vec<Range<usize>> = Vec::new();
        for (i, c) in line.char_indices() {
            if c != '*' {
                continue;
            }
            match runs.last_mut() {
                Some(run) if run.end == i => run.end = i + 1,
                _ => runs.push(i..i + 1),
            }
        }
        runs.retain(|run| !resolved(run));
        let mut out = Vec::new();
        let mut i = 0;
        while i + 1 < runs.len() {
            let (open, close) = (&runs[i], &runs[i + 1]);
            let accepted =
                (open.len() == 2 && close.len() == 2 && eligible(&line[open.end..close.start]))
                    .then(|| accept(open.start..close.end))
                    .flatten();
            if let Some(value) = accepted {
                out.push((open.start..close.end, value));
                i += 2;
            } else {
                i += 1;
            }
        }
        out
    }
}

/// 強調の記号に挟まれた中身として拾うか。空白で始まる・終わる中身 (有意水準の星印
/// `[-2.53]** [-2.38]**` など) と、日本語を含まない中身、コード・URL を除いた跡
/// ([`text::PLACEHOLDER`]) をまたぐ中身は拾わない。
fn eligible(inner: &str) -> bool {
    let (Some(first), Some(last)) = (inner.chars().next(), inner.chars().next_back()) else {
        return false;
    };
    !first.is_whitespace()
        && !last.is_whitespace()
        && inner.chars().count() <= MAX_INNER_CHARS
        && text::contains_japanese(inner)
        && !inner.contains(text::PLACEHOLDER)
}

/// 原文の `span` が、名前から Markdown と分かる文字列の中で、役目の決まった `**` か。
fn is_resolved_star(doc: &Document, span: crate::diagnostic::Span) -> bool {
    doc.resolved_stars
        .binary_search_by_key(&(span.start, span.end), |s| (s.start, s.end))
        .is_ok()
}

impl Rule for MarkupResidue {
    fn unit(&self) -> RuleUnit {
        // 判定はブロックの中の 1 行で閉じ、ブロックをまたいで対を作らない。コメントや表計算のセルの
        // ような断片の集まりにも当てられるので、1 文ずつ判定するルールと同じ扱いにする
        // (P20 もブロックを単位に見て Sentence を返す)。
        RuleUnit::Sentence
    }

    fn meta(&self) -> &'static RuleMeta {
        &P23_META
    }

    fn check(&self, ctx: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        let doc = ctx.doc;
        let markdown = doc.format == SourceFormat::Markdown;
        // ルールの強さは、Markdown の文書の警告で測ったもの。テキストなどの情報の指摘は、
        // その測定に入らない (生成文書に該当するものがなく測れていない) ので中程度にする
        let (item, severity, signal, hint) = if markdown {
            (
                UNRENDERED_ITEM,
                Severity::Warning,
                P23_META.signal,
                "`**` の内側の端に括弧や句読点が来ると、CommonMark では太字になりません。`**` を括弧の内側へ移す (「**語句**」) か、太字をやめてください",
            )
        } else {
            (
                LITERAL_ITEM,
                Severity::Info,
                Some(Signal::Moderate),
                "書き込み先や貼り付け先で太字として表示されないなら、記号を外してください。太字が要るなら、出力先の書式で付けてください",
            )
        };
        let mut seen = HashSet::new();
        // 記号の残骸は置き場所を問わず見えるので、語句ルールのスコープに従わず全ブロックを見る
        for (idx, block) in doc.blocks.iter().enumerate() {
            for (line_start, line) in line_offsets(&block.text) {
                // 原文でも `**` で始まり `**` で終わる、1 行の中の範囲に限る (エスケープした
                // `\*\*` や、解析用テキストでだけ隣り合った記号を外す)。外した対の閉じは、
                // 次の対の開きとして使う
                let pairs = Self::find_pairs(
                    line,
                    |run| {
                        // 控えた記号のない文書 (コードのほかはすべて) では、原文の位置を求めない
                        let range = (line_start + run.start)..(line_start + run.end);
                        !doc.resolved_stars.is_empty()
                            && run.len() == 2
                            && is_resolved_star(doc, block.to_source(range))
                    },
                    |pair| {
                        let range = (line_start + pair.start)..(line_start + pair.end);
                        let span = single_line_span(doc, block, range)?;
                        let source = doc.slice(span);
                        (source.starts_with("**") && source.ends_with("**")).then_some(span)
                    },
                );
                for (pair, span) in pairs {
                    if !seen.insert(span) {
                        continue;
                    }
                    let range = (line_start + pair.start)..(line_start + pair.end);
                    let matched = &block.text[range.clone()];
                    let context = sentence_context(doc, idx, range.start);
                    let message = if markdown {
                        format!(
                            "「{}」は強調として解釈されず、`**` が記号のまま表示されます",
                            quote(matched)
                        )
                    } else {
                        format!(
                            "「{}」は Markdown の強調記法 `**` が文字のまま残っています",
                            quote(matched)
                        )
                    };
                    out.push(
                        diagnostic(
                            &P23_META, span, context, matched, message, hint, severity, signal,
                        )
                        .with_metric("item", item),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "code")]
    use crate::code::CodeLanguage;
    use crate::diagnostic::Metric;
    #[cfg(feature = "code")]
    use crate::document::ParseOptions;
    use crate::rules::testing::{Options, matched, run, run_doc};

    fn item(d: &Diagnostic) -> &str {
        match d.metrics.get("item") {
            Some(Metric::Text(s)) => s,
            other => panic!("item: {other:?}"),
        }
    }

    fn run_text(source: &str) -> Vec<Diagnostic> {
        run_doc(
            &MarkupResidue,
            &Document::plain_text(source),
            Options::default(),
        )
    }

    #[cfg(feature = "code")]
    fn run_rust(source: &str) -> Vec<Diagnostic> {
        let doc = Document::parse(
            "<input>.rs",
            source,
            SourceFormat::Code(CodeLanguage::Rust),
            &ParseOptions::default(),
        );
        run_doc(&MarkupResidue, &doc, Options::default())
    }

    #[test]
    fn flags_unrendered_bold_in_markdown_with_the_original_span() {
        let md = "予定は**「来週の水曜」**に決めた。\n";
        let d = run(&MarkupResidue, md);
        assert_eq!(matched(md, &d), ["**「来週の水曜」**"]);
        assert_eq!(d[0].rule_id, "P23");
        assert_eq!(d[0].severity, Severity::Warning);
        assert_eq!(d[0].signal, Some(Signal::Weak));
        assert_eq!(item(&d[0]), UNRENDERED_ITEM);
        assert!(
            d[0].message.contains("記号のまま表示されます"),
            "{}",
            d[0].message
        );
        assert!(d[0].hint.is_some());
        let context = d[0].context.expect("context");
        assert_eq!(&md[context.range()], "予定は**「来週の水曜」**に決めた。");
    }

    #[test]
    fn a_partly_rendered_line_is_reported_once_from_the_first_to_the_last_marker() {
        // 内側の `**` は「と」を太字にし、外側の 2 つが記号のまま残る
        let md = "よく使うのは**Rate Limit（流量の制限）**と**Circuit Breaker（遮断）**です。\n";
        let d = run(&MarkupResidue, md);
        assert_eq!(
            matched(md, &d),
            ["**Rate Limit（流量の制限）**と**Circuit Breaker（遮断）**"]
        );
    }

    #[test]
    fn rendered_bold_is_not_a_residue() {
        for md in [
            "今月は**売上の回復**を優先する。\n",
            "予定は「**来週の水曜**」に決めた。\n",
            "- **「目的」**: 説明する\n",
            "- **目的**: 説明する\n",
        ] {
            assert!(run(&MarkupResidue, md).is_empty(), "{md}");
        }
    }

    #[test]
    fn ignores_escapes_stars_globs_triple_stars_and_code() {
        for md in [
            "エスケープした \\*\\*強調\\*\\* の記法を示す。\n",
            "係数は [-1.20]** と [-0.85]** だった。\n",
            "除外は **/*.md と書く。\n",
            "***「三つの星」***です。\n",
            "記法は `**「強調」**` と書く。\n",
            "```text\n**「強調」**です。\n```\n",
        ] {
            assert!(run(&MarkupResidue, md).is_empty(), "{md}");
        }
    }

    #[test]
    fn looks_at_headings_tables_and_quotes_regardless_of_the_phrase_scope() {
        let md = "## **「見出し」**の比較\n\n| 列 |\n|---|\n| 値は**「重要」**です |\n\n> 引用の**「強調」**です。\n";
        let d = run(&MarkupResidue, md);
        assert_eq!(
            matched(md, &d),
            ["**「見出し」**", "**「重要」**", "**「強調」**"]
        );
    }

    #[test]
    fn flags_literal_bold_in_plain_text_paragraphs_and_list_items() {
        let text = "今月は**売上の回復**を優先する。\n\n- **作業の分担**: 担当を決める\n";
        let d = run_text(text);
        assert_eq!(matched(text, &d), ["**売上の回復**", "**作業の分担**"]);
        for d in &d {
            assert_eq!(d.severity, Severity::Info);
            // 警告で測ったルールの強さ (弱い) は継がない
            assert_eq!(d.signal, Some(Signal::Moderate));
            assert_eq!(item(d), LITERAL_ITEM);
            assert!(
                d.message.contains("文字のまま残っています"),
                "{}",
                d.message
            );
        }
    }

    #[test]
    fn a_rejected_pair_leaves_its_closing_marker_for_the_next_pair() {
        // 解析用テキストでは前の行の `**` と対になるが、原文では行をまたぐ。その閉じを次の対の
        // 開きに使い、同じ行の本物の対を拾う
        let md = "前の行の**「語句」\n次の行は**「別」**に決めた。\n";
        let d = run(&MarkupResidue, md);
        assert_eq!(matched(md, &d), ["**「別」**"]);
        assert_eq!(d[0].severity, Severity::Warning);
        let context = d[0].context.expect("context");
        assert_eq!(
            &md[context.range()],
            "前の行の**「語句」\n次の行は**「別」**に決めた。"
        );
        // エスケープした `\*\*` は原文で `**` にならないので開きにせず、後ろの対を拾う
        let md = "エスケープ \\*\\*強調と**「語」**に決めた。\n";
        assert_eq!(matched(md, &run(&MarkupResidue, md)), ["**「語」**"]);
        // 対にできる相手がなければ、外した開きの後ろは拾わない
        for md in [
            "前の行の**「語句」\n次の行は**「別」に決めた。\n",
            "エスケープ \\*\\*強調と**「語」に決めた。\n",
        ] {
            assert!(run(&MarkupResidue, md).is_empty(), "{md}");
        }
    }

    #[test]
    fn pairs_stay_within_one_line_but_may_span_sentences() {
        assert!(run_text("**太字の始まり\n続き**です。\n").is_empty());
        let text = "**まず確認します。次に実行します。**\n";
        assert_eq!(
            matched(text, &run_text(text)),
            ["**まず確認します。次に実行します。**"]
        );
    }

    #[test]
    fn requires_japanese_inside_and_a_bounded_length() {
        assert!(run_text("**Note** を読む。\n").is_empty());
        let long = "あ".repeat(MAX_INNER_CHARS + 1);
        assert!(run_text(&format!("これは**{long}**です。\n")).is_empty());
        let limit = "あ".repeat(MAX_INNER_CHARS);
        assert_eq!(run_text(&format!("これは**{limit}**です。\n")).len(), 1);
        // 中身の両端が空白なら拾わない
        assert!(run_text("これは** 強調 **です。\n").is_empty());
    }

    #[test]
    #[cfg(feature = "code")]
    fn plain_comments_keep_the_markers_but_doc_comments_render_them() {
        let d = run_rust("// **注意**: 設定を先に読む\nfn main() {}\n");
        assert_eq!(d.len(), 1);
        assert_eq!(item(&d[0]), LITERAL_ITEM);
        assert_eq!(d[0].severity, Severity::Info);
        assert!(run_rust("/// **注意**: 設定を先に読む\nfn main() {}\n").is_empty());
    }

    #[cfg(feature = "code")]
    #[test]
    fn strings_named_markdown_keep_their_rendered_bold() {
        // 描画を確かめるテストの入力。束縛先の名前から Markdown と分かる
        let source = concat!(
            "#[test]\n",
            "fn renders_markdown_example() {\n",
            "    let markdown = concat!(\n",
            "        \"# 紹介\\n\\n\",\n",
            "        \"朝の散歩には**帽子**と*地図*を持っていきます。\",\n",
            "        \"\\n\\nお茶は帰ってから飲みます。\\n\",\n",
            "    );\n",
            "    let html = render_markdown(markdown);\n",
            "    assert!(html.contains(\"<strong>帽子</strong>\"));\n",
            "}\n",
        );
        assert!(run_rust(source).is_empty());
        // 呼び出し先の名前から分かるものと、コードの中に文字のまま書いた記号
        for source in [
            "fn f() { let html = render_markdown(\"朝は**帽子**を持ちます。\"); }\n",
            "fn f() { for md in [\"朝は**帽子**を持ちます。\", \"次の文です。\"] { run(md); } }\n",
            "fn f() { let md = \"`**帽子**`と書くと太字になります。\"; }\n",
        ] {
            assert!(run_rust(source).is_empty(), "{source}");
        }
    }

    #[cfg(feature = "code")]
    #[test]
    fn markdown_strings_whose_value_is_not_settled_are_still_flagged() {
        // 名前が当たっても、値の全体が字面から決まらない文字列は読まず、情報として指摘を残す
        for source in [
            // 書式の穴に入る値で、記号の役目が変わりうる
            "fn f() { let md = format!(\"{name}さんは**帽子**を持ちます。\"); }\n",
            // 追記と、変換の分からない呼び出し
            "fn f(md: &mut String) { md.push_str(\"朝は**帽子**を持ちます。\"); }\n",
            "fn f(mut md: String) { md += \"朝は**帽子**を持ちます。\"; }\n",
            "fn f() { let md = base.replace(\"帽子です。\", \"朝は**帽子**を持ちます。\"); }\n",
            // 引数が 2 つ以上ある呼び出し
            "fn f() { let html = render_markdown(\"前置きです。\", \"朝は**帽子**を持ちます。\"); }\n",
        ] {
            let d = run_rust(source);
            assert_eq!(matched(source, &d), ["**帽子**"], "{source}");
            assert_eq!(d[0].severity, Severity::Info);
            assert_eq!(item(&d[0]), LITERAL_ITEM);
        }
    }

    #[cfg(feature = "code")]
    #[test]
    fn strings_shown_as_is_are_still_flagged() {
        // 画面にそのまま出す文字列。名前から Markdown と分からないので、情報として指摘を残す
        for source in [
            "fn f() { let label = \"朝は**帽子**を持ちます。\"; }\n",
            "fn f() { println!(\"朝は**帽子**を持ちます。\"); }\n",
            // 囲む関数の名前と、変数に入れた値の行き先は見ない
            "fn markdown_fixture() { alert(\"朝は**帽子**を持ちます。\"); }\n",
            "fn f() { let src = \"朝は**帽子**を持ちます。\"; render_markdown(src); }\n",
        ] {
            let d = run_rust(source);
            assert_eq!(matched(source, &d), ["**帽子**"], "{source}");
            assert_eq!(d[0].severity, Severity::Info);
            assert_eq!(d[0].signal, Some(Signal::Moderate));
            assert_eq!(item(&d[0]), LITERAL_ITEM);
        }
    }

    #[cfg(feature = "code")]
    #[test]
    fn unrendered_bold_in_a_markdown_string_is_flagged_with_its_own_span() {
        // 前後の太字は描画される。括弧に接した記号だけが文字のまま残る。描画される記号を
        // 対を組む前に外すので、残る指摘の範囲は隣の太字の記号とずれない
        let source = "fn f() { let md = \"**前半**の予定は**「来週の水曜」**に決めた。**後半**は未定です。\"; }\n";
        let d = run_rust(source);
        assert_eq!(matched(source, &d), ["**「来週の水曜」**"]);
        assert_eq!(d[0].severity, Severity::Info);
        assert_eq!(d[0].signal, Some(Signal::Moderate));
        assert_eq!(item(&d[0]), LITERAL_ITEM);
    }

    #[cfg(feature = "code")]
    #[test]
    fn markers_are_judged_in_the_joined_value() {
        // リテラルごとに読めば太字に見えるが、つないだ値では太字にならない記号は、指摘を残す
        for (source, found) in [
            // 括弧と前後の字に挟まれる
            (
                "fn f() { let md = concat!(\"案内は\", \"**「注意」**\", \"です。\"); }\n",
                "**「注意」**",
            ),
            // 4 個の連なりになる
            (
                "fn f() { let md = concat!(\"案内は**\", \"**注意**\", \"です。\"); }\n",
                "**注意**",
            ),
            // HTML のブロックの中
            (
                "fn f() { let md = concat!(\"<div>\\n\", \"朝は**注意**です。\\n\", \"</div>\\n\"); }\n",
                "**注意**",
            ),
            // 字下げは値の一部。段落に続く 4 字の字下げの `~~~` は、フェンスにならない
            (
                "fn f() {\n    let md = \"  本文です。\n    ~~~\n    予定は**「注意」**です。\n    ~~~\n\";\n}\n",
                "**「注意」**",
            ),
        ] {
            let d = run_rust(source);
            assert_eq!(matched(source, &d), [found], "{source}");
            assert_eq!(d[0].severity, Severity::Info);
            assert_eq!(item(&d[0]), LITERAL_ITEM);
        }
        // つないだ値で太字になる記号は、開きと閉じが別のリテラルにあっても指摘しない
        for source in [
            "fn f() { let md = concat!(\"案内は\", \" **「注意」** \", \"です。\"); }\n",
            "fn f() { let md = concat!(\"朝は**帽子\", \"と地図**を持ちます。\"); }\n",
            "fn f() { let md = \"**「注意」** を読みます。\"; }\n",
            "fn f() { let html = render_markdown(\"読むのは **「注意」**\"); }\n",
        ] {
            assert!(run_rust(source).is_empty(), "{source}");
        }
    }

    #[cfg(feature = "code")]
    #[test]
    fn pairs_inside_one_literal_follow_the_joined_value() {
        // 対はリテラルごとに組む。つないだ値ではコードの中や、斜体の内側の太字になる対は指摘しない
        for source in [
            "fn f() { let md = concat!(\"`*\", \"**帽子**\", \"*`と書きます。\"); }\n",
            "fn f() { let md = concat!(\"*\", \"**帽子**\", \"*を持ちます。\"); }\n",
        ] {
            assert!(run_rust(source).is_empty(), "{source}");
        }
        // マクロの中の添字とパターンは呼び出しではない。空のバイト列とつなぐ式は、文字列の値に
        // ならない。字句を文字列にするマクロと、引数の読み方を確かめていないマクロ (別のモジュールの
        // 同じ名前のマクロを含む) の中は、呼び出しとして読まない
        for source in [
            "fn f(md: &Seen) { assert!(md[\"朝は**帽子**を持ちます。\"]); }\n",
            "fn f() { let md = concat!(\"朝は**帽子**を持ちます。\", b\"\"); }\n",
            "fn f() { let label = stringify!(render_markdown(\"朝は**帽子**を持ちます。\")); }\n",
            "fn f() { check!(render_markdown(\"朝は**帽子**を持ちます。\")); }\n",
            "fn f() { tokens::assert!(render_markdown(\"朝は**帽子**を持ちます。\")); }\n",
            "fn f(v: Markdown) { assert!(match v { Markdown(\"朝は**帽子**を持ちます。\") => true, _ => false }); }\n",
            "fn f(v: Markdown) { assert!(if let Markdown(\"朝は**帽子**を持ちます。\") = v { true } else { false }); }\n",
        ] {
            let d = run_rust(source);
            assert_eq!(matched(source, &d), ["**帽子**"], "{source}");
            assert_eq!(d[0].severity, Severity::Info);
            assert_eq!(item(&d[0]), LITERAL_ITEM);
        }
        // 引数を式として評価するマクロの中の呼び出しは、否定や丸括弧の中でも読む
        for source in [
            "fn f() { assert!(!(render_markdown(\"朝は**帽子**を持ちます。\").is_empty())); }\n",
            "fn f() { assert!(render_markdown(std::concat!(\"朝は\", \"**帽子**を持ちます。\")).is_empty()); }\n",
            "fn f(k: Kind) { assert!(match k { Kind::A => render_markdown(\"朝は**帽子**を持ちます。\").is_empty(), _ => false }); }\n",
        ] {
            assert!(run_rust(source).is_empty(), "{source}");
        }
    }

    #[cfg(feature = "code")]
    #[test]
    fn dollars_do_not_hide_markers_that_stay_literal_without_math() {
        // 金額の `$` は数式の区切りにも読める。数式を描かない出力先で文字のまま残る記号は指摘する
        let price = "fn f() { let md = \"通常$10、予定は**「帽子」**です。特価$8です。\"; }\n";
        let d = run_rust(price);
        assert_eq!(matched(price, &d), ["**「帽子」**"]);
        assert_eq!(d[0].severity, Severity::Info);
        assert_eq!(item(&d[0]), LITERAL_ITEM);
        // 数式を描く出力先で、開きの記号が文字のまま残る
        let across = "fn f() { let md = \"**帽子$地図**上着$です。\"; }\n";
        assert_eq!(matched(across, &run_rust(across)), ["**帽子$地図**"]);
        // どちらの読み方でも役目が決まる記号は指摘しない (式の一部か、太字)
        for source in [
            "fn f() { let md = \"通常$10、予定は**帽子**です。特価$8です。\"; }\n",
            "fn f() { let md = \"式は $x**帽子**y$ と書きます。\"; }\n",
            "fn f() { let md = \"**帽子**は$5、`**地図**`は$8です。\"; }\n",
        ] {
            assert!(run_rust(source).is_empty(), "{source}");
        }
    }

    #[cfg(feature = "code")]
    #[test]
    fn expected_values_next_to_a_markdown_string_are_still_flagged() {
        // Markdown の入力は外し、同じテストの期待値 (名前から Markdown と分からない) は残す
        let source = concat!(
            "fn f() {\n",
            "    let md = \"朝は**帽子**を持ちます。\";\n",
            "    let d = run(md);\n",
            "    assert_eq!(matched(md, &d), [\"**地図**を持ちます。\"]);\n",
            "}\n",
        );
        let d = run_rust(source);
        assert_eq!(matched(source, &d), ["**地図**"]);
    }

    #[cfg(feature = "code")]
    #[test]
    fn markdown_names_are_read_in_typescript_and_python() {
        let run = |name: &str, source: &str, language: CodeLanguage| {
            let doc = Document::parse(
                name,
                source,
                SourceFormat::Code(language),
                &ParseOptions::default(),
            );
            run_doc(&MarkupResidue, &doc, Options::default())
        };
        let ts =
            "const md = `朝は**帽子**を持ちます。`;\nconst label = \"昼は**地図**を持ちます。\";\n";
        assert_eq!(
            matched(ts, &run("<input>.ts", ts, CodeLanguage::TypeScript)),
            ["**地図**"]
        );
        let py = "st.markdown(\"朝は**帽子**を持ちます。\")\nprint(\"昼は**地図**を持ちます。\")\n";
        assert_eq!(
            matched(py, &run("<input>.py", py, CodeLanguage::Python)),
            ["**地図**"]
        );
        // エスケープのあるタグ付きテンプレートは読まない (タグは、復号する前の字面も受け取れる)。
        // 呼び出しに渡すテンプレートは、復号した値を読む
        let tagged = concat!(
            "const a = md`朝は\\x20**「帽子」** を持ちます。`;\n",
            "const b = renderMarkdown(`昼は\\x20**「地図」** を持ちます。`);\n",
        );
        assert_eq!(
            matched(tagged, &run("<input>.ts", tagged, CodeLanguage::TypeScript)),
            ["**「帽子」**"]
        );
        // JavaScript の `\a` は `a`。値は HTML のブロックになり、記号は文字のまま残る
        let html = "const md = \"<\\article>\\n朝は**帽子**を持ちます。\\n</article>\";\n";
        assert_eq!(
            matched(html, &run("<input>.ts", html, CodeLanguage::TypeScript)),
            ["**帽子**"]
        );
        // 行の終わりの前のバックスラッシュは行継続。エスケープのあるキーは、名前として読まない
        let keys = concat!(
            "const md = \"朝は\\\u{2028}**帽子**を持ちます。\";\n",
            "out[\"not\\md\"] = \"昼は**地図**を持ちます。\";\n",
            "out[\"markdown\"] = \"夜は**上着**を持ちます。\";\n",
        );
        assert_eq!(
            matched(keys, &run("<input>.ts", keys, CodeLanguage::TypeScript)),
            ["**地図**"]
        );
        // Unicode エスケープで書いた名前 (`\u0063md` は `cmd`) は、字面では読まない。古い 8 進の
        // エスケープは、テンプレートでは構文の誤りになる。文字列でも、厳格モードでは構文の誤りに
        // なるので、値として読まない
        let escapes = concat!(
            "const \\u0063md = \"朝は**帽子**を持ちます。\";\n",
            "const md = `見出し\\012\\012昼は**地図**を持ちます。`;\n",
            "const markdown = \"見出し\\012\\012夜は**上着**を持ちます。\";\n",
        );
        assert_eq!(
            matched(
                escapes,
                &run("<input>.js", escapes, CodeLanguage::JavaScript)
            ),
            ["**帽子**", "**地図**", "**上着**"]
        );
        // 名前の当たらない文字列は、断片ごとの読み方のまま検査する (値の全体を読むときの読み方に
        // 合わせない)。数字のエスケープは `\0` と残りの数字に分けて読むので、前後の記号は同じ行の
        // 対になる
        for plain in [
            "const label = \"**甲\\012乙**\";\n",
            "const label = `**甲\\012乙**`;\n",
            "const label = String.raw`**甲\\012乙**`;\n",
        ] {
            assert_eq!(
                matched(plain, &run("<input>.js", plain, CodeLanguage::JavaScript)),
                ["**甲\\012乙**"],
                "{plain}"
            );
        }
        // テンプレートに書いた単独の CR は、値では LF になる。次のリテラルの LF と合わせて空行に
        // なるので、バッククォートは対にならず、括弧に接する記号は文字のまま残る
        let lone = "const md = `前置きの \\`\r` + \"\\n予定は**「帽子」**です。`\";\n";
        assert_eq!(
            matched(lone, &run("<input>.js", lone, CodeLanguage::JavaScript)),
            ["**「帽子」**"]
        );
        // Python の組の添字と、バイト列とつなぐ式は読まない。名前付きの引数は、その名前で見る
        let py = concat!(
            "out[\"markdown\", key] = \"朝は**帽子**を持ちます。\"\n",
            "md = \"昼は**地図**を持ちます。\" + b\"\"\n",
            "show(markdown=\"夜は**上着**を持ちます。\", wide=True)\n",
            "out[b\"markdown\"] = \"次は**手袋**を持ちます。\"\n",
        );
        assert_eq!(
            matched(py, &run("<input>.py", py, CodeLanguage::Python)),
            ["**帽子**", "**地図**", "**手袋**"]
        );
        // 束縛と呼び出しの構文を確かめていない言語では、名前を見ない
        let go = "package main\nfunc f() { md := \"朝は**帽子**を持ちます。\"; _ = md }\n";
        assert_eq!(
            matched(go, &run("<input>.go", go, CodeLanguage::Go)),
            ["**帽子**"]
        );
    }

    #[cfg(feature = "code")]
    #[test]
    fn jsx_bodies_of_markdown_elements_are_read_but_display_attributes_are_not() {
        let run = |source: &str| {
            let doc = Document::parse(
                "<input>.tsx",
                source,
                SourceFormat::Code(CodeLanguage::Tsx),
                &ParseOptions::default(),
            );
            run_doc(&MarkupResidue, &doc, Options::default())
        };
        // じかに書いた本文は、行 (LF・CRLF・単独の CR) を空白 1 つでつなぐ。行の頭の `~~~` は
        // フェンスにならず、括弧に接する記号は文字のまま残る
        for ending in ["\n", "\r\n", "\r"] {
            let source = format!(
                "const a = <Markdown>前置きです。{ending}{ending}~~~{ending}予定は**「帽子」**です。{ending}~~~</Markdown>;\n"
            );
            assert_eq!(
                matched(&source, &run(&source)),
                ["**「帽子」**"],
                "{source:?}"
            );
        }
        // 要素の名前から Markdown と分かる本文は、じかに書いても式で書いても太字になる
        for source in [
            "const a = <ReactMarkdown>朝は**帽子**を持ちます。</ReactMarkdown>;\n",
            "const a = <ReactMarkdown>{\"朝は**帽子**を持ちます。\"}</ReactMarkdown>;\n",
            "const a = <ReactMarkdown>{`朝は**帽子**を持ちます。`}</ReactMarkdown>;\n",
        ] {
            assert!(run(source).is_empty(), "{source}");
        }
        // 表示属性はそのまま表示される。文字列で書いても式で書いても、指摘を残す
        for source in [
            "const a = <ReactMarkdown title=\"朝は**帽子**を持ちます。\" />;\n",
            "const a = <ReactMarkdown title={\"朝は**帽子**を持ちます。\"} />;\n",
            "const a = <Card>朝は**帽子**を持ちます。</Card>;\n",
            // 実体参照のある本文は、子が 2 つ以上になるので読まない
            "const a = <ReactMarkdown>朝は**帽子**を持ちます。&amp;補足</ReactMarkdown>;\n",
            // 小文字で始まる単純な名前の要素は、HTML の要素としてそのまま出る
            "const a = <markdown>朝は**帽子**を持ちます。</markdown>;\n",
            "const a = <markdown>{\"朝は**帽子**を持ちます。\"}</markdown>;\n",
        ] {
            let d = run(source);
            assert_eq!(matched(source, &d), ["**帽子**"], "{source}");
            assert_eq!(d[0].severity, Severity::Info);
            assert_eq!(item(&d[0]), LITERAL_ITEM);
        }
    }

    #[test]
    fn judges_locally_so_fragments_can_use_it() {
        assert_eq!(MarkupResidue.unit(), RuleUnit::Sentence);
    }
}
