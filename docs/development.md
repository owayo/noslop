# 開発とリリース

[README に戻る](../README.md) ・ [設計判断の記録](adr/README.md) ・ [脆弱性の報告](../SECURITY.md)

## 開発

[mise](https://mise.jdx.dev/) が必要です。ツールチェーンの版は `mise.toml` で固定しています。Makefile はツールを `mise exec` 経由で呼ぶので、シェルで `mise activate` を済ませていなくても `mise.toml` の版で動きます。

```bash
make setup   # mise.toml のツールチェーンを入れ（mise install）、依存と同梱辞書を取得する
make ci      # CI と同じ検査
```

ターゲットの一覧は `make`（引数なし）でも表示できます。下の表の説明は、その出力と同じです。

| コマンド | 説明 |
|---|---|
| `make setup` | ツールチェーン (mise) と依存を取得する |
| `make build` | デバッグ版をビルドする |
| `make release` | リリース版をビルドする |
| `make run` | デバッグ版を実行する (引数は ARGS="...") |
| `make install` | リリース版を INSTALL_PATH (既定 /usr/local/bin) に入れる (スキルも入れる) |
| `make uninstall` | INSTALL_PATH から取り除く (スキルは残す) |
| `make test` | テストを実行する |
| `make test-no-default-features` | 文書用ライブラリだけでテストする (--no-default-features) |
| `make test-no-bundled-dict` | 辞書を同梱しない CLI でテストする |
| `make test-library` | ライブラリの feature ごとに clippy とテストを実行する |
| `make test-embedding` | 別の tree-sitter を使うアプリへの組み込みを確かめる |
| `make lint` | clippy を警告ゼロで通す |
| `make clippy` | lint の別名 |
| `make fmt` | コードを整形する (書き換える) |
| `make fmt-check` | 整形済みかを確かめる (書き換えない) |
| `make check` | 整形と静的検査 (書き換えない) |
| `make docs` | 組み込みのルールから docs/rules.md を作り直す |
| `make docs-check` | docs/rules.md が最新かを確かめる (書き換えない) |
| `make ci` | CI と同じ検査 (書き換えない) |
| `make clean` | ビルド成果物を消す |
| `make dict-bundled` | 固定情報に合う同梱辞書を準備する (取得済みなら照合だけ) |
| `make dict-bundled-update` | 同梱辞書の固定情報と表示を、依存の hasami のリリースに更新する |
| `make hasami-update` | 依存の hasami を TAG の版 (省くと最新のリリース) に上げ、同梱の辞書も同じリリースにそろえる |
| `make dict-catalog` | 配布辞書の目録 (dict/catalog.json) を hasami のリリースに合わせる (TAG=... で版を指定、省くと最新) |
| `make dict-check` | 目録の辞書を実際に取得し (圧縮版を展開する)、大きさ・SHA-256・読めることを確かめる (通信が要る) |
| `make help` | このヘルプを表示する |

`make ci` は整形を確認し、clippy の警告をエラーとして扱います。テストの対象には、辞書を同梱しない CLI とライブラリの各 feature も含まれます。別の tree-sitter への組み込みは、独立したアプリで文書の検査と改稿の比較を動かして確かめます。

ルールの定義や説明文を変えたら、`make docs` で `docs/rules.md` を作り直してください。`make ci` は生成結果とこのファイルを照合するので、更新を忘れると失敗します。`docs/rule-catalog.md` の一覧は単体テストが実装と照合します。

cargo のコマンドには `--locked` を付け、`Cargo.lock` のとおりに依存を解決します。依存を足した直後など、`Cargo.lock` を更新したいときは `CARGO_FLAGS=` を付けます。mise を使わない場合は `SYSTEM_TOOLS=1` を付けると、`PATH` 上のツールで動きます（ツールの版はそろいません）。

### CI の実行条件

`main` への push とプルリクエストでは、ルートの README と `docs/` だけの変更なら CI を省きます。ただし、検査で読む `docs/rules.md` と `docs/rule-catalog.md` は、どちらか一方の変更でも CI を実行します。変更したファイルにかかわらず検査するには、GitHub の **Actions → CI → Run workflow** を選びます。

Ubuntu と macOS では `make setup` と `make ci` を実行します。Ubuntu ではその前に、辞書がない状態で CLI をテストします。macOS の検査とビルドは同じジョブです。Windows では `docs/rules.md` の照合を除く検査を cargo で直接実行します。[CI で検査する文書と macOS のジョブを決めた理由](adr/0001-ci-scope.md)を記録しています。

### 語句照合の性能を比べる

`mise exec -- cargo bench --locked --bench phrase_matching` で、P02 の検査時間を CSV に出します。文書の解析と照合器の構築は計測に含めません。短文、100 段落、引用と指摘対象が交互に並ぶ長い一文（200 組・2,000 組）を使い、指摘件数も確認します。

最初の 3 標本をウォームアップとして捨て、続く 7 標本で 1 回の検査にかかったナノ秒を記録します。変更前後でツールチェーン・依存・入力をそろえ、中央値とばらつきを比べてください。この測定は語句照合に範囲を絞っているため、CLI 全体の所要時間を表すものではありません。CI の合否には実行時間の閾値を使いません。

## リリース

同梱辞書の本体 (`dict/ipadic.hsd`) は Git で管理しません。`dict/bundled.json` の版・大きさ・SHA-256 を固定情報として、`make setup`・`make build`・`make release` が準備します。make のない環境では `cargo run --locked -p noslop-xtask -- prepare` で辞書を準備できます。準備は本体をビルドせず、取得済みなら照合だけです。追跡ファイルは書き換えません。`cargo run --locked -p noslop-xtask -- check` は通信せず照合します。Cargo のビルド中にも本体を照合し、欠落・不一致なら準備のコマンドを案内して止めます。`--no-default-features` なら本体は不要です。

辞書を更新するときは `make hasami-update TAG=...` を使います。依存と固定情報・表示をそろえます。依存だけを更新した場合も、`make hasami-update TAG=...` または `make dict-bundled-update` で固定情報を更新してください。配布辞書の最新目録 (`dict/catalog.json`) は、同梱辞書の固定情報とは別です。

HSD本体は過去のGit履歴からも除いています。同梱辞書を使う以前のタグをソースからビルドする場合は、そのタグの `dict/README.md` に記した hasami のリリースから辞書を取得し、SHA-256 を照合して `dict/ipadic.hsd` に置いてください。公開済みのリリースのバイナリには辞書が同梱されています。

GitHub の Actions タブで Release ワークフローを選び、Run workflow で実行します。版は日本時間で `YY.M.COUNTER` の形（`26.9.100` など）で、その月の最初のリリースは COUNTER を 100 から始め、同じ月の 2 回目以降は 1 ずつ上げます。`dry_run` を有効にすると、版と辞書の目録を確認し、目録が変われば検査も回しますが、コミット・タグ・ビルド・公開はしません。リリースには Linux x86_64 / arm64 の GNU 版と musl 版、macOS arm64、Windows x86_64 のアーカイブ（`noslop-<バージョン>-<ターゲット>.tar.gz`、Windows は `.zip`。中身はバイナリと `LICENSE`・`THIRD_PARTY_NOTICES.md`）と、`SHA256SUMS-<バージョン>.txt` が付きます。

公開の後、Homebrew の tap（[owayo/homebrew-noslop](https://github.com/owayo/homebrew-noslop)）の formula を、新しい版の URL と SHA-256 に書き換えて push します。tap への push には GitHub App のトークンを使います。設定する項目は [エージェント向けガイド](../AGENTS.md#リリース) を参照してください。設定が足りなければ、警告を出して tap の更新だけを飛ばします。

あわせて、winget のパッケージ (`owayo.noslop`) の新しい版を、[microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) への PR で出します。PR を出す前に、winget-pkgs の fork を GitHub App のトークンで upstream に同期します。設定する項目は同じく [エージェント向けガイド](../AGENTS.md#リリース) にあります。設定が足りないときと、winget-pkgs にまだ初版が登録されていないときは、警告を出して winget への提出だけを飛ばします。

[Deployments](https://github.com/owayo/noslop/deployments) の `Homebrew` と `WinGet` には、本番の配布ジョブの実行結果が残ります。設定不足で更新を省いた場合もジョブは成功するので、tap の更新や PR の提出は Release の Summary で確かめてください。WinGet の公開状況は [winget-pkgs の登録先](https://github.com/microsoft/winget-pkgs/tree/master/manifests/o/owayo/noslop)で確認できます。

Release ワークフローは、`noslop dict download` が使う配布辞書の目録（`dict/catalog.json`）も hasami の最新のリリースに合わせます。目録が変わったときは、`make ci` と、3 つの辞書を実際に取得して確かめる `make dict-check` を通してから、版の更新と同じコミットに入れます。

配布バイナリの各ビルドジョブでも、固定情報に合うHSD本体を取得・照合してから埋め込みます。辞書はバイナリに入るので、利用者が実行する際の取得は不要です。

## ロードマップ

- LSP（エディタ上でのリアルタイム表示）
- 形態素解析の辞書を使う判定を、埋もれた列挙（R04）と文頭の反復（R08）にも広げる
- `noslop calibrate` で集めたコーパスで辞書なしの近似を再校正し、件数が足りずに中程度としているルール・語句の手掛かりの強さを測る
- CI で前回の JSON 結果と比べ、新しく出た指摘だけを出す（ベースライン）
