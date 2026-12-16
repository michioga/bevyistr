# v0.8.0 の基準値と 0.9.0 開発初期の検証

[開発計画](roadmap-0.9.0.md)で使う初回記録。計測日は 2026-12-16。
基準は `v0.8.0`（`8c422e746309193ba0d3a28ad6bac3fcf26612fa`）、変更後は `devel/0.9.0` のモデル置き換え時の履歴修正を含む。
Windows x86_64（ビルド 26300）、Ryzen 7 7800X3D、Rust 1.99.1 MSVC、Bevy 0.20.1。
リポジトリのルートから PowerShell で実行した。依存クレートはローカルキャッシュを使用。

## 回帰テスト

```powershell
cargo +1.99.1 test --workspace --locked --offline --jobs 2 -- --quiet
```

| 対象 | 成功 | 失敗 | 通常実行の対象外 |
| --- | ---: | ---: | ---: |
| v0.8.0 | 557 | 0 | 27 |
| 履歴修正後 | 560 | 0 | 28 |

追加の 3 件は MSH 置き換え後の Undo／Redo、MSH と同時に読み込んだ CNT の初期値、MSH 読み込み失敗時の履歴維持を検証する。
修正前は同じ節点 ID のある別の MSH を開き、Ctrl+Z を押すと旧モデルの拘束が復活した。
もう 1 件は明示的に実行する履歴計測。以下の個別実行分は上表に加算していない。

## 大規模な拘束を保持したままソルバーの設定を変更

```powershell
cargo +1.99.1 test -p bevyistr-ui --lib --locked --offline --jobs 2 -- large_constraint_history_baseline --ignored --nocapture --test-threads=1
```

[計測コード](../ui/src/undo_tests.rs)はメッシュ生成や描画を省き、10 万節点を対象に各方向 1 件ずつ、計 3 件の拘束を作る。
最大反復数を 1001 から 1020 まで順に設定し、各回の代入から Bevy の `App::update` 終了までを計測する。
その後に Undo と Redo を各 20 回実行し、初期値と再適用中の各設定値を照合する。
変更前は v0.8.0 に計測用のテストモジュールだけを追加。他のビルドの終了後、変更前後のテスト用バイナリを交互に各 5 回実行し、各回の中央値と p95（20 件中の昇順 19 件目）についてそれぞれ中央値を取った。

| test プロファイル | 編集の中央値 (µs) | 編集の p95 (µs) | Undo 内の節点 ID 配列 (bytes) |
| --- | ---: | ---: | ---: |
| 変更前 | 526.3 | 676.0 | 24,000,000 |
| 履歴修正後 | 350.4 | 454.0 | 24,000,000 |

配列容量は Undo の 20 件について `nodes.capacity() × size_of::<NodeId>()` を合計した値。
現在値、変更検出用の前回値、その他のフィールド、アロケータの管理領域は含まない。
前回値を履歴に移す際の複製を 1 回省いたが、履歴には依然として設定全体が残る。差分保存に移行するときはこの保持量とプロセスのピークメモリを別々に比較する。

## ヒンジモデルでの選択と MPI 結果の読み込み

```powershell
$env:BEVYISTR_TUTORIAL_DIR = 'D:\Work\FrontISTR\tutorial'
$env:BEVYISTR_BENCH_MESH = Join-Path $env:BEVYISTR_TUTORIAL_DIR '02_elastic_hinge_parallel\hinge.msh'
cargo +1.99.1 test --workspace --locked --offline --jobs 2 -- real_selection_pipeline_baseline real_mpi_res_baseline --ignored --nocapture --test-threads=1
cargo +1.99.1 test -p bevyistr-ui --release --lib --locked --offline --jobs 2 -- real_selection_pipeline_baseline real_mpi_res_baseline --ignored --nocapture --test-threads=1
```

- `hinge.msh` は 84,056 節点、49,871 要素、境界面 17,866。SHA-256 は `FBDA3C6659B1BA981AA2B0C04FB6575EF70B075ACD17FCA19E04D491F0668410`。
- 同じディレクトリの既存の分割メッシュ（`hinge_4`）と 4 ランク × 2 フレームの RES（8 ファイル、計 44,651,949 bytes）を使用。
- RES はフレーム 0、1 を統合して読み込む。最終時刻 1.0、最大変位 `3.95155661e-2`、全節点で変位が有限であることを確認。初回はプロセス内での最初の読み込みで、OS のファイルキャッシュを消去していない。再読込は続く 5 回の中央値。

| 選択処理 (µs、中央値 / p95) | v0.8.0 test | 履歴修正後 test | 開発初期 release |
| --- | ---: | ---: | ---: |
| 節点 Single ヒット | 1914 / 2149 | 1723 / 2102 | 188 / 249 |
| 辺 Single ヒット | 2252 / 3303 | 2051 / 2879 | 220 / 363 |
| 面 Single ヒット | 1914 / 2309 | 1701 / 2142 | 196 / 261 |
| 要素 Single ヒット | 1926 / 2230 | 1701 / 2077 | 208 / 267 |
| 面 Smooth ヒット | 11249 / 14740 | 8144 / 14097 | 592 / 772 |
| 面のダブルクリック（全境界面） | 154043 / 164113 | 151900 / 173838 | 11504 / 11959 |

| RES 読み込み (ms) | v0.8.0 test | 履歴修正後 test | 開発初期 release |
| --- | ---: | ---: | ---: |
| 初回 | 3556.9 | 3500.1 | 252.1 |
| 再読込 | 3497.8 | 3578.5 | 251.6 |

この選択・RES 計測の test 列ではワークスペーステストで生成した UI テスト実行ファイルを使用した。並行して release のビルドが動いていたため時間は参考値。
release は開発中の個別計測で、v0.8.0 単独の最適化ビルドとの比較は未実施。選択と RES のテストでは履歴処理を実行しない。

## プローブの CPU 計測

```powershell
cargo +1.99.1 run -p bevyistr-visualization --release --example probe_benchmark --locked --offline --jobs 2 -- 8 16 32
```

| 各軸の要素数 | 節点数 | 要素数 | トポロジーを含むメッシュ生成 (ms) | BVH 構築の中央値 (ms) | 探索の平均 (µs) |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 729 | 512 | 2.192 | 0.132 | 0.311 |
| 16 | 4,913 | 4,096 | 12.495 | 0.739 | 0.435 |
| 32 | 35,937 | 32,768 | 99.537 | 4.791 | 0.496 |

全ケースで構築済みの BVH に対する 4,096 本のレイがすべてヒットした。

詳細は[性能の計測](performance.md)を参照。規則格子に対する CPU 計測で、描画は含まない。

## FrontISTR の実解析

履歴修正後、出力先の修正を含むローカルの MS-MPI 版 FrontISTR（`0de79208` ベース、`OMP_NUM_THREADS=1`）で次の 3 件を個別に実行し、すべて成功した。
`FRONTISTR_EXECUTABLE`、`FRONTISTR_PARTITIONER`、`FRONTISTR_MPI_LAUNCHER` に順に fistr1、hecmw_part1、MS-MPI の mpiexec の絶対パスを指定し、`FRONTISTR_RUNTIME=inherit` とした。

```powershell
cargo +1.99.1 test --workspace --locked --offline --jobs 2 -- installed_frontistr_workflow_direct installed_frontistr_workflow_mpi installed_frontistr_named_output_groups_round_trip --ignored --nocapture --test-threads=1
```

- 直接実行と MPI 実行の両方で、20 節点のモデルで荷重を 2 倍にすると最大変位が 0.016 から 0.032 になった。
- 複数部品モデルでは `BASE_BAR_CLAMP` と `UPPER_BAR_TIP` の参照が残り、直接実行と MPI 実行で最大変位 0.016、PVTU の再読込で 40 点を確認した。

## 今後追加する計測

大規模モデルの読み込みとトポロジー構築の内訳、キャンセル応答時間、ピークメモリ、CPU・GPU 使用率、VRAM、フレーム時間と FPS、連番結果の表示切り替えとコンター生成は別途計測する。
メモリや時間の短縮を判定する前に、入力と計測条件を揃え、選択 ID・解析値・出力の参照関係が維持されていることを確認する。
