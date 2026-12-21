# Materials：材料の選択と割り当て

**対象を選ぶ → 材料を選ぶ → Confirm**の順に操作します。

1. ビューポートまたは一覧から部品・要素グループを選びます。対象はシアンの枠で示されます。
2. プロジェクト内の材料、または`materials.toml`の材料を選びます。
3. ライブラリを使う場合はモデルの単位系を選び、数値を確認します。
4. **Confirm**で割り当てます。選んだだけでは解析設定を変更しません。

**Color: Material**では同名材料を同じ色で表示します。色が近い場合もあるため、材料名と割り当て情報で最終確認してください。

## 非圧縮ニュートン流体

`18_cavity_flow` を確認する場合は、**Model → Open Project** で例題の `hecmw_ctrl.dat` を開き、**Materials** のプロジェクト材料一覧で `FLUID` を選びます。**Viscosity mu** に `cavityflow.cnt` の `!FLUID`、**Density rho** に `!DENSITY` の値が表示されます。例題ではそれぞれ `0.001` と `1000` です。メッシュ側のゼロ値は節点4自由度の流体要素 `3414` 用の材料定義として保持し、粘度・密度にはCNT側の値を使います。[`!FLUID` の仕様](https://source-docs.frontistr.com/keyword_reference/cnt/fluid.html) · [`!DENSITY` の仕様](https://source-docs.frontistr.com/keyword_reference/cnt/density.html)

両方の値をモデルの単位系で入力します。Enterで確定し、Escで入力前の値に戻ります。対応範囲は、有限で正の一定の粘度と密度を持つ `INCOMP_NEWTONIAN` です。温度依存のテーブルや他の流体モデルが含まれる場合は、Solveの互換性表示で確認できます。

例題の `.msh` だけを開いた場合は、粘度と密度が未定義なので両欄を空欄で表示します。MSHの再出力では元の `!SECTION, TYPE=SOLID` の割り当てと、同名の `!MATERIAL, ITEM=3` のゼロ3項目を保持します。プロジェクト全体を書き出す手順は、[流体例題のMPI実行](solve/index.md#18_cavity_flow-をmpiで書き出し実行する)を参照してください。 [FrontISTRの `!MATERIAL` 仕様](https://source-docs.frontistr.com/keyword_reference/msh/material.html) · [`!SECTION` 仕様](https://source-docs.frontistr.com/keyword_reference/msh/section.html)

## 超弾性材料

非線形静解析と非線形Newmark時刻歴解析で、CNTに定義されたMooney-Rivlin、Arruda-Boyce、Neo-Hookeanの定数を編集できます。

1. **Model → Open Project** で例題03、04、13のいずれかの `hecmw_ctrl.dat` を開きます。MSHだけを開くと、CNTの超弾性モデルを読み込めません。
2. **Setup → Materials** のプロジェクト材料一覧で `MAT1`（例題13は `M1`）を選びます。見出しに材料モデル名が表示されます。
3. 変更したい係数を入力して **Enter** で確定します。編集中に **Esc** を押すと元の値に戻ります。変更は同じ材料を使うすべての断面に適用されます。
4. **Solve → Run FrontISTR** で別の出力フォルダを選択します。編集値を反映した解析を実行し、結果を読み込みます。出力した `hecmw_ctrl.dat` を再度開くと、保存した定数を確認できます。

| 例題 | モデル | 第1列 | 第2列 | 第3列 |
|---|---|---|---|---|
| 03 円柱 | `MOONEY-RIVLIN` | C10 = 0.1486 | C01 = 0.4849 | D = 0.0789 |
| 04 ばね | `ARRUDA-BOYCE` | mu = 0.71 | lambda_m = 1.7029 | D = 0.1408 |
| 13 はり | `NEOHOOKE` | C10 = 1000 | D = 0.00005 | なし |

例題13では **Density rho** にCNTの密度 `1e-8` が表示されます。MSH側の同名材料にある弾性定数と密度 `1e-9` も独立に保持します。Neo-HookeanのC10とDはどちらも正の値を指定します。

C10、C01、muは応力の単位、lambda_mは無次元、Dは応力の逆数です。単位変換は行いません。C10とC01は和が正になるように指定し、mu、lambda_m、Dには正の値を入力します。係数は倍精度で保持します。例題04の `PRECOND=5` にはML対応のFrontISTRが必要です。

この編集機能は読み込んだモデルの定数を変更します。別の材料モデルへの切り替え、異方性、温度依存、他の構成則との併用には対応していません。[FrontISTRの `!HYPERELASTIC` 仕様](https://source-docs.frontistr.com/en/keyword_reference/cnt/hyperelastic.html)

## von Misesの弾塑性

**Model → Open Project** で `05_plastic_cylinder` の `hecmw_ctrl.dat` を開き、**Materials** で `MAT1` を選びます。**Edit material law...** を開くと、`!PLASTIC` の降伏応力と塑性ひずみの7点を確認・編集できます。応力と硬化係数はモデルの応力単位で、塑性ひずみは無次元です。 [FrontISTRの `!PLASTIC` 仕様](https://source-docs.frontistr.com/keyword_reference/cnt/plastic.html) · [円柱の例題](https://source-docs.frontistr.com/examples/tutorial_05.html)

非線形静解析では、同じ `!MATERIAL` 内の等方弾性 `!ELASTIC` に続く、温度非依存の `YIELD=MISES` を読み込み・再出力できます。**BILINEAR** は正の初期降伏応力とゼロ以上の硬化係数を保持し、硬化係数がゼロなら完全塑性です。**MULTILINEAR** は塑性ひずみゼロから始まり、ひずみが増加する順に並んだ2点以上の表を保持します。

1. プロジェクトの材料を選び、**Edit material law...** から **Bilinear** または **Multilinear** を選びます。
2. **Bilinear** は **Initial yield stress** と **Hardening modulus** を入力します。**Multilinear** は1行に降伏応力と塑性ひずみを入力します。例えば第1行は `450, 0`、第2行は `608, 0.05` です。表計算で選択した2列をタブ区切りのまま貼り付けることもできます。
3. **Apply law** で選択中の材料に反映します。**Cancel** またはEscで下書きを破棄できます。確定後はCtrl+Zで元に戻せます。**Elastic** を選んで確定すると、その材料の `!PLASTIC` を解除します。

弾塑性材料を使う場合は、Solveの解析方式を **Nonlinear** にします。温度依存、他の降伏条件や硬化則、`INFINITESIMAL` 指定はSolveの互換性表示で確認できます。

## Drucker-Pragerの弾塑性

[例題06の缶](https://source-docs.frontistr.com/examples/tutorial_06.html)は、等方弾性にDrucker-Pragerの降伏条件を組み合わせた非線形静解析です。

1. **Model → Open Project** で `06_plastic_can/hecmw_ctrl.dat` を開きます。
2. **Materials** で `M1` を選び、**Edit material law... → Drucker-Prager** を開きます。
3. 次の値を確認し、変更する場合は **Apply law** で確定します。

| 入力欄 | 意味 | 例題06 |
|---|---|---|
| Cohesion c | 粘着力（応力単位） | 500 |
| Friction angle phi | 内部摩擦角（度） | 20 |
| Hardening H | 硬化係数（応力単位） | 0 |
| Dilation psi | ダイレイタンシー角（度） | 空欄（phiと同じ） |

Hの省略時の既定値は0です。psiを空欄にすると内部摩擦角が適用され、明示的に `0` と入力すると0度になります。どちらの欄も省略と0を区別して書き出します。対応範囲は温度依存のない `YIELD=DRUCKER-PRAGER` の二直線硬化（`HARDEN=BILINEAR` または省略）です。[FrontISTRの `!PLASTIC` 仕様](https://source-docs.frontistr.com/keyword_reference/cnt/plastic.html)

[面グループの圧力](boundary-loads.md#面グループの圧力)を確認し、**Solve → Run FrontISTR** で別フォルダに出力します。元の設定では初期状態を含む11フレームの結果を読み込めます。

## 粘弾性とクリープ

**Model → Open Project** で例題の `hecmw_ctrl.dat` を開き、**Materials** で `MAT1` を選択して **Edit material law...** を開きます。どちらの例題もヤング率206900、ポアソン比0.29の等方弾性を基準とします。

### 07 粘弾性円柱

**Viscoelastic** では、せん断緩和の比率 `mu` と緩和時間 `lambda` を1行に1組ずつ入力します。[例題07](https://source-docs.frontistr.com/en/examples/tutorial_07.html)は `0.5, 1` の1行です。複数行の表も入力でき、カンマまたはタブで列を区切れます。比率は0以上で合計1以下、緩和時間は正の値とし、ステップと同じ時間単位を使います。[粘弾性モデルの説明](https://source-docs.frontistr.com/en/theory/constitutive/04_viscoelastic.html) · [`!VISCOELASTIC` の入力形式](https://source-docs.frontistr.com/en/keyword_reference/cnt/viscoelastic.html)

**Solve** では `TYPE=VISCO`、増分 `DTIME=0.2`、時間幅 `ETIME=2` を確認します。この設定では初期状態を含む11フレームを読み込みます。

### 08 クリープ円柱

**Norton creep** で係数 `A`、応力指数 `n`、時間指数 `m` を個別に入力します。例題08では `A=1e-10`、`n=5`、`m=0` です。Aとnには正の値、mには−1より大きい値を指定します。応力・時間の単位に合わせてAを設定してください。[Norton則の説明](https://source-docs.frontistr.com/en/theory/constitutive/05_creep.html)

元の結果を再現するには、`!STEP, SUBSTEPS=5` のまま実行します。初期状態を含む6フレームを読み込みます。材料の編集によってステップの種類が自動変更されることはありません。

> **例題08の時間依存性**　この入力は `TYPE` を省略しているため、既定の `STATIC` で計算されます。確認したFrontISTR（`4e2283aa`）では、このステップでは材料に渡される時間増分がゼロになります。例題の `A` を2倍にしても変位・応力は変わりません。
>
> 時間依存性を調べる場合は、別の出力先を使い、**Solve → Step type** を明示的に **VISCO** にします。荷重の与え方も変わるため、係数や時間刻みの妥当性を確認してください。例題の係数のまま **VISCO** に切り替えた試行は、最初の増分で収束しませんでした。

### 確定と再解析

**Apply law** で確定し、**Solve → Run FrontISTR** で別の出力フォルダを指定します。出力先の `hecmw_ctrl.dat` を開くと再出力した材料定数とステップを確認できます。**Cancel** またはEscで下書きを破棄でき、確定後はCtrl+Zで元に戻せます。**Elastic** を選んで確定すると、選択中の材料の追加の構成則を解除します。

対象は非線形静解析の `!ELASTIC` に続く温度非依存の `!VISCOELASTIC` または `!CREEP, TYPE=NORTON` です。温度依存、`INFINITESIMAL`、複数の追加の構成則を同じ材料に併記する入力は再出力できません。

## materials.toml

起動時と **Reload materials.toml** では、次の順でファイルを探します。

1. 実行ファイルのフォルダーとは別の作業ディレクトリにある `materials.toml`
2. ユーザー用の `materials.toml`。Windowsでは `%APPDATA%\bevyistr\materials.toml`、Linuxでは `$XDG_CONFIG_HOME/bevyistr/materials.toml`（未指定なら `~/.config/bevyistr/materials.toml`）
3. 実行ファイルの隣にある標準の `materials.toml`

WindowsのMSI版は、標準ファイルをユーザー用の場所へコピーしてから編集します。Materialsに表示されるパスで読込先を確認できます。

いずれにもファイルがない場合は、アプリ内蔵の標準材料を使い、**Bundled defaults**と外部ファイルの配置先を表示します。ファイルは自動作成・上書きしません。表示された場所へ`materials.toml`を置いてReloadすると、外部の設定へ切り替わります。既存ファイルの記述ミスや読み込みエラーは、内蔵版へ黙って切り替えずエラーとして表示します。

外部ファイルを編集後、**Reload materials.toml**で再読み込みできます。保存値はPa、kg/m³で、割り当て時に選択したモデル単位系へ変換します。既存形状・荷重・読み込み済み材料をまとめて変換する機能ではありません。

同じプロジェクト材料の物性を変更すると、その材料を使うすべてのセクションに影響します。数値欄はEnterで確定、Escで未確定変更を取り消します。

付属材料は基本的な等方弾性の参考値です。対象の材種・温度・解析条件への適合性を確認してください。
