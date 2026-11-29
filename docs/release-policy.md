# リリース管理方針

0.6.0の作業順と検証結果は[公開チェックリスト](release-0.6.0.md)、配布物の作成と検証は[Windows MSI](windows-package.md)で確認します。
コミット、push、マージ、タグ作成、crates.io公開、GitHub Release公開はメンテナーが行います。

## タグとブランチの役割

- 公開版は注釈付きタグ `vX.Y.Z` で固定する。公開後はタグを移動・再利用しない。
- `main` は統合・次期開発の基点。`feat/*` は作業単位で使う。0.6.0の開発と候補確認は `devel/0.6.0` で行う。
- `release/X.Y.Z` は公開準備用に必要な場合に作り、mainへの統合確認後に整理する。
- `maintenance/X.Y` はその系列に修正を提供する場合に使う。修正版はパッチ番号を上げ、新しいタグを付ける。
- Cargo.tomlの版番号・内部依存、Cargo.lock、画面表示、タグ、Release名、MSI名を一致させる。
  タグからビルド時に版番号を書き換えない。変更はタグを付ける前にコミットする。

## 同じソースからの公開

1. 対象機能と既知の制限を確定し、開発ブランチでリリース候補をまとめる。
2. 全11クレートの版番号、厳密な内部依存、lockfile、マニュアル、リリースノートをそろえる。
3. Windows/Linuxのテスト、パッケージ展開後ビルド、依存ライセンス・脆弱性確認を通す。
   既存の `Release checks` は検証専用で、バイナリの配布ワークフローではない。
4. 候補コミットからWindows配布MSIを作り、実機で動作確認する。修正したら再検証する。
5. 候補をmainへ統合し、公開対象のSHAを確認する。統合でSHAが変わった場合はそのコミットを検証する。
   検証したmain上のコミットに注釈付きタグを付ける。
6. そのコミットから依存順に各クレートのdry-runとcrates.io公開を行う。
   内部依存が未公開の状態では後続クレートのレジストリ向けdry-runは完了できないため、
   事前のローカルアーカイブ検証と区別する。依存先のレジストリ反映を確認してから次へ進む。
7. 同じタグをcheckoutするActionsでWindowsバイナリを作成し、GitHub Releaseの下書きへ添付する。
   MSIのインストール・起動、チェックサム、全クレートの公開を確認後にReleaseを正式公開する。
8. mainからPagesを配信する。公開マニュアルの版、crates.ioからのインストール、MSIからのインストールと起動を確認する。

公開済みクレートの同じバージョンは上書きできない。一部だけ公開された場合、
成功済みの名前・版番号・ソースSHAを記録し、未公開分だけ再開する。
ソース修正が必要になった場合は版番号・依存関係を再検討し、公開済み版を差し替えない。
crates.ioへの公開はメンテナーが依存順に実行する。

## Windowsバイナリ配布の設計

0.6.0から、Windows x86_64は `bevyistr-vX.Y.Z-windows-x86_64.msi` と `SHA256SUMS.txt` を配布する。

- 対象: `x86_64-pc-windows-msvc`。`cargo build --release --locked -p bevyistr --target ...`。
- 同梱: `bevyistr.exe`、`materials.toml`、MIT LICENSE、簡潔な起動説明、必要な第三者ライセンス。
- 同梱しない: ユーザーの `bevyistr.toml`、個人パス、解析データ、FrontISTR/MPI/Gmsh本体。
- 実行ファイルのアイコンは埋め込み済み。作業ディレクトリに依存した素材参照がないか確認する。
  外部materials.tomlの探索場所・編集方法も、実装に合わせて起動説明に記す。
- MSIのSHA-256、ソースSHA、ターゲット、Rustバージョンをビルド記録へ残す。
- runnerは`windows-2025`、Rustは`1.99.1`を指定する。runner内の更新はあるため実image番号も記録する。
- 配布前にDLL依存・VC++ランタイム要否を調べ、開発ツールやoneAPIのPATHに依存せず起動するか検証する。
- 通常ユーザーでインストール、スタートメニューとデスクトップからの起動、設定保存、材料読込、結果表示を確認する。
  FrontISTR未導入でも結果ビューアとして起動でき、Solveでは未設定を明示すること。
- 未署名配布ではSmartScreen等の警告が出る可能性がある。チェックサムはコード署名の代わりではない。
  署名証明書の取得や警告回避のためのセキュリティ設定変更はこの作業に含めない。

Actionsは「ビルド・検証」と「Releaseへの添付」を分ける。
通常のPRビルドはread-only、Release添付ジョブだけ `contents: write` を与える。
タグpushまたは明示的な手動実行を入口とし、任意ブランチのHEADを公開しない。
タグ名とCargoの版番号の不一致は失敗にする。crates.ioの認証情報をバイナリ作成へ渡さない。
実装は`.github/workflows/windows-package.yml`。タグpushはビルドのみ、手動のattach_draft指定で下書きへ添付する。

## ブランチ整理

公開前に全ブランチの先端・祖先関係・未統合コミットを確認する。
積み重ねたブランチでは、最新の先端に古い枝の変更が含まれている場合、重ねてマージしない。
mainへの包含を確認した作業枝だけ、公開後にローカル・リモートを整理する。
未統合コミットを持つ枝は残す。タグと必要な保守ブランチは削除しない。
Pagesの公開元とenvironmentの許可ブランチもmainへ移行して動作確認してから古い枝を整理する。

## 参照

- [Cargo: Publishing on crates.io](https://doc.rust-lang.org/cargo/reference/publishing.html)
- [GitHub: About releases](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases)
- [bevyistrの公開手順と記録](releasing.md)
