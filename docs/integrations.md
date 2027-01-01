# AI エージェントとの連携

文章を書いた AI エージェントや人間の編集者に noslop の指摘を渡すときは、検査のタイミングと渡したい形式に合わせて連携方法を選びます。

| 方法 | 使いどころ | 渡すもの |
|---|---|---|
| `noslop check --report brief` | 検査結果を AI や編集者に貼り付けて直してもらう。プログラムや LLM に渡すなら JSON・TOON | 改稿指示 (Markdown・JSON・TOON) |
| `noslop skill-install` | エージェントに、日本語の文章を書いた・直した後の見直しの手順を覚えさせる | スキル (`SKILL.md`) |
| `noslop mcp` | エージェントが自分で検査・改稿の前後の比較を呼ぶ (Claude Code・Codex CLI など) | 改稿指示・確認事項 (Markdown・JSON・TOON) |
| `noslop hook claude-code` | Claude Code がファイルを書いた直後、gws や gwscli で Google ドキュメント・スプレッドシート・スライドに書き込む前、応答を終えたときに、自動で指摘を渡す | 短い改稿指示 |
| `noslop hook command` | claw-hooks のコマンドフックから、gws や gwscli で書き込む値を書き込む前に検査する (Claude Code・Codex CLI など) | 止める理由・短い改稿指示 (テキスト) |
| `noslop hook file <PATH>` | 編集したファイルのパスだけを渡すフックの仕組み (claw-hooks の extension_hooks など) から、同じ指摘を渡す | 短い改稿指示 (テキスト) |
| `noslop hook git-diff` | フックの入力を渡せない Stop の仕組み (claw-hooks の stop_hooks など) から、リポジトリのコミットしていない変更の指摘を渡す | 短い改稿指示 (テキスト) |

どの方法でも、渡すのは「どこを、なぜ見直すか」と改稿の制約です。語句の置き換え方は指示しません。指摘は疑いの提示なので、件数を減らすこと自体を目的にすると、読点を一律に削る・体言止めを機械的に足すといった別の均一さが生まれます。そのため改稿指示には、残してよいことと、再実行を 1 回で打ち切ることを必ず書いています。

```mermaid
sequenceDiagram
    participant Agent as AI エージェント
    participant CC as Claude Code
    participant Hook as noslop hook claude-code
    participant MCP as noslop mcp

    Agent->>CC: Write / Edit で文書を書く
    CC->>Hook: PostToolUse の入力 (JSON)
    Hook-->>CC: additionalContext (短い改稿指示)
    CC-->>Agent: ツールの結果の横に改稿指示を添える
    Agent->>MCP: tools/call check (必要なら)
    MCP-->>Agent: 改稿指示 (brief)
    Agent->>Agent: 効果の大きい箇所だけ直す / 理由を書いて残す
    Agent->>MCP: tools/call diff (直す前と後の本文)
    MCP-->>Agent: 新しく出た指摘・消えた事実・足した人や担当・改稿の偏り
```

## フックの省略分を確認する

Stop フックの出力を文字数で省略した場合は、注記のコマンドで同じ変更範囲の指摘を全件取得できます。実行場所と、ジャンル・設定ファイル・読みやすさの選択を引き継ぎます。`--brief-limit unlimited` は箇所を省略せず、フックが件数だけにした[弱い手掛かりの情報の指摘](#弱い手掛かりの情報の指摘を件数だけにする)も返します。フックの `--max-chars unlimited` は文字数で切りません。案内するコマンドは、Windows では PowerShell、ほかの OS では POSIX シェルで実行する形です。パスや設定名は展開されないよう引用し、実行場所に移れなければ検査を始めません。

```bash
noslop check --git-diff --no-readability --format json
noslop check --git-diff --no-readability --report brief --format toon --brief-limit unlimited
```

`--whole-file` を指定した Stop と `hook file` の省略分は、同じフックを上限なしで再実行するコマンドを案内します。PostToolUse と書き込みの検査では、文字数で省略した分の全件を再現するコマンドは案内しません。検査した文章と表示されたルールを見直してください。PostToolUse は、ファイル全体を検査するコマンドなら案内します (変わった行に絞ったときと、弱い手掛かりの情報の指摘を件数だけにしたとき)。書き込む値を改めて検査したいときは、その文章自体を個別に検査します。書き込みのコマンドを再実行する必要はありません。

フックは編集のたびに動くため、8 MiB を超えるファイルと読めないファイルを飛ばします。`check --git-diff` はこの大きさの上限を設けず、読み込みの失敗を通常の `check` と同じエラーとして返します。指摘の集合を比較するときは、フックが飛ばしたファイルも確かめてください。

## 改稿指示 (`--format brief`)

```bash
noslop check --format brief docs/
noslop check --format brief --brief-limit 3 draft.md | pbcopy   # AI に貼り付ける
cat draft.md | noslop check --format brief --stdin-filename draft.md -
```

Markdown の先頭に改稿のルールを載せます。主張・確信度・数字・固有名詞・引用・想定読者は維持し、原文にない事実・数字・体験は足さず、足りなければ書き手に確認します。同じ直しを一律に当てず、件数を減らすためだけに直すことも避けます。指摘を残す場合は理由を添えて書き手に報告します。

再実行は 1 回だけです。直す前の文書があれば `noslop diff` で、新しく出た指摘、消えた数字・固有名詞、主語や依頼先に足した人や担当をまとめて確かめます。

| 続く節 | 内容 |
|---|---|
| ファイルごとの節 | 抑制していない指摘の件数（AI 臭さ / 独自ルール / 読みやすさ） |
| 優先して見る箇所 | ルールの日本語名と件数、なぜ疑わしいか（説明文の「なぜ問題か」の冒頭）、直し方の方向、該当箇所（行・指摘・原文） |
| 読みやすさの指摘 | 優先度が低い指摘を別にまとめ、件数を同じ形式で表示（「読みやすさ・情報 1 件」） |
| 編集の問い | 具体性や段落の論旨、エッセイなら書き手自身の判断や経験など、ルールでは拾えない観点。答えが「いいえ」でも、書き手に確かめずに内容を足さないよう注意を添えます。 |

「優先して見る箇所」はルールごとにまとめ、重大度の高い順、[手掛かりの強い順](output.md#手掛かりの強さ)、件数の多い順に並べます。「AI 臭さ・警告 2 件・強い手掛かり」のように、レーン名・最も高い重大度・件数を表示します。AI 臭さのレーンには、最も重い指摘のうち最も強い手掛かりを添えます。該当箇所は 1 ルールあたり `--brief-limit` 件（既定 5）までで、残りは「ほか N 件」とまとめます。

抑制コメントで残した指摘は載せません。指摘が 1 件もなければ、noslop の観点では直す必要がないことと、内容の正しさや読み手への合い方までは確かめていないことだけを出します。終了コードは他の形式と同じです (`--fail-on`)。

文書全体の点数は付けません。件数は見直す箇所の量で、文章の出来を表すものではないため、改稿のルールで件数を減らすことを目的にしないよう断っています。抑制コメントも、指摘を消すための手段としては勧めません。改稿した側は、残した指摘とその理由を書き手への報告に添え、書き手が今後も残すと決めた箇所にだけ抑制コメントを書きます。

### JSON と TOON (`--report brief --format json|toon`)

```bash
noslop check --report brief --format json draft.md   # プログラムで扱う
noslop check --report brief --format toon draft.md   # LLM に少ないトークンで渡す
```

Markdown と同じ改稿指示を、データとして出します。JSON と TOON は同じデータの符号化違いです。

| 階層 | フィールド |
|---|---|
| 全体 | `schemaVersion` (版。互換性のない変更で上げる。いまは 2)・`kind` (`brief`)・`tool`・`columnUnit` (`unicode-scalar`)・`settings` (`genre`・`method` (判定の方式。`dictionary`: 形態素解析の辞書の品詞で判定した、`surface`: 辞書なしの近似)・`dictionary` (使った辞書の名前。手元のパスは載せない))・`revisionRules` (改稿のルール)・`editorialQuestions` (編集の問い)・`note` (指摘がないときの断り書き。あれば `null`)・`files`・`cleanFiles` (指摘のないファイル。20 件まで)・`omittedCleanFiles`・`warnings` (抑制コメントの注意。`path`・`message`)・`errors` (読めなかったファイル。`path`・`message`) |
| `files[]` | `path`・`counts` (`slop`・`custom`・`readability`)・`rules`・`occurrences` |
| `rules[]` | `ruleId`・`ruleName`・`title`・`lane`・`maxSeverity`・`signal` (手掛かりの強さ。最も重い指摘のうち最も強いもの。AI 臭さのレーンだけで、ほかは `null`)・`count` (未抑制の件数)・`omittedCount` (`--brief-limit` を超えて載せなかった件数)・`why` (なぜ疑わしいか)・`hint` (直し方の方向。2 つあれば ` / ` でつなぐ) |
| `occurrences[]` | `ruleId` (`rules` を参照)・`line`・`column` (1 始まり。列は Unicode スカラー値の個数)・`signal` (その指摘の手掛かりの強さ。語句ルールでは語句ごとに違うことがある)・`message`・`excerpt` (指摘を含む文の抜粋。文を持たない指摘は `null`) |

ルールと該当箇所を入れ子にせず、2 つの表に分けているのは、TOON で 1 行 1 要素の表 (tabular form) にするためです。同梱の `examples/ai-smelly.md` を `--no-config --dict bundled` で検査した改稿指示では、トークン数 (`o200k_base`) が TOON 3,893・Markdown 4,406・JSON 4,566 (改行なし) / 5,661 (整形) になります。

データには、metrics・fingerprint・抑制した指摘・バイト位置を入れません。指摘の追跡や前回の結果との突き合わせには全指摘のレポート (`--format json`・`--format toon`) を使います。`note` は指摘がないときだけ入り、内容の正しさまでは確かめていないことを伝えます。

TOON の符号化は公式の Rust 実装 [toon-format](https://github.com/toon-format/toon-rust) (仕様 v4.4) で行います。区切りはカンマ、インデントは 2、末尾に改行を付けません。レーン別件数などのマップも表として出るため、行の配置を固定とみなさず、TOON のデコーダーで読み取ってください。全指摘・改稿指示・diff の出力は、リファレンス実装 (`@toon-format/toon` 4.4.0) の strict モードで JSON と同じデータに戻ることを確かめています。引用符・改行などを含む抜粋と値の型は、Rust 側でも復号して照合します。

## スキル (`noslop skill-install`)

```bash
noslop skill-install claude                       # ~/.claude/skills/noslop/SKILL.md
noslop skill-install codex                        # ~/.codex/skills/noslop/SKILL.md
noslop skill-install claude --dir .claude/skills  # プロジェクトに置く
```

[skills/SKILL.md](../skills/SKILL.md) (バイナリに埋め込んである) を、エージェントのスキルの置き場に `noslop/SKILL.md` として書きます。すでにあれば上書きするので、noslop を更新したら入れ直してください。ソースから `make install` で入れた場合は、バイナリを入れたあとに Claude Code と Codex CLI の両方へ自動で入れ直します (入れる先は `SKILL_TARGETS` で選べ、空にすると入れません)。

スキルには、日本語の文章を書いた後や直した後の見直し、推敲、AI っぽさのチェックの手順と、TOON の読み方を書いています。`noslop check --report brief --format toon` で直す箇所を受け取り、改稿のルールに従って直した後、`noslop diff` で 1 回だけ確かめます。

## MCP サーバー (`noslop mcp`)

標準入出力で JSON-RPC 2.0 のメッセージを 1 行に 1 つずつやり取りする MCP サーバーです。非同期ランタイムは使わず、1 リクエストずつ順に処理します。

### ツール

| ツール | 引数 | 返すもの |
|---|---|---|
| `check` | `text` (必須)、`filename` (拡張子で Markdown・テキスト・コードを判断。コードならコメント・静的な文字列・JSX/HTML の文言を検査する。`[code] static_text = false` でコメント/docstring のみにできる)、`genre`、`report` (`brief` 既定 / `full`)、`format` (`markdown` / `json` / `toon`) | `report: brief` は改稿指示 (`format` の既定は `markdown`)、`report: full` は `check --format json` と同じ全指摘のレポート (`format` の既定は `json`)。`markdown` は `brief` のときだけ |
| `diff` | `before`・`after` (必須)、`filename`、`genre`、`format` (`text` 既定 / `json` / `toon`) | `noslop diff` と同じ確認事項 (新しく出た指摘・事実の変化・改稿の偏り)。text は端末向けの書式を外して返す |
| `explain` | `rule` (必須、ID か名前)、`genre` | `noslop explain` と同じ説明 |
| `rules` | `genre` | `noslop rules` と同じ一覧 (手掛かりの強さの列を含む) |
| `review` | `text`（全文）、`filename`、`profile`、任意の`response` | 18観点の依頼JSON。クライアントが読んだ結果を`response`で渡すと原文と照合したJSON（[文章レビュー](review.md)） |

引数の誤り (本文がない、未知のジャンルなど) と設定ファイルの誤りは、サーバーを止めずにツールの実行エラー (`isError: true`) として返します。エージェントはその文面を読んで引数を直せます。表にない引数は読みません (以前の版の `experimental` を渡しても無視します)。未知のツール名と壊れたメッセージは JSON-RPC のエラーで返します。1 メッセージは 8 MiB、`check` の本文は 4 MiB までです。

### 対応する版

| 版 | 方式 |
|---|---|
| `2026-07-28` | リクエストごとに `_meta` で版とクライアントの能力を名乗る方式。`server/discover` に答え、結果に `resultType` と、`_meta` のサーバー名を載せる。対応外の版には `-32022` (Unsupported protocol version) を、`_meta` の必須項目がなければ `-32602` を返す |
| `2025-11-25`・`2025-06-18`・`2025-03-26`・`2024-11-05` | `initialize` で版を決める方式。要求された版に対応していれば同じ版を、そうでなければ `2025-11-25` を返す。結果はその版の形のまま (`resultType` は付けない) |

`_meta` で版を名乗らないリクエストは、`initialize` の後 (と `ping`) だけ受け付けます。版の決まらないまま処理すると、クライアントがサーバーの方式を判別できないためです。

### 設定ファイル

`check` と同じく、ユーザーの設定 (`~/.config/noslop/config.toml`) に、`noslop.toml` / `.noslop.toml` を親ディレクトリへたどって見つけたプロジェクトの設定を重ねます。プロジェクトの設定を探し始める場所は、環境変数 `CLAUDE_PROJECT_DIR` があればそのディレクトリ (Claude Code が起動したサーバーに渡すプロジェクトのルート)、なければサーバーの作業ディレクトリです。`noslop mcp --config path/to/noslop.toml` でプロジェクトの設定を差し替えたり、`--no-config` でどちらも読まないようにしたりもできます。設定を変えたらサーバーを起動し直してください。

設定ファイルの `[morphology]` (形態素解析の辞書) も効きます。既定 (`dictionary = "auto"`) では、share ディレクトリに取得した配布辞書があればそれを、なければ同梱の辞書を使います。同梱の辞書は、辞書を使うルール (P15・P16・R18・R20) が動く最初の呼び出しで読み、以後の呼び出しで共有します。ファイルの辞書 (share ディレクトリの辞書を含む) は、呼び出しごとに mmap で読みます。使った方式は結果の `settings` (`method`・`dictionary`) に載ります。フックは既定で読みやすさのルール (P15・P16・R20) を止めて動きます。ジャンルが general・essay なら、AI 臭さのルールの R18 が辞書を使うので、フックも辞書を読みます。tech・business では R18 が動かないので、辞書を探しません。

### Claude Code に登録する

```bash
# このプロジェクトだけで使う (local スコープ)
claude mcp add noslop -- noslop mcp

# チームで共有する (.mcp.json に書かれる)
claude mcp add --scope project noslop -- noslop mcp
```

`.mcp.json` に直接書く場合:

```json
{
  "mcpServers": {
    "noslop": {
      "type": "stdio",
      "command": "noslop",
      "args": ["mcp"]
    }
  }
}
```

### Codex CLI に登録する

```bash
codex mcp add noslop -- noslop mcp
```

`~/.codex/config.toml` (信頼したプロジェクトなら `.codex/config.toml` も可) に直接書く場合:

```toml
[mcp_servers.noslop]
command = "noslop"
args = ["mcp"]
```

`noslop` が `PATH` にない場合は、`command` に `~/.cargo/bin/noslop` のようなフルパスを書いてください。

## Claude Code のフック (`noslop hook claude-code`)

Claude Code のフックは指摘があるときだけ短い改稿指示を返します。指摘がないときや検査の対象外のときは何も出力せず、終了コード 0 で終わります。

| イベント | 見るもの | 返し方 |
|---|---|---|
| PostToolUse (Write / Edit / MultiEdit) | 書き換えたファイルの、今回変わった行 | `additionalContext` (ツールの結果の横に添える) |
| PreToolUse (Bash) | gws や gwscli で Google ドキュメント・スプレッドシート・スライドに書き込む値 | ドキュメントの本文に警告以上の指摘があれば 1 度だけ `deny` (理由に改稿指示)。ほかは `additionalContext` |
| Stop | リポジトリのコミットしていない変更 (HEAD との差分と、追跡していないファイル) の変わった行 | `additionalContext` (エラーでない指摘として会話が続く) |

`additionalContext` は、Claude Code がシステムリマインダーとして添えるので、Claude は補足として受け取ります。PostToolUse で `decision: "block"` や終了コード 2 を使わないのは、ツールの失敗に見えるためです。

設定例は [examples/claude-code-settings.json](../examples/claude-code-settings.json) にあります。`~/.claude/settings.json` (すべてのプロジェクト)、`.claude/settings.json` (プロジェクトで共有)、`.claude/settings.local.json` (自分だけ) のいずれかに書きます。使わないイベントは書かなくてかまいません。

```json
{
  "hooks": {
    "PostToolUse": [
      {
        "matcher": "Write|Edit|MultiEdit",
        "hooks": [
          { "type": "command", "command": "noslop hook claude-code", "timeout": 30 }
        ]
      }
    ],
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [
          { "type": "command", "command": "noslop hook claude-code", "timeout": 30 }
        ]
      }
    ],
    "Stop": [
      {
        "hooks": [
          { "type": "command", "command": "noslop hook claude-code", "timeout": 60 }
        ]
      }
    ]
  }
}
```

### フック共通の設定と出力

フックの入力にある `cwd` から親へたどってプロジェクトの設定を探し、ユーザーの設定（`~/.config/noslop/config.toml`）に重ねます。

| オプション | 動作 |
|---|---|
| `--config` | プロジェクトの設定を差し替えます。 |
| `--no-config` | どちらの設定も読みません。 |
| `--include-readability` | AI 臭さと独自ルールに加えて、既定では止めている読みやすさのルールも検査し、指摘を返します。 |
| `--brief-limit` | 1 ルールあたりの箇所を指定します（既定 3 件）。`--brief-limit unlimited` なら全件を返します。 |

通常は、重大度が情報で手掛かりが弱い指摘には[件数だけを添えます](#弱い手掛かりの情報の指摘を件数だけにする)。`--brief-limit unlimited` ならこの指摘も省きません。

Claude Code は 10,000 文字を超える文字列をファイルに保存し、先頭しか表示しません。そこでフックは出力を行単位で 9,000 文字までに切ります。

入力が JSON として読めない場合や 32 MiB を超える場合、設定ファイルが壊れている場合は、標準エラーに理由を書いて終了コード 1 で終わります。Claude Code はこれを処理を止めないエラーとして扱います。

フックの引数の書き誤り（`--brief-limt` など）も終了コード 1 です。ほかのサブコマンドでは引数の誤りに 2 を返しますが、Claude Code は 2 をツールの呼び出しを止める合図として扱うためです。

### 弱い手掛かりの情報の指摘を件数だけにする

どのフックも、重大度が情報で手掛かりが弱い指摘は詳しく返さず、件数だけを添えます。編集のたびに返す改稿指示に、人の文書にもよく出る軽い指摘まで並べると、直す必要の低い箇所まで直させてしまうためです。`hook file`・`hook git-diff`・`hook command` も同じです。

省くのは、重大度が情報で、[手掛かりの強さ](output.md#手掛かりの強さ)が弱い指摘だけです。重大度は、設定の `[rules.<ID>] severity` で変えた後の値で見ます。警告以上の指摘は、手掛かりが弱くても詳しく返します。手掛かりが強い・中程度の指摘と、強さを持たない読みやすさ・独自ルールの指摘も省きません。`--brief-limit unlimited` を付けたフックは、省かずにすべての指摘を返します。

省いたときは、指摘の後ろに「弱い手掛かりの情報の指摘 2 件は省きました。全件は `…` で確認できます。」のような 1 行を添えます。件数は、改稿指示に載せたファイルの分だけを数えます。省いた後に返す指摘が残らないファイルは、指摘がないファイルと同じに扱い、すべてのファイルがそうなら何も出力しません。`hook git-diff` も、指摘がないときと同じく終了コード 0 で終わります。

確認コマンドは、どれも `--brief-limit unlimited` を付けて、省いた指摘も返します。

| フック | 確認コマンド |
|---|---|
| PostToolUse | 書き換えたファイルの全体を `noslop check --report brief` で検査する (読みやすさの選択・ジャンル・設定ファイルを引き継ぐ) |
| Stop・`hook git-diff` | [フックの省略分を確認する](#フックの省略分を確認する)と同じ (`--whole-file` なら同じフックを上限なしで実行し直す) |
| `hook file` | 同じフックを上限なしで実行し直す |
| gws・gwscli の書き込み (PreToolUse・`hook command`) | 添えない (書き込む値はファイルにないため) |

書き込みを止めるかどうかは、省く前の指摘で決めます。止めるのは本文に警告以上の指摘があるときで、省くのは情報の指摘だけなので、止める条件は変わりません。

### 書き換えたファイル (PostToolUse)

Write / Edit / MultiEdit で書き換えたファイルのうち、`[files] extensions`（既定は `md` / `markdown` / `txt`）か `[code] extensions`（コードの文言を検査する拡張子。既定は空）に該当するものを検査します。`[files] exclude` や `.noslopignore` に当たるファイルと、8 MiB を超えるファイルは除きます。

編集のたびに同じ指摘が届くと、残すと決めた箇所まで直しかねません。そこで、今回の変更行に指摘の箇所か文脈（文・段落）が重なるものだけを返します。

| ツールから得られた情報 | 検査結果を絞る範囲 |
|---|---|
| ツールの結果に差分（`tool_response.structuredPatch`）がある | 差分から求めた変更行 |
| 差分がなく、Edit / MultiEdit の `new_string` の位置が一意に決まる | その文字列がある行 |
| 同じ文字列がほかにもある、削除だけの編集、別のフックによる整形などで文字列が見つからない | ファイル全体 |

新しいファイルも全体を見ます。毎回ファイル全体の指摘を受け取るには `--whole-file` を付けます。

改稿指示の 1 行目には「noslop が draft.md に AI 臭さの疑いを 2 件、独自ルールの指摘を 1 件見つけました。」のように、指摘のあるレーンだけ件数を表示します。改稿のルールに続いて、ルールごとの件数（「AI 臭さ・警告 1 件・強い手掛かり」）・直し方の方向・該当箇所が並びます。

変更行に絞ったときや、手掛かりが弱い情報の指摘を件数だけにしたときは、ファイル全体を検査するコマンド（`noslop check --report brief --brief-limit unlimited ... -- <パス>`）を添えます。編集時の出力を短くしたい場合は、1 ルールあたりの箇所を減らす（`--brief-limit 1`）か、読みやすさのルールを止めたまま（既定）にしてください。

一括置換 (`replace_all`) では、重なった出現も含めた候補行をすべて検査します。元から同じ文言があった行と、今回挿入した部分を区別できない場合は、実際の変更行より広い範囲の指摘が返ることがあります。

### 応答を終えたとき (Stop)

Stop の入力には、そのターンに編集したファイルが含まれません。そこで、作業ディレクトリ (入力の `cwd`) を含む git の作業ツリーの、コミットしていない変更を検査します。Bash で書き換えたファイルのように、PostToolUse の検査を通らなかった変更も拾えます。

- HEAD との差分 (index と作業ツリーの両方) のあるファイルは変わった行に、追跡していないファイル (`.gitignore` などで無視するものを除く) はファイル全体に、重なる指摘だけを返します。消したファイルは見ず、名前を変えたファイルは変える前との差分の行を見ます。コミットがまだなければ、index と追跡していないファイルの全体を見ます。`--whole-file` を付けると、変わったファイルの全体の指摘を返します
- 対象の選び方は PostToolUse と同じです (拡張子・`[files] exclude`・`.noslopignore`)。シンボリックリンクと 8 MiB を超えるファイルは見ません。UTF-8 でないファイルは、標準エラーに 1 行書いて飛ばします。git の外では何もしません
- 複数のファイルの指摘は、1 つの改稿指示にまとめます (見出しと改稿のルールは 1 度だけ書き、ファイルごとに件数の行と指摘を並べます)
- `stop_hook_active` が真 (このフックで会話を続けた後の Stop) なら何もしません。同じ指摘をもう出さないための記録は持たないので、コミットするまでは、残した指摘も応答を終えるたびに出ます。改稿指示の注記で、残すと決めた指摘は直さなくてよいと伝えます
- git の index は書き換えません (`diff.autoRefreshIndex=false` で差分を取ります)。Stop のたびに自動でコミットする仕組みを併用するなら、noslop を先に動かしてください。コミットの後では差分が空になります

<a id="gws-の書き込み-pretooluse"></a>

### gws と gwscli の書き込み (PreToolUse)

`$'...'` の ANSI-C クォートに NUL のエスケープがあれば、Bash と同じく、その引用文字列はそこで終わります。NUL から閉じる引用符までの文言は検査の対象外です。引用符を閉じた後に別の文字列を連結した場合は、その部分も検査します。`\x`・`\u`・`\U` の直後に 16 進数字がないときは、バックスラッシュも含めて文字のまま扱います。

Bash の呼び出しのうち、[gws](https://github.com/googleworkspace/cli) と `gwscli` で Google ドキュメント・スプレッドシート・スライドに書き込むものを、書き込む前に検査します。

- コマンドは tree-sitter-bash で解析し、静的に決まる値 (クォートした文字列と、`--json "$(cat <<'EOF' ... EOF)"` のようなヒアドキュメント) だけを読みます。ヒアドキュメントをそのまま出すコマンドとして扱うのは `cat`・`/bin/cat`・`/usr/bin/cat` です。ほかのパスにある同名の実行ファイルの出力や、変数などで決まる値は読みません。コマンドを実行したり、コマンドが読むファイルを開いたりはしません。`&&`・`;`・パイプ・サブシェルでつないだ呼び出しと、`env`・`command` を前に付けた呼び出しは読み、`bash -c '...'`・`sudo`・スクリプトの中の呼び出しは読みません (`bash -c` と `sudo` の中まで読むなら、claw-hooks のコマンドフック [`noslop hook command`](#claw-hooks-のコマンドフック-noslop-hook-command) を使います)。`gws` を含まないコマンドは、設定も読まずに素通しします
- 検査する値は次のとおりです。日本語を含まない値と、`=` で始まるセル (数式) は見ません

  | コマンド | 値 | 扱い |
  |---|---|---|
  | `gwscli sheets update_values` / `append_values` | `--values` (JSON の行列) | 短い値 (セルごと) |
  | `gwscli sheets update_spreadsheet` | `--requests` の `updateCells.rows[].values[].userEnteredValue.stringValue` | 短い値 (セルごと) |
  | `gwscli docs update_doc` | `--requests` の `insertText.text` | 本文 |
  | 〃 | `--requests` の `replaceAllText.replaceText` | 短い値 |
  | `gwscli slides update_presentation` | `--requests` の `insertText.text`・`replaceAllText.replaceText` | 短い値 |
  | `gws docs +write` | `--text` | 本文 |
  | `gws docs documents batchUpdate` | `requests[].insertText.text` | 本文 |
  | 〃 | `requests[].replaceAllText.replaceText` | 短い値 |
  | `gws docs documents create` | `title` | 短い値 |
  | `gws sheets +append` | `--values` (カンマ区切り)・`--json-values` | 短い値 (セルごと) |
  | `gws sheets spreadsheets values update` / `append` | `values` | 短い値 (セルごと) |
  | `gws sheets spreadsheets values batchUpdate` / `batchUpdateByDataFilter` | `data[].values` | 短い値 (セルごと) |
  | `gws sheets spreadsheets batchUpdate` | `updateCells`・`appendCells`・`repeatCell` の `userEnteredValue.stringValue` | 短い値 (セルごと) |

- gwscli の `--requests` はリクエストごとに繰り返します。指摘の `--requests[1].insertText.text` は 2 回目の指定です。値を読めない指定が途中にあっても、番号は詰めません。`--values[0][1]` は先頭行の 2 列目を指します

- ドキュメントの本文に警告以上の指摘があれば、1 度目は書き込みを止め (`deny`)、理由に改稿指示を載せます。Claude は直してから書き込み直すか、残すと決めたら同じコマンドをもう一度実行します。止めた書き込みと同じもの (同じセッションで、同じコマンド・宛先・値のもの) は、止めてから 30 分のあいだ、検査せずにそのまま通します。何度実行しても通り、通しても期間は延びません。この記録は書き込みの許可ではなく、一度示した指摘を繰り返さないためのものです
- 改稿指示の文書の名前には、コマンドと、値の決まる宛先を入れます (`gws docs +write (--document D1) の --text` など)。1 つのコマンドに同じ種類の書き込みが並んでも見分けられます
- セル・タイトルのような短い値の指摘、情報の指摘だけのとき、`--dry-run` のときは止めずに、改稿指示をツールの結果の横に添えます (`additionalContext`。Claude には書き込みの後に届きます)。短い値は、1 文ずつ判定するルールだけを当てた未校正の判定だからです。短い値は 1 行に 1 つ並べて検査し、改稿指示の後ろに行と値の対応 (`L2 = values[0][1]` など) を添えます
- 書き込む値は平文として入るので、`**語句**` のような Markdown の強調の記法は、太字にならずに記号のまま残ります。P23 (記法の残骸) は、値に残った `**…**` を情報の指摘として拾います。書き込み先が記法を描画するかをフックは知らないので、止めません。P23 の強さは Markdown の文書の警告で測った「弱い」ですが、平文の値に出るこの情報の指摘は測れていないので中程度の手掛かりとして扱い、フックでも箇所まで知らせます。太字が要るなら、記号を外して書式を付けるリクエスト (`batchUpdate` の `updateTextStyle` など) で付けます
- 実行時に決まる語で書き込みの形が変わりうるときも、止めずに知らせます。クォートしていない変数・グロブ (`$EXTRA`・`*.txt`。消えることも分かれることもある) と、フラグの値の位置の外にある値の決まらない語 (`"$FLAG"`。`--dry-run` や `--text` かもしれない) がこれに当たります。宛先のようなフラグの値に 1 語だけ入る変数 (`--document "$DOC"`) は、書き込みの形を変えないので止めます
- 止めた記録はキャッシュのディレクトリ (`$XDG_CACHE_HOME/noslop/hook-state`、なければ macOS は `~/Library/Caches/noslop/hook-state`、Linux は `~/.cache/noslop/hook-state`、Windows は `%LOCALAPPDATA%\noslop\cache\hook-state`) に、書き込みごとに置きます。置くのはハッシュと時刻だけで、書き込む値やコマンドは保存しません。記録を残せないとき (入力にセッションの ID がない・キャッシュのディレクトリに書けない) は、打ち直しても通せないので止めずに知らせます

### 手で試す

```bash
# 書き換えたファイル
printf '{"hook_event_name":"PostToolUse","tool_name":"Write","cwd":"%s","tool_input":{"file_path":"docs/guide.md"}}' "$PWD" \
  | noslop hook claude-code

# 応答を終えたとき (リポジトリのコミットしていない変更)
printf '{"hook_event_name":"Stop","cwd":"%s","stop_hook_active":false}' "$PWD" | noslop hook claude-code
```

指摘があれば `{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":"..."}}` のような JSON が 1 行出ます。何も出なければ、対象外か指摘がないかのどちらかです。

## パスだけを渡すフック (`noslop hook file`)

フックの入力 (JSON) を渡せず、編集したファイルのパスだけを渡す仕組みから呼ぶためのものです。たとえば [claw-hooks](https://github.com/owayo/claw-hooks) の `extension_hooks` は、編集したファイルのパスを `{file}` でコマンドに渡し、コマンドの出力をエージェントに返します。

検査するかどうかは noslop が決める (対象外のファイルでは何も出さずにすぐ終わる) ので、編集したすべてのファイルを渡せば足ります。claw-hooks v26.9.103 以上なら、すべてのファイルに当てるキー `"*"` の 1 行で済みます。`"*"` のコマンドは、拡張子のキーのコマンド (整形など) の後に動きます。

```toml
# ~/.config/claw-hooks/config.toml
[extension_hooks]
".rs" = ["rustfmt {file}"]
"*" = ["noslop hook file --max-chars 900 {file}"]
```

- 拡張子のキーにも noslop を書くと、そのファイルでは 2 回動きます (`claw-hooks check` が警告します)
- `"*"` は claw-hooks v26.9.103 以上で書けます。古い版は設定の誤りとして扱い、シェルのコマンドをすべて止めるので、入っている claw-hooks をすべて上げてから書いてください。古い版では、拡張子ごとのキー (`".md" = ["noslop hook file --max-chars 900 {file}"]` など) に並べます
- コードのコメントと静的な文言も見るなら、noslop の設定の `[code] extensions` にコードの拡張子を書きます (`noslop init` のひな形に、読める拡張子すべてを並べてあります)

### 動き

- 検査の中身と改稿指示の形は `noslop hook claude-code` と同じです。対象の拡張子 (`[files] extensions` と `[code] extensions`) と除外 (`[files] exclude` と `.noslopignore`)、既定で読みやすさのルールを止めること、弱い手掛かりの情報の指摘を件数だけにすること、`--brief-limit`・`--include-readability`・`--genre`・`--whole-file`・`--config`・`--no-config` の意味も変わりません。コードのファイルは、`[code] extensions` に拡張子を書いたときだけ見ます
- 結果は JSON ではなくテキストで標準出力に書きます (呼び出し側がエージェントに渡します)。指摘がないとき・対象外のファイルのときは何も書かず、終了コード 0 で終わります
- プロジェクトの設定はカレントディレクトリ (エージェントの作業ディレクトリ) から親へ探し、表示名もそこからの相対パスにします
- 変わった行は、git の差分 (HEAD との比較) から求めます。フックの入力がないので、今回のツール呼び出しで変わった行は分かりません。代わりに、コミットしていない変更に重なる指摘だけを返し、前のコミットの時点で残すと決めた指摘を繰り返し渡さないようにします。git の外・追跡していないファイル・コミットがまだないときは、ファイル全体を見ます
- 出力は `--max-chars` 文字 (既定 9,000) に収まるよう、行の単位で後ろを省きます。呼び出し側に出力の上限があれば、それより短くしてください。claw-hooks は出力の頭に `[noslop] ` を付け、出力全体を `output_max_length` (既定 1,000 文字) で切ります
- 誤りは標準エラーに書いて終了コード 1 で終わります

### 手で試す

```bash
noslop hook file docs/guide.md
```

## Stop の仕組み向けのフック (`noslop hook git-diff`)

フックの入力 (JSON) を渡せない Stop の仕組みから呼ぶためのものです。たとえば claw-hooks の `stop_hooks` は、エージェントが応答を終えたときにコマンドを作業ディレクトリで実行し、終了コードが 0 でなければ出力をエージェントに返します。

```toml
# ~/.config/claw-hooks/config.toml
[[stop_hooks]]
commands = ["noslop hook git-diff --max-chars 900"]
stage = 1      # Stop のたびに自動でコミットする仕組みより前に動かす
report = true  # 終了コードが 0 でなければ、出力をエージェントに返す
```

### 動き

- 検査の中身は `noslop hook claude-code` の Stop と同じです (作業ディレクトリを含む git の作業ツリーの、コミットしていない変更の変わった行)。対象の選び方と、弱い手掛かりの情報の指摘を件数だけにすること、`--brief-limit`・`--include-readability`・`--genre`・`--whole-file`・`--config`・`--no-config` の意味も変わりません
- 指摘があれば改稿指示をテキストで標準出力に書き、終了コード 1 で終わります。指摘がないとき・git の外では何も書かず、0 で終わります。設定ファイルの誤りや git の失敗は標準エラーに書き、2 で終わります
- 出力は `--max-chars` 文字 (既定 9,000) に収めます。改稿指示の後ろを行の単位で省き、末尾の注記は残します。claw-hooks は出力全体を `output_max_length` (既定 1,000 文字) で切るので、それより短くしてください
- claw-hooks は、Stop のフックで会話を続けた後の Stop (`stop_hook_active`) では Stop のフックを動かしません。同じ応答の中で同じ指摘を繰り返すことはありません

### 手で試す

```bash
noslop hook git-diff; echo "exit=$?"
```

## claw-hooks のコマンドフック (`noslop hook command`)

[claw-hooks](https://github.com/owayo/claw-hooks) のコマンドフック (`[[command_hooks]]`) が使う判定器です。claw-hooks はエージェントのシェルコマンドを解析し、gws または gwscli の呼び出し 1 つにつき 1 回、この判定器を起動します。引数はクォートを外して JSON で渡します。検査の中身は `noslop hook claude-code` の [gws と gwscli の書き込み (PreToolUse)](#gws-と-gwscli-の書き込み-pretooluse) と同じです。

Claude Code の PreToolUse に直接登録するのと比べて、次の点が違います。

- `sudo`・`env`・`bash -c '...'`・`xargs` の中の呼び出しも、claw-hooks が見つけて渡します
- Claude Code のほか、Codex CLI・Cursor・Windsurf など、claw-hooks が対応するエージェントで書き込みを止められます (止めずに知らせる指摘が届くのは、Claude Code と Codex CLI の PreToolUse だけです)
- noslop にはコマンド行そのものは渡らず、gws または gwscli の呼び出しの引数だけが渡ります

```toml
# ~/.config/claw-hooks/config.toml (グローバルの設定にだけ書けます。プロジェクトの .claw-hooks.toml に書いたものは無視されます)
[[command_hooks]]
command = "gws"
run = "noslop hook command --max-chars 900"
timeout = 10
on_error = "allow"

# gwscli も使う場合は、こちらも登録します。
[[command_hooks]]
command = "gwscli"
run = "noslop hook command --max-chars 900"
timeout = 10
on_error = "allow"
```

Claude Code の settings.json に `noslop hook claude-code` の PreToolUse を登録しているなら、それは外してください。両方にあると、同じ書き込みを 2 回検査します。PostToolUse と Stop の登録はそのまま使えます。

### 動き

- ドキュメントの本文に警告以上の指摘があれば、止める理由 (改稿指示) を標準エラーに書き、終了コード 2 で終わります。claw-hooks はコマンドを止め、理由の頭に `[noslop] ` を付けてエージェントに返します (noslop 自身は名乗りを付けません)
- 止めない指摘 (セルなどの短い値・情報の指摘だけ・`--dry-run`) は標準出力に書き、0 で終わります。claw-hooks は、補足が届くエージェント (入力の `context_delivery` が真) にだけ渡します。補足が届かないとき (`context_delivery` が偽のときと、Codex CLI の `PermissionRequest`) は、止めるとき以外は何も書きません
- claw-hooks が呼び出しを確定できないとき (入力の `analysis` が `uncertain`。`bash -c "gws docs $ARGS"` のように、静的でない文字列の中から見つけたものなど) は止めず、知らせるだけにします。0 個以上の引数になる語 (`cardinality` が `zero_or_more`) を含むときや、フラグの値の外に値の決まらない語があるときも同じです
- 止めた書き込みと同じものは、止めてから 30 分のあいだ検査せずに通します。claw-hooks は呼び出しごとに判定器を動かし、最初に止めたところでコマンドを止めます。そのため、止める書き込みが 2 つあるコマンドは、1 つずつ止めて示したあとに通ります。記録は `noslop hook claude-code` と共通です。Codex CLI で `PreToolUse` と `PermissionRequest` の両方が届いても、同じ記録を使います
- 入力の誤り (JSON でない・版が 1 でない・`argv` が空など) と設定ファイルの誤り、`run` に書いた引数の誤りは標準エラーに書き、1 で終わります。claw-hooks は `on_error` に従います (`allow` ならコマンドを通して、デバッグログに警告を残します)。2 で終わるのは、止めるときだけです
- 設定ファイルは入力の `cwd` から親へ探します。gws には値を標準入力から渡す書き方がないので、入力の `stdin` は見ません
- 出力は `--max-chars` 文字 (既定 9,000) に収めます。claw-hooks は出力の頭に `[noslop] ` を付け、全体を `output_max_length` (既定 1,000 文字) で切るので、それより短くしてください。止める理由は、書き込んでいないことと打ち直せば通ることを頭に置いてあるので、後ろが切れても伝わります
- claw-hooks は、判定器を 1 回のイベントで 32 回までしか動かさず、解析しきれないコマンド (長すぎる・入れ子が深すぎる) では動かしません。`on_error = "allow"` なら、そうしたコマンドは検査せずに通ります

### 手で試す

```bash
printf '%s' '{"version":1,"agent":"claude-code","event":"PreToolUse","tool_name":"Bash","session_id":"manual","cwd":"'"$PWD"'","analysis":"complete","context_delivery":true,"stdin":null,"argv":[
  {"value":"gws","static":true,"cardinality":"one"},
  {"value":"docs","static":true,"cardinality":"one"},
  {"value":"+write","static":true,"cardinality":"one"},
  {"value":"--document","static":true,"cardinality":"one"},
  {"value":"D1","static":true,"cardinality":"one"},
  {"value":"--text","static":true,"cardinality":"one"},
  {"value":"まとめると、とても便利です。","static":true,"cardinality":"one"}]}' \
  | noslop hook command; echo "exit=$?"
```

止めれば、理由が標準エラーに出て `exit=2` になります。同じ入力を 30 分以内にもう一度流すと、止めた記録で通ります (`session_id` を変えると検査し直します)。

## 参考

- MCP の版と `_meta`: <https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning>
- `server/discover`: <https://modelcontextprotocol.io/specification/2026-07-28/server/discover>
- `initialize` による版の決定 (2025-11-25): <https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle>
- Claude Code のフック: <https://code.claude.com/docs/en/hooks>
- claw-hooks のコマンドフックのプロトコル: <https://github.com/owayo/claw-hooks/blob/main/docs/cli-reference.ja.md#コマンドフックのプロトコル>
- Claude Code の MCP: <https://code.claude.com/docs/en/mcp>
