//! P25: 出典の内容よりも、出典の態度を解説する言い回し。

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use crate::diagnostic::{Diagnostic, Lane, Severity, Signal};
use crate::rules::{Rule, RuleContext, RuleMeta, RuleUnit, quote};
use crate::text;

use super::engine::diagnostic;

static META: RuleMeta = RuleMeta {
    id: "P25",
    name: "SOURCE_STANCE",
    title: "出典の態度の解説",
    lane: Lane::Slop,
    signal: Some(Signal::Strong),
    default_severity: Severity::Info,
    summary: "本・記事・著者や章・節の番号を主語にして、内容よりも出典の態度・たとえ・引用を語る言い回しを見直す",
    explanation: r"### 何を見るか

出典を主語にした文で、主語のあと 40 字以内に、出典の態度・たとえ・引用を語る述語が始まる箇所を探します。主語と述語は同じ文にあるものに限ります。途中で読点のあとに「私は」「私たちは」「筆者は」が来たら、それより前の主語とは結びません。主語のあとで開いた括弧の中にある述語と、主語自体が括弧の中にあるものは数えません。既定は段落だけで、リスト・表・引用は語句ルールのスコープ設定に従います。

主語は次の 2 種類です。

- 出典の語: 「本」「本書」「この本」「著者」「この章」「本章」「記事」「論文」「資料」「ドキュメント」に「は」「が」「では」が続く形です。「この記事」「本資料」なども含みます。「筆者」は書き手自身を指すことがあるため、単独では数えず、「本書の筆者」「この記事の筆者」のように出典を直接添えた主語に限ります。
- 章・節の番号: 「第3章」「3章」「第3節」「3節」と、「10.2」「3.2.1」のようにピリオドで区切った番号に「は」「では」が続く形です。数字は半角か全角の算用数字で、区切りは半角のピリオドです。番号と「は」「では」の間には、半角空白を 1 つ挟めます。ピリオドで区切った番号には「節」「項」「章」が続いてもよく、その間にも半角空白を 1 つ挟めます (「3.2節」「3.2 節」)。漢数字は「章」の前だけで、一から十までの字の並び (「第三章」「十二章」) を数えます。「第二節」「第百章」は数えません。

述語は次の 3 種類です。

- 態度の述語: 「認める」「強調する」「指摘する」「釘を刺す」「戒める」「説く」「念を押す」「主張する」「警告する」の活用形です。
- 「たとえる」: 「例える」「喩える」「譬える」の表記を含み、「る」「た」「て」「ます」「ました」「られ」が続く形です。
- 「引く」: 閉じかぎ括弧か「言葉」「一節」「ことわざ」「格言」「名言」「故事」「例」に「を」を挟んで続く、「引く」「引いて」「引いた」「引きます」「引きました」「引き、」「引きつつ」「引きながら」です。「線を引く」「注意を引く」は数えません。

次の形は数えません。「たとえる」の形は、「例える」「喩える」「譬える」の表記でも同じです。

- ほかの数や名前の一部になる番号: 「第」のない「3章」「3節」「三章」は、直前が漢字・英数字・ピリオドなら数えません (「全12章では」「A.1章では」)。
- 版の番号: ピリオドで区切った番号は、文頭か、読点・ひらがなの直後にあるものだけを数えます。番号の前の空白は飛ばして、その前の字を見ます (「v2.1では」「Python 3.12 では」は数えません)。「節」「項」「章」の付かない番号は、英数字・カタカナ・ピリオドで終わる語に「の」でつないだ形も数えません (「Node.js の 22.3 では」)。「Node.js の 22.3 節では」は数えます。
- 書き手自身のたとえ: 「たとえるなら」「たとえると」「たとえれば」「たとえてみれば」「たとえてみると」と、「たとえて言」「たとえていう」「たとえていえ」で始まる形 (「たとえて言えば」「たとえていうなら」) です。
- 譲歩の「たとえ」: 「たとえ」に「たくさん」「たった」「ただ」「たとえ」「たまに」が続いた形です (「たとえたった一度でも」)。「たとえただけでなく」も、この形に当たるので数えません。
- 打ち消しと願望: 「たとえて」「たとえられて」「引いて」に「いない」「いません」「いなかった」が続く形 (間に「は」が入ってもよい)、「たとえられ」に「ない」「ません」「なかった」が続く形、「たとえたい」「たとえたく」「たとえたかった」「たとえたがる」「たとえたがら」で始まる形です。「たとえられる」のような受け身は、「本書では」のように「では」が付いた主語だけを数えます。「本書は名著にたとえられる」のように出典自体がたとえられる場合があるためです。
- 線の名前: 「補助線「A」を引く」のように、かぎ括弧の前の語が「線」で終わる形です。「ことわざ「急がば回れ」を引いて」は数えます。
- 書き手の予告: 「この記事」「本記事」「この資料」「本資料」「このドキュメント」「本ドキュメント」「この論文」「本論文」が主語で、「たとえて」「引いて」のあとが予告の結びだけの形です (「この記事では、キャッシュを水道にたとえて説明します」)。結びの前に読点と「順に」をそれぞれ挟めます。結びは、「説明」「解説」「紹介」に「する」「します」「していきます」「してみます」「しましょう」が続く形か、「みます」「みましょう」(「考えてみます」を含む)、「いきます」「いきましょう」(「見ていきます」を含む) です。「たとえて説明しています」「たとえています」や、主語が「著者」「本書」「この章」・章や節の番号の文は数えます。

「〜と呼んでいます」のような用語の紹介だけの文や、「効果が認められた」のような受け身の形 (「たとえられ」を除く)、主語のない「先に認めています」だけでは指摘しません。「を」と「引く」の間に語が入る形 (「言葉を二つ引いています」)、「たとえつつ」「たとえながら」「たとえ、」、番号と助詞の間に語が入る参照 (「10.2の後半では」) も拾いません。

### なぜ問題か

出典が強調した・戒めた・たとえたという説明が重なると、その出典に何が書かれているのかを読むまでに遠回りします。ただし、書評で著者の態度自体を論じる場合や、主張と事実を区別するための帰属は必要です。書き手や執筆方法の判定には使えません。

### 直し方

内容の要約なら、出典の態度ではなく内容をそのまま述べられるか確かめます。たとえや引用の紹介も、たとえや引用の中身をそのまま述べられるか確かめます。出典や章・節の番号を示す必要がある場合や、態度そのものを論じる場合は残せます。原文にない事実・引用・ページ番号を足さないでください。

### 例

- 直す前: 本書は、確認を省くと入力の誤りを見逃すと強調しています。
- 直した後: 確認を省くと、入力の誤りを見逃します。
- 直す前: 第3章では、引き継ぎを、渡す側と受ける側の両方が手を伸ばすリレーのバトンにたとえています。
- 直した後: 引き継ぎはリレーのバトンと同じで、渡す側と受ける側の両方が手を伸ばします。

### 根拠

手掛かりの強さは指摘ごとに付けます。出典の語と態度の述語を組み合わせた指摘は「強い」です。「たとえる」「引く」の指摘と、章・節の番号を主語にした指摘は「中程度」です。

2022 年 11 月 30 日より前に公開された人の書評・読書メモ 72 本と、6 つのモデルで生成した書評・読書メモ 144 本で測りました。指摘が出た文書は人 0 本・生成 13 本 (9.0%) で、生成の割合が人の 3 倍以上・人の割合が 5% 以下という強い手掛かりの基準を満たします。出典の語と態度の述語を組み合わせた指摘も人 0 本・生成 13 本に出て、その 16 件はどれも出典の態度を語る文でした。「たとえる」「引く」の指摘と、章・節の番号を主語にした指摘が出た文書は、人 0 本・生成 1 本 (「著者は、〜と例えます。」) です。「引く」と章・節の番号の主語は、人の文書にも生成文書にも出ませんでした。反応した文書が 1 本では強さを測れないため、中程度としています。

書評・読書メモとは別に集めた人の文書 440 本と生成文書 390 本では、出典の語と態度の述語を組み合わせた指摘は出ませんでした (人 0 本・生成 0 本)。記事や業務文書など 3,473 本では、「たとえる」「引く」の指摘と、章・節の番号を主語にした指摘は 1 件 (生成文書の「〜に例えて見せる」) です。単独の「筆者」を含めた旧条件では、人の文書 176 本中 2 本に書き手自身への反応があり、除外後は 0 本でした。生成文書 811 本では、変更前後とも 0 本でした。

出典への帰属が必要な文かどうかは判定できないので、重大度は情報にとどめています。辞書を使わず文字列と括弧で近似し、近い主語との距離で照合します。入れ子の節の主語への帰属は判定しません。章・節の番号のあとに別の行為者がいても区別しません (「第2章では、登場人物が山登りを人生にたとえています」)。小数の値を章・節の番号と読むこともあります (「値が 3.2 では低すぎると指摘しています」)。",
};

pub(super) struct SourceStance;

/// 主語の種類 (診断の metrics の `subject`)。
const SOURCE_WORD: &str = "出典の語";
const SECTION_NUMBER: &str = "章・節の番号";

/// たとえと引用の述語の項目 (診断の metrics の `item`)。
const ANALOGY: &str = "たとえる";
const CITATION: &str = "引く";

/// 書き手が自分の文書を指す主語。
const OWN_DOCUMENTS: [&str; 8] = [
    "この記事",
    "本記事",
    "この資料",
    "本資料",
    "このドキュメント",
    "本ドキュメント",
    "この論文",
    "本論文",
];

static SUBJECT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        // 出典を直接添えた「筆者」を、通常の主語より先に照合する。
        r"(?P<noun>(?:本書|この本|書籍|(?:この|その|本)?(?:記事|論文|資料|ドキュメント))の筆者|",
        r"本書|この本|本|著者|この章|本章|(?:この|本)?(?:記事|論文|資料|ドキュメント))",
        r"(?:では|は|が)",
        // 章・節の番号。置ける位置の条件が形ごとに違うので、グループを分ける。
        r"|(?:(?P<titled>第(?:[0-9０-９]+[章節]|[一二三四五六七八九十]+章))",
        r"|(?P<counted>[0-9０-９]+[章節]|[一二三四五六七八九十]+章)",
        r"|(?P<dotted>[0-9０-９]+(?:\.[0-9０-９]+){1,2}(?: ?[節項章])?))",
        r" ?(?:では|は)",
    ))
    .expect("出典の主語")
});

static PREDICATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"認め(?:る|た|て|ます|ました)|(?:強調|指摘|主張|警告)(?:する|し)|釘を刺[すし]|戒め(?:る|た|て|ます|ました)|説[くいき]|念を押[すし]",
        r"|(?:たとえ|例え|喩え|譬え)(?:る|た|て|ます|ました|られ)",
        // 「引く」は目的語を条件にだけ使い、指す範囲 (グループ verb) は動詞に限る。
        r"|(?:(?P<close>[」』])|言葉|一節|ことわざ|格言|名言|故事|例)を(?P<verb>引(?:く|いて|いた|きます|きました|き、|きつつ|きながら))",
    ))
    .expect("出典の態度の述語")
});

/// 出典のたとえ・引用として数えない、述語から始まる形。
static NOT_SOURCE_ACT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^(?:(?:たとえ|例え|喩え|譬え)(?:",
        // 書き手自身のたとえ (「たとえるなら」「たとえて言えば」)。
        r"るなら|ると|れば|て言|ていう|ていえ|てみれば|てみると",
        // 譲歩の副詞「たとえ」に「た」で始まる語が続いた形 (「たとえたった一度でも」)。
        r"|たくさん|たった|ただ|たとえ|たまに",
        // 打ち消しと願望 (「たとえていない」「たとえられない」「たとえたい」)。
        r"|(?:られ)?ては?い(?:ない|ません|なかった)|られ(?:ない|ません|なかった)|た(?:い|く|かった|がる|がら)",
        r")|引いては?い(?:ない|ません|なかった))",
    ))
    .expect("出典のたとえ・引用でない形")
});

/// 書き手の予告の結び (「たとえて」「引いて」の直後から文末まで)。
static ANNOUNCEMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^、?(?:順に)?(?:(?:説明|解説|紹介)(?:する|し(?:ます|ていきます|てみます|ましょう))",
        r"|(?:考えて)?み(?:ます|ましょう)",
        r"|(?:見て)?いき(?:ます|ましょう))$",
    ))
    .expect("書き手の予告の結び")
});

/// 述語の語幹と、述語の名前。
const ITEMS: [(&str, &str); 14] = [
    ("認め", "認める"),
    ("強調", "強調する"),
    ("指摘", "指摘する"),
    ("主張", "主張する"),
    ("警告", "警告する"),
    ("釘を刺", "釘を刺す"),
    ("戒め", "戒める"),
    ("説", "説く"),
    ("念を押", "念を押す"),
    ("たとえ", ANALOGY),
    ("例え", ANALOGY),
    ("喩え", ANALOGY),
    ("譬え", ANALOGY),
    ("引", CITATION),
];

/// 主語と対になった述語 1 件。
struct Hit<'a> {
    /// 述語の範囲 (文のテキスト上)。
    range: Range<usize>,
    /// 項目 (診断の metrics の `item`)。述語の名前か、章・節の番号を主語にした態度の述語なら
    /// 「章・節の番号」。
    item: &'static str,
    /// 主語の表記 (助詞を除く)。
    noun: &'a str,
    /// 主語の種類 (診断の metrics の `subject`)。
    subject: &'static str,
    /// 手掛かりの強さ。
    signal: Signal,
}

/// 前に調べた位置から続きを読み、対応する閉じ括弧を待つ。
fn advance_brackets(value: &str, stack: &mut Vec<char>) {
    for c in value.chars() {
        if stack.last() == Some(&c) {
            stack.pop();
        } else if let Some(close) = text::closing_bracket(c) {
            stack.push(close);
        }
    }
}

/// 引用の内側にある述語と、書き手に主語が替わったあとの述語を外す。
fn same_clause(between: &str, brackets: &mut Vec<char>) -> bool {
    let mut rest = between;
    while let Some((part, after)) = rest.split_once('、') {
        advance_brackets(part, brackets);
        if brackets.is_empty()
            && ["私は", "私たちは", "筆者は"]
                .iter()
                .any(|s| after.trim_start().starts_with(s))
        {
            return false;
        }
        rest = after;
    }
    advance_brackets(rest, brackets);
    brackets.is_empty()
}

/// 全角・半角のピリオド。
fn is_period(c: char) -> bool {
    matches!(c, '.' | '．')
}

/// 「第」のない番号 (「3章」) が、直前の字とひと続きの数や名前になるか。
///
/// 漢字 (「全12章では」) と、英数字・ピリオド (「A.1章では」) の直後の番号は主語にしない。
fn joins_number(c: char) -> bool {
    text::is_kanji(c) || text::is_alnum(c) || is_period(c)
}

/// ピリオドで区切った番号 (「10.2」「3.2節」) を主語として置ける位置か。`before` は番号より前の
/// テキスト、`bare` は「節」「項」「章」の付かない番号か。
///
/// 文頭か、読点・ひらがなの直後に限る (「Python 3.12 では」「v2.1では」のような版の番号や、
/// 「1.2.3.4」の途中を主語にしないため)。番号の前の空白は飛ばして、その前の字を見る。
/// 「節」「項」「章」の付かない番号は、名前に「の」でつないだ形 (「Node.js の 22.3 では」) も
/// 版の番号とみなす。開き括弧の直後は、主語が括弧の中にあるので数えない。
fn dotted_number_starts_clause(before: &str, bare: bool) -> bool {
    let head = before.trim_end();
    let Some(last) = head.chars().next_back() else {
        return true;
    };
    if text::is_comma(last) {
        return true;
    }
    // 長音符はカタカナの語の末尾にもあるので、ひらがなの直後とみなさない。
    if !text::is_hiragana(last) || last == 'ー' {
        return false;
    }
    !(bare && last == 'の' && ends_with_name(&head[..head.len() - last.len_utf8()]))
}

/// 版の番号を従える名前 (英数字・カタカナ・ピリオドで終わる語) で終わるか。末尾の空白は飛ばす。
fn ends_with_name(value: &str) -> bool {
    value
        .trim_end()
        .chars()
        .next_back()
        .is_some_and(|c| text::is_alnum(c) || text::is_katakana(c) || is_period(c))
}

/// 閉じかぎ括弧 (`close` はその位置) で終わる引用が、線の名前か (「補助線「A」」)。
///
/// 対応する開きかぎ括弧の前の語が「線」で終わるものを線の名前とみなす (間の空白は飛ばす)。
/// 対応する開きがなければ、線の名前とはみなさない。
fn names_a_line(value: &str, close: usize) -> bool {
    let Some(closer) = value[close..].chars().next() else {
        return false;
    };
    let opener = if closer == '』' { '『' } else { '「' };
    let mut depth = 0usize;
    for (at, c) in value[..close].char_indices().rev() {
        if c == closer {
            depth += 1;
        } else if c == opener {
            if depth == 0 {
                return value[..at].trim_end().ends_with('線');
            }
            depth -= 1;
        }
    }
    false
}

/// 書き手が自分の文書の進め方を予告する形か (「この記事では、〜にたとえて説明します」)。
///
/// 主語が自分の文書を指し、述語 (`matched`) が「たとえて」「引いて」で、その直後から文末
/// (`rest`。文末記号を除く) までが予告の結びだけのもの。
fn announces_own_text(noun: &str, matched: &str, rest: &str) -> bool {
    OWN_DOCUMENTS.contains(&noun)
        && matches!(
            matched,
            "たとえて" | "例えて" | "喩えて" | "譬えて" | "引いて"
        )
        && ANNOUNCEMENT.is_match(rest.trim_end_matches(text::is_sentence_ender))
}

impl SourceStance {
    fn find(value: &str) -> Vec<Hit<'_>> {
        // 主語の終わり (助詞まで)・表記・種類。括弧の状態を次の候補へ引き継ぐ。
        let mut brackets = Vec::new();
        let mut scanned = 0;
        let mut subjects = SUBJECT
            .captures_iter(value)
            .filter_map(|s| {
                let whole = s.get(0).expect("主語の全体");
                let before = &value[..whole.start()];
                let prev = before.chars().next_back();
                let (noun, kind, placed) = if let Some(noun) = s.name("noun") {
                    let placed =
                        noun.as_str().starts_with("この") || !prev.is_some_and(text::is_kanji);
                    (noun, SOURCE_WORD, placed)
                } else if let Some(noun) = s.name("titled") {
                    (noun, SECTION_NUMBER, true)
                } else if let Some(noun) = s.name("counted") {
                    (noun, SECTION_NUMBER, !prev.is_some_and(joins_number))
                } else {
                    let noun = s.name("dotted").expect("ピリオドで区切った番号");
                    let bare = !noun.as_str().ends_with(['節', '項', '章']);
                    let placed = dotted_number_starts_clause(before, bare);
                    (noun, SECTION_NUMBER, placed)
                };
                // 位置の合わない番号も、照合した範囲は読み飛ばす。数字とピリオドの並びの途中から
                // 始まる番号は、直前が数字かピリオドなので位置の条件で外れる (「1.2.3.4では」)。
                advance_brackets(&value[scanned..whole.start()], &mut brackets);
                scanned = whole.start();
                (placed && brackets.is_empty()).then(|| (whole.end(), noun.as_str(), kind))
            })
            .peekable();
        let mut nearest = None;
        let mut between_brackets = Vec::new();
        let mut out = Vec::new();
        for predicate in PREDICATE.captures_iter(value) {
            let verb = predicate
                .name("verb")
                .unwrap_or_else(|| predicate.get(0).expect("述語の全体"));
            // 連用中止の「引き、」の読点は条件にだけ使い、指す範囲に入れない。
            let matched = verb.as_str().trim_end_matches('、');
            let range = verb.start()..verb.start() + matched.len();
            // 「解説」「力説」の末尾を独立した「説く」とみなさない。
            if matched.starts_with('説')
                && value[..range.start]
                    .chars()
                    .next_back()
                    .is_some_and(text::is_kanji)
            {
                continue;
            }
            if NOT_SOURCE_ACT.is_match(&value[range.start..]) {
                continue;
            }
            // 述語も主語も原文の順なので、直前の主語だけを覚えておく。
            while let Some(next) = subjects.next_if(|s| s.0 <= range.start) {
                nearest = Some(next);
            }
            let Some((subject_end, noun, subject)) = nearest else {
                continue;
            };
            // 「本書は名著にたとえられる」のように出典がたとえられる側の文は外す。
            if matched.ends_with("られ") && !value[..subject_end].ends_with("では") {
                continue;
            }
            let between = &value[subject_end..range.start];
            if between.chars().nth(39).is_some() {
                continue;
            }
            between_brackets.clear();
            if !same_clause(between, &mut between_brackets) {
                continue;
            }
            // かぎ括弧で囲んだ線の名前 (「補助線「A」を引く」) は、引用ではない。
            if predicate
                .name("close")
                .is_some_and(|close| names_a_line(between, close.start() - subject_end))
            {
                continue;
            }
            if announces_own_text(noun, matched, &value[range.end..]) {
                continue;
            }
            let name = ITEMS
                .iter()
                .find(|(stem, _)| matched.starts_with(stem))
                .expect("述語の名前")
                .1;
            // 強さは項目ごとに 1 つにする (校正は項目ごとに強さを比べる)。態度の述語が強いのは
            // 出典の語が主語のときなので、章・節の番号が主語の指摘は別の項目にまとめる。
            let (item, signal) = if name == ANALOGY || name == CITATION {
                (name, Signal::Moderate)
            } else if subject == SECTION_NUMBER {
                (SECTION_NUMBER, Signal::Moderate)
            } else {
                (name, Signal::Strong)
            };
            out.push(Hit {
                range,
                item,
                noun,
                subject,
                signal,
            });
        }
        out
    }
}

impl Rule for SourceStance {
    fn unit(&self) -> RuleUnit {
        RuleUnit::Sentence
    }
    fn meta(&self) -> &'static RuleMeta {
        &META
    }

    fn check(&self, ctx: &RuleContext<'_>, out: &mut Vec<Diagnostic>) {
        for (idx, block) in ctx.scoped_blocks() {
            for sentence in ctx.doc.block_sentences(idx) {
                let value = &block.text[sentence.range.clone()];
                for hit in Self::find(value) {
                    let matched = &value[hit.range.clone()];
                    let span = block.to_source(
                        sentence.range.start + hit.range.start
                            ..sentence.range.start + hit.range.end,
                    );
                    out.push(diagnostic(&META, span, sentence.span, matched,
                        format!("出典への言及「{}」のあとにある「{}」が、内容の説明に必要か確かめてください", quote(hit.noun), quote(matched)),
                        "内容を直接述べられるか確かめてください。必要な帰属は残し、原文にない事実を足さないでください",
                        Severity::Info, Some(hit.signal)).with_metric("item", hit.item).with_metric("subject", hit.subject));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Document, DocumentKind};
    use crate::engine::{Engine, EngineOptions, Selection};
    use crate::genre::Genre;
    use crate::rules::{
        Scope,
        testing::{Options, matched, run, run_with},
    };

    #[test]
    fn flags_source_predicates_with_original_positions() {
        for (md, expected) in [
            (
                "確認の難しさを、本は「見落とし」と呼び、起こり得ると先に認めています。",
                "認めて",
            ),
            (
                "間違いが起こると、本が先に認めている点を覚えています。",
                "認めて",
            ),
            ("**著者**は、確認が必要だと**強調しています**。", "強調し"),
            (
                "本書は、手順を省く危険にも先回りして釘を刺しています。",
                "釘を刺し",
            ),
            (
                "この章は、確認を省く行動をはっきりと戒めています。",
                "戒めて",
            ),
        ] {
            let findings = run(&SourceStance, md);
            assert_eq!(matched(md, &findings), [expected], "{md}");
            assert_eq!(findings[0].severity, Severity::Info);
            assert_eq!(findings[0].signal, Some(Signal::Strong));
            assert_eq!(findings[0].lane, Lane::Slop);
            assert!(findings[0].context.is_some());
        }
    }

    #[test]
    fn excludes_terms_passive_predicates_and_quoted_predicates() {
        for md in [
            "第2節では、この操作を「確認」と呼んでいます。",
            "著者は「手順を強調する」という言葉を紹介しています。",
            "本書は（資料が『確認を戒める』とする）記述を紹介しています。",
            "著者は「本書は手順を強調する」と書いた。",
            "本書は（資料が確認を戒める）記述を紹介しています。",
            "この論文では改善が認められた。",
            "記事は確認の方法を説明します。",
            "日本がこの方針を認めた。",
            "脚本は困難を認めています。",
            "先に認めています。",
            "著者は確認の必要性を述べた。別の人が強調する。",
            "`著者は強調しています` は例文です。",
        ] {
            assert!(run(&SourceStance, md).is_empty(), "{md}");
        }
        let md = "著者は「確認を強調する」という語を戒めています。";
        assert_eq!(matched(md, &run(&SourceStance, md)), ["戒めて"]);
    }

    #[test]
    fn keeps_predicates_inside_the_character_window() {
        let inside = format!("資料は{}強調する。", "あ".repeat(36));
        let outside = format!("資料は{}強調する。", "あ".repeat(40));
        assert_eq!(run(&SourceStance, &inside).len(), 1);
        assert!(run(&SourceStance, &outside).is_empty());
    }

    #[test]
    fn handles_subject_boundaries_all_items_and_multiple_predicates() {
        use crate::diagnostic::Metric;
        for (md, item) in [
            ("今回この資料では確認の必要性を強調しています。", "強調する"),
            ("本書は再度認めています。", "認める"),
            ("著者は再三警告する。", "警告する"),
            ("この章は一度念を押す。", "念を押す"),
            ("ドキュメントでは危険を指摘する。", "指摘する"),
            ("本書の筆者は確認を主張した。", "主張する"),
            ("本章は手順を説いている。", "説く"),
            ("記事は危険に釘を刺した。", "釘を刺す"),
            ("この本は確認の省略を戒めます。", "戒める"),
        ] {
            let findings = run(&SourceStance, md);
            assert_eq!(findings.len(), 1, "{md}");
            assert_eq!(
                findings[0].metrics.get("item"),
                Some(&Metric::Text(item.into()))
            );
            // 出典の語を主語にした態度の述語は、どれも強い
            assert_eq!(findings[0].signal, Some(Signal::Strong), "{md}");
        }
        let md = "著者は、本書が認めた点を強調している。";
        let findings = run(&SourceStance, md);
        assert_eq!(matched(md, &findings), ["認めた", "強調し"]);
        let md = "本書は危険を指摘し、対策を強調する。";
        assert_eq!(matched(md, &run(&SourceStance, md)), ["指摘し", "強調する"]);
        assert!(run(&SourceStance, "本書では手順を解説しています。").is_empty());
        let md = format!("資料は{}釘を刺す。", "あ".repeat(39));
        assert_eq!(matched(&md, &run(&SourceStance, &md)), ["釘を刺す"]);
    }

    #[test]
    fn avoids_unqualified_writer_mentions_but_keeps_explicit_sources() {
        for md in [
            "筆者は、誤りを指摘する行為を否定していません。",
            "この記事の筆者である私は、安全を強調しています。",
            "筆者が説明するかは別として、変更を認める条件を先に決めます。",
            "筆者は危険を警告しています。",
            "**筆者**は確認を主張しています。",
            "筆者は『本書の筆者は確認を強調する』と書いた。",
        ] {
            assert!(run(&SourceStance, md).is_empty(), "{md}");
        }
        for source in [
            "本書",
            "この本",
            "書籍",
            "記事",
            "この記事",
            "その論文",
            "資料",
            "ドキュメント",
        ] {
            let md = format!("{source}の**筆者**は確認を強調しています。");
            let d = run(&SourceStance, &md);
            assert_eq!(matched(&md, &d), ["強調し"], "{md}");
            assert!(d[0].message.contains(&format!("{source}の筆者")));
        }
        // 自己言及を飛ばしても、別の出典への言及は残る。
        let md = "筆者は同意しないが、本書は確認を強調しています。";
        assert_eq!(matched(md, &run(&SourceStance, md)), ["強調し"]);
    }

    #[test]
    fn follows_scope_and_selection_even_for_fragments() {
        let md = "# 本書は強調する\n\n- 本書は強調する。\n\n> 本書は強調する。\n";
        assert!(run(&SourceStance, md).is_empty());
        assert_eq!(
            run_with(
                &SourceStance,
                md,
                Options {
                    scope: Scope::ALL,
                    ..Options::default()
                }
            )
            .len(),
            2
        );
        for (disabled, expected) in [(false, 1), (true, 0)] {
            let engine = Engine::with_rules(
                vec![Box::new(SourceStance)],
                EngineOptions {
                    selection: Selection {
                        cli_disable: if disabled { vec!["P25".into()] } else { vec![] },
                        ..Selection::default()
                    },
                    ..EngineOptions::default()
                },
            )
            .unwrap();
            let mut doc = Document::plain_text("本書は確認の必要性を強調しています。");
            assert_eq!(engine.lint(doc.clone()).diagnostics.len(), expected);
            doc.kind = DocumentKind::Fragments;
            assert_eq!(engine.lint(doc).diagnostics.len(), expected);
        }
    }

    /// 診断の metrics の文字列の値。
    fn text_metric<'a>(d: &'a Diagnostic, key: &str) -> Option<&'a str> {
        match d.metrics.get(key) {
            Some(crate::diagnostic::Metric::Text(s)) => Some(s),
            _ => None,
        }
    }

    #[test]
    fn flags_analogies_and_citations_with_original_positions() {
        for (md, expected, item) in [
            // たとえる (表記と活用形ごと)
            (
                "この章では、記憶を引き出しにたとえています。",
                "たとえて",
                "たとえる",
            ),
            ("本書は、会議を交差点に例える。", "例える", "たとえる"),
            ("著者は、締め切りを坂道に喩えた。", "喩えた", "たとえる"),
            (
                "この記事は、設定の移行を引っ越しに譬えます。",
                "譬えます",
                "たとえる",
            ),
            (
                "資料では、障害対応を火消しにたとえました。",
                "たとえました",
                "たとえる",
            ),
            (
                "本書では、組織が生き物にたとえられています。",
                "たとえられ",
                "たとえる",
            ),
            // 引く (目的語と活用形ごと)
            (
                "本では「道は歩く人がつくる」という言葉を引いています（9.2）。",
                "引いて",
                "引く",
            ),
            (
                "本書は、ことわざの「急がば回れ」を引いて、確認を省かないよう勧めています。",
                "引いて",
                "引く",
            ),
            ("著者は『静かな朝』を引く。", "引く", "引く"),
            ("この論文は、先行する報告の一節を引いた。", "引いた", "引く"),
            ("著者は、古いことわざを引いている。", "引いて", "引く"),
            ("記事では、古い格言を引きます。", "引きます", "引く"),
            ("本書は、創業者の名言を引きました。", "引きました", "引く"),
            // 連用中止は読点が続くときだけ数え、読点は指す範囲に入れない
            (
                "著者は中国の故事を引き、備えの大切さを述べる。",
                "引き",
                "引く",
            ),
            (
                "本書は身近な実例を引きつつ、手順を説明します。",
                "引きつつ",
                "引く",
            ),
            (
                "この資料は、過去の事例を引きながら、費用を見積もっています。",
                "引きながら",
                "引く",
            ),
            (
                "本章では、具体例を引いて、移行の順序を示します。",
                "引いて",
                "引く",
            ),
            // 装飾を外した解析用テキストの位置を、原文に戻す
            (
                "**本書**は、ことわざの「**急がば回れ**」を**引いて**います。",
                "引いて",
                "引く",
            ),
        ] {
            let findings = run(&SourceStance, md);
            assert_eq!(matched(md, &findings), [expected], "{md}");
            assert_eq!(text_metric(&findings[0], "item"), Some(item), "{md}");
            assert_eq!(
                text_metric(&findings[0], "subject"),
                Some("出典の語"),
                "{md}"
            );
            assert_eq!(findings[0].severity, Severity::Info);
            assert_eq!(findings[0].signal, Some(Signal::Moderate));
            assert_eq!(findings[0].lane, Lane::Slop);
            assert!(findings[0].context.is_some());
        }
    }

    #[test]
    fn takes_chapter_and_section_numbers_as_subjects() {
        for (md, expected, noun, item) in [
            (
                "第3章では、チームを船にたとえています。",
                "たとえて",
                "第3章",
                "たとえる",
            ),
            (
                "5章は、会議を交差点にたとえる。",
                "たとえる",
                "5章",
                "たとえる",
            ),
            (
                "第2節では、古いことわざを引いています。",
                "引いて",
                "第2節",
                "引く",
            ),
            ("4節は、創業者の言葉を引く。", "引く", "4節", "引く"),
            (
                "10.2では、作業の流れを水車にたとえています。",
                "たとえて",
                "10.2",
                "たとえる",
            ),
            (
                "3.2.1 では、障害対応を火消しにたとえています。",
                "たとえて",
                "3.2.1",
                "たとえる",
            ),
            (
                "3.2節では、締め切りを坂道にたとえています。",
                "たとえて",
                "3.2節",
                "たとえる",
            ),
            (
                "2.4項は、先行する報告の一節を引いた。",
                "引いた",
                "2.4項",
                "引く",
            ),
            (
                "1.3章では、設定の移行を引っ越しにたとえます。",
                "たとえます",
                "1.3章",
                "たとえる",
            ),
            // 番号と「節」の間、「では」の前の半角空白
            (
                "3.2 節 では、締め切りを坂道にたとえています。",
                "たとえて",
                "3.2 節",
                "たとえる",
            ),
            // 全角の数字
            (
                "第１２章では、会議を交差点にたとえています。",
                "たとえて",
                "第１２章",
                "たとえる",
            ),
            (
                "１０.２は、古い格言を引きます。",
                "引きます",
                "１０.２",
                "引く",
            ),
            // 漢数字の章
            (
                "第三章では、チームを船にたとえています。",
                "たとえて",
                "第三章",
                "たとえる",
            ),
            (
                "十二章は、創業者の名言を引きました。",
                "引きました",
                "十二章",
                "引く",
            ),
            // 態度の述語との組み合わせ (項目は、章・節の番号の指摘としてまとめる)
            (
                "第3章では、確認を省くと入力の誤りを見逃すと強調しています。",
                "強調し",
                "第3章",
                "章・節の番号",
            ),
            (
                "5章は、見積もりの甘さを指摘する。",
                "指摘する",
                "5章",
                "章・節の番号",
            ),
            (
                "第2節は、手順の省略を戒めています。",
                "戒めて",
                "第2節",
                "章・節の番号",
            ),
            (
                "10.2 は、記録を残すよう念を押す。",
                "念を押す",
                "10.2",
                "章・節の番号",
            ),
            (
                "3.2.1では、移行を急がないよう説いている。",
                "説い",
                "3.2.1",
                "章・節の番号",
            ),
            // 番号だけの主語を置ける位置 (読点・ひらがなの直後。空白は飛ばして前の字を見る)
            (
                "まず、10.2では、組織を船にたとえています。",
                "たとえて",
                "10.2",
                "たとえる",
            ),
            (
                "続く10.2では、組織を船にたとえています。",
                "たとえて",
                "10.2",
                "たとえる",
            ),
            (
                "同じく 3.2 では、会議を交差点にたとえています。",
                "たとえて",
                "3.2",
                "たとえる",
            ),
            // 「第」のある番号は、直前の字を問わない
            (
                "本書第3章では、チームを船にたとえています。",
                "たとえて",
                "第3章",
                "たとえる",
            ),
            (
                "A.第1章では、チームを船にたとえています。",
                "たとえて",
                "第1章",
                "たとえる",
            ),
            // 説明文の例
            (
                "第3章では、引き継ぎを、渡す側と受ける側の両方が手を伸ばすリレーのバトンにたとえています。",
                "たとえて",
                "第3章",
                "たとえる",
            ),
            // かぎ括弧の引用を受けた「ことわざ」が目的語
            (
                "4.2では「石橋を叩いて渡る」ということわざを引いて、公開の前に設定を見直すよう勧めています。",
                "引いて",
                "4.2",
                "引く",
            ),
        ] {
            let findings = run(&SourceStance, md);
            assert_eq!(matched(md, &findings), [expected], "{md}");
            assert_eq!(text_metric(&findings[0], "item"), Some(item), "{md}");
            assert_eq!(
                text_metric(&findings[0], "subject"),
                Some("章・節の番号"),
                "{md}"
            );
            assert!(findings[0].message.contains(&format!("「{noun}」")), "{md}");
            assert_eq!(findings[0].severity, Severity::Info);
            assert_eq!(findings[0].signal, Some(Signal::Moderate), "{md}");
        }
        // 説明文の「直した後」の文は指摘しない
        for md in [
            "確認を省くと、入力の誤りを見逃します。",
            "引き継ぎはリレーのバトンと同じで、渡す側と受ける側の両方が手を伸ばします。",
        ] {
            assert!(run(&SourceStance, md).is_empty(), "{md}");
        }
    }

    #[test]
    fn signals_follow_the_subject_and_the_predicate() {
        use Signal::{Moderate, Strong};
        for (md, expected) in [
            // 強いのは、出典の語を主語にした態度の述語だけ
            (
                "本書は、確認を省くと入力の誤りを見逃すと強調しています。",
                vec![("強調し", "強調する", "出典の語", Strong)],
            ),
            (
                "著者は、会議を交差点にたとえています。",
                vec![("たとえて", "たとえる", "出典の語", Moderate)],
            ),
            (
                "記事では、古い格言を引いています。",
                vec![("引いて", "引く", "出典の語", Moderate)],
            ),
            // 章・節の番号が主語なら、態度の述語も中程度
            (
                "第3章では、確認を省かないよう強調しています。",
                vec![("強調し", "章・節の番号", "章・節の番号", Moderate)],
            ),
            (
                "10.2では、会議を交差点にたとえています。",
                vec![("たとえて", "たとえる", "章・節の番号", Moderate)],
            ),
            (
                "4節は、創業者の言葉を引く。",
                vec![("引く", "引く", "章・節の番号", Moderate)],
            ),
            // 同じ文の中でも、指摘ごとに付ける
            (
                "本書は危険を指摘し、制度を氷山にたとえています。",
                vec![
                    ("指摘し", "指摘する", "出典の語", Strong),
                    ("たとえて", "たとえる", "出典の語", Moderate),
                ],
            ),
            // 主語が 2 つあれば、述語に近いほうで決まる
            (
                "本書は、第3章では確認を強調しています。",
                vec![("強調し", "章・節の番号", "章・節の番号", Moderate)],
            ),
            (
                "第3章では、著者が確認を強調しています。",
                vec![("強調し", "強調する", "出典の語", Strong)],
            ),
        ] {
            let findings = run(&SourceStance, md);
            let found: Vec<_> = matched(md, &findings)
                .into_iter()
                .zip(&findings)
                .map(|(text, d)| {
                    (
                        text,
                        text_metric(d, "item").unwrap(),
                        text_metric(d, "subject").unwrap(),
                        d.signal.unwrap(),
                    )
                })
                .collect();
            assert_eq!(found, expected, "{md}");
            assert!(findings.iter().all(|d| d.severity == Severity::Info));
        }
        // ルールの既定の強さは、書評と読書メモで測ったルール全体の強さ
        assert_eq!(META.signal, Some(Strong));
    }

    #[test]
    fn excludes_numbers_that_are_not_chapters_or_sections() {
        for md in [
            // 版の番号 (直前が英数字・カタカナ・漢字・ピリオド。空白は飛ばして前の字を見る)
            "Python 3.12 では、型の注釈を強調しています。",
            "v2.1では、互換性の維持を強調しています。",
            "バージョン1.2では、移行の手順を強調しています。",
            "サーバー 3.2 では、設定の確認を強調しています。",
            "図1.2では、流れを川にたとえています。",
            // 名前に「の」でつないだ、「節」「項」「章」の付かない番号
            "Node.js の 22.3 では、古い設定に頼らないよう警告します。",
            "Pythonの3.12では、型の注釈を強調しています。",
            "サーバーの 3.2 では、設定の確認を強調しています。",
            "ver. の 2.1 では、互換性の維持を強調しています。",
            "Ｎｏｄｅの２２.３では、古い設定に頼らないよう警告します。",
            // 数字とピリオドの並びの途中から、番号を取り直さない
            "1.2.3.4では、流れを川にたとえています。",
            "1.2.3.4章では、流れを川にたとえています。",
            "A.1章では、チームを船にたとえています。",
            "A1章では、チームを船にたとえています。",
            "１．２章では、チームを船にたとえています。",
            // 「第」のない番号の直前が漢字
            "全12章では、チームを船にたとえています。",
            "全十二章は、チームを船にたとえています。",
            "計3節では、チームを船にたとえています。",
            // 主語が括弧の中
            "（10.2では、組織を船にたとえています）",
            "「第3章では、組織を船にたとえています」",
            // 漢数字は「章」の前の一〜十だけ。番号に続く「が」も数えない
            "第二節では、チームを船にたとえています。",
            "第百章では、チームを船にたとえています。",
            "第3章が、チームを船にたとえています。",
            "10.2が、チームを船にたとえています。",
        ] {
            assert!(run(&SourceStance, md).is_empty(), "{md}");
        }
        // 対になる、章・節の番号として数える形
        for (md, expected, noun) in [
            (
                "Node.js の 22.3 節では、古い設定に頼らないよう警告します。",
                "警告し",
                "22.3 節",
            ),
            (
                "Node.js の 22.3節では、古い設定に頼らないよう警告します。",
                "警告し",
                "22.3節",
            ),
            (
                "前章の 3.2 では、組織を船にたとえています。",
                "たとえて",
                "3.2",
            ),
            (
                "本書の3.2では、記録を残すよう念を押しています。",
                "念を押し",
                "3.2",
            ),
            (
                "付録の1章では、チームを船にたとえています。",
                "たとえて",
                "1章",
            ),
            (
                "続く12章では、チームを船にたとえています。",
                "たとえて",
                "12章",
            ),
            ("1.2.3では、流れを川にたとえています。", "たとえて", "1.2.3"),
        ] {
            let findings = run(&SourceStance, md);
            assert_eq!(matched(md, &findings), [expected], "{md}");
            assert!(findings[0].message.contains(&format!("「{noun}」")), "{md}");
            assert_eq!(
                text_metric(&findings[0], "subject"),
                Some("章・節の番号"),
                "{md}"
            );
        }
    }

    #[test]
    fn excludes_own_analogies_concessions_and_other_objects() {
        for md in [
            // 書き手自身のたとえ
            "この章は、たとえるなら旅の地図です。",
            "本書は、たとえると辞書に近い。",
            "この本は、たとえれば道具箱です。",
            "本書は、たとえて言えば道具箱です。",
            "この記事は、たとえていうなら入門の入門です。",
            "この資料は、たとえていえば下書きです。",
            "本書は、たとえてみれば旅の地図です。",
            "著者は、たとえてみると案内人に近い。",
            "本書は、例えるなら旅の地図です。",
            "この章は、喩えると辞書に近い。",
            "本書は、譬えて言えば道具箱です。",
            // 譲歩の副詞と、それに続く語 (表記ごと)
            "本書は、たとえ失敗しても続けるよう勧めています。",
            "著者は、たとえたった一度の失敗でも記録するよう勧めています。",
            "本書は、たとえたくさんの反対があっても進めるよう勧めています。",
            "著者は、たとえただの思いつきでも書き残すよう勧めています。",
            "本書は、たとえたとえ話であっても出典を書くよう勧めています。",
            "著者は、例えたった一度の失敗でも記録するよう勧めています。",
            "本書は、喩えたくさんの反対があっても進めるよう勧めています。",
            "著者は、譬えただの思いつきでも書き残すよう勧めています。",
            "本書は、例えたとえ話であっても出典を書くよう勧めています。",
            "本書は、たとえば手順書を例に挙げています。",
            // 目的語の合わない「引く」
            "本書は、重要な箇所に線を引くよう勧めています。",
            "この記事は、読者の注意を引く見出しを並べています。",
            "著者は、分からない語は辞書を引くと書いています。",
            "資料では、担当の順番を決めるためにくじを引いています。",
            "この本は、冒頭の逸話で興味を引きます。",
            "本書は、早めに手を引くよう勧めています。",
            // 目的語に「を」が続かない形と、列挙していない活用形
            "本書は、ことわざから引いた例を並べています。",
            "著者は、先人の言葉を引き合いに出しています。",
            "著者は、先人の言葉を二つ引いています。",
            // 「」の中の述語
            "著者は「組織を船にたとえる」という書き方を避けています。",
            "本書は「先人の言葉を引く」という節を設けています。",
            "第3章では「組織を船にたとえる」という見出しを置いています。",
            // 用語の紹介
            "本では、この空白を「余白」と呼んでいます。",
            "10.2では、この現象を「ゆり戻し」と呼んでいます。",
        ] {
            assert!(run(&SourceStance, md).is_empty(), "{md}");
        }
        // 譲歩の副詞に続く 4 つの語は、どの表記でも数えない
        for stem in ["たとえ", "例え", "喩え", "譬え"] {
            for rest in [
                "たくさんの反対があっても",
                "たった一度の失敗でも",
                "ただの思いつきでも",
                "たとえ話であっても",
            ] {
                let md = format!("本書は、{stem}{rest}記録するよう勧めています。");
                assert!(run(&SourceStance, &md).is_empty(), "{md}");
            }
        }
        // 「たとえた」に「だけ」が続く形は、譲歩の「たとえただ」と字面が同じなので拾えない
        assert!(
            run(
                &SourceStance,
                "本書は組織を船にたとえただけでなく、航路まで示しています。"
            )
            .is_empty()
        );
        // 譲歩の「たとえ」と紛れない過去形は数える
        for (md, expected) in [
            ("著者は、締め切りを坂道にたとえた。", "たとえた"),
            (
                "本書は、会議を交差点に例えたうえで、進め方を示します。",
                "例えた",
            ),
        ] {
            assert_eq!(matched(md, &run(&SourceStance, md)), [expected], "{md}");
        }
    }

    #[test]
    fn excludes_negations_and_wishes_after_analogies_and_citations() {
        for md in [
            // 打ち消し
            "本書は、組織を機械にたとえていない。",
            "著者は、組織を機械にたとえてはいません。",
            "この章は、組織を機械に例えていなかった。",
            "本書では、組織は機械にたとえられない。",
            "本書では、組織は機械に喩えられません。",
            "本書では、組織は機械に譬えられなかった。",
            "本書では、組織は機械にたとえられていない。",
            "第3章では、記憶は引き出しに例えられてはいません。",
            "この章では、記憶が引き出しに喩えられていなかった。",
            "資料では、流れが川に譬えられてはいない。",
            "本書は、先人の言葉を引いていない。",
            "著者は、古いことわざを引いてはいません。",
            "この論文は、先行する報告の一節を引いていなかった。",
            // 願望
            "著者は、組織を機械にたとえたい。",
            "著者は、組織を機械にたとえたくない。",
            "著者は、組織を機械に例えたかった。",
            "著者は、何でも機械にたとえたがる。",
            "著者は、組織を機械に喩えたがらない。",
        ] {
            assert!(run(&SourceStance, md).is_empty(), "{md}");
        }
        // 対になる、打ち消しでも願望でもない形
        for (md, expected) in [
            ("本書は、組織を機械にたとえている。", "たとえて"),
            (
                "著者は、組織を機械にたとえてはいるが、違いも述べる。",
                "たとえて",
            ),
            ("本書では、組織が機械にたとえられています。", "たとえられ"),
            ("著者は、組織を機械にたとえた。", "たとえた"),
            ("本書は、先人の言葉を引いている。", "引いて"),
            (
                "著者は、古いことわざを引いてはいるが、出典を書いていない。",
                "引いて",
            ),
        ] {
            let findings = run(&SourceStance, md);
            assert_eq!(matched(md, &findings), [expected], "{md}");
            assert_eq!(findings[0].signal, Some(Signal::Moderate), "{md}");
        }
    }

    #[test]
    fn excludes_named_lines_but_keeps_quoted_sayings() {
        for md in [
            "本書は、線「A」を引く手順を示しています。",
            "本書は、補助線「A」を引く手順を示しています。",
            "この資料では、直線『L』を引いて交点を求めます。",
            "著者は、下線 「重要」を引いた箇所を読み返すよう勧めています。",
            // 中に別のかぎ括弧があっても、対応する開きの前を見る
            "本書は、補助線「『A』の延長」を引く手順を示しています。",
            "本書は、補助線「辺「A」の延長」を引く手順を示しています。",
        ] {
            assert!(run(&SourceStance, md).is_empty(), "{md}");
        }
        // 開きかぎ括弧の前が「線」で終わらなければ、字種を問わずに数える
        for md in [
            "本書は、ことわざ「急がば回れ」を引いて、確認を省かないよう勧めています。",
            "著者は、格言「時は金なり」を引いて、会議を短くするよう勧めています。",
            "本書は、路線図の説明に「乗り換えは一度まで」を引いています。",
            // 線の名前のあとの、別の引用
            "著者は、補助線「A」の説明に続けて『静かな朝』を引いています。",
            // 対応する開きのない閉じかぎ括弧
            "著者は、補助線の説明に続けて静かな朝」を引いています。",
        ] {
            let findings = run(&SourceStance, md);
            assert_eq!(matched(md, &findings), ["引いて"], "{md}");
            assert_eq!(text_metric(&findings[0], "item"), Some("引く"), "{md}");
        }
    }

    #[test]
    fn excludes_announcements_about_the_writers_own_text() {
        for md in [
            "この記事では、キャッシュを水道にたとえて、順に説明します。",
            "本論文では、処理の流れを川にたとえて解説する。",
            // 自分の文書を指す主語と、結びの形ごと
            "この記事では、キャッシュを水道にたとえて説明します。",
            "本記事では、権限の仕組みを鍵束にたとえて解説していきます。",
            "この資料では、移行の手順を引っ越しにたとえて紹介してみます。",
            "本資料では、障害対応を火消しにたとえて説明しましょう。",
            "このドキュメントでは、設定の階層を引き出しにたとえて考えてみます。",
            "本ドキュメントでは、処理の流れを川にたとえてみましょう。",
            "この論文では、先行する報告の一節を引いて見ていきます。",
            "本論文では、古いことわざを引いていきましょう。",
            // 漢字の表記と、句点のない文末・句点でない文末記号
            "この記事では、キャッシュを水道に例えて説明します。",
            "この記事では、キャッシュを水道に喩えてみます。",
            "この記事では、キャッシュを水道に譬えていきます",
            "この記事は、キャッシュを水道にたとえて説明します！",
        ] {
            assert!(run(&SourceStance, md).is_empty(), "{md}");
        }
        for (md, expected) in [
            // 結びが予告の形だけでない
            (
                "この記事では、キャッシュを水道にたとえて説明しています。",
                "たとえて",
            ),
            (
                "この記事では、キャッシュを水道にたとえています。",
                "たとえて",
            ),
            (
                "この記事では、キャッシュを水道にたとえて説明しますが、例外もあります。",
                "たとえて",
            ),
            (
                "この論文では、先行する報告の一節を引いて検討します。",
                "引いて",
            ),
            // て形でない
            ("この記事は、キャッシュを水道に例えます。", "例えます"),
            // 主語が自分の文書を指す形でない
            ("著者は、キャッシュを水道にたとえて説明します。", "たとえて"),
            (
                "本書では、キャッシュを水道にたとえて説明します。",
                "たとえて",
            ),
            (
                "この章では、キャッシュを水道にたとえて説明します。",
                "たとえて",
            ),
            (
                "記事では、キャッシュを水道にたとえて説明します。",
                "たとえて",
            ),
            (
                "この記事の筆者は、キャッシュを水道にたとえて説明します。",
                "たとえて",
            ),
            (
                "第3章では、キャッシュを水道にたとえて説明します。",
                "たとえて",
            ),
            (
                "10.2では、キャッシュを水道にたとえて説明します。",
                "たとえて",
            ),
        ] {
            assert_eq!(matched(md, &run(&SourceStance, md)), [expected], "{md}");
        }
        // 除くのは候補ごとで、同じ文の別の述語の指摘は残る
        let md = "この記事では、確認の大切さを強調し、手順を料理にたとえて説明します。";
        assert_eq!(matched(md, &run(&SourceStance, md)), ["強調し"]);
    }

    #[test]
    fn periods_in_a_number_do_not_split_the_sentence_or_the_window() {
        // 番号の中のピリオドで文が切れると、主語と述語が別の文になって指摘が出ない
        let md = "10.2.1では、制度を氷山にたとえています。";
        let findings = run(&SourceStance, md);
        assert_eq!(matched(md, &findings), ["たとえて"]);
        assert!(findings[0].message.contains("「10.2.1」"));
        assert_eq!(&md[findings[0].context.unwrap().range()], md);
        // 番号のあとに出典の語があれば、述語に近いそちらを主語にする
        let md = "10.2.1では、著者が制度を氷山にたとえています。";
        let findings = run(&SourceStance, md);
        assert_eq!(matched(md, &findings), ["たとえて"]);
        assert!(findings[0].message.contains("「著者」"));
        assert_eq!(text_metric(&findings[0], "subject"), Some("出典の語"));
        assert_eq!(&md[findings[0].context.unwrap().range()], md);
        // 40 字の窓は、番号に続く助詞の終わりから数える
        let inside = format!("10.2.1では{}強調する。", "あ".repeat(39));
        let outside = format!("10.2.1では{}強調する。", "あ".repeat(40));
        assert_eq!(matched(&inside, &run(&SourceStance, &inside)), ["強調する"]);
        assert!(run(&SourceStance, &outside).is_empty());
    }

    #[test]
    fn measures_the_window_to_the_verb_of_a_citation() {
        // 「引く」は、目的語ではなく動詞の始まりまでを 40 字の窓で測る
        let inside = format!("資料は{}言葉を引く。", "あ".repeat(36));
        let outside = format!("資料は{}言葉を引く。", "あ".repeat(37));
        assert_eq!(matched(&inside, &run(&SourceStance, &inside)), ["引く"]);
        assert!(run(&SourceStance, &outside).is_empty());
    }

    #[test]
    fn new_subjects_and_predicates_follow_the_scope() {
        let md = "# 第3章では船にたとえる\n\n- 10.2では、組織を船にたとえています。\n\n> 本書は、古いことわざを引いています。\n";
        assert!(run(&SourceStance, md).is_empty());
        let all = run_with(
            &SourceStance,
            md,
            Options {
                scope: Scope::ALL,
                ..Options::default()
            },
        );
        assert_eq!(matched(md, &all), ["たとえて", "引いて"]);
        assert!(
            all.iter()
                .all(|d| d.severity == Severity::Info && d.signal == Some(Signal::Moderate))
        );
    }

    #[test]
    fn distinguishes_the_writer_and_the_target_of_an_analogy() {
        for md in [
            "本書はよく旅行案内にたとえられます。",
            "著者が名将に例えられた理由を調べた。",
            "本書は、たとえたまにしか使わなくても練習を勧める。",
            "著者は道を選んだが、私は山登りにたとえた。",
            "本書は道を選んだが、私たちは別の例を引く。",
        ] {
            assert!(run(&SourceStance, md).is_empty(), "{md}");
        }
        let md = "本書は備えを説くが、筆者は速さを強調したい。";
        assert_eq!(matched(md, &run(&SourceStance, md)), ["説く"]);
        let md = "著者は「ここで、私は待つ」を引いている。";
        assert_eq!(matched(md, &run(&SourceStance, md)), ["引いて"]);
    }

    #[test]
    fn keeps_the_nearest_unquoted_subject_across_many_clauses() {
        let clause = "本書では「著者は『第3章では』と強調した」と指摘し、第4章では例を引き、";
        let text = clause.repeat(512);
        let found = SourceStance::find(&text);
        assert_eq!(found.len(), 1024);
        for pair in found.as_chunks::<2>().0 {
            assert_eq!((pair[0].noun, pair[0].item), ("本書", "指摘する"));
            assert_eq!((pair[1].noun, pair[1].item), ("第4章", "引く"));
        }
    }

    #[test]
    fn flags_the_cited_lines_in_tech_and_general() {
        use Signal::{Moderate, Strong};
        let md = "本では「道は歩く人がつくる」という言葉を引いています（9.2）。\n\
                  \n\
                  この章では、記憶を引き出しにたとえています。\n\
                  \n\
                  10.2では、作業の流れを水車にたとえています。\n\
                  \n\
                  本書は、ことわざの「急がば回れ」を引いて、確認を省かないよう勧めています。\n\
                  \n\
                  本書は、確認を省くと入力の誤りを見逃すと強調しています。\n\
                  \n\
                  本では、この空白を「余白」と呼んでいます。\n";
        for genre in [Genre::Tech, Genre::General] {
            let engine = Engine::new(EngineOptions {
                genre,
                selection: Selection {
                    only: Some(vec!["P25".into()]),
                    ..Selection::default()
                },
                ..EngineOptions::default()
            })
            .unwrap();
            let report = engine.lint(Document::markdown(md));
            let found: Vec<_> = report
                .diagnostics
                .iter()
                .map(|d| {
                    (
                        report.doc.line_col(d.span.start).0,
                        &md[d.span.range()],
                        text_metric(d, "subject"),
                        d.signal,
                    )
                })
                .collect();
            assert_eq!(
                found,
                [
                    (1, "引いて", Some("出典の語"), Some(Moderate)),
                    (3, "たとえて", Some("出典の語"), Some(Moderate)),
                    (5, "たとえて", Some("章・節の番号"), Some(Moderate)),
                    (7, "引いて", Some("出典の語"), Some(Moderate)),
                    (9, "強調し", Some("出典の語"), Some(Strong)),
                ],
                "{genre}"
            );
            assert!(report.diagnostics.iter().all(|d| d.rule_id == "P25"));
        }
    }
}
