//! CLI の統合テスト。
//!
//! 組み込みルールの増減に左右されないよう、件数を確かめるテストは設定ファイルの
//! 独自ルール (`X01`) と `--only-rules` を使う。

use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use assert_cmd::Command;
use noslop::dictionaries::{DICTIONARIES, RECOMMENDED};
use predicates::prelude::*;
use tempfile::TempDir;

const CONFIG: &str = r#"
[[custom]]
id = "X01"
name = "TEAM_TERM"
pattern = "ユーザー様"
message = "「ユーザー様」ではなく「利用者」と書きます"
hint = "用語集の表記に合わせてください"
severity = "warning"
"#;

const DOC_WITH_TERM: &str =
    "# 利用案内\n\n新しい機能はユーザー様の声から生まれました。\n\n問題のない段落です。\n";
const DOC_CLEAN: &str = "# メモ\n\n今日は晴れた。散歩に出かけた。\n";

#[test]
fn repeated_short_slogans_run_by_default_and_do_not_count_fragments() {
    let source = "## 点検を、仕組みで続ける\n\n小さな記録が示す、次の一手\n\n待っている間に、機会は失われる\n";
    for filename in ["sample.md", "sample.txt"] {
        let input = if filename.ends_with(".txt") {
            source.replace("## ", "")
        } else {
            source.to_string()
        };
        let output = noslop()
            .args([
                "check",
                "-",
                "--stdin-filename",
                filename,
                "--no-config",
                "--no-dict",
                "--genre",
                "tech",
                "--format",
                "json",
            ])
            .write_stdin(input.as_str())
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        let report = json(&output);
        assert_eq!(rule_count(&report, "R21"), 3, "{filename}");
        for d in report["files"][0]["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["ruleId"] == "R21")
        {
            assert_eq!(d["severity"], "info");
            assert_eq!(d["signal"], "moderate");
            assert!(d.get("status").is_none());
        }
    }
    let fragments = "const A: &str = \"点検を、仕組みで続ける\";\nconst B: &str = \"小さな記録が示す、次の一手\";\nconst C: &str = \"待っている間に、機会は失われる\";\n";
    let output = noslop()
        .args([
            "check",
            "-",
            "--stdin-filename",
            "sample.rs",
            "--no-config",
            "--no-dict",
            "--only-rules",
            "R21",
            "--format",
            "json",
        ])
        .write_stdin(fragments)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert_eq!(rule_count(&json(&output), "R21"), 0);
}

#[test]
fn html_line_breaks_lint_following_prose_at_original_positions() {
    let phrase = "非常に重要";
    for filename in ["sample.md", "sample.html"] {
        for tag in ["<br>", "<br/>", "<br />", "<BR>", "<br class=\"line\">"] {
            for template in [
                "<p>前の文。{br}この案は非常に重要です。</p>",
                "<div>前の行{br}この案は非常に重要です。</div>",
                "<p>前の行{br}この案は非常に重要です。{br}別の案も非常に重要です。</p>",
                "<p>この案は非常に重要です。{br}次の行</p>",
                "<p>前の行{br}続き<span>この案は非常に重要です。</span></p>",
                "前の行{br}この案は非常に重要です。",
                "<html><body><p>前の行{br}この案は非常に重要です。</p></body></html>",
                "<p>前の行{br}\n  この案は非常に重要です。</p>",
                "<p>前の行{br}{br}この案は非常に重要です。</p>",
                "<p>前の行{br}この案は非常に重要です。",
            ] {
                let source = template.replace("{br}", tag);
                let output = noslop()
                    .args([
                        "check",
                        "-",
                        "--stdin-filename",
                        filename,
                        "--no-config",
                        "--no-dict",
                        "--only-rules",
                        "P06",
                        "--format",
                        "json",
                    ])
                    .write_stdin(source.as_str())
                    .assert()
                    .success()
                    .get_output()
                    .stdout
                    .clone();
                let report = json(&output);
                let diagnostics = report["files"][0]["diagnostics"].as_array().unwrap();
                let expected: Vec<_> = source.match_indices(phrase).collect();
                assert_eq!(
                    diagnostics.len(),
                    expected.len(),
                    "{filename}: {source}: {report}"
                );
                for (diagnostic, (start, _)) in diagnostics.iter().zip(expected) {
                    assert_eq!(diagnostic["ruleId"], "P06");
                    for (endpoint, offset) in [("start", start), ("end", start + phrase.len())] {
                        let position = &diagnostic["range"][endpoint];
                        assert_eq!(position["offset"], offset, "{filename}: {source}");
                        assert_eq!(
                            position["line"],
                            source[..offset].bytes().filter(|b| *b == b'\n').count() + 1
                        );
                        assert_eq!(
                            position["column"],
                            source[..offset]
                                .rsplit('\n')
                                .next()
                                .unwrap()
                                .chars()
                                .count()
                                + 1
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn markdown_html_blocks_lint_visible_prose_at_original_positions() {
    for source in [
        "<p>保存先を分けると言えるでしょう。</p>\n",
        "<div class=\"note\">保存先を分けると言えるでしょう。</div>\n",
        "前置き。<span>保存先を分けると言えるでしょう。</span>\n",
        "<p class=\"lead\">\n保存先を分けると言えるでしょう。\n</p>\n",
        "<p class=\"lead\">\n\n保存先を分けると言えるでしょう。\n\n</p>\n",
    ] {
        let output = noslop()
            .args([
                "check",
                "-",
                "--stdin-filename",
                "sample.md",
                "--no-config",
                "--no-dict",
                "--only-rules",
                "P01",
                "--format",
                "json",
            ])
            .write_stdin(source)
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        let report = json(&output);
        assert_eq!(rule_count(&report, "P01"), 1, "{source}: {report}");
        let diagnostic = &report["files"][0]["diagnostics"][0];
        let start = source.find("と言えるでしょう").unwrap();
        assert_eq!(diagnostic["range"]["start"]["offset"], start);
        assert_eq!(
            diagnostic["range"]["start"]["line"],
            source[..start].bytes().filter(|b| *b == b'\n').count() + 1
        );
    }
    let source = "<div>\n<pre>例と言えるでしょう。</pre>\n<code>例と言えるでしょう。</code>\n<script>const x = '設定と言えるでしょう';</script>\n<style>/* 装飾と言えるでしょう */</style>\n<!-- コメントと言えるでしょう -->\n</div>\n";
    let output = noslop()
        .args([
            "check",
            "-",
            "--stdin-filename",
            "sample.md",
            "--no-config",
            "--no-dict",
            "--only-rules",
            "P01",
            "--format",
            "json",
        ])
        .write_stdin(source)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert_eq!(rule_count(&json(&output), "P01"), 0);
}

#[test]
fn p06_point_phrase_respects_word_boundaries_in_documents_and_code() {
    for (filename, source) in [
        (
            "sample.md",
            "エンド**ポイントは**設定画面で確認する。\n\nこの**ポイントは**保存先を分けることだ。\n",
        ),
        (
            "sample.txt",
            "チェックポイントは設定画面で確認する。\n\nポイントは保存先を分けることだ。\n",
        ),
        (
            "sample.rs",
            "// ブレークポイントは設定画面で確認する。\nconst MESSAGE: &str = \"このポイントは保存先を分けることだ。\";\n",
        ),
        (
            "sample.tsx",
            "const view = <p>エントリーポイントは設定画面で確認する。</p>;\nconst tip = <p>ポイントは保存先を分けることだ。</p>;\n",
        ),
    ] {
        let output = noslop()
            .args([
                "check",
                "-",
                "--stdin-filename",
                filename,
                "--no-config",
                "--no-dict",
                "--only-rules",
                "P06",
                "--format",
                "json",
            ])
            .write_stdin(source)
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        let report = json(&output);
        assert_eq!(rule_count(&report, "P06"), 1, "{filename}: {report}");
        let diagnostic = &report["files"][0]["diagnostics"][0];
        assert_eq!(diagnostic["metrics"]["matched"], "ポイントは");
        assert_eq!(diagnostic["severity"], "info");
        // 人の文書にも生成文書と同じくらい出る語句なので、弱い手掛かり
        assert_eq!(diagnostic["signal"], "weak");
        let start = source.rfind("ポイントは").unwrap();
        assert_eq!(diagnostic["range"]["start"]["offset"], start);
        assert_eq!(
            diagnostic["range"]["end"]["offset"],
            start + "ポイントは".len()
        );
    }
}

#[test]
fn citation_artifacts_check_visible_blocks_and_keep_exact_offsets() {
    for (filename, source, expected) in [
        (
            "sample.md",
            "# 案内 [cite: 0]\n\n- 結果 [cite: 1]\n\n> 根拠 [cite: 2]\n\n| 根拠 |\n| --- |\n| [cite: 3] |\n\n`[cite: 4]` は記法の説明です。\n",
            vec!["[cite: 0]", "[cite: 1]", "[cite: 2]", "[cite: 3]"],
        ),
        (
            "sample.rs",
            "// 結果 [cite: 1]\nconst TEXT: &str = \"根拠 [cite: 2]\";\n",
            vec!["[cite: 1]", "[cite: 2]"],
        ),
        (
            "sample.txt",
            "根拠 [cite: 1]\r\n結果 [cite: 2]\r\n",
            vec!["[cite: 1]", "[cite: 2]"],
        ),
    ] {
        for selected in [false, true] {
            let mut cmd = noslop();
            cmd.args([
                "check",
                "-",
                "--stdin-filename",
                filename,
                "--no-config",
                "--no-dict",
                "--format",
                "json",
                "--fail-on",
                "never",
            ]);
            if selected {
                cmd.args(["--only-rules", "P22"]);
            }
            let output = cmd
                .write_stdin(source)
                .assert()
                .success()
                .get_output()
                .stdout
                .clone();
            let report = json(&output);
            let findings: Vec<_> = report["files"][0]["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|d| d["ruleId"] == "P22")
                .collect();
            // 既定でも、P22 だけを動かしても同じ箇所を拾う
            assert_eq!(findings.len(), expected.len(), "{filename} {selected}");
            for (d, marker) in findings.iter().zip(&expected) {
                let start = source.find(marker).unwrap();
                assert_eq!(d["range"]["start"]["offset"], start, "{filename}");
                assert_eq!(d["range"]["end"]["offset"], start + marker.len());
                assert_eq!(d["signal"], "strong");
                assert_eq!(d["metrics"]["matched"], *marker);
            }
        }
    }
}

#[test]
fn closing_call_to_action_respects_genre_and_document_kind() {
    for (filename, genre, flags, expected) in [
        ("draft.md", "general", vec![], 1),
        ("draft.md", "tech", vec!["--no-readability"], 1),
        ("draft.md", "general", vec!["--ignore-rules", "R19"], 0),
        // 業務文書と随筆では既定で止まり、明示すれば動く
        ("draft.md", "business", vec![], 0),
        ("draft.md", "essay", vec![], 0),
        ("draft.md", "essay", vec!["--only-rules", "R19"], 1),
        ("sample.rs", "general", vec!["--only-rules", "R19"], 0),
    ] {
        let text = if filename.ends_with(".rs") {
            "// まずは身近な方法から試してみましょう。\nfn main() {}\n"
        } else {
            "まずは身近な方法から試してみましょう。\n"
        };
        let output = noslop()
            .args([
                "check",
                "-",
                "--stdin-filename",
                filename,
                "--no-config",
                "--no-dict",
                "--genre",
                genre,
                "--format",
                "json",
            ])
            .args(&flags)
            .write_stdin(text)
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        let report = json(&output);
        assert_eq!(
            rule_count(&report, "R19"),
            expected,
            "{filename} {genre} {flags:?}"
        );
    }
}

#[test]
fn citation_and_prose_pattern_rules_run_by_default_and_skip_fragment_statistics() {
    let guide = "すべて変える必要はありません。手順の確認が大切です。誤りを見つけやすくなります。"
        .repeat(50);
    let nominal = "早朝の冷気、駅の階段、店の看板。".repeat(2);
    let text = format!("引用元 [cite: 7]。\n\n{guide}\n\n{nominal}");
    for enabled in [false, true] {
        let mut cmd = noslop();
        cmd.args([
            "check",
            "-",
            "--stdin-filename",
            "draft.md",
            "--no-config",
            "--no-dict",
            "--format",
            "json",
        ]);
        if !enabled {
            cmd.args(["--ignore-rules", "P22,R17,R18"]);
        }
        let output = cmd
            .write_stdin(text.as_str())
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        let report = json(&output);
        for (id, count) in [("P22", 1), ("R17", 1), ("R18", 2)] {
            assert_eq!(
                rule_count(&report, id),
                if enabled { count } else { 0 },
                "{id}"
            );
        }
        if enabled {
            for d in report["files"][0]["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|d| ["P22", "R17", "R18"].contains(&d["ruleId"].as_str().unwrap()))
            {
                assert_eq!(d["signal"], "strong");
                assert_eq!(d["lane"], "slop");
                assert_eq!(
                    d["severity"],
                    if d["ruleId"] == "P22" {
                        "warning"
                    } else {
                        "info"
                    }
                );
            }
        }
    }
    // コメントを集めた文書には文書単位の集計を当てず、引用マーカーだけ拾う。
    let code = format!("// 引用元 [cite: 7]。\n// {guide}\n// {nominal}\nfn main() {{}}\n");
    let output = noslop()
        .args([
            "check",
            "-",
            "--stdin-filename",
            "sample.rs",
            "--no-config",
            "--no-dict",
            "--only-rules",
            "P22,R17,R18",
            "--format",
            "json",
        ])
        .write_stdin(code)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let report = json(&output);
    assert_eq!(rule_count(&report, "P22"), 1);
    assert_eq!(rule_count(&report, "R17"), 0);
    assert_eq!(rule_count(&report, "R18"), 0);
}

#[test]
fn markup_residue_in_plain_text_is_information() {
    let text = "今月は**売上の回復**を優先する。\n";
    for (flags, expected) in [
        (vec![], 1),
        (vec!["--only-rules", "P23"], 1),
        (vec!["--ignore-rules", "P23"], 0),
    ] {
        let output = noslop()
            .args([
                "check",
                "-",
                "--stdin-filename",
                "memo.txt",
                "--no-config",
                "--no-dict",
                "--format",
                "json",
            ])
            .args(&flags)
            .write_stdin(text)
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        let report = json(&output);
        assert_eq!(rule_count(&report, "P23"), expected, "{flags:?}");
        if expected > 0 {
            let d = report["files"][0]["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .find(|d| d["ruleId"] == "P23")
                .unwrap();
            assert_eq!(d["severity"], "info");
            // ルールの強さ (弱い) は Markdown の警告で測ったもの。テキストの情報の指摘は測れておらず中程度
            assert_eq!(d["signal"], "moderate");
            assert_eq!(d["lane"], "slop");
            assert_eq!(d["metrics"]["item"], "文字のまま残った強調の記法");
        }
    }
}

#[test]
fn markup_residue_skips_rendered_bold_in_strings_named_markdown() {
    // 描画を確かめるテストの入力 (名前から Markdown と分かる) と、画面にそのまま出す文字列
    let code = concat!(
        "#[cfg(test)]\n",
        "#[test]\n",
        "fn renders_markdown_example() {\n",
        "    let markdown = concat!(\n",
        "        \"# 紹介\\n\\n\",\n",
        "        \"朝の散歩には**帽子**と*地図*を持っていきます。\",\n",
        "        \"\\n\\nお茶は帰ってから飲みます。\\n\",\n",
        "    );\n",
        "    let html = render_markdown(markdown);\n",
        "    assert!(html.contains(\"<strong>帽子</strong>\"));\n",
        "    println!(\"昼の散歩には**水筒**を持っていきます。\");\n",
        "}\n",
    );
    let output = noslop()
        .args([
            "check",
            "-",
            "--stdin-filename",
            "fixture.rs",
            "--no-config",
            "--no-dict",
            "--only-rules",
            "P23",
            "--format",
            "json",
        ])
        .write_stdin(code)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let report = json(&output);
    assert_eq!(rule_count(&report, "P23"), 1);
    let d = &report["files"][0]["diagnostics"][0];
    assert_eq!(d["range"]["start"]["line"], 11);
    assert_eq!(d["severity"], "info");
    assert_eq!(d["signal"], "moderate");
    assert_eq!(d["metrics"]["item"], "文字のまま残った強調の記法");
}

#[test]
fn nominal_list_calibration_does_not_suggest_a_forbidden_single_occurrence() {
    let dir = tempfile::tempdir().unwrap();
    let human = dir.path().join("human");
    let ai = dir.path().join("ai");
    fs::create_dir_all(&human).unwrap();
    fs::create_dir_all(&ai).unwrap();
    let sentence = "早朝の冷気、駅の階段、店の看板。";
    fs::write(human.join("ordinary.md"), "朝の電車で学校に向かった。").unwrap();
    fs::write(ai.join("single.md"), sentence).unwrap();
    fs::write(ai.join("repeated.md"), sentence.repeat(2)).unwrap();
    let config = dir.path().join("noslop.toml");
    fs::write(&config, "[morphology]\nmode = \"off\"\n").unwrap();
    let output = noslop()
        .args(["calibrate", "--human"])
        .arg(&human)
        .arg("--ai")
        .arg(&ai)
        .args([
            "--holdout",
            "0",
            "--genre",
            "essay",
            "--format",
            "json",
            "--config",
        ])
        .arg(config)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let report = json(&output);
    let sweep = report["thresholds"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["ruleId"] == "R18")
        .unwrap();
    assert_eq!(sweep["suggested"]["threshold"], 2.0);
    assert_eq!(sweep["suggested"]["all"]["aiFired"], 1);
}

#[test]
fn new_editorial_rules_run_by_default_and_report_their_lanes() {
    let dir = tempfile::tempdir().unwrap();
    let text = "おっしゃる通りです。必要であれば表も作成できます。\n\n専門家は有効だと指摘しています。\n\n申請書は提出前に担当者が記入漏れと添付資料の不足を確認してください。\n\n申請書は提出前に担当者が記入漏れと添付資料の不足を確認してください。\n\n操作は速く、柔軟で、直感的です。導入で効率、品質、成長を支えます。運用で信頼、安心、価値を届けます。\n\n運用には課題が残ります。しかし、今後の普及が期待されます。\n";
    for enabled in [false, true] {
        let mut cmd = noslop();
        cmd.current_dir(dir.path()).args([
            "check",
            "-",
            "--stdin-filename",
            "draft.md",
            "--no-config",
            "--no-dict",
            "--format",
            "json",
        ]);
        if !enabled {
            cmd.args(["--ignore-rules", "P18,P21,R14,R15,R16"]);
        }
        let out = cmd
            .write_stdin(text)
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        let report = json(&out);
        for (id, count) in [("P18", 2), ("P21", 1), ("R14", 1), ("R15", 1), ("R16", 3)] {
            assert_eq!(
                rule_count(&report, id),
                if enabled { count } else { 0 },
                "{id}"
            );
        }
        if enabled {
            let diagnostics = report["files"][0]["diagnostics"].as_array().unwrap();
            for d in diagnostics.iter().filter(|d| {
                ["P18", "P21", "R14", "R15", "R16"].contains(&d["ruleId"].as_str().unwrap())
            }) {
                // 読みやすさの R14 は強さを持たない。ほかは件数が少なく測れていないので中程度
                let signal = if d["ruleId"] == "R14" {
                    serde_json::Value::Null
                } else {
                    "moderate".into()
                };
                assert_eq!(d["signal"], signal, "{d}");
                assert_eq!(d["severity"], "info");
                assert_eq!(
                    d["lane"],
                    if d["ruleId"] == "R14" {
                        "readability"
                    } else {
                        "slop"
                    }
                );
            }
            let duplicate = diagnostics.iter().find(|d| d["ruleId"] == "R14").unwrap();
            assert!(
                duplicate["message"]
                    .as_str()
                    .unwrap()
                    .contains("初出は 5 行 1 列")
            );
            assert_eq!(duplicate["related"][0]["start"]["line"], 5);
        }
    }
    // 指定したルールだけを動かせる。
    let out = noslop()
        .current_dir(dir.path())
        .args([
            "check",
            "-",
            "--stdin-filename",
            "draft.md",
            "--no-config",
            "--no-dict",
            "--format",
            "json",
            "--only-rules",
            "P21,R14,R15,R16",
        ])
        .write_stdin(text)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let report = json(&out);
    assert_eq!(rule_count(&report, "P18"), 0);
    assert_eq!(report["summary"]["diagnostics"], 6);
}

/// 手元の設定と辞書から切り離した noslop。ユーザーの設定 (`~/.config/noslop`) を読まないよう
/// HOME と USERPROFILE (Windows のホーム) を、auto が手元の辞書を選ばないよう share ディレクトリ
/// (HASAMI_DATA_DIR) を空のディレクトリにし、HASAMI_DICT を外す。テストはこれらを上書きしてよい。
fn noslop() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_noslop"));
    let empty = empty_dir();
    cmd.env_remove("NO_COLOR")
        .env_remove("CLICOLOR_FORCE")
        .env("HOME", empty)
        .env("USERPROFILE", empty)
        .env("HASAMI_DATA_DIR", empty)
        .env_remove("HASAMI_DICT");
    cmd
}

/// 中に何も置かないディレクトリ (テストの実行ごとに 1 つ)。
fn empty_dir() -> &'static Path {
    static EMPTY: OnceLock<TempDir> = OnceLock::new();
    EMPTY.get_or_init(|| tempfile::tempdir().unwrap()).path()
}

/// 設定ファイルと 2 つの文書を置いた作業ディレクトリ。
fn workspace() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("noslop.toml"), CONFIG).unwrap();
    fs::create_dir_all(dir.path().join("docs")).unwrap();
    fs::write(dir.path().join("docs/guide.md"), DOC_WITH_TERM).unwrap();
    fs::write(dir.path().join("docs/memo.md"), DOC_CLEAN).unwrap();
    dir
}

fn json(output: &[u8]) -> serde_json::Value {
    serde_json::from_slice(output).unwrap_or_else(|e| {
        panic!(
            "JSON として読めません: {e}\n{}",
            String::from_utf8_lossy(output)
        )
    })
}

fn x01_count(v: &serde_json::Value) -> usize {
    v["files"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|f| f["diagnostics"].as_array().unwrap().iter())
        .filter(|d| d["ruleId"] == "X01" && d["suppressed"].is_null())
        .count()
}

#[test]
fn prints_version() {
    noslop()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::starts_with(format!(
            "noslop {}",
            env!("CARGO_PKG_VERSION")
        )));
}

#[test]
fn check_reports_but_exits_zero_by_default() {
    let dir = workspace();
    noslop()
        .current_dir(dir.path())
        .args(["check", "--color", "never", "--only-rules", "X01"])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("📄 docs/guide.md"))
        .stdout(predicate::str::contains("  独自ルールの指摘 1 件\n"))
        .stdout(predicate::str::contains(
            "3:7  警告  [独自ルール]  X01 TEAM_TERM",
        ))
        .stdout(predicate::str::contains("^^^^^^^^^^"))
        .stdout(predicate::str::contains(
            "💡 用語集の表記に合わせてください",
        ))
        .stdout(predicate::str::contains("📄 docs/memo.md"))
        .stdout(predicate::str::contains(
            "✖ AI 臭さの指摘 0 件、独自ルールの指摘 1 件 (警告 1) — 2 ファイルを検査",
        ));
}

#[test]
fn lint_alias_and_quiet_mode() {
    let dir = workspace();
    noslop()
        .current_dir(dir.path())
        .args([
            "lint",
            "-q",
            "--color",
            "never",
            "--only-rules",
            "X01",
            "docs",
        ])
        .assert()
        .code(0)
        .stdout(predicate::str::contains("docs/guide.md"))
        .stdout(predicate::str::contains("docs/memo.md").not())
        .stdout(predicate::str::contains("ファイルを検査").not());
}

#[test]
fn fail_on_controls_the_exit_code() {
    let dir = workspace();
    noslop()
        .current_dir(dir.path())
        .args(["check", "--fail-on", "warning", "--only-rules", "X01"])
        .assert()
        .code(1);
    noslop()
        .current_dir(dir.path())
        .args(["check", "--fail-on", "error", "--only-rules", "X01"])
        .assert()
        .code(0);
    // 設定ファイルの fail_on も効く
    fs::write(
        dir.path().join("noslop.toml"),
        format!("fail_on = \"warning\"\n{CONFIG}"),
    )
    .unwrap();
    noslop()
        .current_dir(dir.path())
        .args(["check", "--only-rules", "X01"])
        .assert()
        .code(1);
}

#[test]
fn missing_paths_are_errors_but_other_files_are_still_checked() {
    let dir = workspace();
    noslop()
        .current_dir(dir.path())
        .args([
            "check",
            "--color",
            "never",
            "--only-rules",
            "X01",
            "docs",
            "missing.md",
        ])
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "missing.md: ファイルまたはディレクトリが見つかりません",
        ))
        .stdout(predicate::str::contains("X01 TEAM_TERM"));
}

#[test]
fn json_output_has_a_stable_schema() {
    let dir = workspace();
    let out = noslop()
        .current_dir(dir.path())
        .args(["check", "--format", "json", "--only-rules", "X01"])
        .assert()
        .code(0)
        .get_output()
        .stdout
        .clone();
    let v = json(&out);
    assert_eq!(v["schemaVersion"], 3);
    assert_eq!(v["tool"]["name"], "noslop");
    assert_eq!(v["columnUnit"], "unicode-scalar");
    assert_eq!(v["settings"]["genre"], "general");
    let files = v["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0]["path"], "docs/guide.md");
    assert_eq!(files[0]["format"], "markdown");
    let d = &files[0]["diagnostics"][0];
    assert_eq!(d["ruleId"], "X01");
    assert_eq!(d["ruleName"], "TEAM_TERM");
    assert_eq!(d["lane"], "custom");
    // 独自ルールは手掛かりの強さを持たない
    assert_eq!(d["signal"], serde_json::Value::Null);
    assert!(d.get("status").is_none());
    assert!(v["settings"].get("experimental").is_none());
    assert_eq!(d["range"]["start"]["line"], 3);
    assert_eq!(d["range"]["start"]["column"], 7);
    assert_eq!(d["excerpt"], "新しい機能はユーザー様の声から生まれました。");
    assert_eq!(d["metrics"]["matched"], "ユーザー様");
    assert!(d["fingerprint"].as_str().unwrap().len() == 16);
    assert_eq!(v["summary"]["diagnostics"], 1);
    assert_eq!(v["summary"]["byLane"]["custom"], 1);
    assert_eq!(v["errors"].as_array().unwrap().len(), 0);
}

#[test]
fn github_output_emits_annotations() {
    let dir = workspace();
    noslop()
        .current_dir(dir.path())
        .args(["check", "-f", "github-actions", "--only-rules", "X01"])
        .assert()
        .code(0)
        .stdout(predicate::str::starts_with(
            "::warning file=docs/guide.md,line=3,col=7,endLine=3,endColumn=12,title=[独自ルール] X01 TEAM_TERM::「ユーザー様」ではなく「利用者」と書きます%0A💡 用語集の表記に合わせてください",
        ));
}

#[test]
fn reads_stdin_with_a_filename_for_format_detection() {
    let dir = workspace();
    let out = noslop()
        .current_dir(dir.path())
        .args([
            "check",
            "-",
            "--stdin-filename",
            "memo.txt",
            "--format",
            "json",
            "--only-rules",
            "X01",
        ])
        .write_stdin("　ユーザー様へのお知らせです。\n")
        .assert()
        .code(0)
        .get_output()
        .stdout
        .clone();
    let v = json(&out);
    assert_eq!(v["files"][0]["path"], "memo.txt");
    assert_eq!(v["files"][0]["format"], "text");
    assert_eq!(x01_count(&v), 1);

    noslop()
        .current_dir(dir.path())
        .args(["check", "-", "--color", "never", "--only-rules", "X01"])
        .write_stdin("ユーザー様です。\n")
        .assert()
        .code(0)
        .stdout(predicate::str::contains("📄 <stdin>"));
}

#[test]
fn config_is_discovered_from_parent_directories_and_can_be_skipped() {
    let dir = workspace();
    let nested = dir.path().join("docs");
    let out = noslop()
        .current_dir(&nested)
        .args([
            "check",
            "guide.md",
            "--format",
            "json",
            "--only-rules",
            "X01",
        ])
        .assert()
        .code(0)
        .get_output()
        .stdout
        .clone();
    assert_eq!(x01_count(&json(&out)), 1);

    // --no-config なら独自ルールは存在しない
    noslop()
        .current_dir(&nested)
        .args(["check", "guide.md", "--no-config", "--only-rules", "X01"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("未知のルール"));

    // --config で別の設定を指定できる
    let other = dir.path().join("other.toml");
    fs::write(&other, CONFIG.replace("ユーザー様", "声")).unwrap();
    let out = noslop()
        .current_dir(&nested)
        .args([
            "check",
            "guide.md",
            "--format",
            "json",
            "--only-rules",
            "X01",
            "--config",
        ])
        .arg(&other)
        .assert()
        .code(0)
        .get_output()
        .stdout
        .clone();
    let v = json(&out);
    assert_eq!(v["files"][0]["diagnostics"][0]["metrics"]["matched"], "声");
}

#[test]
fn exclude_and_extensions_in_config() {
    let dir = workspace();
    fs::write(
        dir.path().join("noslop.toml"),
        format!("[files]\nextensions = [\"md\", \"text\"]\nexclude = [\"docs/memo.md\"]\n{CONFIG}"),
    )
    .unwrap();
    fs::write(dir.path().join("notes.text"), "ユーザー様。\n").unwrap();
    fs::write(dir.path().join("skip.txt"), "ユーザー様。\n").unwrap();
    let out = noslop()
        .current_dir(dir.path())
        .args(["check", "--format", "json", "--only-rules", "X01"])
        .assert()
        .code(0)
        .get_output()
        .stdout
        .clone();
    let v = json(&out);
    let paths: Vec<_> = v["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(paths, vec!["docs/guide.md", "notes.text"]);
}

#[test]
fn suppression_comments_keep_a_record() {
    let dir = workspace();
    fs::write(
        dir.path().join("docs/guide.md"),
        "<!-- noslop-disable-next-line X01 -- 引用のため原文どおり -->\nユーザー様の声を引用する。\n\nユーザー様と書いてしまった。\n",
    )
    .unwrap();
    let out = noslop()
        .current_dir(dir.path())
        .args([
            "check",
            "docs/guide.md",
            "--format",
            "json",
            "--only-rules",
            "X01",
        ])
        .assert()
        .code(0)
        .get_output()
        .stdout
        .clone();
    let v = json(&out);
    let diags = v["files"][0]["diagnostics"].as_array().unwrap();
    assert_eq!(diags.len(), 2);
    assert_eq!(diags[0]["suppressed"]["reason"], "引用のため原文どおり");
    assert_eq!(diags[0]["suppressed"]["line"], 1);
    assert!(diags[1]["suppressed"].is_null());
    assert_eq!(v["summary"]["suppressed"], 1);

    noslop()
        .current_dir(dir.path())
        .args([
            "check",
            "docs/guide.md",
            "--color",
            "never",
            "--only-rules",
            "X01",
            "--show-suppressed",
        ])
        .assert()
        .code(0)
        .stdout(predicate::str::contains(
            "↳ 抑制済み (L1: 引用のため原文どおり)",
        ));
}

#[test]
fn invalid_config_and_unknown_rules_are_errors() {
    let dir = workspace();
    noslop()
        .current_dir(dir.path())
        .args(["check", "--ignore-rules", "NOPE"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("NOPE"));
    fs::write(dir.path().join("noslop.toml"), "unknown_key = 1\n").unwrap();
    noslop()
        .current_dir(dir.path())
        .arg("check")
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "設定ファイルの書式が正しくありません",
        ));
    fs::write(
        dir.path().join("noslop.toml"),
        "[rules.X]\nseverity = \"loud\"\n",
    )
    .unwrap();
    noslop()
        .current_dir(dir.path())
        .arg("check")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("severity"));
}

#[test]
fn rules_lists_builtin_and_custom_rules() {
    let dir = workspace();
    noslop()
        .current_dir(dir.path())
        .arg("rules")
        .assert()
        .success()
        .stdout(predicate::str::contains("X01"))
        .stdout(predicate::str::contains("TEAM_TERM"));
    let out = noslop()
        .current_dir(dir.path())
        .args(["rules", "--format", "json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let v = json(&out);
    let x01 = v["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "X01")
        .unwrap();
    assert_eq!(x01["builtin"], false);
    assert_eq!(x01["enabled"], true);
    assert_eq!(x01["lane"], "custom");
    assert_eq!(x01["signal"], serde_json::Value::Null);
    assert_eq!(x01["calibrationBasis"], serde_json::Value::Null);
    // 組み込みのルールは、ジャンルが許す限り既定で動く (試験的に止めておく区分はない)。
    // ジャンルを限ったルール (随筆だけの R22 など) は、ほかのジャンルでは止まる。
    // AI 臭さのレーンだけが手掛かりの強さを持つ
    for rule in v["rules"].as_array().unwrap() {
        if rule["builtin"] == true {
            assert_eq!(rule["enabled"], rule["allowedInGenre"], "{rule}");
            // general で止まる組み込みのルールは、随筆だけの R22 のほかにない
            if rule["id"] != "R22" {
                assert_eq!(rule["enabled"], true, "{rule}");
            }
            assert_eq!(rule["signal"].is_string(), rule["lane"] == "slop", "{rule}");
            assert!(rule["calibrationBasis"].is_string(), "{rule}");
            assert!(rule.get("status").is_none(), "{rule}");
        }
    }
    let r22 = |v: &serde_json::Value| {
        v["rules"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "R22")
            .unwrap()
            .clone()
    };
    // 既定の general では止まる
    let general = r22(&v);
    assert_eq!(general["enabled"], false, "{general}");
    assert_eq!(general["allowedInGenre"], false, "{general}");
    let essay = noslop()
        .current_dir(dir.path())
        .args(["rules", "--format", "json", "--genre", "essay"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let essay = r22(&json(&essay));
    assert_eq!(essay["enabled"], true, "{essay}");
    assert_eq!(essay["allowedInGenre"], true, "{essay}");
    noslop()
        .current_dir(dir.path())
        .args(["rules", "--format", "markdown"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("# noslop のルール"))
        .stdout(predicate::str::contains("## X01"));
}

#[test]
fn rules_and_explain_do_not_read_the_dictionary() {
    // share ディレクトリに読めない配布辞書 (古い形式のまま残った辞書など) がある環境
    let share = tempfile::tempdir().unwrap();
    fs::write(
        share.path().join("ipadic-neologd-sudachi.hsd"),
        b"not a dictionary",
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    for args in [
        &["rules", "--format", "markdown", "--no-config"][..],
        &["explain", "P16", "--no-config"],
    ] {
        noslop()
            .current_dir(dir.path())
            .env("HASAMI_DATA_DIR", share.path())
            .args(args)
            .assert()
            .success();
    }
    // 文書の検査は、これまでどおり読めない辞書を設定の誤りにする
    noslop()
        .current_dir(dir.path())
        .env("HASAMI_DATA_DIR", share.path())
        .args(["check", "--no-config", "--stdin-filename", "a.md", "-"])
        .write_stdin("本文です。\n")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("ipadic-neologd-sudachi.hsd"));
}

#[test]
fn explain_shows_rule_details_and_rejects_unknown_rules() {
    let dir = workspace();
    noslop()
        .current_dir(dir.path())
        .args(["explain", "team_term"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("X01 TEAM_TERM"))
        .stdout(predicate::str::contains("独自ルール"));
    noslop()
        .current_dir(dir.path())
        .args(["explain", "NOPE"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("未知のルールです: NOPE"));
}

#[test]
fn init_writes_a_template_once() {
    let dir = tempfile::tempdir().unwrap();
    noslop()
        .current_dir(dir.path())
        .arg("init")
        .assert()
        .success()
        .stdout(predicate::str::contains("noslop.toml を作成しました"));
    let written = fs::read_to_string(dir.path().join("noslop.toml")).unwrap();
    assert!(written.contains("[[custom]]"));
    noslop()
        .current_dir(dir.path())
        .arg("init")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--force"));
    noslop()
        .current_dir(dir.path())
        .args(["init", "--force"])
        .assert()
        .success();
    // 生成したひな形はそのまま読める
    noslop()
        .current_dir(dir.path())
        .args(["check", "--color", "never"])
        .assert()
        .code(0);
}

/// `init --user` は、ホームディレクトリの `.config/noslop/config.toml` にユーザーの設定のひな形を
/// 書く (ディレクトリも作る)。プロジェクトの `noslop.toml` は作らない。
#[test]
fn init_user_writes_the_user_config_template() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let init = |extra: &[&str]| {
        let mut cmd = noslop();
        cmd.env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .current_dir(work.path())
            .args(["init", "--user"])
            .args(extra);
        cmd
    };
    init(&[])
        .assert()
        .success()
        .stdout(predicate::str::contains("config.toml を作成しました"));
    let path = home
        .path()
        .join(".config")
        .join("noslop")
        .join("config.toml");
    let written = fs::read_to_string(&path).unwrap();
    assert!(written.contains("ユーザーの設定"), "{written}");
    assert!(written.contains("# dictionary = \"auto\""), "{written}");
    assert!(!work.path().join("noslop.toml").exists());

    // すでにあれば止まり、--force で上書きする
    fs::write(&path, "genre = \"tech\"\n").unwrap();
    init(&[])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--force"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "genre = \"tech\"\n");
    init(&["--force"]).assert().success();
    assert_eq!(fs::read_to_string(&path).unwrap(), written);

    // 作ったひな形はそのまま読める (ユーザーの設定として読み込んでも、既定値から何も変えない)
    fs::write(work.path().join("doc.md"), DOC_CLEAN).unwrap();
    noslop()
        .env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .current_dir(work.path())
        .args(["check", "--color", "never", "doc.md"])
        .assert()
        .code(0);
}

#[test]
fn unreadable_files_are_reported_with_exit_code_two() {
    let dir = workspace();
    fs::write(dir.path().join("docs/broken.md"), [0xff, 0xfe, 0x00, 0x41]).unwrap();
    let out = noslop()
        .current_dir(dir.path())
        .args(["check", "--format", "json", "--only-rules", "X01"])
        .assert()
        .code(2)
        .get_output()
        .stdout
        .clone();
    let v = json(&out);
    assert_eq!(v["errors"][0]["path"], "docs/broken.md");
    assert_eq!(v["files"].as_array().unwrap().len(), 2);
}

#[test]
fn explicit_files_ignore_extension_filters() {
    let dir = workspace();
    let odd = dir.path().join("draft.text");
    fs::write(&odd, "ユーザー様。\n").unwrap();
    let out = noslop()
        .current_dir(dir.path())
        .args(["check", "--format", "json", "--only-rules", "X01"])
        .arg(Path::new("draft.text"))
        .assert()
        .code(0)
        .get_output()
        .stdout
        .clone();
    assert_eq!(x01_count(&json(&out)), 1);
}

#[test]
fn json_offsets_count_a_leading_bom() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("noslop.toml"), CONFIG).unwrap();
    let src = "\u{FEFF}# 見出し\n\nこれはユーザー様の声です。\n";
    fs::write(dir.path().join("bom.md"), src).unwrap();
    let out = noslop()
        .current_dir(dir.path())
        .args(["check", "--format", "json", "--only-rules", "X01", "bom.md"])
        .output()
        .unwrap();
    let v = json(&out.stdout);
    let start = &v["files"][0]["diagnostics"][0]["range"]["start"];
    // オフセットはファイル上のバイト位置 (BOM を含む)、列は BOM を数えない
    assert_eq!(start["offset"], src.find("ユーザー様").unwrap());
    assert_eq!(start["line"], 3);
    assert_eq!(start["column"], 4);
}

/// 設定ファイル (X01) と Markdown の文書 1 つを置いて検査し、X01 の指摘の
/// (行, 列, ファイル上のオフセット) を返す。
fn x01_positions(src: &str) -> Vec<(u64, u64, u64)> {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("noslop.toml"), CONFIG).unwrap();
    fs::write(dir.path().join("doc.md"), src).unwrap();
    let out = noslop()
        .current_dir(dir.path())
        .args(["check", "--format", "json", "--only-rules", "X01", "doc.md"])
        .output()
        .unwrap();
    json(&out.stdout)["files"][0]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            let start = &d["range"]["start"];
            let field = |key: &str| start[key].as_u64().unwrap();
            (field("line"), field("column"), field("offset"))
        })
        .collect()
}

#[test]
fn front_matter_at_the_top_is_skipped_and_positions_stay_exact() {
    // front matter の中の「ユーザー様」は数えない (... で閉じる形なので、読んでしまうと
    // 段落になって指摘が出る)。BOM の直後の front matter も先頭のものとして扱う
    let src = "\u{FEFF}---\ntitle: ユーザー様の声\n...\n\n# 見出し\n\nこれはユーザー様の声です。\n";
    let offset = src.rfind("ユーザー様").unwrap() as u64;
    assert_eq!(x01_positions(src), [(7, 4, offset)]);
}

#[test]
fn marker_lines_in_the_middle_are_not_front_matter() {
    // 段落の直後でない --- の行から、次の --- か ... の行までが front matter として
    // 検査から漏れていた。閉じのつもりの --- の直前の行 (1 つ目と 2 つ目の 6 行目) は
    // 下線形式の見出しになるので、語句のルールは見ない
    let cases = [
        (
            "一つ目はユーザー様の声です。\n\n---\n二つ目はユーザー様の声です。\n\n\
             三つ目はユーザー様の声です。\n---\n\n四つ目はユーザー様の声です。\n",
            vec![1, 4, 9],
        ),
        // 1 つ目の --- の後に空行がある
        (
            "一つ目はユーザー様の声です。\n\n---\n\n二つ目はユーザー様の声です。\n\n\
             三つ目はユーザー様の声です。\n---\n\n四つ目はユーザー様の声です。\n",
            vec![1, 5, 10],
        ),
        // 閉じの行がない
        (
            "一つ目はユーザー様の声です。\n\n---\n二つ目はユーザー様の声です。\n\n\
             三つ目はユーザー様の声です。\n\n四つ目はユーザー様の声です。\n",
            vec![1, 4, 6, 8],
        ),
        // ... の行で閉じる形
        (
            "一つ目はユーザー様の声です。\n\n---\n二つ目はユーザー様の声です。\n\n\
             三つ目はユーザー様の声です。\n...\n\n四つ目はユーザー様の声です。\n",
            vec![1, 4, 6, 9],
        ),
    ];
    for (src, lines) in cases {
        let found: Vec<u64> = x01_positions(src).iter().map(|p| p.0).collect();
        assert_eq!(found, lines, "{src:?}");
    }
}

#[test]
fn directive_examples_inside_ordinary_comments_do_not_suppress() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("noslop.toml"), CONFIG).unwrap();
    fs::write(
        dir.path().join("doc.md"),
        "<!-- 例: <!-- noslop-disable-file --> -->\n\nこれはユーザー様の声です。\n",
    )
    .unwrap();
    let out = noslop()
        .current_dir(dir.path())
        .args(["check", "--format", "json", "doc.md"])
        .output()
        .unwrap();
    assert_eq!(x01_count(&json(&out.stdout)), 1);
}

#[test]
fn builtin_rules_separate_the_bundled_examples() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let run = |file: &str| {
        let out = noslop()
            .current_dir(root)
            .args(["check", "--no-config", "--format", "json", file])
            .output()
            .unwrap();
        json(&out.stdout)["files"][0].clone()
    };
    let smelly = run("examples/ai-smelly.md");
    let ids: Vec<&str> = smelly["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["ruleId"].as_str().unwrap())
        .collect();
    for id in ["P01", "P06", "R05"] {
        assert!(ids.contains(&id), "{id} が出ていない: {ids:?}");
    }
    // 文書全体の点数は出さず、AI 臭さの指摘をレーン・重大度ごとに数える
    assert!(smelly.get("score").is_none(), "{smelly}");
    let slop = &smelly["counts"]["slop"];
    let serious = slop["error"].as_u64().unwrap() + slop["warning"].as_u64().unwrap();
    assert!(serious >= 5, "重大と警告が少ない: {slop}");

    let natural = run("examples/natural.md");
    assert_eq!(natural["diagnostics"].as_array().unwrap().len(), 0);
    for lane in ["slop", "readability", "custom"] {
        for severity in ["error", "warning", "info"] {
            assert_eq!(natural["counts"][lane][severity], 0, "{lane} {severity}");
        }
    }
}

#[test]
fn diff_reports_new_findings_and_lost_facts() {
    let dir = workspace();
    fs::write(
        dir.path().join("before.md"),
        "# 案内\n\n2024 年に導入した機能は、利用者の声から生まれました。\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("after.md"),
        "# 案内\n\n新しい機能は、ユーザー様の声から生まれました。\n",
    )
    .unwrap();
    let out = noslop()
        .current_dir(dir.path())
        .args([
            "diff",
            "before.md",
            "after.md",
            "--format",
            "json",
            "--only-rules",
            "X01",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "確認事項があっても 0 で終わる");
    let v = json(&out.stdout);
    assert_eq!(v["kind"], "diff");
    assert_eq!(v["hasConcerns"], true);
    assert_eq!(v["findings"]["summary"]["new"], 1);
    assert_eq!(v["findings"]["new"][0]["ruleId"], "X01");
    let removed: Vec<&str> = v["facts"]["removed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["text"].as_str().unwrap())
        .collect();
    assert!(
        removed.iter().any(|t| t.contains("2024")),
        "消えた数値が出ていない: {removed:?}"
    );

    // text 形式 (色なし) でも同じ内容を出す
    noslop()
        .current_dir(dir.path())
        .args([
            "diff",
            "before.md",
            "after.md",
            "--color",
            "never",
            "--only-rules",
            "X01",
        ])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("before.md → after.md")
                .and(predicate::str::contains("X01"))
                .and(predicate::str::contains("\u{1b}[").not()),
        );
}

#[test]
fn diff_reports_people_and_roles_added_as_subjects_or_addressees() {
    let dir = workspace();
    fs::write(
        dir.path().join("before.md"),
        "設定を変更したら、再起動してください。\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("after.md"),
        "設定を変更したら、担当者が再起動します。管理者に完了を報告してください。\n",
    )
    .unwrap();
    let out = noslop()
        .current_dir(dir.path())
        .args([
            "diff",
            "before.md",
            "after.md",
            "--no-config",
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let v = json(&out.stdout);
    assert_eq!(v["schemaVersion"], 4);
    let actors: Vec<(&str, &str, bool)> = v["facts"]["added"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["kind"] == "actor")
        .map(|f| {
            (
                f["key"].as_str().unwrap(),
                f["text"].as_str().unwrap(),
                f["suspicious"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        actors,
        [("担当", "担当者", false), ("管理者", "管理者", false)]
    );
    assert_eq!(v["facts"]["removed"], serde_json::json!([]));

    noslop()
        .current_dir(dir.path())
        .args([
            "diff",
            "before.md",
            "after.md",
            "--no-config",
            "--color",
            "never",
        ])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("人・組織・担当「担当者」 0 → 1 回 (後 1 行)")
                .and(predicate::str::contains(
                    "人・組織・担当「管理者」 0 → 1 回 (後 1 行)",
                ))
                .and(predicate::str::contains(
                    "原文にない人や担当を補っていないか確かめてください",
                )),
        );
}

#[test]
fn diff_compares_decimal_amounts_without_float_rounding() {
    let dir = workspace();
    for (before, after, changed) in [
        ("9007199254740992万円", "9007199254740993万円", true),
        ("3.000万円", "30000.000円", false),
        ("0.00001万円", "0.1円", false),
    ] {
        fs::write(
            dir.path().join("before.txt"),
            format!("金額は{before}です。"),
        )
        .unwrap();
        fs::write(dir.path().join("after.txt"), format!("金額は{after}です。")).unwrap();
        let out = noslop()
            .current_dir(dir.path())
            .args([
                "diff",
                "before.txt",
                "after.txt",
                "--format",
                "json",
                "--no-dict",
                "--only-rules",
                "X01",
            ])
            .output()
            .unwrap();
        assert!(out.status.success());
        let v = json(&out.stdout);
        assert_eq!(v["hasConcerns"], changed, "{before} → {after}");
        assert_eq!(
            v["facts"]["removed"].as_array().unwrap().len(),
            usize::from(changed)
        );
        assert_eq!(
            v["facts"]["added"].as_array().unwrap().len(),
            usize::from(changed)
        );
        if changed {
            assert_eq!(v["facts"]["removed"][0]["text"], before);
            assert_eq!(v["facts"]["added"][0]["text"], after);
            assert_eq!(v["facts"]["added"][0]["suspicious"], true);
        }
    }
}

#[test]
fn diff_detects_proper_nouns_even_without_morphology_rules() {
    use hasami::DictEntry;
    use hasami::dict::DictBuilder;

    let dir = workspace();
    let dictionary = dir.path().join("names.hsd");
    let mut builder = DictBuilder::new();
    for (surface, pos) in [
        ("山田", "名詞,固有名詞,人名,姓"),
        ("東京", "名詞,固有名詞,地域,一般"),
        ("トヨタ", "名詞,固有名詞,組織,*"),
        ("ソニー", "名詞,固有名詞,組織,*"),
        ("担当者", "名詞,一般,*,*"),
        ("本社", "名詞,一般,*,*"),
        ("他社", "名詞,一般,*,*"),
        ("メール", "名詞,一般,*,*"),
    ] {
        builder.add_entry(DictEntry {
            surface: surface.into(),
            left_id: 1,
            right_id: 1,
            cost: -1000,
            pos: pos.into(),
            base_form: surface.into(),
            ..Default::default()
        });
    }
    builder
        .write_hsd(&dictionary, &builder.write_options(), |_, _| {})
        .unwrap();
    fs::write(
        dir.path().join("before.md"),
        "# 担当\n\n山田さんが**東京**本社でトヨタとの提携を担当した。メールで連絡した。\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("after.md"),
        "# 担当\n\n担当者が本社で他社との提携を担当した。ソニーに連絡した。\n",
    )
    .unwrap();
    let run = |extra: &[&str]| {
        let out = noslop()
            .current_dir(dir.path())
            .args([
                "diff",
                "before.md",
                "after.md",
                "--format",
                "json",
                "--only-rules",
                "X01",
            ])
            .args(extra)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        json(&out.stdout)
    };
    let v = run(&["--dict", dictionary.to_str().unwrap()]);
    let removed = v["facts"]["removed"].as_array().unwrap();
    assert_eq!(
        removed
            .iter()
            .map(|f| f["text"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["山田", "東京", "トヨタ"]
    );
    for fact in removed {
        assert_eq!(fact["kind"], "proper");
    }
    assert_eq!(v["facts"]["added"][0]["text"], "ソニー");
    assert_eq!(v["facts"]["added"][0]["suspicious"], false);
    let v = run(&["--no-dict"]);
    assert_eq!(v["facts"]["removed"], serde_json::json!([]));
    assert_eq!(v["facts"]["added"], serde_json::json!([]));
}

#[test]
fn diff_reads_one_side_from_stdin() {
    let dir = workspace();
    fs::write(
        dir.path().join("after.md"),
        "# 案内\n\n新しい機能は、ユーザー様の声から生まれました。\n",
    )
    .unwrap();
    let out = noslop()
        .current_dir(dir.path())
        .args([
            "diff",
            "-",
            "after.md",
            "--stdin-filename",
            "old.md",
            "--format",
            "json",
            "--only-rules",
            "X01",
        ])
        .write_stdin("# 案内\n\n新しい機能は、ユーザー様の声から生まれました。\n")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let v = json(&out.stdout);
    assert_eq!(v["before"]["path"], "old.md");
    assert_eq!(v["findings"]["summary"]["new"], 0);
    assert_eq!(v["findings"]["summary"]["persisting"], 1);
    assert_eq!(v["hasConcerns"], false);

    noslop()
        .current_dir(dir.path())
        .args(["diff", "-", "-"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("どちらか一方"));
    noslop()
        .current_dir(dir.path())
        .args(["diff", "missing.md", "after.md"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("missing.md"));
}

#[test]
fn calibrate_measures_rates_on_a_corpus() {
    let dir = workspace();
    for (group, text) in [
        ("human", "# 記録\n\n利用者の声を聞いて直した。\n"),
        ("ai", "# 記録\n\nユーザー様の声を聞いて直しました。\n"),
    ] {
        let base = dir.path().join("corpus").join(group);
        fs::create_dir_all(&base).unwrap();
        for i in 0..3 {
            fs::write(base.join(format!("doc{i}.md")), text).unwrap();
        }
    }
    let out = noslop()
        .current_dir(dir.path())
        .args([
            "calibrate",
            "--human",
            "corpus/human",
            "--ai",
            "corpus/ai",
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v = json(&out.stdout);
    let x01 = v["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "X01")
        .expect("独自ルールも測る");
    assert_eq!(x01["human"]["fired"], 0);
    assert_eq!(x01["ai"]["fired"], 3);
    assert!(
        !v["warnings"].as_array().unwrap().is_empty(),
        "件数が少ないことを警告する"
    );

    // markdown 形式は記録用の見出しから始まる
    noslop()
        .current_dir(dir.path())
        .args([
            "calibrate",
            "--human",
            "corpus/human",
            "--ai",
            "corpus/ai",
            "-f",
            "markdown",
        ])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("#"));
}

#[test]
fn calibrate_reports_unreadable_inputs_and_invalid_options() {
    let dir = workspace();
    fs::create_dir_all(dir.path().join("human")).unwrap();
    fs::write(dir.path().join("human/a.md"), DOC_CLEAN).unwrap();
    noslop()
        .current_dir(dir.path())
        .args(["calibrate", "--human", "human", "--ai", "missing"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("missing"));
    noslop()
        .current_dir(dir.path())
        .args([
            "calibrate",
            "--human",
            "human",
            "--ai",
            "human",
            "--target-fp",
            "2",
        ])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--target-fp"));
}

#[test]
fn directories_without_files_are_warned_about() {
    let dir = workspace();
    fs::create_dir_all(dir.path().join("corpus/human")).unwrap();
    fs::write(dir.path().join("corpus/human/a.md"), DOC_CLEAN).unwrap();
    // `dir/**` はファイルに当たるので、指定したディレクトリの中身まで除外される
    fs::write(dir.path().join(".gitignore"), "/corpus/**\n").unwrap();
    noslop()
        .current_dir(dir.path())
        .args(["check", "corpus/human", "--color", "never"])
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "corpus/human には検査するファイルがありません",
        ));
    // ファイルのあるディレクトリでは何も言わない
    noslop()
        .current_dir(dir.path())
        .args(["check", "docs", "--color", "never"])
        .assert()
        .success()
        .stderr(predicate::str::contains("検査するファイルがありません").not());
}

#[test]
fn brief_report_comes_as_json_or_toon() {
    let dir = workspace();
    let out = noslop()
        .current_dir(dir.path())
        .args([
            "check",
            "docs",
            "--only-rules",
            "X01",
            "--report",
            "brief",
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let v = json(&out.stdout);
    assert_eq!(v["kind"], "brief");
    assert_eq!(v["revisionRules"].as_array().unwrap().len(), 6);
    let file = &v["files"][0];
    assert_eq!(file["path"], "docs/guide.md");
    assert_eq!(file["rules"][0]["ruleId"], "X01");
    assert_eq!(file["rules"][0]["hint"], "用語集の表記に合わせてください");
    assert_eq!(file["occurrences"][0]["ruleId"], "X01");
    assert_eq!(file["occurrences"][0]["line"], 3);
    assert_eq!(v["cleanFiles"], serde_json::json!(["docs/memo.md"]));

    let out = noslop()
        .current_dir(dir.path())
        .args([
            "check",
            "docs",
            "--only-rules",
            "X01",
            "--report",
            "brief",
            "--format",
            "toon",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.starts_with("schemaVersion: 2\nkind: brief\n"),
        "{text}"
    );
    assert!(
        text.contains("occurrences[1]{ruleId,line,column,signal,message,excerpt}:"),
        "{text}"
    );
    assert!(!text.ends_with('\n'), "TOON は末尾に改行を付けない");
}

#[test]
fn full_report_comes_as_toon_and_bad_combinations_are_errors() {
    let dir = workspace();
    noslop()
        .current_dir(dir.path())
        .args(["check", "docs", "--only-rules", "X01", "--format", "toon"])
        .assert()
        .success()
        .stdout(
            predicate::str::starts_with("schemaVersion: 3\n")
                .and(predicate::str::contains("diagnostics["))
                .and(predicate::str::contains("TEAM_TERM")),
        );
    for args in [
        ["--report", "full", "--format", "markdown"],
        ["--report", "brief", "--format", "github"],
    ] {
        noslop()
            .current_dir(dir.path())
            .arg("check")
            .args(args)
            .assert()
            .code(2)
            .stderr(predicate::str::contains("エラー"));
    }
    // --format brief は --report brief --format markdown の省略形
    noslop()
        .current_dir(dir.path())
        .args(["check", "docs", "--only-rules", "X01", "--format", "brief"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("# noslop の改稿指示"));
}

#[test]
fn diff_comes_as_toon() {
    let dir = workspace();
    fs::write(
        dir.path().join("before.md"),
        "# 案内\n\n2024 年に導入した。\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("after.md"),
        "# 案内\n\n新しい機能はユーザー様の声から生まれた。\n",
    )
    .unwrap();
    noslop()
        .current_dir(dir.path())
        .args([
            "diff",
            "before.md",
            "after.md",
            "--only-rules",
            "X01",
            "-f",
            "toon",
        ])
        .assert()
        .success()
        .stdout(
            predicate::str::starts_with("schemaVersion: 4\nkind: diff\n")
                .and(predicate::str::contains("hasConcerns: true")),
        );
}

#[test]
fn skill_install_writes_the_skill_for_each_agent() {
    let home = tempfile::tempdir().unwrap();
    for (target, config) in [("claude", ".claude"), ("codex", ".codex")] {
        noslop()
            .env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .args(["skill-install", target])
            .assert()
            .success()
            .stdout(predicate::str::contains("noslop のスキルを"));
        let skill = home
            .path()
            .join(config)
            .join("skills")
            .join("noslop")
            .join("SKILL.md");
        let text = fs::read_to_string(&skill).unwrap();
        assert!(text.starts_with("---\nname: noslop\n"), "{target}");
    }

    // --dir でプロジェクトなどの置き場を指定できる
    let project = tempfile::tempdir().unwrap();
    let skills = project.path().join(".claude").join("skills");
    noslop()
        .args(["skill-install", "claude-code", "--dir"])
        .arg(&skills)
        .assert()
        .success();
    assert!(skills.join("noslop").join("SKILL.md").is_file());

    noslop().args(["skill-install", "cursor"]).assert().code(2);
}

// ---------------------------------------------------------------------------
// 形態素解析の辞書
// ---------------------------------------------------------------------------

/// 「の」の連鎖を品詞で数えるのに要る語だけの辞書 (hasami の .hsd) を書き出す。
fn write_dictionary(path: &Path) {
    use hasami::DictEntry;
    use hasami::dict::DictBuilder;

    let mut builder = DictBuilder::new();
    for (surface, pos) in [
        ("俺", "名詞,代名詞,一般,*"),
        ("の", "助詞,連体化,*,*"),
        ("魂", "名詞,一般,*,*"),
        ("安静", "名詞,形容動詞語幹,*,*"),
        ("ため", "名詞,非自立,副詞可能,*"),
        ("に", "助詞,格助詞,一般,*"),
        ("祈る", "動詞,自立,*,*"),
        ("。", "記号,句点,*,*"),
    ] {
        builder.add_entry(DictEntry {
            surface: surface.into(),
            left_id: 1,
            right_id: 1,
            cost: 1000 - 10 * surface.chars().count() as i16,
            pos: pos.into(),
            base_form: surface.into(),
            ..Default::default()
        });
    }
    builder
        .write_hsd(path, &builder.write_options(), |_, _| {})
        .unwrap();
}

/// 辞書なしでは「ため」で連鎖が切れて拾えず、辞書ありでは拾う文書。
const DOC_NO_CHAIN: &str = "# メモ\n\n俺の魂の安静のために祈る。\n";

fn rule_count(v: &serde_json::Value, id: &str) -> usize {
    v["files"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|f| f["diagnostics"].as_array().unwrap().iter())
        .filter(|d| d["ruleId"] == id)
        .count()
}

/// 辞書を探す場所を空にした noslop (手元に入れた辞書に左右されないように)。
fn noslop_without_installed_dictionary(empty: &Path) -> Command {
    let mut cmd = noslop();
    cmd.env_remove("HASAMI_DICT")
        .env_remove("HASAMI_DATA_DIR")
        .env("XDG_DATA_HOME", empty);
    cmd
}

#[test]
fn a_dictionary_switches_part_of_speech_rules_to_the_precise_method() {
    let dir = tempfile::tempdir().unwrap();
    let dict = dir.path().join("test.hsd");
    write_dictionary(&dict);
    let doc = dir.path().join("doc.md");
    fs::write(&doc, DOC_NO_CHAIN).unwrap();
    let base = [
        "check",
        "--no-config",
        "--only-rules",
        "P16",
        "--format",
        "json",
    ];

    let out = noslop()
        .args(base)
        .arg("--no-dict")
        .arg(&doc)
        .output()
        .unwrap();
    let v = json(&out.stdout);
    assert_eq!(v["settings"]["morphology"]["method"], "surface");
    assert_eq!(v["settings"]["morphology"]["reason"], "disabled");
    assert_eq!(rule_count(&v, "P16"), 0);

    let out = noslop()
        .args(base)
        .arg("--dict")
        .arg(&dict)
        .arg(&doc)
        .output()
        .unwrap();
    let v = json(&out.stdout);
    let morphology = &v["settings"]["morphology"];
    assert_eq!(morphology["requested"], "required");
    assert_eq!(morphology["method"], "dictionary");
    assert_eq!(morphology["dictionary"]["source"], "file");
    assert!(
        morphology["dictionary"]["path"]
            .as_str()
            .unwrap()
            .ends_with("test.hsd")
    );
    assert_eq!(rule_count(&v, "P16"), 1);

    // 改稿指示には方式と辞書の名前だけを載せ、手元のパスは渡さない
    let out = noslop()
        .args([
            "check",
            "--no-config",
            "--only-rules",
            "P16",
            "--report",
            "brief",
        ])
        .args(["--format", "json", "--dict"])
        .arg(&dict)
        .arg(&doc)
        .output()
        .unwrap();
    let v = json(&out.stdout);
    assert_eq!(v["settings"]["method"], "dictionary");
    assert!(!v["settings"].to_string().contains("test.hsd"));

    // text は集計の行に方式を添える
    noslop()
        .args(["check", "--no-config", "--only-rules", "P16", "--dict"])
        .arg(&dict)
        .arg(&doc)
        .assert()
        .success()
        .stdout(predicate::str::contains("辞書あり"));
}

#[test]
fn dictionary_settings_are_checked_and_auto_falls_back() {
    let dir = tempfile::tempdir().unwrap();
    let empty = tempfile::tempdir().unwrap();
    let doc = dir.path().join("doc.md");
    fs::write(&doc, DOC_NO_CHAIN).unwrap();

    // 指定した辞書が読めなければ設定の誤り
    noslop()
        .args(["check", "--no-config", "--dict", "missing.hsd"])
        .arg(&doc)
        .assert()
        .code(2)
        .stderr(predicate::str::contains("辞書"));
    // --dict と --no-dict は同時に使えない
    noslop()
        .args(["check", "--no-config", "--dict", "x.hsd", "--no-dict"])
        .arg(&doc)
        .assert()
        .code(2);

    // HASAMI_DICT で指定した辞書が読めなければ、同梱の辞書に黙って切り替えず設定の誤り
    noslop()
        .env("HASAMI_DICT", dir.path().join("missing.hsd"))
        .args(["check", "--no-config", "--only-rules", "P16"])
        .arg(&doc)
        .assert()
        .code(2)
        .stderr(predicate::str::contains("missing.hsd"));

    // 指定がなく share ディレクトリに辞書もなければ、同梱の辞書を使う (同梱しないビルドでは辞書なしの
    // 近似に戻る)。share ディレクトリの辞書を選ぶ場合は auto_uses_the_best_dictionary_in_the_share_directory
    let out = noslop_without_installed_dictionary(empty.path())
        .args([
            "check",
            "--no-config",
            "--only-rules",
            "P16",
            "--format",
            "json",
        ])
        .arg(&doc)
        .output()
        .unwrap();
    let v = json(&out.stdout);
    let morphology = &v["settings"]["morphology"];
    assert_eq!(morphology["requested"], "auto");
    if cfg!(feature = "bundled-dict") {
        assert_eq!(morphology["method"], "dictionary");
        assert_eq!(morphology["dictionary"]["name"], "ipadic");
        assert_eq!(morphology["dictionary"]["source"], "bundled");
        assert!(morphology["dictionary"]["path"].is_null());
        // 辞書で数えるので、ひらがなの語で終わる連鎖も拾う
        assert_eq!(rule_count(&v, "P16"), 1);
    } else {
        assert_eq!(morphology["reason"], "not-found");
    }

    // required で見つからなければ設定の誤り (同梱の辞書があれば、それで満たされる)
    fs::write(
        dir.path().join("noslop.toml"),
        "[morphology]\nmode = \"required\"\n",
    )
    .unwrap();
    let required = noslop_without_installed_dictionary(empty.path())
        .current_dir(dir.path())
        .args(["check", "--only-rules", "P16", "doc.md"])
        .assert();
    if cfg!(feature = "bundled-dict") {
        required.success();
    } else {
        required
            .code(2)
            .stderr(predicate::str::contains("辞書が見つかりません"));
    }

    // 辞書を使うルールが動かなければ、required でも辞書を探さない
    noslop_without_installed_dictionary(empty.path())
        .current_dir(dir.path())
        .args(["check", "--only-rules", "P01", "doc.md"])
        .assert()
        .success();

    // 設定ファイルの相対パスは、設定ファイルのディレクトリが基準
    write_dictionary(&dir.path().join("test.hsd"));
    fs::write(
        dir.path().join("noslop.toml"),
        "[morphology]\ndictionary = \"test.hsd\"\n",
    )
    .unwrap();
    fs::create_dir_all(dir.path().join("sub")).unwrap();
    let out = noslop_without_installed_dictionary(empty.path())
        .current_dir(dir.path().join("sub"))
        .args([
            "check",
            "--only-rules",
            "P16",
            "--format",
            "json",
            "../doc.md",
        ])
        .output()
        .unwrap();
    let v = json(&out.stdout);
    assert_eq!(v["settings"]["morphology"]["method"], "dictionary");
    assert_eq!(rule_count(&v, "P16"), 1);
}

// ---------------------------------------------------------------------------
// 配布辞書の取得 (noslop dict)
// ---------------------------------------------------------------------------

/// プロキシの環境変数を外した noslop (通信は 127.0.0.1 のテスト用のサーバーとだけ行う)。
fn noslop_offline() -> Command {
    let mut cmd = noslop();
    for var in [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        cmd.env_remove(var);
    }
    cmd
}

/// `/<name>.hsd` への GET に `body` を返す (ほかは 404) テスト用の HTTP サーバー。URL と、受けた
/// 要求の数を返す。
fn serve_file(file: &str, body: Vec<u8>) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let requests = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&requests);
    let served = format!("GET /{file} ");
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            count.fetch_add(1, Ordering::SeqCst);
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request_line = String::new();
            let _ = reader.read_line(&mut request_line);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) if line == "\r\n" => break,
                    Ok(_) => {}
                }
            }
            let (status, body) = if request_line.starts_with(&served) {
                ("200 OK", &body[..])
            } else {
                ("404 Not Found", &[][..])
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream
                .write_all(head.as_bytes())
                .and_then(|()| stream.write_all(body))
                .and_then(|()| close_after_peer(&stream, &mut reader));
        }
    });
    (url, requests)
}

/// 送信側だけを閉じ、相手が読み終えて閉じるまで待つ (待つのは 10 秒まで)。書き終えてすぐに
/// 閉じると、Windows では相手が本文を受け取っている途中で接続が切られることがある
/// (CI の Windows で `Peer disconnected` になった)。
fn close_after_peer(stream: &TcpStream, reader: &mut BufReader<TcpStream>) -> io::Result<()> {
    stream.shutdown(Shutdown::Write)?;
    reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_secs(10)))?;
    io::copy(reader, &mut io::sink()).map(drop)
}

/// `dict list` の表で、名前が `name` の行。
fn dictionary_row<'a>(stdout: &'a str, name: &str) -> &'a str {
    stdout
        .lines()
        .find(|line| line.split_whitespace().next() == Some(name))
        .unwrap_or_else(|| panic!("{name} の行がない:\n{stdout}"))
}

/// ディレクトリに残った一時ファイル。
fn partial_files(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".part"))
        .collect()
}

#[test]
fn dict_list_shows_whether_each_dictionary_is_downloaded() {
    let dir = tempfile::tempdir().unwrap();
    let list = || {
        let out = noslop()
            .args(["dict", "list", "--dir"])
            .arg(dir.path())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0));
        String::from_utf8(out.stdout).unwrap()
    };
    let stdout = list();
    for dict in &DICTIONARIES {
        assert!(
            dictionary_row(&stdout, dict.name).contains("未取得"),
            "{stdout}"
        );
    }

    // 目録と中身の違うファイルは「中身が違う」。同梱の辞書も、目録の版と違えばこうなる
    // (目録と同じ中身で「取得済み」になる表示は cli.rs の単体テストで確かめる)
    let [first, second] = [&DICTIONARIES[0], &DICTIONARIES[1]];
    fs::write(
        dir.path().join(first.file_name()),
        b"not the catalog dictionary",
    )
    .unwrap();
    let stdout = list();
    assert!(
        dictionary_row(&stdout, first.name).contains("中身が違う"),
        "{stdout}"
    );
    assert!(dictionary_row(&stdout, second.name).contains("未取得"));
}

/// 保存先は --dir、省くと share ディレクトリ (HASAMI_DATA_DIR、なければ $XDG_DATA_HOME/hasami)。
/// 取得の前に保存先を作るので、目録と合わない中身を返すサーバーでも、どこに置こうとしたかが分かる。
/// 既定では圧縮版 (<名前>.hsd.zst) を取る。取得できる場合は目録の実物が要るので、単体テスト
/// (dictionaries・cli) と make dict-check で確かめる
#[test]
fn dict_download_puts_the_dictionary_in_the_chosen_directory() {
    let dict = &DICTIONARIES[0];
    let compressed = dict.compressed.expect("目録の辞書には圧縮版がある");
    // 目録と大きさの違う中身を返す (受信の前に Content-Length で断る)
    let (url, requests) = serve_file(compressed.file, Vec::new());
    let root = tempfile::tempdir().unwrap();

    let explicit = root.path().join("explicit");
    noslop_offline()
        .args(["dict", "download", dict.name, "--source", &url, "--dir"])
        .arg(&explicit)
        .assert()
        .code(2)
        .stdout(predicate::str::contains(format!("{} (圧縮版 ", dict.name)))
        .stdout(predicate::str::contains("を取得しています: "))
        .stderr(predicate::str::contains(format!(
            "{} の大きさが違います",
            compressed.file
        )))
        .stderr(predicate::str::contains("の圧縮版は"));
    assert!(explicit.is_dir());
    assert!(!explicit.join(dict.file_name()).exists());
    assert!(partial_files(&explicit).is_empty());

    // HASAMI_DATA_DIR は XDG_DATA_HOME より先 (hasami の data_dir と同じ規則)。下に hasami を足さない
    let preferred = root.path().join("preferred");
    let xdg = root.path().join("xdg");
    noslop_offline()
        .env("HASAMI_DATA_DIR", &preferred)
        .env("XDG_DATA_HOME", &xdg)
        .args(["dict", "download", dict.name, "--source", &url])
        .assert()
        .code(2);
    assert!(preferred.is_dir());
    assert!(!xdg.exists());

    noslop_offline()
        .env_remove("HASAMI_DATA_DIR")
        .env("XDG_DATA_HOME", &xdg)
        .args(["dict", "download", dict.name, "--source", &url])
        .assert()
        .code(2);
    assert!(xdg.join("hasami").is_dir());
    assert_eq!(requests.load(Ordering::SeqCst), 3);
}

#[test]
fn dict_download_rejects_unknown_names_and_failed_downloads() {
    noslop()
        .args(["dict", "download", "unidic"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains(RECOMMENDED));

    // 圧縮版が 404 なら非圧縮版も試し、どちらもなければ非圧縮版の URL で誤りを伝える。
    // サーバーは目録の先頭の辞書の、展開前のファイルだけを配る。
    let [first, second] = [&DICTIONARIES[0], &DICTIONARIES[1]];
    let (url, requests) = serve_file(&first.file_name(), Vec::new());
    let dir = tempfile::tempdir().unwrap();
    noslop_offline()
        .args(["dict", "download", second.name, "--dir"])
        .arg(dir.path())
        .args(["--source", &url])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("HTTP 404"))
        .stderr(predicate::str::contains(format!(
            "{url}/{} を取得できません",
            second.file_name()
        )))
        .stderr(predicate::str::contains("--uncompressed").not());
    assert_eq!(requests.load(Ordering::SeqCst), 2);
    // --uncompressed なら展開前の辞書を取る。中身の違うものは置かない (大きさが合わない)
    noslop_offline()
        .args(["dict", "download", first.name, "--uncompressed", "--dir"])
        .arg(dir.path())
        .args(["--source", &url])
        .assert()
        .code(2)
        .stdout(predicate::str::contains(format!(
            "{} ({} MB)",
            first.name,
            megabytes(first.size)
        )))
        .stderr(predicate::str::contains(format!(
            "{} の大きさが違います",
            first.file_name()
        )))
        .stderr(predicate::str::contains("--uncompressed").not());
    assert_eq!(requests.load(Ordering::SeqCst), 3);
    assert!(!dir.path().join(second.file_name()).exists());
    assert!(!dir.path().join(first.file_name()).exists());
    assert!(partial_files(dir.path()).is_empty());
}

/// 同じ辞書も古い辞書も取り直し、検証に失敗したときは既存の中身を保つ。
/// 目録の版に依存しないよう、テスト用の小さな辞書を配布する。
#[test]
fn dictionary_download_always_replaces_after_verification() {
    // ライブラリは親プロセスのプロキシ設定を読む。ほかの並列テストの環境を変えずに、
    // このテストだけプロキシを外した子プロセスで実行する。
    const CHILD: &str = "NOSLOP_TEST_DOWNLOAD_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--exact",
                "dictionary_download_always_replaces_after_verification",
                "--nocapture",
            ])
            .env(CHILD, "1");
        for var in [
            "ALL_PROXY",
            "all_proxy",
            "HTTPS_PROXY",
            "https_proxy",
            "HTTP_PROXY",
            "http_proxy",
        ] {
            child.env_remove(var);
        }
        let output = child.output().unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let source = tempfile::tempdir().unwrap();
    let source_path = source.path().join("test.hsd");
    write_dictionary(&source_path);
    let body = fs::read(&source_path).unwrap();
    let dict = noslop::dictionaries::Distributed {
        name: "test",
        summary: "テスト用",
        size: body.len() as u64,
        sha256: hasami::download::sha256_file(&source_path).unwrap().leak(),
        compressed: None,
    };
    let (url, requests) = serve_file(&dict.file_name(), body.clone());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(dict.file_name());
    for (i, old) in [b"old dictionary".as_slice(), body.as_slice()]
        .into_iter()
        .enumerate()
    {
        fs::write(&path, old).unwrap();
        let mut received = 0;
        let placed =
            noslop::dictionaries::download(&dict, dir.path(), &url, true, &mut |r, _| received = r)
                .unwrap();
        assert_eq!(placed, path);
        assert_eq!(fs::read(&path).unwrap(), body);
        assert_eq!(received, dict.size);
        assert_eq!(requests.load(Ordering::SeqCst), i + 1);
    }

    // 大きさが同じでも SHA-256 が違う中身は置かない。
    let mut corrupt = body.clone();
    corrupt[0] ^= 1;
    let (url, requests) = serve_file(&dict.file_name(), corrupt);
    let err = noslop::dictionaries::download(&dict, dir.path(), &url, true, &mut |_, _| {})
        .unwrap_err()
        .to_string();
    assert!(err.contains("SHA-256 が違います"), "{err}");
    assert_eq!(requests.load(Ordering::SeqCst), 1);
    assert_eq!(fs::read(&path).unwrap(), body);
    assert!(partial_files(dir.path()).is_empty());
}

/// `dict download` の表示と同じ、10 進の MB で小数 1 桁。
fn megabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1_000_000.0)
}

#[test]
fn share_specs_point_to_the_share_directory() {
    let data = tempfile::tempdir().unwrap();
    let doc = data.path().join("doc.md");
    fs::write(&doc, DOC_NO_CHAIN).unwrap();
    let check = || {
        let mut cmd = noslop();
        cmd.env_remove("HASAMI_DICT")
            .env_remove("HASAMI_DATA_DIR")
            .env("XDG_DATA_HOME", data.path())
            .args([
                "check",
                "--no-config",
                "--only-rules",
                "P16",
                "--format",
                "json",
                "--dict",
                "share:ipadic",
            ])
            .arg(&doc);
        cmd
    };

    // まだ取得していなければ、取得のコマンドを案内する
    check()
        .assert()
        .code(2)
        .stderr(predicate::str::contains("share:ipadic の辞書がありません"))
        .stderr(predicate::str::contains("`noslop dict download ipadic`"));

    let placed = data.path().join("hasami").join("ipadic.hsd");
    fs::create_dir_all(placed.parent().unwrap()).unwrap();
    write_dictionary(&placed);
    let dictionary_name = hasami::Dictionary::load(&placed)
        .unwrap()
        .meta()
        .name()
        .to_owned();
    let out = check().output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v = json(&out.stdout);
    let morphology = &v["settings"]["morphology"];
    assert_eq!(morphology["method"], "dictionary");
    assert_eq!(morphology["dictionary"]["name"], dictionary_name);
    assert_eq!(morphology["dictionary"]["source"], "file");
    assert_eq!(
        morphology["dictionary"]["path"].as_str(),
        placed.to_str(),
        "share:<名前> は share ディレクトリのファイルに直す"
    );
    assert_eq!(rule_count(&v, "P16"), 1);

    // 設定ファイルの share:<名前> も、設定ファイルのディレクトリ基準のパスにしない
    let project = tempfile::tempdir().unwrap();
    fs::write(
        project.path().join("noslop.toml"),
        "[morphology]\ndictionary = \"share:ipadic\"\n",
    )
    .unwrap();
    let out = noslop()
        .env_remove("HASAMI_DICT")
        .env_remove("HASAMI_DATA_DIR")
        .env("XDG_DATA_HOME", data.path())
        .current_dir(project.path())
        .args(["check", "--only-rules", "P16", "--format", "json"])
        .arg(&doc)
        .output()
        .unwrap();
    let v = json(&out.stdout);
    assert_eq!(
        v["settings"]["morphology"]["dictionary"]["path"].as_str(),
        placed.to_str()
    );

    // HASAMI_DATA_DIR があれば XDG_DATA_HOME より先に見る (hasami の data_dir と同じ規則)。
    // HASAMI_DATA_DIR は置き場そのもので、下に hasami を足さない
    let preferred = tempfile::tempdir().unwrap();
    let placed_in_preferred = preferred.path().join("ipadic.hsd");
    write_dictionary(&placed_in_preferred);
    let out = check()
        .env("HASAMI_DATA_DIR", preferred.path())
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v = json(&out.stdout);
    assert_eq!(
        v["settings"]["morphology"]["dictionary"]["path"].as_str(),
        placed_in_preferred.to_str()
    );
}

/// 古い形式の配布辞書を share:<名前> で指定したときは、CLI と設定ファイルの両方で取り直しを案内する。
#[test]
fn outdated_shared_dictionaries_explain_how_to_download_again() {
    let share = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let name = noslop::dictionaries::RECOMMENDED;
    let filename = format!("{name}.hsd");
    let dictionary = share.path().join(&filename);
    write_dictionary(&dictionary);
    // 辞書の形式の版だけを v5 に戻し、旧形式の読み込みエラーを再現する。
    let mut bytes = fs::read(&dictionary).unwrap();
    bytes[8..12].copy_from_slice(&5u32.to_le_bytes());
    fs::write(&dictionary, bytes).unwrap();
    assert!(matches!(
        hasami::Dictionary::load(&dictionary),
        Err(hasami::DictError::UnsupportedVersion(5))
    ));
    let doc = project.path().join("doc.md");
    fs::write(&doc, DOC_NO_CHAIN).unwrap();

    for spec in [format!("share:{name}"), format!("share:{filename}")] {
        let config = project.path().join("noslop.toml");
        fs::write(&config, format!("[morphology]\ndictionary = \"{spec}\"\n")).unwrap();
        for from_cli in [true, false] {
            let mut cmd = noslop();
            cmd.env("HASAMI_DATA_DIR", share.path())
                .current_dir(project.path())
                .args(["check", "--only-rules", "P16"])
                .arg(&doc);
            if from_cli {
                cmd.args(["--no-config", "--dict", &spec]);
            }
            cmd.assert()
                .code(2)
                .stderr(predicate::str::contains("dictionary format v5"))
                .stderr(predicate::str::contains(dictionary.to_string_lossy()))
                .stderr(predicate::str::contains(format!(
                    "`noslop dict download {name}`"
                )))
                .stderr(predicate::str::contains("自動で選んだ辞書").not());
        }
    }
}

/// 辞書を指定しないとき (auto) は、share ディレクトリの配布辞書を hasami の推奨順で選ぶ。
/// bundled なら share ディレクトリに辞書があっても同梱の辞書。選んだ辞書が読めなければ設定の誤り。
#[test]
fn auto_uses_the_best_dictionary_in_the_share_directory() {
    let share = tempfile::tempdir().unwrap();
    let doc = share.path().join("doc.md");
    fs::write(&doc, DOC_NO_CHAIN).unwrap();
    for name in ["ipadic", "ipadic-neologd-sudachi"] {
        write_dictionary(&share.path().join(format!("{name}.hsd")));
    }
    let best = share.path().join("ipadic-neologd-sudachi.hsd");
    let check = |extra: &[&str]| {
        let mut cmd = noslop();
        cmd.env("HASAMI_DATA_DIR", share.path())
            .args([
                "check",
                "--no-config",
                "--only-rules",
                "P16",
                "--format",
                "json",
            ])
            .args(extra)
            .arg(&doc);
        cmd.output().unwrap()
    };

    let out = check(&[]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v = json(&out.stdout);
    let morphology = &v["settings"]["morphology"];
    assert_eq!(morphology["requested"], "auto");
    assert_eq!(morphology["dictionary"]["source"], "file");
    assert_eq!(morphology["dictionary"]["path"].as_str(), best.to_str());
    assert_eq!(rule_count(&v, "P16"), 1);

    // dictionary = "auto" と --dict auto も同じ辞書を選ぶ (--dict は辞書を必須にする)
    let out = check(&["--dict", "auto"]);
    let v = json(&out.stdout);
    assert_eq!(v["settings"]["morphology"]["requested"], "required");
    assert_eq!(
        v["settings"]["morphology"]["dictionary"]["path"].as_str(),
        best.to_str()
    );

    // bundled は share ディレクトリの辞書を見ない
    let out = check(&["--dict", "bundled"]);
    if cfg!(feature = "bundled-dict") {
        let v = json(&out.stdout);
        assert_eq!(
            v["settings"]["morphology"]["dictionary"]["source"],
            "bundled"
        );
    } else {
        assert_eq!(out.status.code(), Some(2));
    }

    // dict list は、辞書を指定しないときに今使う辞書を示す
    noslop()
        .env("HASAMI_DATA_DIR", share.path())
        .args(["dict", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("今は ipadic-neologd-sudachi ("));

    // 選んだ辞書が読めなければ、下の候補 (ipadic) に切り替えずに設定の誤り
    fs::write(&best, b"not a dictionary").unwrap();
    let out = check(&[]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("自動で選んだ辞書"), "{stderr}");
    assert!(
        stderr.contains("`noslop dict download ipadic-neologd-sudachi`"),
        "{stderr}"
    );
}

/// ユーザーの設定 (~/.config/noslop/config.toml) の上に、プロジェクトの設定を項目ごとに重ねる。
#[test]
fn the_user_config_is_layered_under_the_project_config() {
    let home = tempfile::tempdir().unwrap();
    let user_config = home
        .path()
        .join(".config")
        .join("noslop")
        .join("config.toml");
    fs::create_dir_all(user_config.parent().unwrap()).unwrap();
    // 独自ルール X01 と、share ディレクトリの辞書の指定 (相対パスでない share: はそのまま)
    fs::write(
        &user_config,
        format!("{CONFIG}\n[morphology]\ndictionary = \"share:ipadic\"\n[files]\nexclude = [\"/drafts/\"]\n"),
    )
    .unwrap();
    // auto なら推奨順の先頭 (ipadic-neologd-sudachi) を選ぶので、ユーザーの設定 (share:ipadic) が
    // 効いているかを見分けられる
    let share = tempfile::tempdir().unwrap();
    let [ipadic, best] =
        ["ipadic", "ipadic-neologd-sudachi"].map(|name| share.path().join(format!("{name}.hsd")));
    write_dictionary(&ipadic);
    write_dictionary(&best);
    let dictionary_path = |v: &serde_json::Value| {
        PathBuf::from(
            v["settings"]["morphology"]["dictionary"]["path"]
                .as_str()
                .unwrap(),
        )
    };

    let dir = workspace();
    fs::remove_file(dir.path().join("noslop.toml")).unwrap();
    fs::create_dir_all(dir.path().join("drafts")).unwrap();
    fs::write(dir.path().join("drafts/wip.md"), DOC_WITH_TERM).unwrap();
    let check = |extra: &[&str]| {
        let mut cmd = noslop();
        cmd.env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .env("HASAMI_DATA_DIR", share.path())
            .current_dir(dir.path())
            .args(["check", "--format", "json"])
            .args(extra);
        let out = cmd.output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        json(&out.stdout)
    };

    // プロジェクトの設定がなくても、ユーザーの設定が効く。除外は検査の起点 (.) が基準
    let v = check(&[]);
    assert_eq!(x01_count(&v), 1, "docs/guide.md だけ (drafts/ は除外)");
    assert_eq!(dictionary_path(&v), ipadic);

    // プロジェクトの設定の同じ ID の独自ルールは、ユーザーの定義を置き換える
    fs::write(
        dir.path().join("noslop.toml"),
        "[[custom]]\nid = \"x01\"\npattern = \"問題のない\"\nmessage = \"プロジェクトの定義\"\n[files]\nexclude = []\n",
    )
    .unwrap();
    let v = check(&[]);
    let messages: Vec<&str> = v["files"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|f| f["diagnostics"].as_array().unwrap())
        .filter(|d| d["ruleId"] == "x01")
        .map(|d| d["message"].as_str().unwrap())
        .collect();
    assert_eq!(
        messages, ["プロジェクトの定義"; 2],
        "exclude = [] でユーザーの除外も外れる"
    );
    assert_eq!(x01_count(&v), 0);
    assert_eq!(
        dictionary_path(&v),
        ipadic,
        "プロジェクトに書いていない項目はユーザーの設定"
    );

    // --no-config はユーザーの設定も読まない (辞書は auto で選ぶ)
    let v = check(&["--no-config"]);
    assert_eq!(x01_count(&v), 0);
    assert_eq!(dictionary_path(&v), best);
}
