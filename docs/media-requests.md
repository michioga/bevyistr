# マニュアル用の撮影依頼

0.9.0の撮影候補と掲載画像の記録です。掲載済みのResults画像は0.9.0の実画面で撮り直しました。

## 出力先と保存間隔

- 保存先: `D:\Work\bevyistr\docs\media-inbox\solve-output-intervals.png`
- 掲載先: [出力先・保存間隔・物理量](src/solve/output-fields.md)
- SolveでStaticまたはNonlinearを選択し、SAVE RESULTSのRES: ON／Every 2 stepsとVTK: ON／Every 5 stepsを確定した状態。
- SAVE RESULTSと直下のOUTPUT FIELDSが読める画面を撮影してください。新しい解析の実行は不要です。

## 固有値解析の設定

- 保存先: `D:\Work\bevyistr\docs\media-inbox\solve-eigen-settings.png`
- 掲載先: [固有値解析の設定](src/solve/eigen.md)
- 公開可能なモデルでSolve → Eigenvalueを選択し、MUMPSと専用4項目が見える状態。
- モード数5・許容差1e-8・最大反復80・シフト0.01をEnterで確定し、文字が読めるウィンドウ全体を撮影してください。
- 実行ログや成功結果は不要です。この撮影は入力画面の説明用で、解析成功の証拠とは扱いません。
- 既存のチュートリアル入力や結果を上書きしないでください。

Results素材の保存先はローカルの`D:\Work\bevyistr\docs\media-inbox\`です。このフォルダはGit管理・公開対象外です。素材を確認してから公開用フォルダへ移します。

## 1. コンターの物理量メニュー

- 保存名: `results-field-menu.png`
- 掲載先: [コンター・変形・色範囲](src/results/contours.md)
- データ: 公開可能な円柱などの結果。複数フィールドを持つVTU／PVTUまたはRES。
- 操作: Resultsで**Display field**を開いたまま撮影します。
- 写してほしいもの: モデル、物理量の一覧、現在項目の`[x]`、ボタン右端の開閉印、カラーバー。
- ウィンドウ全体が入り、文字が読める大きさにしてください。ファイル選択ダイアログは不要です。
- 公開用配置予定: `src/assets/images/results-field-menu.png`

## 2. フレーム間の色範囲の比較

- 保存名: `results-color-range.mp4`
- 掲載先: [コンター・変形・色範囲](src/results/contours.md)と[アニメーション](src/results/animation.md)
- データ: `03_hyperelastic_cylinder`など、複数フレームで値が変わる結果。`18_cavity_flow`を使う場合は **Load full series** で全101フレームを読み込み、`PRESSURE`など時間で変化する物理量を選びます。
- 長さの目安: 20〜40秒、音声不要。1280×720以上、可能なら1920×1080。
- 操作:
  1. `NodalMISES`などの物理量を選びます。
  2. **Current frame**で先頭から再生し、カラーバーの数値も写します。
  3. 一時停止して**Shared scale**へ切り替えます。
  4. 先頭へ戻して再生し、カラーバーの範囲が固定される様子を写します。
  5. 最後に一時停止します。
- 撮影中はカメラを固定し、切り替え操作の前後で少し間を空けてください。
- 公開用配置予定: `src/assets/videos/results-color-range.mp4`

## 3. 固定プローブの履歴（動作確認後）

- 保存名: `results-probe-history.png`
- 掲載先: [ホバープローブ・固定プローブ](src/results/probe.md)
- データ: 円柱など、複数フレームで値が変わる公開可能な結果。
- 操作: 停止中に表面をクリックして固定し、`>`で途中のフレームへ進めます。
- 写してほしいもの: PINNED欄の部品・対象ID・物理量、HISTORYグラフの黄色い目印、モデル。
- CSVを保存した状態を撮影し、**Export pinned history CSV...**と**Saved:**も含めてください。保存先は個人名・機密情報を含まないパスを使ってください。
- 保存先: `D:\Work\bevyistr\docs\media-inbox\results-probe-history.png`
- 公開用配置予定: `src/assets/images/results-probe-history.png`

## 4. 複数プローブ比較（掲載済み）

- [掲載画像](src/assets/images/results-probe-comparison.png) · [プローブと比較](src/results/probe.md)
- `05_plastic_cylinder` の `necking.res.0.40` を全フレームで開き、NodalMISESを選びます。
- Part 1のNode 190（水色）とNode 13（橙色）を比較し、Frame 5/5、Step 40で2曲線と凡例を確認します。

## 5. 固有値解析のモード表示（掲載済み）

- [掲載画像](src/assets/images/results-eigen-mode.png) · [連番とアニメーション](src/results/animation.md)
- `15_eigen_spring` の `spring.res.0.3` を全フレームで開き、Mode 3、固有値 `3.260034264e7` を確認します。
- 変位コンターを **Shared scale**、**Deform scale** を4.5に設定します。

## 6. 熱解析の温度・固定プローブ（掲載済み）

- [掲載画像](src/assets/images/results-heat-probe.png) · [プローブ](src/results/probe.md)
- `16_heat_block/block_vis_psf.0001.pvtu` を直接開き、TEMPERATUREを選びます。
- Node 76（20）とNode 23984（100）を比較し、後者を固定します。Frame 1/1で2点の履歴と **Deformation: unavailable** を確認します。
- 旧画像と同時に受領した `probe_part1_node_5845.csv` は旧画像の節点を元VTKと照合した記録です。現行画像の固定節点とは異なります。

## 7. 流体8ピースのフィールド・プローブ（時刻0の素材記録）

以下は2026-10-01時点の撮影手順です。0.6.0の流体例題では全101フレームを確認しています。 [現在の結果読込手順](src/results/opening.md)

- データ: `18_cavity_flow/cavityflow_vis_psf.0000.pvtu`。ソルバーの再実行は不要です。
- 保存先: `D:\Work\bevyistr\docs\media-inbox\results-flow-probe.png`
- 操作: `VELOCITY[1]`を選び、表面をクリックして固定。可能なら異なるPartからもう1対象を比較へ追加します。
- 写してほしいもの: モデル、8ピースの説明、選択成分、凡例0〜0.001、PINNED／COMPARISONのPartとNode。
- 固定対象を変えずに`VELOCITY[2]`へ切り替えた画面も`results-flow-constant.png`として同じフォルダに保存してください。Constant 0とPart／Nodeが分かる範囲で構いません。
- 各画面の状態でCSVを別名保存し、そのパスを教えてください。例: `flow_vx_partN_nodeM.csv`、`flow_vy_partN_nodeM.csv`。同じ既定名で上書きしないよう注意してください。
- `results-flow-probe.png`と`results-flow-constant.png`は受領済み・未掲載です。時刻0の表示を解析成功例として公開しません。比較解除・再生の操作確認も保留します。

## 後で依頼する候補（今回は不要）

- 左→右／右→左ドラッグによる選択の違い。
- オブジェクト→材料→決定と、材料色の確認。
- 接触候補のレビューと表示用分離。
- 正確な数値入力とビューポート操作の組み合わせ。

各章を詳しく整える段階で、改めて操作・ファイル名を指定します。撮影前に通知や個人パスを隠し、モデル・結果・画面内情報の公開可否を確認してください。
