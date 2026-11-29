# 0.6.0 公開チェックリスト

## 候補の検証

- [x] 全11クレートの版番号、厳密な内部依存、Cargo.lock、README、mdBookとリリースノートを0.6.0にそろえる。 [GitHub Release用ノート](../distribution/release-notes-0.6.0.md)
- [x] 流体例題のMPIと結果断面、非線形静解析の接触・複数ステップ、弾塑性材料、STEPから接触解析までの代表ケースを検証する。 [開発計画と結果](roadmap-0.6.0.md) · [解析例の検証記録](verification.md)
- [x] 更新した `Cargo.lock` をRustSec DB `3eebb903b`（2026-11-28）で監査。脆弱性と `unsound` は0件。保守終了の許容警告は4件。
- [ ] 候補をpushし、同じSHAで **Release checks**（Windows／Ubuntu）と **Dependency security**（Ubuntu）を確認する。`devel/0.6.0`では、必要な実行を手動で開始する。 [公開手順](releasing.md#検証)
- [ ] 同じSHAで **Windows package** を実行し、MSIの版・ライセンス・両ショートカット・チェックサム・同梱ファイルを照合する。 [Windows MSIの検証手順](windows-package.md)
- [ ] RustとoneAPIのないWindows x86_64で、MSIのインストール、両ショートカットからの起動、ユーザー設定を残した更新とアンインストールを確認する。

### ローカル候補の確認記録

ソース `d6647b57efd376466584f87176a1ba785b4c5e58` で、配布アーカイブ11個の展開ビルドと509件のテスト、`bevyistr-fem-core` の公開dry-runが成功した。
同じコミットのWindows MSIを展開し、721ファイル、版表示、ライセンスウィザードと両ショートカットの設定、展開したEXEの起動を確認した。
クリーンなWindowsでのインストール・更新・アンインストールと、公開対象の最終SHAでのCIは上の項目で確認する。

## 公開

- [ ] 検証した候補をmainへ統合し、公開するSHAに注釈付きタグ `v0.6.0` を付ける。
- [ ] 全11クレートを依存順にcrates.ioへ公開し、`cargo install bevyistr --version 0.6.0 --locked` を確認する。 [クレートの公開手順](releasing.md)
- [ ] タグを指定して **Windows package** を手動実行し、`attach_draft` でMSIと `SHA256SUMS.txt` を下書きへ添付する。タグ、ビルド情報のSHA、版番号を照合した後にGitHub Releaseを公開する。
- [ ] mainから **Documentation** を `publish=true` で実行し、公開したマニュアルの版番号とリリースノートを確認する。 [公開マニュアル](https://michioga.github.io/bevyistr/)
