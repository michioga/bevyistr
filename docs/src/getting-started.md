# 起動と最初の操作

## 準備

本書の対象版は0.8.0です。入手できる版はcrates.ioで確認できます。 [bevyistrのパッケージ](https://crates.io/crates/bevyistr)
Cargoからのインストールもソースのコンパイルを行うため、Rust、ネイティブのビルド環境、
Bevy/wgpuに対応するグラフィックス環境が必要です。Windows MSVCではWindows SDK、
LinuxではBevyが必要とするウィンドウ・音声関連の開発ライブラリも用意してください。
ソルバーを動かす場合はFrontISTRを別途用意します。既存結果を表示するだけなら、ソルバーの実行は不要です。

## 公開版をインストールする

次のコマンドで0.8.0をインストールします。

```text
cargo install bevyistr --version 0.8.0 --locked
bevyistr
```

リポジトリのクローンは不要です。`bevyistr`が見つからない場合は、Cargoのインストール先
（通常はホームディレクトリの`.cargo/bin`）が`PATH`に含まれているか確認してください。
アプリアイコンと標準材料は内蔵されているため、起動用に別途配置する必要はありません。
材料を独自に変更する場合は[材料ライブラリ](materials.md)を参照してください。

## WindowsでMSIを使う

v0.6.0から、Windows x86_64の実行ファイルはMSIで配布します。GitHub Releaseで目的の版の `bevyistr-vX.Y.Z-windows-x86_64.msi` を入手してください。MSIを開き、日本語のウィザードでMITライセンスの全文を確認します。**使用許諾契約書に同意します**を選択して **インストール** を押すと、現在のユーザーの `%LOCALAPPDATA%\Programs\bevyistr` にインストールされます。デスクトップのショートカット、またはスタートメニューの **bevyistr** から起動できます。 [GitHub Release](https://github.com/michioga/bevyistr/releases)

v0.5.0のZIP版から移行する場合、編集済みの `materials.toml` があれば、`%APPDATA%\bevyistr\materials.toml` にコピーしてください。ユーザー設定は、そのまま `%APPDATA%\bevyistr\bevyistr.toml` から読み込まれます。設定先を `BEVYISTR_CONFIG` で指定している場合は、同じ環境で起動してください。

更新時は新しい版のMSIを開きます。削除するときはWindowsの **設定 → アプリ → インストールされているアプリ** で **bevyistr** を選びます。ユーザー用の材料と設定、インストール先の外に保存した解析ファイルは残ります。

## ソースから実行する

0.8.0と同じソースを使う場合は、公開時のタグ`v0.8.0`を選びます。
mainや開発ブランチには、その後の変更が含まれる場合があります。

リポジトリのルートで実行します。

```text
cargo run --package bevyistr
```

処理性能を確認するときはreleaseビルドを使用できます。

```text
cargo run --release --package bevyistr
```

## 最初の画面

初回起動時は **Quick Guide** でカメラ操作、面の選択、固定拘束の例を確認できます。**Got it** で閉じた後も、右上の **Quick Guide** から開けます。

左の **WORKFLOW** から **Model**、**Setup**、**Solve**、**Results** を選びます。中央がモデルを操作するビューポート、右が選択内容と設定のペインです。左右のペインはそれぞれポインターを置いてホイールでスクロールできます。[面の選択から設定する](operation.md)

## まず結果を表示する

タイトルバーと左上のヘッダーにバージョン番号を表示します。不具合報告時には、この番号もお知らせください。アプリアイコンは実行ファイルに内蔵され、別途画像ファイルを配置する必要はありません。

1. **Results**ページへ移動します。
2. **Open Results...**でASCII VTU／PVTUを選びます。
3. **Display field**で表示する物理量を選びます。
4. [カメラ操作](operation.md)でモデルを回転し、凡例と値を確認します。

VTU／PVTUは形状を含むため、MSHを先に開く必要はありません。RESの場合は対応するMSHを案内します。詳細は[結果を開く](results/opening.md)を参照してください。

## 解析設定から始める

MSHやCNTの読み込み中は、上部の **Loading... Cancel** で中止できます。Model のファイル情報に処理中の工程が表示されます。**Open Project** はメッシュと解析条件の両方が読み込めてからモデルを切り替えます。ファイルを読めなかった場合や中止した場合は、元のモデルで Undo／Redo を続けられます。読み込み中に別の入力を開くと、新しい要求が優先されます。元のモデルや設定を編集すると、処理中だった入力の反映を取りやめます。


1. **Model → Open Project**で`hecmw_ctrl.dat`を選びます。
2. 左の **PRE-ANALYSIS CHECKLIST** で材料の未割り当て、拘束、荷重、接触を確認します。各項目をクリックすると、対応する **Setup** の設定を開けます。
3. **Solve**で出力先と実行設定を確認します。

元のプロジェクトは別に保管してください。読み込み・編集・再出力はFrontISTRの全キーワードを保証するものではありません。
