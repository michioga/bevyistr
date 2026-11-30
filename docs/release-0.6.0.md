# 0.6.0 公開記録

## 公開した成果物

- 注釈付きタグ `v0.6.0` はコミット `93ca4afb1a415496462408079b1c5513785345f5` を指します。 [ソース](https://github.com/michioga/bevyistr/tree/v0.6.0)
- アプリと内部クレートの全11件をcrates.ioへ公開しました。公開アーカイブのSHA-256、Git SHA、非yankを全件確認しました。 [bevyistr 0.6.0](https://crates.io/crates/bevyistr/0.6.0)
- GitHub ReleaseにWindows x86_64のMSIと `SHA256SUMS.txt` を公開しました。MSIのSHA-256は `59b348fe82028211d4aa5207493872ccb5e8b3470fdbccb2e4df9be2b665127e` です。公開URLから再取得して照合しました。 [GitHub Release](https://github.com/michioga/bevyistr/releases/tag/v0.6.0)
- 2026-11-30にGitHub Pagesを更新し、表紙、リリースノート、インストール手順が0.6.0であることを確認しました。 [公開マニュアル](https://michioga.github.io/bevyistr/) · [配信ログ](https://github.com/michioga/bevyistr/actions/runs/46392704011)

## 検証

- 版番号、厳密な内部依存、`Cargo.lock`、README、mdBook、リリースノートを0.6.0にそろえました。 [リリースノート](../distribution/release-notes-0.6.0.md)
- 流体例題のMPIと断面、非線形静解析の接触と複数ステップ、弾塑性材料、STEPから接触解析までの代表ケースを検証しました。 [開発計画と結果](roadmap-0.6.0.md) · [解析例の検証記録](verification.md)
- リリースコミットでWindows／Ubuntuの配布アーカイブの展開ビルドとテスト、先頭クレートの公開dry-runが成功しました。依存監査も成功しました。 [Release checks](https://github.com/michioga/bevyistr/actions/runs/46247423401) · [Dependency security](https://github.com/michioga/bevyistr/actions/runs/46247423425)
- タグ指定のWindowsビルドでMSIを作成し、版番号・タグ・ソースSHA、同梱721ファイル、MITライセンスと両ショートカットの設定を照合しました。利用者のWindowsでMSIのインストールとアンインストールを確認しました。 [タグのWindows package](https://github.com/michioga/bevyistr/actions/runs/46247435830) · [MSIの検証手順](windows-package.md)
- Windowsで `cargo +1.99.1 install bevyistr --version 0.6.0 --locked` を一時的なインストール先に実行し、登録された実行ファイルの製品バージョンと起動時のタイトルが0.6.0であることを確認しました。

## 次のMSI版で確認すること

0.6.0が最初の正式なMSI配布です。後継MSIで上書き更新し、ユーザー設定と材料の引き継ぎ、ショートカットとアプリ登録が各1件になることを確認します。Rust、FrontISTR、oneAPIを入れていないWindowsでのインストール操作は未確認です。

## 事前検証の記録

事前候補 `d6647b57efd376466584f87176a1ba785b4c5e58` では、配布アーカイブ11個の展開ビルドと509件のテスト、`bevyistr-fem-core` の公開dry-runが成功しました。同じコミットのWindows MSIを展開し、721ファイル、版表示、ライセンスウィザードと両ショートカットの設定、展開したEXEの起動を確認しました。RustSec DB `3eebb903b`（2026-11-28）による監査では脆弱性と `unsound` は0件、保守終了の許容警告は4件でした。
