//! 名前から Markdown と分かる文字列の値と、役目の決まる記号の控え。
//!
//! 構文ごとの見本を実際の文法で読ませて、ノードの種類とフィールドの名前が合っていることも確かめる。

use super::*;
use crate::document::{Document, ParseOptions, SourceFormat};

fn parse(source: &str, lang: CodeLanguage) -> Document {
    Document::parse(
        "<input>",
        source,
        SourceFormat::Code(lang),
        &ParseOptions::default(),
    )
}

/// 原文のうち、役目が決まったと控えた記号で挟まれた範囲 (記号を含む)。
///
/// 控えた記号を始まりの順に 2 つずつ組にする (見本では、控える記号を入れ子にしない)。
fn resolved(source: &str, lang: CodeLanguage) -> Vec<&str> {
    let doc = parse(source, lang);
    for star in &doc.resolved_stars {
        assert_eq!(&source[star.range()], "**", "記号の範囲: {source}");
    }
    assert_eq!(doc.resolved_stars.len() % 2, 0, "記号の数: {source}");
    doc.resolved_stars
        .chunks(2)
        .map(|pair| &source[pair[0].start..pair[1].end])
        .collect()
}

/// 原文の、控えた記号を `@@` に置き換えたもの (控えた記号の位置を 1 つずつ確かめる)。
fn marked(source: &str, lang: CodeLanguage) -> String {
    let doc = parse(source, lang);
    let mut out = source.to_string();
    for star in doc.resolved_stars.iter().rev() {
        assert_eq!(&source[star.range()], "**", "記号の範囲: {source}");
        out.replace_range(star.range(), "@@");
    }
    out
}

/// 見本の文字列を Markdown として読み、`**注意**` の記号を控えること。
fn assert_markdown(lang: CodeLanguage, samples: &[&str]) {
    for source in samples {
        assert_eq!(resolved(source, lang), ["**注意**"], "{source}");
    }
}

/// 見本の文字列を Markdown として読まず、記号を控えないこと。
fn assert_unread(lang: CodeLanguage, samples: &[&str]) {
    for source in samples {
        assert!(resolved(source, lang).is_empty(), "{source}");
    }
}

#[test]
fn rust_bindings_named_markdown() {
    assert_markdown(
        CodeLanguage::Rust,
        &[
            r#"fn f() { let md = "**注意**です。"; }"#,
            r#"fn f() { let markdown: &str = "**注意**です。"; }"#,
            r##"fn f() { let md = r#"**注意**です。"#; }"##,
            r#"fn f() { let mut readme_md = String::from("**注意**です。"); }"#,
            r#"const README_MD: &str = "**注意**です。";"#,
            r#"static BODY_MARKDOWN: &str = "**注意**です。";"#,
            r#"fn f() { let md = &"**注意**です。"; }"#,
            r#"fn f() { let md = ("**注意**です。"); }"#,
            r#"fn f() { let md = "**注意**です。" as &str; }"#,
            // 文字列に書けるエスケープ (`\x` は `7F` まで、`\u{…}` は 6 桁まで)
            r#"fn f() { let md = "\x7F\x41\u{3042}\u{003042}**注意**です。\0"; }"#,
            r#"fn f() { let md = Some("**注意**です。"); }"#,
            r#"fn f() { let md = "**注意**です。".to_string(); }"#,
            r#"fn f(mut md: String) { md = "**注意**です。".to_owned(); }"#,
            r#"fn f(page: &mut Page) { page.markdown = "**注意**です。".to_string(); }"#,
            r#"fn f() { let page = Page { markdown: "**注意**です。", title: "題名" }; }"#,
            r#"fn f() { let page = Page { markdown: Some("**注意**です。".to_string()) }; }"#,
            // 繰り返しの配列は、要素ごとに 1 つの値が束縛先に入る
            r#"fn f() { for md in ["**注意**です。", "次の項目です。"] { run(md); } }"#,
        ],
    );
}

#[test]
fn rust_callees_named_markdown() {
    assert_markdown(
        CodeLanguage::Rust,
        &[
            r#"fn f() { let html = render_markdown("**注意**です。"); }"#,
            r#"fn f() { let html = render_markdown(&"**注意**です。"); }"#,
            r#"fn f() { let html = render_markdown(&String::from("**注意**です。")); }"#,
            r#"fn f() { let html = render_markdown::<String>("**注意**です。"); }"#,
            r#"fn f() { let doc = Document::markdown("**注意**です。"); }"#,
            r#"fn f(page: &mut Page) { page.set_markdown("**注意**です。"); }"#,
            // 型の `new`・`from` は、型の名前で見る
            r#"fn f() { let doc = Markdown::new("**注意**です。"); }"#,
            r#"fn f() { let doc = MarkdownSource::from("**注意**です。"); }"#,
            r#"fn f() { let doc = docs::Markdown::from("**注意**です。"); }"#,
            r#"fn f() { let doc = docs::Markdown::<Wide>::new("**注意**です。"); }"#,
            r#"fn f() { let doc = Markdown("**注意**です。"); }"#,
            // 引数の読み方を確かめていないマクロは、ただ 1 つのリテラルを渡す形だけを読む
            r#"fn f() { let html = markdown!("**注意**です。"); }"#,
            r#"fn f() { let html = markdown!("**注意**です。",); }"#,
            r#"fn f() { let html = docs::markdown!["**注意**です。"]; }"#,
            // 引数を式として評価するマクロの中は、式として読み直して、ふつうの式と同じに読む
            r#"fn f() { assert_eq!(render_markdown("**注意**です。"), expected); }"#,
            r#"fn f() { assert_eq!(render_markdown /* 補足 */ ("**注意**です。"), expected); }"#,
            r#"fn f() { assert_eq!(render_markdown::<String>("**注意**です。"), expected); }"#,
            r#"fn f() { assert!(Document::markdown("**注意**です。").blocks.is_empty()); }"#,
            r#"fn f() { assert!(Markdown::new("**注意**です。").is_ok()); }"#,
            r#"fn f() { assert!(page.set_markdown("**注意**です。").is_ok()); }"#,
            // 引数を式として評価するマクロが重なっていても読む
            r#"fn f() { assert_eq!(format!("{}", render_markdown("**注意**です。")), x); }"#,
            r#"fn f() { let pages = vec![render_markdown("**注意**です。")]; }"#,
            r#"fn f() { dbg!(render_markdown("**注意**です。")); }"#,
            r#"fn f() { pretty_assertions::assert_eq!(render_markdown("**注意**です。"), x); }"#,
            r#"fn f() { std::assert!(render_markdown("**注意**です。").is_empty()); }"#,
            r#"fn f() { assert !(render_markdown("**注意**です。").is_empty()); }"#,
            r#"fn f() { println!("{}", render_markdown("**注意**です。")); }"#,
            r#"fn f() { assert!(markdown!("**注意**です。").is_empty()); }"#,
            // 否定・丸括弧・クロージャの本体・`match` の腕の値は、式の中の呼び出し
            r#"fn f() { assert!(!(render_markdown("**注意**です。").is_empty())); }"#,
            r#"fn f(on: bool) { assert!(on && !render_markdown("**注意**です。").is_empty()); }"#,
            r#"fn f() { assert!(words.iter().any(|w| render_markdown("**注意**です。").contains(w))); }"#,
            r#"fn f(k: Kind) { assert!(match k { Kind::A => render_markdown("**注意**です。").is_empty(), _ => false }); }"#,
            // キーワードの後ろの `!` は、否定の演算子
            r#"fn f() { assert!({ return !(render_markdown(concat!("案内は", "**注意**です。")).is_empty()); }); }"#,
            r#"fn f(on: bool) { assert!(if !(render_markdown("**注意**です。").is_empty()) { on } else { false }); }"#,
            // マクロの中の束縛先も、名前で見る
            r#"fn f() { assert_eq!(Page { markdown: "**注意**です。" }.render(), expected); }"#,
            r#"fn f() { assert!({ let md = "**注意**です。"; render(md) }.is_empty()); }"#,
            r#"fn f(md: &str) { println!("{:?}", { md = "**注意**です。"; }); }"#,
            // `vec!` は、丸括弧でも角括弧でも配列になる (繰り返しの形も読む)
            r#"fn f() { for md in vec!["**注意**です。", "次の項目です。"] { run(md); } }"#,
            r#"fn f() { for md in vec!("**注意**です。", "次の項目です。") { run(md); } }"#,
            r#"fn f() { let pages = vec!(render_markdown("**注意**です。"); 2); }"#,
            // `core`・`alloc` は、公開しているマクロだけを読み直す
            r#"fn f() { core::assert!(render_markdown("**注意**です。").is_empty()); }"#,
            r#"fn f() { let s = alloc::format!("{}", render_markdown("**注意**です。")); }"#,
            r#"fn f() { let pages = alloc::vec![render_markdown("**注意**です。")]; }"#,
        ],
    );
}

#[test]
fn rust_macros_are_read_where_an_expression_is_evaluated() {
    // 式か、ブロックの中の文として書いたマクロ
    assert_markdown(
        CodeLanguage::Rust,
        &[
            r#"fn f() { markdown!("**注意**です。"); }"#,
            r#"fn f() -> Html { markdown!("**注意**です。") }"#,
            r#"const README: Html = markdown!("**注意**です。");"#,
            r#"static README: Html = markdown!("**注意**です。");"#,
            r#"fn f() { render(markdown!("**注意**です。")); }"#,
            r#"fn f(mut html: Html) { html = markdown!("**注意**です。"); }"#,
            r#"fn f() { let page = Page { body: markdown!("**注意**です。") }; }"#,
            r#"fn f() { let page = Page { title: 1, ..markdown!("**注意**です。") }; }"#,
            r#"fn f() { let html = &markdown!("**注意**です。"); }"#,
            r#"fn f() { let html = (markdown!("**注意**です。")); }"#,
            r#"fn f() { let n = markdown!("**注意**です。").len(); }"#,
            r#"fn f() -> Option<Html> { let html = markdown!("**注意**です。")?; Some(html) }"#,
            r#"fn f() { let html = [markdown!("**注意**です。")]; }"#,
            r#"fn f() -> Html { return markdown!("**注意**です。"); }"#,
            r#"fn f(k: Kind) -> Html { match k { _ => markdown!("**注意**です。") } }"#,
            r#"fn f(k: Kind) -> u8 { match k { _ if markdown!("**注意**です。").is_empty() => 1, _ => 2 } }"#,
            r#"fn f() { let build = || markdown!("**注意**です。"); }"#,
            r#"fn f() { if let Some(html) = markdown!("**注意**です。") { show(html); } }"#,
            r#"fn f() { if markdown!("**注意**です。").is_empty() { stop(); } }"#,
            r#"fn f() { let html = unsafe { markdown!("**注意**です。") }; }"#,
            // 組・演算・添字・範囲・呼び出し先・型の変換の値
            r#"fn f() { let pair = (markdown!("**注意**です。"), 1); }"#,
            r#"fn f() { let off = !markdown!("**注意**です。"); }"#,
            r#"fn f(tail: Html) { let html = markdown!("**注意**です。") + tail; }"#,
            r#"fn f(mut html: Html) { html += markdown!("**注意**です。"); }"#,
            r#"fn f(pages: &Pages) { let page = &pages[markdown!("**注意**です。")]; }"#,
            r#"fn f(end: Html) { let span = markdown!("**注意**です。")..end; }"#,
            r#"fn f() { let html = markdown!("**注意**です。")(1); }"#,
            r#"fn f() { let html = markdown!("**注意**です。") as Html; }"#,
            // 条件・繰り返す値・`match` の値と腕の条件
            r#"fn f() { if markdown!("**注意**です。") { stop(); } }"#,
            r#"fn f() { while markdown!("**注意**です。") { stop(); } }"#,
            r#"fn f() { for line in markdown!("**注意**です。") { show(line); } }"#,
            r#"fn f() { match markdown!("**注意**です。") { _ => {} } }"#,
            r#"fn f(k: Kind) -> u8 { match k { _ if markdown!("**注意**です。") => 1, _ => 2 } }"#,
            // `.await`・`break`・`yield` の値
            r#"async fn f() { let html = markdown!("**注意**です。").await; }"#,
            r#"fn f() { let html = loop { break markdown!("**注意**です。"); }; }"#,
            r#"fn f() { let pages = || { yield markdown!("**注意**です。"); }; }"#,
            // 確かめたマクロも、式の場所にあるものを読み直す
            r#"const CHECKED: () = assert!(render_markdown("**注意**です。").is_empty());"#,
        ],
    );
    // 型・パターン・項目・属性の値に書いたマクロは、引数を値として評価するとは限らない
    assert_unread(
        CodeLanguage::Rust,
        &[
            r#"type Page = markdown!("**注意**です。");"#,
            r#"fn f(page: markdown!("**注意**です。")) {}"#,
            r#"fn f() -> markdown!("**注意**です。") { todo!() }"#,
            r#"fn f() { let page: markdown!("**注意**です。") = load(); }"#,
            r#"fn f() { let pages = Vec::<markdown!("**注意**です。")>::new(); }"#,
            r#"fn f() { let page = load() as markdown!("**注意**です。"); }"#,
            r#"fn f(page: &str) -> u8 { match page { markdown!("**注意**です。") => 1, _ => 2 } }"#,
            r#"fn f(page: &str) { let markdown!("**注意**です。") = page; }"#,
            r#"fn f(pages: &[&str]) { for markdown!("**注意**です。") in pages {} }"#,
            r#"markdown!("**注意**です。");"#,
            r#"mod docs { markdown!("**注意**です。"); }"#,
            r#"impl Page { markdown!("**注意**です。"); }"#,
            r#"#[doc = markdown!("**注意**です。")] fn f() {}"#,
            r#"enum Kind { A = markdown!("**注意**です。") }"#,
            // クロージャーの戻り値の型
            r#"fn f() { let build = || -> markdown!("**注意**です。") { todo!() }; }"#,
            // 配列の型の長さと、`let` をつないだ条件にじかに書いたマクロは、挙げていない組み合わせ
            r#"fn f() { let a: [u8; markdown!("**注意**です。")] = load(); }"#,
            r#"fn f(y: Option<u8>) { if markdown!("**注意**です。") && let Some(x) = y {} }"#,
            // 確かめたマクロの引数の中でも、型・パターンの場所のマクロは読まない (外側を読み直して
            // から、中のマクロの場所を確かめる)
            r#"fn f(page: &str) { assert!(match page { markdown!("**注意**です。") => true, _ => false }); }"#,
            r#"fn f() { dbg!(|| -> markdown!("**注意**です。") { todo!() }); }"#,
            r#"fn f() { dbg!({ let page: markdown!("**注意**です。") = load(); }); }"#,
            // 型の場所の `vec!` を配列の型に書き換えると、長さの中の呼び出しが式に見える
            r#"fn f() { dbg!({ let _: std::vec![(); { render_markdown("**注意**です。"); 1 }] = [()]; }); }"#,
            r#"fn f() { dbg!({ let _: vec![(); { render_markdown("**注意**です。"); 1 }] = [()]; }); }"#,
            r#"fn f() { assert!({ let _ = load() as vec![(); { render_markdown("**注意**です。"); 1 }]; true }); }"#,
            // 項目・属性の場所の確かめたマクロは、読み直さない
            r#"assert!(render_markdown("**注意**です。").is_empty());"#,
            r#"mod docs { assert!(render_markdown("**注意**です。").is_empty()); }"#,
            r#"#[doc = assert!(render_markdown("**注意**です。"))] fn f() {}"#,
            r#"#![doc = assert!(render_markdown("**注意**です。"))]"#,
            // 属性の値は、呼び出しの形に見えても、実行時に評価する式ではない
            r#"#[doc = wrap(render_markdown("**注意**です。"))] fn f() {}"#,
            r#"#[doc = wrap(assert!(render_markdown("**注意**です。")))] fn f() {}"#,
            r#"#![doc = wrap(render_markdown("**注意**です。"))]"#,
        ],
    );
}

#[test]
fn macro_names_and_depth_are_checked_on_the_original_source() {
    use CodeLanguage::Rust;
    assert_unread(
        Rust,
        &[
            r#"fn f() { let label = Markdown::new!("**注意**"); }"#,
            r#"fn f() { let label = docs::Markdown::from!("**注意**"); }"#,
            r#"fn f() { markdown!("**注意**", "**別の引数**"); }"#,
        ],
    );
    assert_markdown(
        Rust,
        &[r#"fn f(mut md: &str) { let _ = vec![md = "**注意**"]; }"#],
    );
    // 上限に達した箇所の前後にある浅いマクロは引き続き読む。
    let nested = |depth| {
        format!(
            "{}markdown!(\"**深い**\"){};",
            "dbg!(".repeat(depth),
            ")".repeat(depth)
        )
    };
    let source = format!(
        "fn f() {{ {} {} markdown!(\"**浅い**\"); {} }}",
        nested(EXPAND_ROUNDS),
        nested(EXPAND_ROUNDS - 1),
        nested(EXPAND_ROUNDS),
    );
    assert_eq!(resolved(&source, Rust), ["**深い**", "**浅い**"]);
}

#[test]
fn mismatched_siblings_and_invalid_case_values_affect_only_their_statement_or_arm() {
    use CodeLanguage::*;
    for lang in [JavaScript, Tsx] {
        for value in ["**注意**", r#"{"**注意**"}"#] {
            for siblings in [
                format!("<b></i><Markdown>{value}</Markdown>"),
                format!("<Markdown>{value}</Markdown><b></i>"),
            ] {
                let source = format!(
                    "const bad = <div>{siblings}</div>;\nconst ok = <docs . Markdown>**別の文**</docs.Markdown>;"
                );
                assert_eq!(resolved(&source, lang), ["**別の文**"], "{source}");
            }
        }
        assert_unread(lang, &[r#"const x = <a.Markdown>**注意**</b.Markdown>;"#]);
    }
    for lang in [JavaScript, TypeScript, Tsx] {
        let source = r#"switch (n) {
            case (1 +): const md = "**注意**"; break;
            case 2: const other_md = "**別の腕**"; break;
        }"#;
        assert_eq!(resolved(source, lang), ["**別の腕**"]);
    }
}

#[test]
fn python_names_and_physical_newlines_must_have_an_unambiguous_value() {
    use CodeLanguage::Python;
    assert_unread(
        Python,
        &[
            "ｃmd = '**注意**'",
            "page.ｃmd = '**注意**'",
            "page.ｃmd('**注意**')",
            "show(ｃmd='**注意**')",
            "md = '案内\r**注意**'",
            "md = '案内\\\\\r**注意**'",
            "md = r'案内\r**注意**'",
        ],
    );
    assert_markdown(
        Python,
        &[
            "out['案内_md'] = '**注意**'",
            "md = '''案内\r**注意**'''",
            "md = '案内\\\r**注意**'",
            "md = '案内\\\r\n**注意**'",
        ],
    );
}

#[test]
fn nested_macros_are_expanded_one_level_at_a_time() {
    // 確かめたマクロの入れ子は、外側から 1 段ずつ読み直す。読み直すのは `EXPAND_ROUNDS` 段までで、
    // それより内側のマクロは字句の並びのまま残す (中の値は読まない)
    let nested = |depth: usize| {
        format!(
            "fn f() {{ {}render_markdown(\"**注意**です。\"){}; }}",
            "dbg!(".repeat(depth),
            ")".repeat(depth)
        )
    };
    for depth in 1..=EXPAND_ROUNDS {
        assert_eq!(
            resolved(&nested(depth), CodeLanguage::Rust),
            ["**注意**"],
            "{depth} 段"
        );
    }
    assert!(resolved(&nested(EXPAND_ROUNDS + 1), CodeLanguage::Rust).is_empty());
    // 種類の違うマクロが重なっていても、1 段ずつ読み直す
    assert_markdown(
        CodeLanguage::Rust,
        &[
            r#"fn f() { assert_eq!(format!("{:?}", vec![dbg!(render_markdown("**注意**です。"))]), x); }"#,
            r#"fn f() { dbg!(vec![render_markdown(concat!("案内は", concat!("**注意**", "です。")))].len()); }"#,
        ],
    );
}

#[test]
fn rust_strings_without_a_markdown_name() {
    assert_unread(
        CodeLanguage::Rust,
        &[
            r#"fn f() { let label = "**注意**です。"; }"#,
            r#"fn f() { println!("**注意**です。"); }"#,
            r#"fn f() { alert("**注意**です。"); }"#,
            // 囲む関数の名前と、変数に入れた値の行き先は見ない
            r#"fn markdown_fixture() { alert("**注意**です。"); }"#,
            r#"fn f() { let src = "**注意**です。"; render_markdown(src); }"#,
            // 受け手やモジュールにだけ語がある呼び出しは、最後の名前で見る
            r#"fn f(md: &mut String) { md.push_str("**注意**です。"); }"#,
            r#"fn f() { let html = markdown::to_html("**注意**です。"); }"#,
            r#"fn f() { let doc = markdown::Parser::new("**注意**です。"); }"#,
            // 小文字で始まる名前は、モジュールかもしれないので、型の名前として読まない
            r#"fn f() { markdown::new("**注意**です。"); }"#,
            r#"fn f() { let doc = docs::markdown::from("**注意**です。"); }"#,
            r#"fn f() { assert!(markdown::new("**注意**です。").is_ok()); }"#,
            r#"fn f() { let doc = markdown::<Wide>::new("**注意**です。"); }"#,
            // `new`・`from` の前に書いた名前だけを、型の名前として読む (さらに前は、モジュール)
            r#"fn f() { let doc = markdown::new::from("**注意**です。"); }"#,
            r#"fn f() { let doc = markdown::from::new("**注意**です。"); }"#,
            r#"fn f() { let doc = markdown::Parser::<Wide>::from("**注意**です。"); }"#,
            r#"fn f() { toast /* Markdown でも使う */ .warn("**注意**です。"); }"#,
            r#"fn f() -> Result<(), MarkdownError> { Err::<(), MarkdownError>("**注意**です。".to_string()) }"#,
            r#"fn f() { toast::<fn() -> MarkdownError>("**注意**です。"); }"#,
            r#"fn f() { assert!(toast::<fn() -> MarkdownError>("**注意**です。")); }"#,
            // フィールドの名前が当たらない構造体は、型の名前では読まない
            r#"fn f() { let page = Markdown { body: "**注意**です。" }; }"#,
            // 分解パターンは、どの値がどの名前に入るかを対応させない
            r#"fn f() { let (md, n) = ("**注意**です。", 1); }"#,
            r#"fn f() { for (md, n) in [("**注意**です。", 1)] { run(md, n); } }"#,
            r#"fn f() { let MarkdownCard { title } = card("**注意**です。"); }"#,
            // 制御構文とブロックの値は追わない
            r#"fn f(on: bool) { let md = if on { "**注意**です。" } else { "" }; }"#,
            // マクロの中の期待値と、波括弧の中
            r#"fn f() { let md = json!({ "body": "**注意**です。" }); }"#,
            // マクロの中の添字と構造体の式は、呼び出しではない
            r#"fn f(md: &Seen) { assert!(md["**注意**です。"]); }"#,
            r#"fn f() { assert!(Markdown { "**注意**です。" }); }"#,
            r#"fn f() { assert_eq!(found, ["**注意**です。"]); }"#,
            r#"fn f() { let md = 1; assert_eq!(matched(md), ["**注意**です。"]); }"#,
            // 字句を文字列にするだけのマクロと、引数の読み方を確かめていないマクロの中は、
            // 呼び出しとして読まない
            r#"fn f() { let label = stringify!(render_markdown("**注意**です。")); }"#,
            r#"fn f() { assert!(stringify!(render_markdown("**注意**です。")).is_empty()); }"#,
            r#"fn f() { check!(render_markdown("**注意**です。")); }"#,
            r#"fn f() { assert!(check!(render_markdown("**注意**です。"))); }"#,
            r#"fn f() { let md = stringify!(concat!("案内は", "**注意**です。")); }"#,
            r#"fn f() { assert!(matches!(found, Markdown("**注意**です。"))); }"#,
            // マクロの中のパターンは、呼び出しではない
            r#"fn f(v: Markdown) { assert!(match v { Markdown("**注意**です。") => true, _ => false }); }"#,
            r#"fn f(v: Option<Markdown>) { assert!(match v { Some(Markdown("**注意**です。")) => true, _ => false }); }"#,
            r#"fn f(v: Markdown) { assert!(if let Markdown("**注意**です。") = v { true } else { false }); }"#,
            r#"fn f(v: Vec<Markdown>) { dbg!(for Markdown("**注意**です。") in v {}); }"#,
            r#"fn f(v: Vec<Markdown>) { assert!(v.iter().all(|Markdown("**注意**です。")| true)); }"#,
            // 修飾した名前のマクロは、確かめたクレートのものだけを読み直す (同じ名前でも別の定義)
            r#"fn f() { tokens::assert!(render_markdown("**注意**です。")); }"#,
            r#"fn f() { std::assert!(tokens::assert!(render_markdown("**注意**です。"))); }"#,
            r#"fn f() { crate::assert!(render_markdown("**注意**です。")); }"#,
            r#"fn f() { ::std::assert!(render_markdown("**注意**です。")); }"#,
            r#"fn f() { assert!(std::fmt::format!(render_markdown("**注意**です。"))); }"#,
            // `core`・`alloc` が公開していないマクロは、同じ名前でも別の定義
            r#"fn f() { alloc::assert!(render_markdown("**注意**です。").is_empty()); }"#,
            r#"fn f() { core::println!("{}", render_markdown("**注意**です。")); }"#,
            r#"fn f() { let pages = core::vec![render_markdown("**注意**です。")]; }"#,
            r#"fn f() { let s = core::format!("{}", render_markdown("**注意**です。")); }"#,
            // 型や予約語と同じ名前のマクロも、確かめていないマクロ
            r#"fn f() { assert!(u8!(render_markdown("**注意**です。"))); }"#,
            r#"fn f() { assert!(default!(render_markdown("**注意**です。"))); }"#,
            // 波括弧で書いたマクロは読み直さない
            r#"fn f() { assert! { render_markdown("**注意**です。").is_empty() } }"#,
            // 属性の引数と、マクロの定義の中
            r#"#[cfg_attr(test, doc = concat!("案内は", "**注意**です。"))] fn f() {}"#,
            r#"macro_rules! m { () => { assert!(render_markdown("**注意**です。").is_empty()) }; }"#,
            // `md` を含むだけの名前
            r#"fn f() { let cmd = "**注意**です。"; }"#,
            r#"fn f() { let md5 = "**注意**です。"; }"#,
            r#"fn f() { let metadata = "**注意**です。"; }"#,
        ],
    );
}

#[test]
fn rust_values_that_are_not_settled_by_the_source() {
    // 名前が当たっても、値の全体が字面から決まらない文字列は読まない
    assert_unread(
        CodeLanguage::Rust,
        &[
            // 書式の文字列 (穴がなくても、波括弧を書式として読む)
            r#"fn f() { let md = format!("{name}さんは**注意**してください。"); }"#,
            r#"fn f() { let md = format!("**注意**は{}件です。", n); }"#,
            r#"fn f() { let md = format!("**注意**です。"); }"#,
            // 変換の分からない呼び出しとマクロ
            r#"fn f() { let md = indoc!("**注意**です。"); }"#,
            r#"fn f() { let md = base.replace("注意です。", "**注意**です。"); }"#,
            r#"fn f() { let md = vec!["**注意**です。"].join("\n"); }"#,
            r#"fn f() -> Option<()> { let md = load("**注意**です。")?; Some(()) }"#,
            r#"fn f() { let md = "**注意**です。".trim(); }"#,
            r#"fn f(page: &mut Page) { page.markdown = "**注意**です。".into(); }"#,
            r#"fn f() { let html = render_markdown(&wrap("**注意**です。")); }"#,
            // 追記と、ほかの値とつなぐ式
            r#"fn f(mut md: String) { md += "**注意**です。"; }"#,
            r#"fn f() { let md = "前置きです。".to_owned() + "**注意**です。"; }"#,
            r#"fn f() { let md = concat!("朝は**注意**です。", env!("TAIL")); }"#,
            r#"fn f() { let md = concat!("朝は**注意**です。", 1); }"#,
            // 文字列に書けないエスケープ (`\x` は `7F` まで、`\u{…}` は 6 桁まで。文法は読む)
            r#"const MD: &str = "\xFF**注意**です。";"#,
            r#"const MD: &str = "\x80**注意**です。";"#,
            r#"const MD: &str = "\u{0000041}**注意**です。";"#,
            r#"fn f() { let md = concat!("案内は\xFF", "**注意**です。"); }"#,
            // バイト列は文字列の値にならない (空でも同じ)
            r#"fn f() { let md = b"**注意**です。"; }"#,
            r#"fn f() { let md = concat!("朝は**注意**です。", b""); }"#,
            // 配列の中 (繰り返しの束縛先に入るものを除く)
            r#"fn f() { let md = ["**注意**です。", "次の項目です。"]; }"#,
            r#"fn f() { for md in &["**注意**です。"] { run(md); } }"#,
            // 引数が 2 つ以上ある呼び出しは、ほかの引数とのつながり方が分からない
            r#"fn f() { let html = render_markdown("**注意**です。", &options); }"#,
            r#"fn f() { assert!(measure_md(&Density::new(), "**注意**です。").is_empty()); }"#,
            r#"fn f() { let html = markdown!("**注意**です。", wide); }"#,
            r#"fn f() { assert!(markdown!("**注意**です。", wide).is_empty()); }"#,
            r#"fn f() { println!("{}{}", render_markdown("**注意**です。", &options), 1); }"#,
            // マクロの中の、書式の文字列と配列
            r#"fn f() { let md = format!("{}", "**注意**です。"); }"#,
            r#"fn f() { let md = vec!["**注意**です。", "次の項目です。"]; }"#,
            r#"fn f() { let md = vec!("**注意**です。", "次の項目です。"); }"#,
            // 書式の名前付きの引数は、書式の穴に入る値 (前後の文字列とつながる)
            r#"fn f() { println!("{md}", md = "**注意**です。"); }"#,
            r#"fn f() { let s = format!("`{markdown}`", markdown = "**注意**です。"); }"#,
            r#"fn f(ok: bool) { assert!(ok, "{md}", md = "**注意**です。"); }"#,
            r#"fn f(md: &str) { dbg!(md = "**注意**です。"); }"#,
            // 波括弧の `concat!` と、リテラルでない字句のある `concat!` は読み直さない
            r#"fn f() { let md = concat! {"案内は", "**注意**です。"}; }"#,
            r#"fn f() { let md = concat!(("案内は"), "**注意**です。"); }"#,
            r#"fn f() { let md = concat!(render_markdown("**注意**です。")); }"#,
            r#"fn f() { assert!(concat!(render_markdown("**注意**です。")).is_empty()); }"#,
            r#"fn f() { let md = concat!("案内は" + "**注意**です。"); }"#,
            r#"fn f() { let md = concat!(crate::lead!(), "**注意**です。"); }"#,
            // `concat!` の引数のマクロは、つないだ値の一部になる。名前が当たっても、1 つの値を
            // 受け取る呼び出しとして読まない
            r#"const LABEL: &str = concat!("案内は", markdown!("**注意**"), "です。");"#,
            r#"fn f() { let label = concat!("案内は", markdown!("**注意**です。")); }"#,
            r#"fn f() { dbg!(concat!("案内は", markdown!("**注意**"), "です。")); }"#,
            r#"fn f() { let label = concat!("案内は", concat!(markdown!("**注意**"), "です。")); }"#,
            r#"fn f() { let md = concat!("案内は", stringify!(x), "**注意**です。"); }"#,
            // 項が、リテラル 1 つでも、`concat!` の呼び出し 1 つでもない
            r#"fn f() { let n = concat!(1 - markdown!("**注意**です。")); }"#,
            r#"fn f() { let md = concat!("案内は" "**注意**です。"); }"#,
            r#"fn f() { let md = concat!("案内は",, "**注意**です。"); }"#,
            r#"fn f() { let md = concat!(, "**注意**です。"); }"#,
            r#"fn f() { let md = concat!(-"**注意**です。"); }"#,
            r#"fn f() { let md = concat!("案内は", tokens::concat!("**注意**", "です。")); }"#,
        ],
    );
}

#[test]
fn rust_concat_is_read_as_one_value() {
    // `concat!` は、つないだ全体を 1 回だけ読む
    assert_markdown(
        CodeLanguage::Rust,
        &[
            "fn f() { let md = concat!(\"# 紹介\\n\\n\", \"朝は**注意**して歩きます。\"); }",
            r#"fn f() { let md = concat!("案内は", "**注意**", "です。"); }"#,
            r#"fn f() { let md = concat!("案内は", "", "**注意**です。", "Thanks."); }"#,
            r#"fn f() { let md = concat!("案内は", concat!("**注意**", "です。")); }"#,
            r#"fn f() { let md = std::concat!("案内は", "**注意**です。"); }"#,
            r#"fn f() { let md = core::concat!("案内は", std::concat!("**注意**", "です。")); }"#,
            r#"fn f() { let md = concat !("案内は", /* 補足! */ "**注意**です。",); }"#,
            // 引数を囲む括弧は、丸括弧でも角括弧でも同じ
            r#"fn f() { let md = concat!["案内は", "**注意**です。"]; }"#,
            r#"fn f() { let md = concat!("案内は", concat!["**注意**", "です。"]); }"#,
            // 終わりのコンマと、空の `concat!()`
            r#"fn f() { let md = concat!("案内は", concat!(), "**注意**です。",); }"#,
            // 値を、変換やほかの呼び出しに渡す
            r#"fn f() { let md = concat!("案内は", "**注意**です。").to_string(); }"#,
            r#"fn f() { assert!(render_markdown(std::concat!("案内は", "**注意**です。")).is_empty()); }"#,
            r#"fn f() { let html = render_markdown(concat!("案内は", "**注意**です。")); }"#,
            r#"fn f() { assert_eq!(render_markdown(concat!("案内は", "**注意**です。")), x); }"#,
            r#"fn f() { for md in [concat!("案内は", "**注意**です。")] { run(md); } }"#,
        ],
    );
    // 開きと閉じが別のリテラルにある太字も、つないだ値では対になる
    let split = r#"fn f() { let md = concat!("朝は**注意", "して**歩きます。"); }"#;
    assert_eq!(
        marked(split, CodeLanguage::Rust),
        r#"fn f() { let md = concat!("朝は@@注意", "して@@歩きます。"); }"#
    );
}

#[test]
fn joined_values_decide_what_the_markers_mean() {
    // 断片ごとに読むと太字に見える記号も、つないだ値で太字にならなければ控えない
    for source in [
        // 4 個の連なりになる
        r#"fn f() { let md = concat!("案内は**", "**注意**", "です。"); }"#,
        // HTML のブロックの中
        "fn f() { let md = concat!(\"<div>\\n\", \"朝は**注意**です。\\n\", \"</div>\\n\"); }",
        // 括弧に接する記号の外側が、別のリテラルの字
        r#"fn f() { let md = concat!("案内は", "**「注意」**", "です。"); }"#,
    ] {
        assert!(resolved(source, CodeLanguage::Rust).is_empty(), "{source}");
    }
    // 前のリテラルの記号と対になる (Markdown の文書に `**前半**注意**です。` と書いたときと同じ)
    let earlier = r#"fn f() { let md = concat!("**前半", "**注意**です。"); }"#;
    assert_eq!(
        marked(earlier, CodeLanguage::Rust),
        r#"fn f() { let md = concat!("@@前半", "@@注意**です。"); }"#
    );
    // 外側の隣の字が値の中で決まれば、括弧に接する記号も太字になる
    for source in [
        r#"fn f() { let md = concat!("案内は", " **「注意」** ", "です。"); }"#,
        r#"fn f() { let md = concat!("案内は、", "**「注意」**", "。次の文です。"); }"#,
        r#"fn f() { let md = "**「注意」** を読みます。"; }"#,
        r#"fn f() { let md = "読むのは **「注意」**"; }"#,
        r#"fn f() { let md = String::from("**「注意」** を読みます。"); }"#,
        r#"fn f() { assert!(render_markdown("**「注意」** を読みます。").is_empty()); }"#,
    ] {
        assert_eq!(
            resolved(source, CodeLanguage::Rust),
            ["**「注意」**"],
            "{source}"
        );
    }
    for (lang, source) in [
        (
            CodeLanguage::TypeScript,
            r#"const md = "案内は" + "**「注意」**" + "です。";"#,
        ),
        (
            CodeLanguage::Python,
            "md = (\"案内は\" \"**「注意」** を読みます。\")\n",
        ),
        (
            CodeLanguage::Tsx,
            "const a = <Markdown>案内は**「注意」**です。</Markdown>;",
        ),
    ] {
        assert!(resolved(source, lang).is_empty(), "{source}");
    }
}

#[test]
fn indentation_is_part_of_the_value() {
    // 字下げは値の一部として読む (外して読むと、値にないフェンスができる)。段落に続く行の
    // `~~~` は、4 字の字下げがあるのでフェンスにならない
    let fence = "fn f() {\n    let md = \"  本文です。\n    ~~~\n    予定は**「注意」**です。\n    ~~~\n\";\n}\n";
    assert!(resolved(fence, CodeLanguage::Rust).is_empty());
    // 4 字以上の字下げで始まる行は字下げコード。記号は文字のまま見せるもの
    let code =
        "fn f() {\n    let md = \"\n        # 見出し\n\n        **注意**です。\n    \";\n}\n";
    assert_eq!(resolved(code, CodeLanguage::Rust), ["**注意**"]);
    let python = "def f():\n    md = \"\"\"\n  # 見出し\n\n  朝は**注意**です。\n\"\"\"\n";
    assert_eq!(resolved(python, CodeLanguage::Python), ["**注意**"]);
}

#[test]
fn javascript_bindings_and_callees() {
    for lang in [
        CodeLanguage::JavaScript,
        CodeLanguage::TypeScript,
        CodeLanguage::Tsx,
    ] {
        assert_markdown(
            lang,
            &[
                r#"const md = "**注意**です。";"#,
                "const markdown = `**注意**です。`;",
                r#"let bodyMd; bodyMd = "**注意**です。";"#,
                r#"out.md = "**注意**です。";"#,
                r#"this.#md = "**注意**です。";"#,
                r#"pages[i].markdown = "**注意**です。";"#,
                r#"out["markdown"] = "**注意**です。";"#,
                r#"const doc = { markdown: "**注意**です。", title: "題名" };"#,
                r#"const doc = { "body_md": "**注意**です。" };"#,
                r#"const md = ("**注意**です。");"#,
                r#"const md = "前置きです。" + "**注意**です。";"#,
                r#"const md = "前置きです。" + ("**注意**" + "です。");"#,
                r#"for (const md of ["**注意**です。", "次の項目です。"]) { use(md); }"#,
                r#"class Page { markdown = "**注意**です。"; }"#,
                r#"class Page { static md = "**注意**です。"; }"#,
                r#"function render(md = "**注意**です。") {}"#,
                r#"const html = renderMarkdown("**注意**です。");"#,
                r#"const html = marked.parseMarkdown("**注意**です。");"#,
                r#"const view = new MarkdownView("**注意**です。");"#,
                "const html = md`**注意**です。`;",
                // 呼び出しに渡すテンプレートは、エスケープを復号した値を読む
                "const html = renderMarkdown(`案内は\\x20**注意**です。`);",
                // 意味の決まっていない字のエスケープは、その字そのもの
                r#"const md = "案内は\-**注意**です。";"#,
                // 行の終わりの前のバックスラッシュは行継続 (LF・CR・U+2028・U+2029)
                "const md = \"案内は\\\n**注意**です。\";",
                "const md = \"案内は\\\r**注意**です。\";",
                "const md = \"案内は\\\u{2028}**注意**です。\";",
                "const markdown = `案内は\\\u{2029}**注意**です。`;",
                // 数字の続かない `\0` は NUL (厳格モードでも書ける)
                r#"const md = "**注意**です。\0";"#,
            ],
        );
        assert_unread(
            lang,
            &[
                r#"const label = "**注意**です。";"#,
                r#"console.log("**注意**です。");"#,
                r#"const [md] = ["**注意**です。"];"#,
                r#"function markdownFixture() { alert("**注意**です。"); }"#,
                r#"const src = "**注意**です。"; renderMarkdown(src);"#,
                r#"const md = on ? "**注意**です。" : "";"#,
                r#"const cmd = "**注意**です。";"#,
                // 添字の後ろのフィールドと、式で決まる添字は、その名前で見る
                r#"md[i].title = "**注意**です。";"#,
                r#"md[i] = "**注意**です。";"#,
                r#"out["markdown"]["title"] = "**注意**です。";"#,
                r#"out["title" + markdownSuffix] = "**注意**です。";"#,
                // 受け手にだけ語がある呼び出し
                r#"const html = md.render("**注意**です。");"#,
                r#"toast /* Markdown のプレビューでも使う */ .warn("**注意**です。");"#,
                // 補間と、文字列のリテラルでない項
                "const markdown = `**注意**は${count}件です。`;",
                r#"const md = head + "**注意**です。";"#,
                "const md = \"前置きです。\" + `**注意**は${count}件です。`;",
                // 追記・変換の分からない呼び出し・オブジェクトと配列の中
                r#"out.md += "**注意**です。";"#,
                r#"const md = "**注意**です。".trim();"#,
                "const md = dedent`**注意**です。`;",
                r#"const html = renderMarkdown(dedent("**注意**です。"));"#,
                r#"async function f() { const md = await load("**注意**です。"); }"#,
                r#"const markdown = { ja: "**注意**です。", en: "Note." };"#,
                r#"const md = ["**注意**です。", "次の項目です。"].join("\n");"#,
                // `for…in` が取り出すのは添字
                r#"for (const md in ["**注意**です。"]) { use(md); }"#,
                // 引数が 2 つ以上ある呼び出し
                r#"const html = renderMarkdown("**注意**です。", options);"#,
                // エスケープのあるタグ付きテンプレートは、タグが復号する前の字面も受け取れる
                "const html = md`案内は\\x20**注意**です。`;",
                // コンマでつないだ添字は、最後の式の値がキーになる
                r#"out["markdown", key] = "**注意**です。";"#,
                // エスケープを含むキーは、字面と値が同じとは限らないので、名前として読まない
                r#"out["not\md"] = "**注意**です。";"#,
                r#"out["m\x64"] = "**注意**です。";"#,
                r#"const doc = { "not\md": "**注意**です。" };"#,
                // Unicode エスケープで書いた名前 (`\u0063md` は `cmd`) も、字面では読まない
                r#"const \u0063md = "**注意**です。";"#,
                r#"out.\u0063md = "**注意**です。";"#,
                r#"const html = \u0063md("**注意**です。");"#,
                r#"const html = lib.\u0063md("**注意**です。");"#,
                // 古い 8 進のエスケープと `\8`・`\9` は、厳格モードでは構文の誤りになる。ファイルが
                // 厳格モードかは文字列から分からないので、値として読まない
                r#"const md = "前置きです。\012\012**注意**です。";"#,
                r#"export const md = "\8**注意**です。";"#,
                r#"const md = "前置きです。\1**注意**です。";"#,
                r#"const md = "前置きです。\00**注意**です。";"#,
                r#"const md = "前置きです。" + "\012**注意**です。";"#,
                // テンプレートには、古い 8 進のエスケープも `\8`・`\9` もない (構文の誤りで、値が
                // 決まらない)
                "const md = `前置きです。\\012\\012**注意**です。`;",
                "const md = `前置きです。\\08**注意**です。`;",
                "const md = `前置きです。\\1**注意**です。`;",
                "const md = `前置きです。\\8**注意**です。`;",
                "const md = \"前置きです。\" + `\\012**注意**です。`;",
            ],
        );
        // 数字の続かない `\0` は、テンプレートでも NUL になる
        assert_markdown(lang, &["const md = `**注意**です。\\0`;"]);
    }
}

#[test]
fn typescript_type_assertions() {
    for lang in [CodeLanguage::TypeScript, CodeLanguage::Tsx] {
        assert_markdown(
            lang,
            &[
                r#"const md: string = "**注意**です。";"#,
                r#"const md = "**注意**です。" as const;"#,
                r#"const md = "**注意**です。" satisfies string;"#,
                r#"const md = ("**注意**" + "です。") as string;"#,
                r#"function render(md: string = "**注意**です。") {}"#,
                r#"class Page { private readonly markdown: string = "**注意**です。"; }"#,
            ],
        );
        assert_unread(
            lang,
            &[
                r#"const md = pick("**注意**です。")!;"#,
                r#"const md = ("**注意**" as string) + "です。";"#,
            ],
        );
    }
}

#[test]
fn jsx_elements_named_markdown() {
    for lang in [CodeLanguage::Tsx, CodeLanguage::JavaScript] {
        assert_markdown(
            lang,
            &[
                // 本文が、式で書いた文字列 1 つ
                r#"const a = <Markdown>{"**注意**です。"}</Markdown>;"#,
                "const a = <ReactMarkdown>{`**注意**です。`}</ReactMarkdown>;",
                "const a = <Markdown>\n  {`**注意**です。`}\n</Markdown>;",
                r#"const a = <Markdown>{"案内は" + "**注意**です。"}</Markdown>;"#,
                // 本文が、じかに書いた文字列 1 つ
                "const a = <Markdown>案内は**注意**です。</Markdown>;",
                "const a = <ReactMarkdown>\n  案内は**注意**です。\n</ReactMarkdown>;",
                "const a = <docs.Markdown>案内は**注意**です。</docs.Markdown>;",
                // 修飾した名前は、小文字で始まってもコンポーネントになる
                "const a = <docs.markdown>案内は**注意**です。</docs.markdown>;",
                // コメントだけの式は、本文に数えない
                "const a = <Markdown>{/* 補足 */}案内は**注意**です。</Markdown>;",
                r#"const a = <Markdown>{/* 補足 */}{"**注意**です。"}</Markdown>;"#,
            ],
        );
        assert_unread(
            lang,
            &[
                r#"const a = <p>{"**注意**です。"}</p>;"#,
                "const a = <Card>案内は**注意**です。</Card>;",
                // 小文字で始まる単純な名前と、ハイフンを含む名前は、HTML の要素としてそのまま出る
                "const a = <markdown>案内は**注意**です。</markdown>;",
                r#"const a = <markdown>{"**注意**です。"}</markdown>;"#,
                "const a = <my-markdown>案内は**注意**です。</my-markdown>;",
                // 修飾した名前は、最後の部分で見る
                "const a = <Markdown.Toolbar>案内は**注意**です。</Markdown.Toolbar>;",
                // 表示属性は Markdown として描画されない (式で書いても、文字列で書いても)
                r#"const a = <Markdown title={"**注意**です。"}>本文です。</Markdown>;"#,
                r#"const a = <Markdown title={"**注意**です。"} />;"#,
                r#"const a = <Markdown title="**注意**です。" />;"#,
                r#"const a = <Card title={"**注意**です。"} />;"#,
                // 入れ子の要素の中は、外側の要素の Markdown として読まない
                "const a = <Markdown><p>案内は**注意**です。</p></Markdown>;",
                "const a = <Markdown><span>案内は**注意**です。</span></Markdown>;",
                r#"const a = <Markdown><p>{"**注意**です。"}</p></Markdown>;"#,
                r#"const a = <MarkdownProvider><Card>{"**注意**です。"}</Card></MarkdownProvider>;"#,
                // 子が 2 つ以上ある本文は、1 つの文字列の値にならない
                "const a = <Markdown>案内は<b>とくに</b>**注意**です。</Markdown>;",
                "const a = <Markdown>{name}**注意**です。</Markdown>;",
                r#"const a = <Markdown>{name}{"**注意**です。"}</Markdown>;"#,
                r#"const a = <Markdown>{"前置きです。"}{"**注意**です。"}</Markdown>;"#,
                r#"const a = <Markdown>{" "}{"**注意**です。"}</Markdown>;"#,
                // 実体参照は別の子になる
                "const a = <Markdown>案内は**注意**です。&amp;補足</Markdown>;",
                // 全角空白だけの行は、JSX が本文に残す
                "const a = <Markdown>\n  {`**注意**です。`}\n\u{3000}\n</Markdown>;",
                "const a = <Markdown>\n\u{3000}\n{\"**注意**です。\"}</Markdown>;",
                "const a = <Markdown>{\"**注意**です。\"}\r\n\u{a0}\r\n</Markdown>;",
                "const a = <Markdown> {\"**注意**です。\"}</Markdown>;",
                // 開きタグと閉じタグの名前が違う要素 (文法は、名前の対応を確かめない)
                "const a = <Markdown>案内は**注意**です。</div>;",
                r#"const a = <Markdown>{"**注意**です。"}</div>;"#,
                "const a = <Markdown>案内は**注意**です。</docs.Markdown>;",
                "const a = <Markdown>案内は**注意**です。</>;",
                // 囲む要素のタグの名前が違うときも読まない (どこまでが本文か、決まらない)
                "const a = <div><Markdown>案内は**注意**です。</Markdown></span>;",
                r#"const a = <div><Markdown>{"**注意**です。"}</Markdown></span>;"#,
                "const a = <Card><div><Markdown>案内は**注意**です。</Markdown></div></Panel>;",
                r#"const a = <div>{show(<Markdown>{"**注意**です。"}</Markdown>)}</span>;"#,
                r#"const a = <div>{items.map(() => { const md = "**注意**です。"; return md; })}</span>;"#,
            ],
        );
        // 名前の合う要素と、名前のないフラグメントに囲まれた要素は読む
        assert_markdown(
            lang,
            &[
                "const a = <div><Markdown>案内は**注意**です。</Markdown></div>;",
                r#"const a = <><Markdown>{"**注意**です。"}</Markdown></>;"#,
                "const a = <docs.Card><Markdown>案内は**注意**です。</Markdown></docs.Card>;",
            ],
        );
    }
    // じかに書いた文字列と、式で書いた文字列で、端の読み方は同じ
    for source in [
        "const a = <Markdown>**「注意」** を読みます。</Markdown>;",
        r#"const a = <Markdown>{"**「注意」** を読みます。"}</Markdown>;"#,
    ] {
        assert_eq!(
            resolved(source, CodeLanguage::Tsx),
            ["**「注意」**"],
            "{source}"
        );
    }
}

#[test]
fn python_bindings_and_callees() {
    assert_markdown(
        CodeLanguage::Python,
        &[
            "md = \"**注意**です。\"\n",
            "md = \"\"\"**注意**です。\"\"\"\n",
            "md = r\"**注意**です。\"\n",
            "README_MD: str = \"**注意**です。\"\n",
            "self.markdown = \"**注意**です。\"\n",
            "pages[i].markdown = \"**注意**です。\"\n",
            "out[\"markdown\"] = \"**注意**です。\"\n",
            "md = (\"**注意**です。\" \"次の文です。\")\n",
            "md = (\n    \"案内は\"  # 前置き\n    \"**注意**です。\"\n)\n",
            "md = \"前置きです。\" + \"**注意**です。\"\n",
            "doc = {\"markdown\": \"**注意**です。\"}\n",
            "for md in [\"**注意**です。\", \"次の項目です。\"]:\n    use(md)\n",
            "for md in (\"**注意**です。\", \"次の項目です。\"):\n    use(md)\n",
            "def render(md=\"**注意**です。\"):\n    pass\n",
            "def render(md: str = \"**注意**です。\"):\n    pass\n",
            "html = render_markdown(\"**注意**です。\")\n",
            "st.markdown(\"**注意**です。\")\n",
            "show(markdown=\"**注意**です。\")\n",
            // 名前付きの引数 1 つだけの呼び出しは、呼び出し先の名前でも見る
            "st.markdown(body=\"**注意**です。\")\n",
            // 名前付きの引数は、ほかに引数があっても、引数の名前で見る
            "show(markdown=\"**注意**です。\", wide=True)\n",
        ],
    );
    assert_unread(
        CodeLanguage::Python,
        &[
            "label = \"**注意**です。\"\n",
            "print(\"**注意**です。\")\n",
            "a, md = 1, \"**注意**です。\"\n",
            "def markdown_fixture():\n    alert(\"**注意**です。\")\n",
            "src = \"**注意**です。\"\nrender_markdown(src)\n",
            "md = \"**注意**です。\" if on else \"\"\n",
            "show(title=\"**注意**です。\")\n",
            "md[i].title = \"**注意**です。\"\n",
            // コンマで区切った添字は、組がキーになる
            "out[\"markdown\", key] = \"**注意**です。\"\n",
            "out[\"markdown\",] = \"**注意**です。\"\n",
            // バイト列のキーと、接頭辞やエスケープのあるキーは、名前として読まない
            "out[b\"markdown\"] = \"**注意**です。\"\n",
            "out[r\"markdown\"] = \"**注意**です。\"\n",
            "out[\"not\\md\"] = \"**注意**です。\"\n",
            "doc = {b\"markdown\": \"**注意**です。\"}\n",
            "toast.warn(  # markdown でも使う\n    \"**注意**です。\")\n",
            // 書式の文字列 (穴がなくても、波括弧を書式として読む) とバイト列
            "md = f\"**注意**は{count}件です。\"\n",
            "md = f\"**注意**です。\"\n",
            "md = (\"案内は\" f\"{name}\" \"**注意**です。\")\n",
            "md = \"**注意**は%d件です。\" % count\n",
            "md = b\"**注意**です。\"\n",
            "md = \"**注意**です。\" + b\"\"\n",
            // 追記・変換の分からない呼び出し・組と辞書の中
            "md += \"**注意**です。\"\n",
            "md = head + \"**注意**です。\"\n",
            "md = \"**注意**です。\".strip()\n",
            "md = textwrap.dedent(\"**注意**です。\")\n",
            "md = \"\\n\".join([\"**注意**です。\", \"次の項目です。\"])\n",
            "md = (\"**注意**です。\", \"次の項目です。\")\n",
            "markdown = {\"ja\": \"**注意**です。\", \"en\": \"Note.\"}\n",
            // 引数が 2 つ以上ある呼び出し
            "st.markdown(\"**注意**です。\", unsafe_allow_html=True)\n",
            "st.markdown(body=\"**注意**です。\", help=\"補足\")\n",
        ],
    );
}

#[test]
fn other_languages_are_never_markdown() {
    // 束縛と呼び出しの構文を確かめていない言語では、名前が当たっても控えない
    let samples = [
        (
            CodeLanguage::Go,
            "package main\nfunc f() { md := \"**注意**です。\"; _ = md }\n",
        ),
        (
            CodeLanguage::Java,
            "class A { String md = \"**注意**です。\"; }\n",
        ),
        (CodeLanguage::Ruby, "md = \"**注意**です。\"\n"),
        (CodeLanguage::Php, "<?php $md = \"**注意**です。\";\n"),
        (CodeLanguage::Kotlin, "val md = \"**注意**です。\"\n"),
        (CodeLanguage::Swift, "let md = \"**注意**です。\"\n"),
        (
            CodeLanguage::CSharp,
            "class A { string md = \"**注意**です。\"; }\n",
        ),
        (CodeLanguage::C, "const char *md = \"**注意**です。\";\n"),
        (CodeLanguage::Cpp, "const char *md = \"**注意**です。\";\n"),
        (CodeLanguage::Lua, "local md = \"**注意**です。\"\n"),
        (CodeLanguage::Bash, "md=\"**注意**です。\"\n"),
        (CodeLanguage::Yaml, "md: \"**注意**です。\"\n"),
        (CodeLanguage::Toml, "md = \"**注意**です。\"\n"),
        (
            CodeLanguage::Html,
            "<markdown>案内は**注意**です。</markdown>\n",
        ),
    ];
    for (lang, source) in samples {
        assert!(resolved(source, lang).is_empty(), "{source}");
    }
}

#[test]
fn only_strong_emphasis_is_resolved() {
    let rust = |body: &str| format!("fn f() {{ let md = \"{body}\"; }}");
    // 括弧に接して太字にならない記号は控えない (前後の太字は控える)
    let source = rust("**前半**の予定は**「注意」**です。**後半**は未定です。");
    assert_eq!(
        resolved(&source, CodeLanguage::Rust),
        ["**前半**", "**後半**"]
    );
    // 下線の太字・3 個と 4 個の連なり・エスケープした記号・閉じのない記号は、`**` の対として控えない
    for body in [
        "__注意__です。",
        "***注意***です。",
        "****注意****です。",
        r"\\*\\*注意\\*\\*です。",
        "**注意です。",
        // HTML のブロックの中の記号は、太字でもコードでもない
        "<div>\\n朝は**注意**です。\\n</div>",
    ] {
        let source = rust(body);
        assert!(resolved(&source, CodeLanguage::Rust).is_empty(), "{source}");
    }
}

#[test]
fn stars_inside_code_are_resolved() {
    // インラインコードとコードブロックの中の記号は、文字のまま見せるために書いたもの
    let inline = "fn f() { let md = \"`**注意**`と書くと太字になります。\"; }";
    assert_eq!(resolved(inline, CodeLanguage::Rust), ["**注意**"]);
    let fenced = "fn f() { let md = \"書き方の例です。\\n\\n```\\n**注意**です。\\n```\\n\"; }";
    assert_eq!(resolved(fenced, CodeLanguage::Rust), ["**注意**"]);
    // フェンスの後ろの言語の指定は、コードの本文ではない
    let info = "fn f() { let md = \"例です。\\n\\n~~~ **注意**\\n本文です。\\n~~~\\n\"; }";
    assert!(resolved(info, CodeLanguage::Rust).is_empty());
    // 名前から Markdown と分からない文字列では、コードの中でも控えない
    let label = "fn f() { let label = \"`**注意**`と書くと太字になります。\"; }";
    assert!(resolved(label, CodeLanguage::Rust).is_empty());
}

#[test]
fn dollars_are_read_with_and_without_math() {
    let rust = |body: &str| format!("fn f() {{ let md = \"{body}\"; }}");
    // 数式を描く出力先では式の一部、描かない出力先では太字。どちらでも役目が決まる
    for body in [
        "式は $x**注意**y$ と書きます。",
        "通常$10、予定は**注意**です。特価$8です。",
    ] {
        let source = rust(body);
        assert_eq!(
            resolved(&source, CodeLanguage::Rust),
            ["**注意**"],
            "{source}"
        );
    }
    // 金額の `$` は数式の区切りにも読めるが、数式を描かない出力先では、括弧に接する記号が
    // 文字のまま残る
    let price = rust("通常$10、予定は**「注意」**です。特価$8です。");
    assert!(resolved(&price, CodeLanguage::Rust).is_empty());
    // 数式を描く出力先では、開きの記号が文字のまま残る (対のどちらも控えない)
    let across = rust("**甲$乙**丙$です。");
    assert!(resolved(&across, CodeLanguage::Rust).is_empty());
    // `$` の外の太字と、`$` を含む値のコードの中の記号は、読み方によらず控える
    let outside = rust("**前半**は$5、`**後半**`は$8です。");
    assert_eq!(
        marked(&outside, CodeLanguage::Rust),
        rust("@@前半@@は$5、`@@後半@@`は$8です。")
    );
}

#[test]
fn runs_are_counted_inside_each_literal() {
    // P23 は、リテラルごとの本文でちょうど 2 個の連なりを対にする。つないだ値では 3 個の連なりに
    // なる記号も、リテラルの中で 2 個なら控える
    let code = r#"fn f() { let md = concat!("`*", "**注意**", "*`と書きます。"); }"#;
    assert_eq!(
        marked(code, CodeLanguage::Rust),
        r#"fn f() { let md = concat!("`*", "@@注意@@", "*`と書きます。"); }"#
    );
    // 斜体の内側の太字 (`***注意***`) の、太字に使われる 2 個
    let nested = r#"fn f() { let md = concat!("*", "**注意**", "*です。"); }"#;
    assert_eq!(
        marked(nested, CodeLanguage::Rust),
        r#"fn f() { let md = concat!("*", "@@注意@@", "*です。"); }"#
    );
    // リテラルの中で 3 個以上の連なりは、P23 が対にしないので控えない
    let long = r#"fn f() { let md = "***注意***です。"; }"#;
    assert!(resolved(long, CodeLanguage::Rust).is_empty());
    // 斜体の内側の太字は、どちらの端も断片の 2 個の連なりに当たらない
    let across = r#"fn f() { let md = concat!("**", "*注意***です。"); }"#;
    assert!(resolved(across, CodeLanguage::Rust).is_empty());
}

#[test]
fn names_that_mean_markdown() {
    for name in [
        "md",
        "MD",
        "markdown",
        "Markdown",
        "MARKDOWN",
        "README_MD",
        "readmeMd",
        "MdDoc",
        "MDText",
        "HTMLToMD",
        "md2html",
        "md1",
        "body_markdown",
        "renderMarkdown",
        "markdownify",
        "MarkDown",
        "mark_down",
        "mdx",
        "#md",
        "\"markdown\"",
        "'body_md'",
    ] {
        assert!(names_markdown(name), "{name}");
    }
    for name in [
        "",
        "cmd",
        "cmdLine",
        "mdns",
        "amd64",
        "admin",
        "metadata",
        "md5",
        "md5sum",
        "MD5",
        "benchmark_download",
        "benchmarkDownload",
        "bookmark",
        "label",
    ] {
        assert!(!names_markdown(name), "{name}");
    }
}

#[test]
fn resolved_stars_keep_their_source_positions() {
    // 日本語・復号した改行・CRLF をまたいでも、控える記号は原文の同じ位置にある
    let escaped = "fn f() { let md = \"一行目です。\\n**注意**と**「括弧」**です。\\n\"; }";
    assert_eq!(
        marked(escaped, CodeLanguage::Rust),
        "fn f() { let md = \"一行目です。\\n@@注意@@と**「括弧」**です。\\n\"; }"
    );
    let crlf =
        "fn f() {\r\n    let md = \"\r\n  # 見出し\r\n\r\n  朝は**帽子**です。\r\n\";\r\n}\r\n";
    assert_eq!(
        marked(crlf, CodeLanguage::Rust),
        crlf.replace("**帽子**", "@@帽子@@")
    );
    // コードの中の記号は、対になっていなくても 1 つずつ控える
    let odd = "fn f() { let md = \"`**注意` と書きます。**残り**です。\"; }";
    assert_eq!(
        marked(odd, CodeLanguage::Rust),
        "fn f() { let md = \"`@@注意` と書きます。@@残り@@です。\"; }"
    );
    let python = "md = \"\"\"\n朝は**帽子**、夜は`**`を**「灯り」**にします。\n\"\"\"\n";
    assert_eq!(
        marked(python, CodeLanguage::Python),
        "md = \"\"\"\n朝は@@帽子@@、夜は`@@`を**「灯り」**にします。\n\"\"\"\n"
    );
    // つないだ値でも、記号はそれぞれのリテラルの中の位置に戻る
    let joined =
        "md = (\n    \"# 見出し\\n\\n\"\n    \"朝は**帽子**、\"\n    \"夜は**灯り**です。\"\n)\n";
    assert_eq!(
        marked(joined, CodeLanguage::Python),
        joined
            .replace("**帽子**", "@@帽子@@")
            .replace("**灯り**", "@@灯り@@")
    );
    // 太字の一端がリテラルをまたいだり、エスケープを含んだりしても、もう一端は太字に使われる。
    for source in [
        "fn f() { let md = \"朝は\\u{2a}*注意**です。\"; }",
        r#"fn f() { let md = concat!("朝は*", "*注意**です。"); }"#,
    ] {
        assert_eq!(
            marked(source, CodeLanguage::Rust),
            source.replace("注意**", "注意@@")
        );
    }
}

#[test]
fn matches_fragment_markers_to_roles_in_the_complete_value() {
    let source = r#"fn f() { let md = concat!("*", "*帽子**と**靴*", "*"); }"#;
    assert_eq!(
        marked(source, CodeLanguage::Rust),
        source.replace("**と**", "@@と@@")
    );
    let js = r#"const md = "`\***注意**\*`";"#;
    assert_eq!(
        marked(js, CodeLanguage::JavaScript),
        js.replace("**注意**", "@@注意@@")
    );
}

#[test]
fn each_value_is_read_once() {
    // つないだ式は、どのリテラルから来ても 1 回だけ読む
    let source =
        r#"fn f() { let md = concat!("朝は**帽子**、", "夜は**灯り**、", "昼は**日傘**です。"); }"#;
    let doc = parse(source, CodeLanguage::Rust);
    assert_eq!(doc.resolved_stars.len(), 6);
    assert!(
        doc.resolved_stars
            .windows(2)
            .all(|pair| pair[0].end <= pair[1].start)
    );
}

#[test]
fn operands_of_a_walked_expression_stop_early() {
    // つなぐ式は、先に来た項が値の全体を読む。丸括弧の中の項から来ても、たどり終えた式で打ち切る
    let source = r#"const md = ("**甲** ") + ("**乙** ") + ("**丙**");"#;
    let tree = crate::code::extract::tree(source, CodeLanguage::JavaScript).unwrap();
    let mut literals = Vec::new();
    let mut nodes = vec![tree.root_node()];
    while let Some(node) = nodes.pop() {
        if node.kind() == "string" {
            literals.push(node);
            continue;
        }
        let mut c = node.walk();
        let children: Vec<_> = node.named_children(&mut c).collect();
        nodes.extend(children.into_iter().rev());
    }
    assert_eq!(literals.len(), 3);
    let mut walked = HashSet::new();
    let root = value(source, CodeLanguage::JavaScript, literals[0], &mut walked).unwrap();
    assert_eq!(
        &source[root.byte_range()],
        r#"("**甲** ") + ("**乙** ") + ("**丙**")"#
    );
    // 1 つ目の項が、外側の `+` の式を 2 つともたどっている
    assert_eq!(walked.len(), 2);
    for later in &literals[1..] {
        assert!(value(source, CodeLanguage::JavaScript, *later, &mut walked).is_none());
    }
    assert_eq!(walked.len(), 2);
    assert_eq!(
        resolved(source, CodeLanguage::JavaScript),
        ["**甲**", "**乙**", "**丙**"]
    );
}

#[test]
fn line_endings_in_the_source_become_line_feeds() {
    // 原文の行の終わり (CRLF・単独の CR) は、値では LF になる。
    //
    // テンプレートの単独の CR は LF になり、次のリテラルの LF と合わせて空行になる。バッククォートは
    // 段落をまたいで対にならないので、括弧に接する記号は文字のまま残る
    let lone = "const md = `前置きの \\`\r` + \"\\n予定は**「注意」**です。`\";";
    assert!(resolved(lone, CodeLanguage::JavaScript).is_empty());
    // エスケープで書いた CR は値に残る。原文の CRLF の LF と合わせて、行の終わり 1 つになる。
    // インラインコードは行をまたぐので、記号はコードの中
    let escaped = "const md = `前置きの \\`\\r\r\n予定は**「注意」**です。\\``;";
    assert_eq!(
        resolved(escaped, CodeLanguage::JavaScript),
        ["**「注意」**"]
    );
    // Python の文字列も、原文の CRLF を LF として読む
    let python = "md = \"\"\"前置きの `\\r\r\n予定は**「注意」**です。`\"\"\"\r\n";
    assert_eq!(resolved(python, CodeLanguage::Python), ["**「注意」**"]);
    // Python は単独の CR も行の終わりとして読むので、その前のバックスラッシュは行継続になる
    let continued = "md = \"\"\"前置きです。\\\r**注意**です。\"\"\"\r";
    assert_eq!(resolved(continued, CodeLanguage::Python), ["**注意**"]);
    // Rust は、原文の CRLF を LF として読む。単独の CR は文字列に書けない (構文の誤りになるが、
    // 文法は読む) ので、値として読まない
    let crlf = "fn f() {\r\n    let md = \"# 見出し\r\n\r\n朝は**注意**です。\";\r\n}\r\n";
    assert_eq!(resolved(crlf, CodeLanguage::Rust), ["**注意**"]);
    for lone in [
        "fn f() { let md = \"前置きです。\r**注意**です。\"; }",
        "fn f() { let md = r\"前置きです。\r**注意**です。\"; }",
        "fn f() { let md = concat!(\"前置きです。\", \"**注意**です。\r\"); }",
    ] {
        assert!(resolved(lone, CodeLanguage::Rust).is_empty(), "{lone:?}");
    }
    // 行の終わりを直しても、控える記号は原文の同じ位置にある
    for (lang, source) in [
        (
            CodeLanguage::TypeScript,
            "const md = `\r\n# 見出し\r\n\r\n朝は**帽子**です。\r\n`;\r\n",
        ),
        (
            CodeLanguage::Python,
            "md = \"\"\"\r\n# 見出し\r\n\r\n朝は**帽子**です。\r\n\"\"\"\r\n",
        ),
        (
            CodeLanguage::JavaScript,
            "const md = `# 見出し\r\r朝は**帽子**です。\r`;\r",
        ),
    ] {
        assert_eq!(
            marked(source, lang),
            source.replace("**帽子**", "@@帽子@@"),
            "{source:?}"
        );
    }
}

#[test]
fn jsx_text_with_a_lone_carriage_return_is_not_read() {
    // JSX は、じかに書いた本文を行に分け、空白 1 つでつなぐ。行の頭の `~~~` はフェンスに
    // ならないので、括弧に接する記号は文字のまま残る
    for ending in ["\n", "\r\n"] {
        let joined = format!(
            "const a = <Markdown>前置きです。{ending}  案内は**注意**です。{ending}</Markdown>;"
        );
        assert_eq!(
            resolved(&joined, CodeLanguage::Tsx),
            ["**注意**"],
            "{joined:?}"
        );
        let fence = format!(
            "const a = <Markdown>前置きです。{ending}{ending}~~~{ending}予定は**「注意」**です。{ending}~~~</Markdown>;"
        );
        assert!(resolved(&fence, CodeLanguage::Tsx).is_empty(), "{fence:?}");
    }
    // JSX は単独の CR も行の終わりとして読むが、検査する断片は LF と CRLF だけを行の終わりに
    // する。断片の本文が実際の値と違うので、単独の CR を含む本文は読まない
    for lone in [
        "const a = <Markdown>前置きです。\r  案内は**注意**です。</Markdown>;",
        "const a = <Markdown>案内は**注意**です。\r</Markdown>;",
        "const a = <Markdown>\r\n案内は**注意**です。\r後書きです。\r\n</Markdown>;",
    ] {
        assert!(resolved(lone, CodeLanguage::Tsx).is_empty(), "{lone:?}");
    }
    // 行の終わりを含む空白だけの文字列は、JSX が捨てる (単独の CR でも同じ)
    for ending in ["\n", "\r\n", "\r"] {
        let padded =
            format!("const a = <Markdown>{ending}  {{`**注意**です。`}}{ending}</Markdown>;");
        assert_eq!(
            resolved(&padded, CodeLanguage::Tsx),
            ["**注意**"],
            "{padded:?}"
        );
    }
}

#[test]
fn statements_with_a_syntax_error_are_not_read() {
    use CodeLanguage::*;
    // 文法が読めない構文は、誤りから回復した木になる。基本型の名前のマクロは、その名前の関数の
    // 呼び出しとして回復し、引数の中の呼び出しが式に見える
    assert_unread(
        Rust,
        &[
            r#"fn f() { u8!(render_markdown("**注意**です。")); }"#,
            r#"fn f() { let a = bool!(render_markdown("**注意**です。")); }"#,
            r#"fn f() { assert!(str!(render_markdown("**注意**です。"))); }"#,
        ],
    );
    // 文を囲む構文が誤りから回復していれば、内側の文に誤りがなくても読まない。引数にブロックを
    // 書いた形は、誤りのノード (`!`) が外側の呼び出しの子になる。波括弧の形は、読み飛ばした
    // `u8` の隣が、否定の式とブロックになる
    assert_unread(
        Rust,
        &[
            r#"fn f() { u8!({ render_markdown("**注意**です。"); }); }"#,
            r#"fn f() { u8!({ let md = "**注意**です。"; }); }"#,
            r#"fn f() { u8! { render_markdown("**注意**です。"); } }"#,
            r#"fn f() { u8! { let md = "**注意**です。"; } }"#,
            r#"fn f() { let a = u8!(|| { let md = "**注意**です。"; }); }"#,
        ],
    );
    // 読み飛ばした字句の隣の文は、その字句の続きかもしれないので読まない
    assert_unread(Rust, &[r#"fn f() { u8 let md = "**注意**です。"; }"#]);
    assert_unread(
        JavaScript,
        &[
            r#"@@@ const md = "**注意**です。";"#,
            r#"const md = "**注意**です。"; @@@"#,
            "@@@ /* 補足 */ const md = \"**注意**です。\";",
        ],
    );
    assert_unread(Python, &["?\nmd = \"**注意**です。\"\n"]);
    // 同じ文のほかの場所に誤りがあっても読まない
    assert_unread(JavaScript, &[r#"const md = "**注意**です。", b = 1 +;"#]);
    assert_unread(
        Tsx,
        &[
            "const a = <div><Markdown>**注意**です。</Markdown><p>{1 +}</p></div>;",
            r#"const a = <div><Markdown>{"**注意**です。"}</Markdown><p>{1 +}</p></div>;"#,
        ],
    );
    assert_unread(Python, &["show(markdown=\"**注意**です。\", wide=(1 +))\n"]);
    // ほかの文の誤りと、隣り合わない読み飛ばしは、読み方を変えない
    assert_markdown(
        Rust,
        &[
            r#"fn f() { u8!(x); let md = "**注意**です。"; }"#,
            r#"fn f() { u8!(x); assert!(render_markdown("**注意**です。").is_empty()); }"#,
            r#"fn f() { u8! {}; let md = "**注意**です。"; }"#,
            r#"fn f() { let a = 1; ) let b = 2; let md = "**注意**です。"; }"#,
        ],
    );
    assert_markdown(
        JavaScript,
        &[
            "const a = 1 +;\nconst md = \"**注意**です。\";",
            "function f() { const a = 1 +; }\nfunction g() { const md = \"**注意**です。\"; }",
            r#"const a = 1; @@@ const b = 2; const md = "**注意**です。";"#,
        ],
    );
    assert_markdown(
        Tsx,
        &["const b = 1 +;\nconst a = <Markdown>**注意**です。</Markdown>;"],
    );
    // `switch` の腕は、文を並べる。別の腕の誤りと、同じ腕のほかの文の誤りは、読み方を変えない
    for lang in [JavaScript, TypeScript, Tsx] {
        assert_markdown(
            lang,
            &[
                "switch (n) {\n  case 0: const bad = 1 +; break;\n  case 1: const md = \"**注意**です。\"; break;\n}",
                "switch (n) {\n  case 0: const bad = 1 +; break;\n  default: const md = \"**注意**です。\";\n}",
                "switch (n) {\n  default: const bad = 1 +; break;\n  case 1: const md = \"**注意**です。\";\n}",
                "switch (n) { case 1: const bad = 1 +; const md = \"**注意**です。\"; }",
            ],
        );
        // 同じ腕の、読み飛ばした字句の隣の文と、腕の隣に読み飛ばした字句のある `switch` は読まない
        assert_unread(
            lang,
            &[
                r#"switch (n) { case 1: @@@ const md = "**注意**です。"; break; }"#,
                r#"switch (n) { default: @@@ const md = "**注意**です。"; }"#,
                r#"switch (n) { default: const md = "**注意**です。"; @@@ }"#,
            ],
        );
    }
    assert_markdown(
        Python,
        &[
            "x = (1 +)\nmd = \"**注意**です。\"\n",
            "def f():\n    x = (1 +)\n\ndef g():\n    md = \"**注意**です。\"\n",
            "x = 1\n?\ny = 2\nmd = \"**注意**です。\"\n",
        ],
    );
}

#[test]
fn the_innermost_statement_bounds_the_error_check() {
    use CodeLanguage::*;
    // 文を並べる構文 (ブロックと、ファイル・モジュール・クラスの本体、`switch` の腕) の直下が、
    // 文になる
    let cases = [
        (
            Rust,
            "fn f() { let md = \"甲\"; }\nmod m { const MD: &str = \"乙\"; }\nimpl A { const MD: &str = \"丙\"; }\nstatic MD: &str = \"丁\";\n",
            vec![
                "let md = \"甲\";",
                "const MD: &str = \"乙\";",
                "const MD: &str = \"丙\";",
                "static MD: &str = \"丁\";",
            ],
        ),
        (
            JavaScript,
            "class A { md = \"甲\"; f() { const md = \"乙\"; } }\nconst h = () => { const md = \"丙\"; };\nconst md = \"丁\";\nswitch (n) { case 1: const md = \"戊\"; break; default: const md = \"己\"; }\n",
            vec![
                "md = \"甲\"",
                "const md = \"乙\";",
                "const md = \"丙\";",
                "const md = \"丁\";",
                "const md = \"戊\";",
                "const md = \"己\";",
            ],
        ),
        (
            TypeScript,
            "class A { private md: string = \"甲\"; }\nnamespace N { const md = \"乙\"; }\n",
            vec!["private md: string = \"甲\"", "const md = \"乙\";"],
        ),
        (
            Python,
            "class A:\n    md = \"甲\"\n    def f(self):\n        md = \"乙\"\nmd = \"丙\"\n",
            vec!["md = \"甲\"", "md = \"乙\"", "md = \"丙\""],
        ),
    ];
    for (lang, source, expected) in cases {
        let tree = crate::code::extract::tree(source, lang).unwrap();
        let mut found = Vec::new();
        let mut nodes = vec![tree.root_node()];
        while let Some(node) = nodes.pop() {
            if strings::is_literal(lang, node.kind()) {
                let mut statement = node;
                while let Some(parent) = statement.parent() {
                    if holds_statements(lang, parent.kind()) {
                        break;
                    }
                    statement = parent;
                }
                found.push(&source[statement.byte_range()]);
                continue;
            }
            let mut c = node.walk();
            let children: Vec<_> = node.named_children(&mut c).collect();
            nodes.extend(children.into_iter().rev());
        }
        assert_eq!(found, expected, "{lang:?}");
    }
}
