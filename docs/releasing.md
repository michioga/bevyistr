# リリース手順と公開記録（メンテナー向け）

0.9.0の対象コミットと検証結果は[公開チェックリスト](release-0.9.0.md)に記録します。
タグとブランチの運用は[リリース管理方針](release-policy.md)、バイナリの作成と検証は[Windows MSI](windows-package.md)を参照してください。
コミット、push、マージ、タグ作成、公開はメンテナーが行います。

## 構成と順序

ワークスペース構成とRustのライブラリ名は維持します。公開パッケージ名は
`bevyistr`および`bevyistr-*`にし、内部依存は同一バージョンを厳密指定します。
バージョン更新時はルートCargo.tomlのworkspace.packageとworkspace.dependenciesを
一緒に更新してください。タイトル・ヘッダー・Windowsファイル情報はCargoの番号を使います。

依存先から公開します。0.9.0では全11クレートを同じ版番号で公開します。

1. bevyistr-fem-core
2. bevyistr-interaction
3. bevyistr-camera
4. bevyistr-selection
5. bevyistr-box-select
6. bevyistr-hecmw
7. bevyistr-gmsh
8. bevyistr-picking
9. bevyistr-visualization
10. bevyistr-ui
11. bevyistr

公開名の利用可否・所有者は実際の公開前にcrates.ioで確認します。
内部クレートのAPIはアプリと同じリリースで更新します。

## 同梱ファイル

- `assets/bevyistr.png`: ユーザー提供のアイコン原本。
- `app/assets/bevyistr.png`: crates.ioパッケージ内の同一コピー。
  原本を更新したらこちらも同期します。起動時に読み込む外部画像ではありません。
- WindowsのICOはビルド時に16/24/32/48/64/128/256pxで生成し、実行ファイルに埋め込みます。
  元画像の背景・余白は除去しません。ウィンドウとタスクバーにも埋め込みPNGを設定します。
  原本PNGの背景にはアルファ透明度があり、その透明度を保持します。
- Windows MSVCはWindows SDKの`rc.exe`を自動探索します。`RC`で明示できます。
  Windows GNUは`windres`（`WINDRES`で指定可）が必要です。
  LinuxターゲットではWindows用のリソース処理は実行しません。
  Linuxデスクトップメニューへの登録やWaylandのアイコンテーマ配布は別途必要です。
- `materials.toml`: 外部編集用標準材料。
- `ui/assets/materials.toml`: 外部ファイルがない場合の内蔵版。標準値の更新時には同期します。
- 全11パッケージにREADME・MIT LICENSE・必要なテスト用fixtureを同梱します。
  FrontISTR/MPI/Gmsh本体やチュートリアルの解析結果は同梱しません。

## 検証

0.9.0 の実解析は [動作確認記録](verification.md) の条件で行います。候補コミットでは -Full を -Package に替え、-Extended を併用すると、通常テスト、再開4件、追加の実解析15件、一括パッケージ検証の順に実行します。Cargo が内部依存の展開で停止した場合は、下記の補助検証結果と通常検証の失敗を区別して記録します。

PowerShell（Windowsまたはpwshを導入したLinux）:

```powershell
./scripts/check-release.ps1 -Offline -AllowDirty
```

メタデータと同梱コピーの整合性を検査し、`cargo package --workspace`で全クレートの
パッケージ作成・展開後ビルドを検証します。公開はしません。
`-AllowDirty`は開発途中の検査用です。公開前にはコミット済みの状態で外します。
Offlineはキャッシュのみを使います。通常のネット接続でも検証してください。
ワークスペース一括パッケージ検証に対応したCargoを使用します。

Cargo #14396で通常の検証が停止する環境には、明示的な補助検証があります。

```powershell
./scripts/check-release.ps1 -ArchiveBuild -Offline -AllowDirty
```

このモードは`.crate`を作成後、`target/release-archives/<一意なID>/`へ展開します。
展開した11パッケージだけでアプリをビルドし、全テストとUI単体チェックを実行します。
内部依存だけを展開先への`[patch.crates-io]`で解決し、公開用Cargo.tomlやユーザーの
Cargo設定は書き換えません。第三者の依存バージョン・チェックサムは元のCargo.lockで固定します。
生成物は調査用に残します。これは通常のpackage検証やcrates.ioからのインストール成功とは
別の確認であり、`--no-verify`だけで成功扱いにはしません。

GitHub Actionsの**Release checks**はWindows / Ubuntuでこの補助検証を行います。
`main`／`publish_crates_io`へのpush、`main`宛てPR、手動実行が入口です。
`devel/0.9.0`の候補は手動実行します。差分が `docs/**` に限られるpushやPRも手動で検証します。
`Dependency security` は `Cargo.toml` や `Cargo.lock` の変更で自動起動し、手動でも実行できます。

```powershell
gh workflow run release-check.yml --ref devel/0.9.0 -F native_package=false
gh workflow run security.yml --ref devel/0.9.0
```

実行結果のソースSHAを候補と照合します。ローカルで配布アーカイブも監査する場合は、展開した各クレートの `Cargo.lock` に対して `cargo audit --deny unsound` を実行します。
さらに、未公開の内部依存を持たない`bevyistr-fem-core`について、通常の
`cargo publish --dry-run --package bevyistr-fem-core --locked --target-dir target --jobs 2`
を実行します。これは実際のレジストリへ接続する検証ですが、アップロードは行いません。
CIへ公開用トークンを設定する必要はありません。この成功は最初の1クレートの確認であり、
残り10クレートのdry-run成功を意味しません。
手動実行で`native_package`を有効にすると、通常のCargo package検証も実行します。
CI成功はビルド・自動テストの確認であり、LinuxのGPU表示・ダイアログ等の実機確認とは別です。

```text
cargo test --workspace --locked
cargo build --package bevyistr --release --locked
mdbook build docs
```

WindowsとLinuxでビルド・起動、アイコン、材料の外部上書きとReload、Resultsの
PVTU/RES読み込み・フィールド選択・全フレーム再生・プローブ履歴を確認します。
Windows ExplorerのアイコンはOSキャッシュにより更新が遅れる場合があります。

## crates.ioの公開

[候補の検証記録](release-0.9.0.md)と公開対象のコミットを照合し、差分があれば再検証します。
mainへの統合後、公開するコミットに注釈付きタグ `v0.9.0` を付け、`git rev-parse HEAD 'v0.9.0^{commit}'` で
作業ツリーのHEADとタグが同じコミットを指していることを確認します。

対象版のタグをチェックアウトしたクリーンな作業ツリーで、上の依存順に1クレートずつ進めます。
先頭の例です。

```powershell
cargo +1.99.1 publish -p bevyistr-fem-core --dry-run --locked
cargo +1.99.1 publish -p bevyistr-fem-core --locked
```

公開した版がcrates.ioで利用できることを確認してから、次のクレートで同じ手順を実行します。
途中で止まった場合はレジストリを照合し、未公開のクレートから再開します。
全11クレートの公開後は、クリーンな環境でインストールと起動を確認します。

```powershell
cargo install bevyistr --version 0.9.0 --locked
bevyistr
```

## GitHub Releaseとマニュアル

1. [Windows MSI手順](windows-package.md#github-actions)に従って、`v0.9.0`のMSIと`SHA256SUMS.txt`をGitHub Releaseの下書きへ添付します。
2. タグ、MSIとEXEの版番号、`BUILD-INFO.json`のソースSHAとチェックサムを照合し、クレートの公開結果と合わせて確認してからReleaseを公開します。
3. mainから **Documentation** を `publish=true` で実行し、Pagesの表紙とリリースノートに0.9.0が表示されることを確認します。 [Pagesの実行手順](README.md#github-pages)

## 過去の公開記録

- [0.8.0のリリースノート](../distribution/release-notes-0.8.0.md)
- [0.7.0のリリースノート](../distribution/release-notes-0.7.0.md)
- [0.6.0の公開記録](release-0.6.0.md)

- 0.5.0の[リリースノート](../distribution/release-notes-0.5.0.md)と[当時のチェックリスト](release-0.5.0.md)。
- 0.4.0の[リリースノート](../distribution/release-notes-0.4.0.md)と[当時のチェックリスト](release-0.4.0.md)。

### 0.3.0公開記録（2026-10-31）

[bevyistr 0.3.0](https://crates.io/crates/bevyistr/0.3.0)と内部10クレートを公開しました。
ソースは注釈付きタグ`v0.3.0`、commit `794a994ad85beab814dbb380186d96a0f823d032`です。
全11配布アーカイブのchecksum・Git SHA・非yankを確認しました。
[GitHub Release](https://github.com/michioga/bevyistr/releases/tag/v0.3.0)にCIのWindows ZIPとチェックサムを公開し、
[Pages](https://michioga.github.io/bevyistr/)もmainから更新しました。
CIリンク・チェックサム・検証範囲は[0.3.0記録](release-0.3.0.md)を参照してください。

### 0.2.0公開結果（2026-09-20）

準備ブランチ `publish_crates_io` をmainに統合して公開しました。

- [bevyistr v0.2.0](https://crates.io/crates/bevyistr/0.2.0)と内部10クレートを公開済みです。
- 公開ソース: [`70db85dcc704600666f9eda3841ec02e17fd3965`](https://github.com/michioga/bevyistr/commit/70db85dcc704600666f9eda3841ec02e17fd3965)。
  crates.ioから取得した全11アーカイブのSHA256をレジストリのチェックサムと照合し、
  `.cargo_vcs_info.json`のGit SHAがこのコミットに一致することを確認しました。
  確認時点で全11クレートの0.2.0はyankされていません。
- [mainのRelease checks](https://github.com/michioga/bevyistr/actions/runs/35498571963)は
  Windows / Ubuntuとも成功。展開後ビルド・テスト・UI単体チェックと、最初のクレートの
  通常のpublish dry-runを確認しています。一括native package検証はスキップされています。
- メンテナーが依存順に各クレートのdry-runと公開を実行し、成功を報告しました。
- メンテナーのWindows環境で`cargo install bevyistr --version 0.2.0 --locked`による
  インストール後の起動・バージョン表示・アイコンを確認済みです。
  クリーンな新規環境やLinux GUIでの実機確認を意味するものではありません。
- Linux GUIの実機操作確認と、網羅的な依存ライセンス・脆弱性監査は、この公開記録では
  完了を保証しません。今後の確認事項として区別します。

この文書の更新は公開後の整備です。公開済み0.2.0のパッケージやcrates.io上のREADMEを
差し替えるものではなく、Cargoのバージョンも変更しません。

### v0.2.0タグの作成手順（当時の記録）

タグはこのドキュメント更新後のHEADではなく、上記の公開ソースへ付けます。
まず同名タグの有無を確認してください。

```powershell
git tag --list v0.2.0
git ls-remote --tags origin refs/tags/v0.2.0 'refs/tags/v0.2.0^{}'
```

同名タグが存在しないことを確認してから、次を実行します。

```powershell
git tag -a v0.2.0 70db85dcc704600666f9eda3841ec02e17fd3965 -m "bevyistr v0.2.0"
git show --no-patch v0.2.0
git push origin refs/tags/v0.2.0
```

既存タグがある場合は上書きせず、`git rev-list -n 1 v0.2.0`等で対象を確認します。
GitHub Releaseを作る場合もこのタグを使い、crates.io公開とWindowsでの起動確認、
LinuxはCI検証済みであること、対応範囲の制限を明記します。
これらのコマンドは手順の記載であり、自動実行はしていません。

### 0.2.0のローカル検証記録（2026-09-20）

Windowsで`./scripts/check-release.ps1 -ArchiveBuild -Offline -AllowDirty`が完了しました。

- 全11パッケージの作成、メタデータ・ライセンス・同梱アイコン／材料の整合性確認。
- 展開したパッケージのソースだけでアプリのビルドに成功。
- 展開後のworkspaceテスト: 333成功、0失敗、6無視。
- 展開後の`bevyistr-ui`単体チェックに成功。
- `mdbook build docs`と`git diff --check`に成功。

この補助検証は当時の未コミット変更を含んでいました。その後のmainのCI・個別公開・
インストール確認は上の0.2.0公開結果に記録しています。

### 0.2.0公開時のCargoとネットワークの記録

2026-09-19時点で、crates.io APIに対する読み取りで11個の公開予定名すべてについて
404（未登録）を確認しました。名前の予約ではないため公開直前にも再確認します。
エージェントのWindows実行環境ではCargo/PowerShellのHTTPSがSchannelの`SEC_E_NO_CREDENTIALS`で失敗しましたが、
Node.jsの通常の証明書検証付きHTTPSで名前を確認できました。証明書検証は無効化していません。
メンテナー自身のPowerShellとGitHub Actionsでは通常のdry-runに成功しており、
PC全体で公開できない問題ではありませんでした。

Cargo 1.98.1のオフラインworkspaceパッケージ作成は完了しますが、展開後検証で
`no hash listed for bevyistr-fem-core v0.2.0`というCargo内部エラーが発生します。
生成したインデックス・Cargo.lock・アーカイブのSHA256は一致し、外部依存のない
2クレートだけの再現例でも同じエラーでした。bevyistr固有の画像や依存構成が原因ではありません。
同じ症状は[Cargo #14396](https://github.com/rust-lang/cargo/issues/14396)でも報告されています。

この一括workspace検証の問題は未解決として記録します。v0.2.0では補助検証に加え、
依存順の通常の個別dry-run・公開で確認しました。今後も個別公開を選ぶ場合は、まず
`cargo publish -p bevyistr-fem-core --dry-run --locked`を確認し、メンテナーが公開した
依存がレジストリへ反映されてから、次のクレートのdry-run・公開へ進みます。
補助検証の成功だけを根拠に、全クレートを自動公開しないでください。

今回の新規クレート連続公開ではHTTP 429も発生しました。ビルド不良ではなく公開頻度の
制限であり、サーバーが指定した時刻まで待って同じバージョンを再試行し、成功しました。
429の回避目的でバージョンやアカウントを変えたり、連続リトライしたりしないでください。

参考: [Cargo publishing](https://doc.rust-lang.org/cargo/reference/publishing.html)、
[cargo package](https://doc.rust-lang.org/cargo/commands/cargo-package.html)。
