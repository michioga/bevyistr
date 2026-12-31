# bevyistr 0.9.0 公開チェックリスト

## リリース候補の検証記録

対象は `devel/0.9.0` の [05f9a646b7b41dc0c6f748fb79e2c61dbc9474f5](https://github.com/michioga/bevyistr/commit/05f9a646b7b41dc0c6f748fb79e2c61dbc9474f5) です。
以下の結果はこのコミットに限ります。候補の更新後は対象SHAを照合し、検証結果を追記します。

| 検証 | 結果 |
| --- | --- |
| [Release checks](https://github.com/michioga/bevyistr/actions/runs/52723445349) | Windows と Ubuntu 24.04 で配布ソースのビルド・テストと先頭クレートの公開ドライランが成功 |
| [Windows package](https://github.com/michioga/bevyistr/actions/runs/52723453542) | 依存関係の監査、MSIの作成・検証、成果物 `windows-x86_64` のアップロードが成功。下書きへの添付は対象外 |
| [Documentation](https://github.com/michioga/bevyistr/actions/runs/52723289631) | mdBookビルド成功。Pagesへの公開は未実施 |
| ローカルのWindows | 全11クレートのアーカイブを展開して647件のテストが成功。MSIのチェックサム、版、ソースSHA、展開した720ファイルを検証 |

Release checks は内部依存を展開先に向ける補助検証です。Cargo標準の一括検証は無効で、
crates.io向けのドライランは `bevyistr-fem-core` のみです。
[開発時の実解析・Cargoの制限](verification.md)と[パッケージ検証の手順](releasing.md)も参照してください。

## 公開までの確認項目

- [ ] 最新の候補でWindows・Ubuntuの検証、依存関係の監査、文書ビルドを確認する。
- [ ] [Windows MSI](windows-package.md)を実機でインストールし、起動、設定復元、アンインストールを確認する。チェックサムは同じビルドの一覧と照合する。
- [ ] main統合後のSHAを検証し、同じコミットに注釈付きタグ `v0.9.0` を付ける。
- [ ] [公開手順](releasing.md)の依存順で全11クレートのドライラン、公開、レジストリへの反映を確認する。
- [ ] タグから作成したMSIとSHA256SUMS.txtを下書きに添付し、[リリースノート](../distribution/release-notes-0.9.0.md)と配布物を確認して公開する。
- [ ] mainから[マニュアル](README.md#github-pages)を公開し、表紙、リリースノート、Resultsの画像を確認する。
- [ ] 公開されたMSIとcrates.ioの両方からインストールと起動を確認する。
