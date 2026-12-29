//! リズム・統計系ルール (`R` で始まる ID)。
//!
//! 文や段落をまたいだ集計で、機械的に均された文章のリズムを拾う。統計の母集団は
//! 地の文 ([`crate::document::Document::prose_sentences`]) で、校正に使った条件
//! (見出し・リスト・引用・表を除いた本文) に合わせている。改行で並べた「ラベル: 値」の行
//! ([`crate::document::Sentence::label_value`]) も母集団に入れない。
//! R21 だけは、見出しと独立した短い段落を対象にする。R22 は既定では随筆だけで動き (明示的に有効にすればほかのジャンルでも動く)、地の文を約 1,300 字の窓に分けて数える。

mod action_closer;
mod antithesis;
mod buried_list;
mod burstiness;
mod cleft;
mod commas;
mod duplicates;
mod endings;
mod future_closer;
mod guide_density;
mod leads;
mod length;
mod nominal_lists;
mod overcorrection;
mod paragraphs;
mod phrase_cluster;
mod self_answer;
mod slogans;
mod style;
mod triads;

use crate::diagnostic::Span;
use crate::document::{Block, Document, MarkKind, Sentence};
use crate::genre::Genre;
// 子のモジュール (`rhythm/*.rs`) は、設定項目の補助関数を `super::` から読む
use crate::rules::{Rule, option_count, option_f64_in, unknown_option};
// 各ルールは `super::` から使う (文末と体言止めの判定は `noslop diff` と共有する)
use crate::text::{is_nominal_ending, is_nounish, strip_sentence_end};

/// リズム・統計系の組み込みルール。
pub fn rules(genre: Genre) -> Vec<Box<dyn Rule>> {
    vec![
        Box::new(burstiness::LowBurstiness::new(genre)),
        Box::new(endings::RepetitiveEnding::new(genre)),
        Box::new(length::LongSentence::new(genre)),
        Box::new(buried_list::BuriedList::new(genre)),
        Box::new(antithesis::AntithesisRepetition::new(genre)),
        Box::new(endings::NoNominalEnding::new(genre)),
        Box::new(paragraphs::UniformParagraphs::new(genre)),
        Box::new(leads::RepeatedSentenceLead::new(genre)),
        Box::new(paragraphs::ParagraphLeadConjunction::new(genre)),
        Box::new(cleft::CleftBecause::new(genre)),
        Box::new(self_answer::SelfAnswer::new(genre)),
        Box::new(overcorrection::Overcorrection::new(genre)),
        Box::new(commas::CommaProfile::new(genre)),
        Box::new(duplicates::DuplicatePassage::default()),
        Box::new(future_closer::FormulaicFutureCloser),
        Box::new(triads::RepeatedEvaluativeTriad::default()),
        Box::new(guide_density::GuideClicheDensity::default()),
        Box::new(nominal_lists::RepeatedNominalList::default()),
        Box::new(action_closer::ClosingCallToAction),
        Box::new(style::MixedWritingStyle::default()),
        Box::new(slogans::RepeatedShortSlogan::default()),
        Box::new(phrase_cluster::EssayPhraseCluster::default()),
    ]
}

/// 本文の末尾まで確認し、文書の結びに当たる日本語の地の文を返す。
///
/// 本文の範囲 ([`Document::body`]) の終わりまでに、空白のほかの原文 (コードブロック・区切り線など)
/// がなければ結びとみなす。本文全体を ```` ```markdown ```` で包んだ文書の閉じのフェンスは、本文の
/// 外にあるので結びを妨げない。
fn final_prose_sentence(doc: &Document) -> Option<(&Sentence, &Block)> {
    let last = doc.sentences.last()?;
    let block = &doc.blocks[last.block];
    let body_end = doc.body.range.end.max(block.span.end);
    (last.japanese
        && block.is_prose()
        && last.block + 1 == doc.blocks.len()
        && doc.source[block.span.end..body_end].trim().is_empty())
    .then_some((last, block))
}

/// 指定した原文の範囲に、リンク・コード・数式・画像が重なるか。
fn has_embedded_content(block: &Block, span: Span) -> bool {
    block.marks.iter().any(|m| {
        m.span.start < span.end
            && span.start < m.span.end
            && matches!(
                m.kind,
                MarkKind::Link | MarkKind::Code | MarkKind::Math | MarkKind::Image
            )
    })
}

/// 間に別の内容を挟まない、日本語の地の文の組。
///
/// 対象外の文を先に除くと英文や見出しを飛び越すため、全文の隣接を先に見る。
/// コードや HTML などブロックに残らない内容は、ブロック間の原文で確かめる。
fn adjacent_prose_pairs(doc: &Document) -> impl Iterator<Item = (&Sentence, &Sentence)> {
    doc.sentences.windows(2).filter_map(|pair| {
        let (first, second) = (&pair[0], &pair[1]);
        let (previous, next) = (&doc.blocks[first.block], &doc.blocks[second.block]);
        let adjacent = first.block == second.block
            || (first.block + 1 == second.block
                && doc.source[previous.span.end..next.span.start]
                    .trim()
                    .is_empty());
        (first.japanese && second.japanese && previous.is_prose() && next.is_prose() && adjacent)
            .then_some((first, second))
    })
}

/// 平均と母標準偏差。空なら `None`。
fn mean_sd(values: &[f64]) -> Option<(f64, f64)> {
    if values.is_empty() {
        return None;
    }
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let var = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
    Some((mean, var.sqrt()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostic::{Lane, Severity, Signal};
    use crate::document::Document;
    use crate::rules::RuleContext;
    use crate::rules::testing::{self, assert_measures_agree};

    /// measure を実装しているルール。R10・R11・R15・R19 は閾値を持たない。
    const MEASURED: [&str; 18] = [
        "R01", "R02", "R03", "R04", "R05", "R06", "R07", "R08", "R09", "R12", "R13", "R14", "R16",
        "R17", "R18", "R20", "R21", "R22",
    ];

    fn rule_by_id(id: &str) -> Box<dyn Rule> {
        rules(Genre::General)
            .into_iter()
            .find(|r| r.meta().id == id)
            .unwrap_or_else(|| panic!("{id} がありません"))
    }

    #[test]
    fn repetition_positions_stay_in_order_without_copying_large_groups() {
        for (id, paragraph, count_key) in [
            ("R05", "今日は雨ではなく晴れです。", "count"),
            ("R08", "明日の予定を確認した。", "count"),
            ("R09", "また、扉を開けた。", "conjunction_paragraphs"),
        ] {
            let rule = rule_by_id(id);
            let unit = format!("{paragraph}\n\n");
            for n in [64, 65, 256] {
                let md = unit.repeat(n);
                let ds = testing::run(&*rule, &md);
                assert_eq!(ds.len(), n, "{id}");
                let spans: Vec<_> = ds.iter().map(|d| d.span).collect();
                for (i, d) in ds.iter().enumerate() {
                    assert_eq!(d.span.start, i * unit.len() + spans[0].start, "{id}");
                    assert_eq!(d.span.end, i * unit.len() + spans[0].end, "{id}");
                    assert_eq!(d.metrics[count_key], n.into());
                    if n <= 64 || i == 0 {
                        assert_eq!(d.related, spans);
                        assert!(!d.metrics.contains_key("related_omitted"));
                    } else {
                        assert_eq!(d.related, [spans[0], spans[i]]);
                        assert_eq!(d.metrics["related_omitted"], (n - 2).into());
                    }
                }
                #[cfg(feature = "cli")]
                {
                    let last = ds.last().unwrap();
                    assert!(crate::changed::touches(last, &[last.span]));
                    assert!(!crate::changed::touches(last, &[spans[0]]));
                    let mut kept = ds;
                    crate::diagnostic::Diagnostic::retain_with_related(&mut kept, |d| {
                        crate::changed::touches(d, &[spans[2], spans[n - 1]])
                    });
                    assert_eq!(kept.len(), 2);
                    assert_eq!(kept[0].related, spans);
                    assert!(!kept[0].metrics.contains_key("related_omitted"));
                    assert_eq!(kept[1].span, spans[n - 1]);
                }
            }
        }
    }

    #[test]
    fn sentence_pair_rules_do_not_skip_intervening_content() {
        for (id, first, second) in [
            (
                "R10",
                "これは運用上の問題だ。",
                "なぜなら、記録が残らないからだ。",
            ),
            (
                "R11",
                "なぜ記録が残らないのか？",
                "理由は、保存先を指定していないからだ。",
            ),
        ] {
            let rule = rule_by_id(id);
            for separator in [
                "\n\n## 別の話題\n\n",
                "\n\n- 点検を終えた。\n\n",
                "\n\n> 点検を終えた。\n\n",
                "\n\n| 項目 |\n| --- |\n| 点検 |\n\n",
                "\n\n```text\n点検を終えた。\n```\n\n",
                "\n\n<div>別の話題</div>\n\n",
                "\n\n<!-- 注記 -->\n\n",
                "\n\n![図](figure.png)\n\n",
                "\n\n---\n\n",
                "\n\nNo records were found.\n\n",
                "No records were found. ",
            ] {
                let md = format!("{first}{separator}{second}\n");
                assert!(testing::run(rule.as_ref(), &md).is_empty(), "{id}: {md}");
            }
            // 空白だけの段落間と、装飾された文の間は隣接とみなす。
            for md in [
                format!("{first}\n\n{second}\n"),
                format!("**{first}**\n\n**{second}**\n"),
                format!("{first}\r\n\r\n{second}\r\n"),
                format!("{first}\n\n\n\n{second}\n"),
                format!("{first}\n{second}\n"),
            ] {
                assert_eq!(testing::run(rule.as_ref(), &md).len(), 1, "{id}: {md}");
            }
        }
    }

    /// 同じ長さの文を並べた段落。
    fn lengths(lengths: &[usize]) -> String {
        lengths
            .iter()
            .map(|&n| format!("{}。", "文".repeat(n)))
            .collect::<String>()
            + "\n"
    }

    /// 述語で終わる、指定した長さ (「あ」の数) の文を並べた段落。
    fn predicate_lengths(lengths: &[usize]) -> String {
        lengths
            .iter()
            .map(|&n| format!("{}た。", "あ".repeat(n)))
            .collect::<String>()
            + "\n"
    }

    /// 動詞で終わる文を `chars` 字ぶん以上並べた本文 (体言止めなし)。
    fn verb_only(chars: usize) -> String {
        let sentence = "担当者が毎朝の点検で見つけた不具合を記録して上長に報告した。";
        let per = crate::text::reading_length(sentence);
        sentence.repeat(chars / per + 1) + "\n"
    }

    fn repeated_lead(lead: &str, n: usize) -> String {
        (0..n)
            .map(|i| format!("{lead}{i}番目の手順を確かめた。"))
            .collect::<String>()
            + "\n"
    }

    /// 指摘する例・しない例をひととおり含む文書。
    fn samples() -> Vec<String> {
        let mut varied = Vec::new();
        for i in 0..24 {
            varied.push([4, 60, 25][i % 3]);
        }
        let contrast = |fillers: usize| {
            let mut s = String::from(
                "これは通知ではなく、仕組みだ。\n\n手順ではなく、考え方を示す。\n\n速さだけでなく、正確さも求められる。\n\n",
            );
            for i in 0..fillers {
                s.push_str(&format!("補足の文をここに{i}つ目として置いた。"));
            }
            s.push('\n');
            s
        };
        let alternating: Vec<usize> = (0..20).map(|i| [10, 40][i % 2]).collect();
        let clustered: Vec<usize> = (0..20).map(|i| 10 + (i / 5) * 10).collect();
        vec![
            // R22 (同じ窓の 2 系統と、1 系統だけの例)
            "駅の階段の途中で立ち止まった。\n\n空は静かに暮れていった。\n".into(),
            "駅の階段の途中で立ち止まった。\n".into(),
            // R21 (短い宣言の反復と、回数が足りない例)
            "## 点検を、仕組みで続ける\n\n小さな記録が示す、次の一手\n\n待っている間に、機会は失われる\n".into(),
            "点検を、仕組みで続ける\n\n小さな記録が示す、次の一手\n".into(),
            String::new(),
            "# 見出しだけ\n".to_string(),
            "- 項目。\n- 項目。\n- 項目。\n- 項目。\n".to_string(),
            // R20
            "設定を読み込みます。項目を確認します。処理を開始する。結果を表示する。".into(),
            "設定を読み込みます。項目を確認します。処理を開始する。".into(),
            // R01
            (0..22)
                .map(|i| format!("担当者が手順書の{}番目の項目を読んで確かめた。", i % 10))
                .collect::<String>()
                + "\n",
            lengths(&varied),
            lengths(&[20; 15]),
            lengths(&[20; 9]),
            // R02
            "在庫を数えています。差異を集計しています。原因を調べています。\n".to_string(),
            "成果物の評価。担当者の確認。期限の設定。\n".to_string(),
            "これは重要な課題です。対応は来月です。担当はまだ未定です。\n".to_string(),
            // R03
            format!("{}。{}。\n", "長".repeat(95), "長".repeat(40)),
            format!("{}。\n", "長".repeat(90)),
            // R04
            "本機能は、監視対象のサーバーから集めたログの収集、しきい値を超えたかどうかの判定、当番の担当者への通知、対応履歴の記録を自動で行います。\n".to_string(),
            "来月の説明会に向けて、会場の手配を担当する総務部との予算の調整、講師の先生方の移動を含めた日程の調整、当日の受付と誘導を担う担当者の確認を、今週中に終えておく必要があります。\n".to_string(),
            "予算、日程、担当者の確認を行います。\n".to_string(),
            // R05 (重大・情報になる比率と、下限の比率に届かない例・回数が足りない例)
            contrast(7),
            contrast(117),
            contrast(200),
            "これは通知ではなく、仕組みだ。手順ではなく、考え方を示す。\n".to_string(),
            // R06
            verb_only(2100),
            verb_only(1200),
            verb_only(2100) + "\n残る課題は夜間の一次対応。\n",
            // R07 (そろった段落・ばらつく段落と、1 文ごとに段落を分けた判定の対象外の例)
            "最初の文を書いた。次の文を書いた。最後の文を書いた。\n\n".repeat(4),
            "一文だけの段落。\n\n一つ目。二つ目。三つ目。四つ目。五つ目。\n\n二文の段落。もう一文。\n\n一つ目。二つ目。三つ目。四つ目。五つ目。六つ目。\n".to_string(),
            "一文の段落を書いた。\n\n".repeat(6),
            // R08
            repeated_lead("また、", 6),
            repeated_lead("また、", 5),
            // R09
            "結論から書く。\n\nしかし、例外もある。\n\nまた、費用の問題もある。\n\n最後に日程を決めた。\n".to_string(),
            "一段落目。\n\n二段落目。\n\n三段落目。\n\n四段落目。\n\nしかし、五段落目。\n".to_string(),
            "しかし、一段落目。\n\n二段落目。\n".to_string(),
            // R12 (長短の交互・体言止めの多さ)
            predicate_lengths(&alternating),
            predicate_lengths(&clustered),
            "申請の窓口を一本化した。理由は単純。締め日が部署ごとに違った。結果は良好。差し戻しは減った。次の課題は夜間の対応。担当者も増やした。問い合わせは半分。記入例も添えた。効果は明白。\n".to_string(),
            "申請の窓口を一本化した。理由は単純。締め日が部署ごとに違った。差し戻しは減った。次の課題は夜間の対応。担当者も増やした。問い合わせは半分に減った。記入例も添えた。効果ははっきり出た。来月も続ける。\n".to_string(),
            // R13 (読点の多さ)
            "今回は、申請の手順を、担当者ごとに、分けて説明します。".repeat(20) + "\n",
            "今回は申請の手順を、担当者ごとに分けて説明します。".repeat(20) + "\n",
            "申請は来週です。".repeat(20) + "\n",
            // R14 (長い重複と短い重複)
            "申請書は提出前に担当者が記入漏れと添付資料の不足を確認してください。\n\n".repeat(2),
            "受付は九時です。\n\n".repeat(2),
            // R16 (三項列挙の反復と単発)
            "操作は速く、柔軟で、直感的です。導入で効率、品質、成長を支えます。運用で信頼、安心、価値を届けます。\n".into(),
            "操作は速く、柔軟で、直感的です。\n".into(),
            // R18 (辞書なしでも拾える名詞句の反復と単発)
            "早朝の冷気、駅の階段、店の看板。".repeat(2),
            "早朝の冷気、駅の階段、店の看板。".into(),
            // R17 (密集と、字数を満たすが密度の低い本文)
            "すべて変える必要はありません。手順の確認が大切です。誤りを見つけやすくなります。".repeat(50),
            format!("すべて変える必要はありません。手順の確認が大切です。誤りを見つけやすくなります。{}", "記録を読んだ。".repeat(300)),
        ]
    }

    #[test]
    fn measures_agree_with_check() {
        let docs: Vec<Document> = samples().into_iter().map(Document::markdown).collect();
        for rule in rules(Genre::General) {
            let id = rule.meta().id;
            if !MEASURED.contains(&id) {
                assert!(
                    docs.iter()
                        .all(|d| rule.measure(&RuleContext::new(d)).is_empty()),
                    "{id}: measure を実装したら MEASURED に足してください"
                );
                continue;
            }
            let agreement = assert_measures_agree(|| rule_by_id(id), &docs);
            assert!(agreement.fired > 0, "{id}: 指摘する例がありません");
            // R18 の既定値は許される最小値なので、測定対象はすべて発火する。
            // 閾値を上げたときの非発火は、辞書ありのルール別テストで確かめる。
            if id != "R18" {
                assert!(
                    agreement.quiet > 0,
                    "{id}: 値を測れて指摘しない例がありません"
                );
            }
            // 重大度の切り替えを決める閾値を持つのは R05 の error_above だけ
            let switches: &[Severity] = if id == "R05" { &[Severity::Error] } else { &[] };
            assert_eq!(agreement.switches, switches, "{id}");
        }
    }

    #[test]
    fn mean_sd_is_population() {
        let (m, sd) = mean_sd(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]).unwrap();
        assert!((m - 5.0).abs() < 1e-9);
        assert!((sd - 2.0).abs() < 1e-9);
        assert!(mean_sd(&[]).is_none());
    }

    #[test]
    fn rule_ids_are_in_order() {
        let ids: Vec<_> = rules(Genre::General).iter().map(|r| r.meta().id).collect();
        let expected: Vec<String> = (1..=22).map(|n| format!("R{n:02}")).collect();
        assert_eq!(ids, expected);
    }

    /// 手掛かりの強さは、人の文書 440 本と生成文書 390 本で測った反応率から決めた値
    /// (測れないものは中程度)。読みやすさのレーンのルールは持たない。
    #[test]
    fn lanes_and_signals_follow_the_calibration() {
        for genre in Genre::ALL {
            for rule in rules(genre) {
                let m = rule.meta();
                let signal = match m.id {
                    "R01" | "R05" | "R07" | "R09" | "R17" | "R18" | "R22" => Some(Signal::Strong),
                    "R06" | "R10" | "R15" | "R16" | "R19" | "R21" => Some(Signal::Moderate),
                    "R08" | "R11" | "R12" | "R13" => Some(Signal::Weak),
                    _ => None,
                };
                assert_eq!(m.signal, signal, "{} ({genre})", m.id);
                let lane = if signal.is_some() {
                    Lane::Slop
                } else {
                    Lane::Readability
                };
                assert_eq!(m.lane, lane, "{}", m.id);
            }
        }
    }

    /// 説明は 5 つの見出しと直す前・直した後の例を持つ。AI 臭さのレーンのルールは根拠に
    /// 手掛かりの強さを書き、読みやすさのレーンのルールは書かない。実行の区分 (試験的) は書かない。
    #[test]
    fn metas_follow_the_explanation_template() {
        for rule in rules(Genre::General) {
            let m = rule.meta();
            for section in [
                "### 何を見るか",
                "### なぜ問題か",
                "### 直し方",
                "### 例",
                "### 根拠",
            ] {
                assert!(m.explanation.contains(section), "{} {section}", m.id);
            }
            assert!(m.explanation.contains("- 直す前: "), "{}", m.id);
            assert!(m.explanation.contains("- 直した後: "), "{}", m.id);
            assert!(!m.summary.contains('\n'), "{}", m.id);
            for text in [m.summary, m.explanation] {
                assert!(!text.contains("実験的"), "{}: {text}", m.id);
            }
            let basis = m.explanation.split("### 根拠").nth(1).unwrap_or_default();
            match m.signal {
                Some(signal) => {
                    assert!(basis.contains("手掛かりの強さ"), "{}", m.id);
                    assert!(basis.contains(signal.level_ja()), "{}", m.id);
                }
                None => assert!(!m.explanation.contains("手掛かりの強さ"), "{}", m.id),
            }
        }
    }
}
