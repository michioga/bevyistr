# Solve：出力と実行

## 設定を確認する

解析方式と連立方程式ソルバーは **Solve → Solver Settings** で選択します。反復法は CG、BiCGSTAB、GMRES、GPBiCG、CR、PipeCG、GroppCG、直接法は Direct、DIRECTmf、MUMPS、MKL（`DIRECTmkl`）です。実行方式の Direct／MPI は独立した設定です。

Solveでは線形反復と非線形ステップの設定をそれぞれ表示します。

- **LINEAR ITERATION | !SOLVER** で反復法の最大反復数と相対残差を編集します。直接法に切り替えると直接法の案内が表示され、反復法に戻すと入力値が復元されます。
- **NONLINEAR STEP | !STEP**：Nonlinearでステップが1件のときに、固定増分のサブステップ数、Newton反復上限、非線形残差の許容値を編集できます。線形反復とは独立しており、MUMPSでも設定できます。
- Enterで確定、Escで復元します。非線形の初期値は反復上限50・残差許容値`1e-3`です。変位増分など、ここで編集できない他の収束判定はFrontISTRの既定値を使用します。

MUMPSとMKLは別のMETHODとして読み込み・出力します。メニューにあることは実行環境での利用可否の保証ではなく、FrontISTRのビルドによって使用可能なソルバーが異なります。
線形反復は[!SOLVER](https://source-docs.frontistr.com/keyword_reference/cnt/solver.html)、非線形反復は[!STEP](https://source-docs.frontistr.com/keyword_reference/cnt/step.html)に対応します。
[出力先・保存間隔・物理量](output-fields.md)も実行前に設定してください。

Nonlinearを選ぶと、**Contact algorithm** で `ALAGRANGE`（拡張ラグランジュ乗数法）または `SLAGRANGE`（ラグランジュ乗数法）を指定できます。接触ペアのあるプロジェクトの `!CONTACT_ALGO` に書き出します。`ALAGRANGE` の **Contact AUGITER** は接触状態探索ごとの乗数更新回数です。正の整数を入力してEnterで確定し、空欄で確定するとFrontISTRの既定値（2）を使います。 [FrontISTRの `!CONTACT_ALGO` 仕様](https://source-docs.frontistr.com/keyword_reference/cnt/contact_algo.html)

既存の非線形静解析プロジェクトでは、固定増分の `!STEP` を複数読み込み、定義順と有効化する拘束・荷重・接触の `GRPID` を保持します。Solveでは各ステップの `DTIME`（増分）と `ETIME`（時間幅）、有効なグループを確認できます。複数ステップの場合、各ステップの設定は確認表示です。既存のステップを持つプロジェクトにグループを追加した場合、対象ステップから参照されているグループが有効になります。参照先のグループを削除すると、該当ステップを示して書き出しを止めます。 [FrontISTRの `!STEP` 仕様](https://source-docs.frontistr.com/keyword_reference/cnt/step.html)

非線形静解析で固定増分の `!STEP` が1件あり、時間のデータ行がある場合は **Increment (DTIME)** と **Duration (ETIME)** を編集できます。時間行だけで増分が指定されている場合、**Substeps** 欄は表示されません。**Step type** は読込時の設定を維持します。固定増分の単一ステップで時間行または **Substeps** がある場合と、新規の非線形静解析では **STATIC** と **VISCO** を切り替えられます。複数ステップの種類は確認のみです。[例題07と08の操作手順](../materials.md#粘弾性とクリープ)

通常の強制変位は増分として適用されます。例えば同じ自由度に第1ステップで `-0.153`、第2ステップでも `-0.153` を与えると、総変位は `-0.306` です。 [FrontISTRの境界条件・荷重の仕様](https://source-docs.frontistr.com/functions_reference/04_boundary_load.html)

Eigenvalueを選ぶと、独立した **EIGENVALUE | !EIGEN** 欄でモード数・許容差・最大反復数・シフト量を編集できます。[固有値解析の設定](eigen.md)を参照してください。

**Preconditioner** で SSOR（`PRECOND=1`／`2`）、対角スケーリング（`3`）、ML AMG（`5`）、Block ILU(0)／(1)／(2)（`10`／`11`／`12`）、SA-AMG（`22`）を選べます。反復法の各項目は、選択中の解法や前処理に応じて表示されます。

- **Precond. iterations**（`iterPREmax`）は前処理の反復回数です。**GMRES subspaces**（`NREST`）はGMRESで表示します。
- **Ordering colors**（`NCOLOR_IN`）は多色順序付けの色数で、FrontISTRではOpenMPが2スレッド以上のときに適用されます。**Precond. reuse**（`RECYCLEPRE`）は非線形静解析で表示し、`0` で再利用を無効にします。
- **Diagonal scale**（`SIGMA_DIAG`）は対角スケーリング、**SSOR relaxation**（`OMEGA`）はSSORで表示します。FrontISTRは `0 < OMEGA < 2` の範囲を使い、従来の `0` は `1` として扱います。
- 線形反復欄を空欄にしてEnterを押すと、FrontISTRの既定値を使います。`NITER`、`iterPREmax`、`RESID` の省略も、解析タイプや前処理を切り替えて表示されなくなった値も保持します。`RESID` は倍精度で扱います。 [FrontISTRの `!SOLVER` 仕様](https://source-docs.frontistr.com/en/keyword_reference/cnt/solver.html)

反復法の **Matrix scaling** は3次元解析用の `!SOLVER, SCALING` に対応します。**Default** はパラメーターを省略し、**On** は `YES`、**Off** は `NO` を出力します。直接法を選ぶと欄が非表示になり、反復法に戻すと選択値が復元されます。 [FrontISTRの `!SOLVER` 仕様](https://source-docs.frontistr.com/keyword_reference/cnt/solver.html)

### 解法・前処理ごとのオプションを設定する

ML AMG、SA-AMG、DIRECTmf を選択すると、それぞれの数値欄が表示されます。ML AMG は `!SOLVER` の4行目、SA-AMG と DIRECTmf は4行目に整数、5行目に実数を書き出します。行番号には `!SOLVER` のヘッダーを含みます。Enterで確定し、空欄と明示的な `0` は区別して保持します。途中を空欄にしても後続の値は同じ列に残ります。解法や前処理を切り替えて戻すと、入力値を確認できます。

`LOGLEVEL` は診断ログの詳細度、`ESTCOND` は条件数推定の頻度です。`RECOMPUTE_RESIDUAL` は CG、BiCGSTAB、GPBiCG、PipeCG の残差再計算間隔を指定します。`METHOD2` は CG、PipeCG、GroppCG が発散した場合に使う第2解法です。`CONTACT_ELIM=1` で、直接法でも接触の自由度を消去します。 [FrontISTRの `!SOLVER` 仕様](https://source-docs.frontistr.com/keyword_reference/cnt/solver.html)

利用できる解法・前処理は FrontISTR のビルド設定に依存します。ML AMG には ML、SA-AMG には LAPACK が必要です。 [FrontISTR 6.0 リリースノート](https://source-docs.frontistr.com/en/release_notes/v6_0.html)

### ソルバーログを設定する

- **Residual log** は `ITERLOG` に対応します。Onで、反復法では残差履歴、直接法では解の相対残差を出力します。
- **Solver timing log** は `TIMELOG` に対応します。Summaryで計算時間を出力し、Verboseでソルバーが対応する詳細を追加します。
- **Default** は対応するパラメーターを `.cnt` から省略し、使用するFrontISTRの既定動作を適用します。読み込んだファイルの明示的なOffもそのまま保持します。 [FrontISTRの `!SOLVER` 仕様](https://source-docs.frontistr.com/en/keyword_reference/cnt/solver.html)

### 係数行列と右辺を保存する

- **Matrix dump** で Matrix Market（`MM`）、`CSR`、`BSR`、または **Off**（`NONE`）を選びます。設定は `.cnt` の `!SOLVER, DUMPTYPE=...` に反映されます。
- **Dump action** が **Continue solve** の場合はダンプ後も計算を続けます。**Exit after dump**（`DUMPEXIT=YES`）ではダンプ後に終了するため、bevyistrは解析結果の自動読込を行わず、実行フォルダの確認を案内します。Matrix dump が Off のときは、ダンプによる終了は発生しません。
- 出力先は実行フォルダです。行列と右辺のファイル名には、FrontISTRがソルバー呼び出し番号とMPIランク番号を付けます。 [FrontISTRのソルバー・前処理](https://source-docs.frontistr.com/functions_reference/06_solver.html)

## 実行する

### はりの時刻歴解析を実行する（例題12・13）

1. **Model → Open Project** で例題の `hecmw_ctrl.dat` を開きます。`beam.msh` の振幅表と `beam.cnt` の拘束・荷重を一緒に読み込みます。
2. **Solve** で時間積分法、監視節点 `3121`、`STEP DTIME`、`STEP ETIME` を確認します。例題13の材料は **Setup → Materials → M1** で[Neo-Hookeanの係数](../materials.md#超弾性材料)を編集できます。
3. **Direct → Run FrontISTR** で新しい出力フォルダを選びます。解析が正常に終了すると **Results** が開きます。入力を再確認するには、出力先の `hecmw_ctrl.dat` を **Open Project** で開き直します。

| 元の設定 | 12_dynamic_beam | 13_dynamic_beam_nonlinear |
|---|---|---|
| 時間積分 | 線形・陽解法（中央差分 `11, 1`） | 非線形・陰解法（Newmark `1, 1`） |
| `!DYNAMIC` の終了時刻 | 1 | 0.1 |
| `!STEP` の DTIME / ETIME | 1e-8 / 5e-3 | 1e-8 / 1e-3 |
| ステップ数の上限 | 500000 | 100000 |
| RES出力間隔 | 5000 | 100 |
| 初期状態を含むフレーム数 | 101 | 1001 |

**TIME INTEGRATION** の **End time**、**Fallback substeps**、**Increment (t_delta)** は `!DYNAMIC` の値です。固定増分の `!STEP` には **STEP DTIME**（増分）、**STEP ETIME**（時間幅）、**STEP substeps**（上限）を個別に指定します。片方を編集しても他方は変わりません。Newmarkのgamma、betaは陰解法の場合に表示します。**LOG every (steps)** は `!WRITE,LOG` の間隔です。空欄にするとこの指定を省略します。RES出力間隔は **SAVE RESULTS** で別に設定します。

**UTABLE every (steps)** には `!WRITE, UTABLE` の出力間隔を正の整数で入力します。空欄で指定を外せます。LOG・RES・VISUALの間隔とは独立しています。`!WRITE, UTABLE, GROUP=...` は未対応のため、再出力を停止します。

**MSH !AMPLITUDE** または **CNT !AMPLITUDE** で定義元、表名、点数、相対値（Relative）か絶対値（Absolute）かを確認します。複数の表がある場合は **Table no.**、次に **Point no.** に1から始まる番号を入力し、各欄で **Enter** を押します。**Value** と **Time** はそれぞれ **Enter** で確定、**Esc** で取り消します。時刻は隣の点と重ならない昇順にします。両例題の `AMP1` は501点あり、`FIX` の拘束と `CL1` の集中荷重が同じ表を参照します。表の変更は両方に適用されます。

構造の時刻歴解析は単一メッシュ、正の密度、固定増分の `!STEP` 1件が対象です。陽解法は線形・集中質量、超弾性材料は非線形Newmarkに対応します。振幅表は値、時刻の順に読み込み、`!BOUNDARY` と `!CLOAD` の `AMP` を保持します。MPC、HHT、周波数応答は対象外です。[FrontISTRの `!DYNAMIC` 仕様](https://source-docs.frontistr.com/keyword_reference/cnt/dynamic.html) · [`!STEP` 仕様](https://source-docs.frontistr.com/keyword_reference/cnt/step.html)

振幅表は元のファイルに書き戻します。次の例はCNT内の定義です。

```text
!AMPLITUDE, NAME=AMP1, DEFINITION=TABULAR, TIME=STEP, VALUE=RELATIVE
 0, 0
 1, 0.001
```

MSHでのステップ時間指定は `TIME=STEP TIME` です。標準設定のTABULAR、ステップ時間、RELATIVEは再出力時に省略します。`VALUE=ABSOLUTE` は明示して保持します。外部ファイル参照（`INPUT`）、全時間指定、同名の表の重複は再出力できません。

### 14_dynamic_plate_contact の動的接触解析

1. **Open Project** で例題14の `hecmw_ctrl.dat` を開きます。**Setup → Contact** で `CP1` のスレーブ節点群 `slave`、マスター面群 `master`、摩擦係数とペナルティを確認できます。
2. **Solve → TIME INTEGRATION** の **Initial velocity** で `plate` の第3自由度の初速度（元の値は `-4427`）を編集し、Enterで確定します。**STEP max iterations** と **STEP convergence** は非線形反復の上限と収束判定値です。元の設定はそれぞれ `100` と `1e-5` です。
3. **IMPORTED !STEP** で `BOUNDARY` と `CONTACT` がともにグループ1で、接触アルゴリズムが `SLAGRANGE` であることを確認します。MUMPSを有効にしたFrontISTRを選び、**Direct → Run FrontISTR** で別の出力先に書き出します。元の条件では200ステップ、初期状態を含めて21フレームです。

対象は非線形Newmark法、`SLAGRANGE` と `FSLID` の組み合わせです。初速度はMSHの名前付き節点群に対する並進1成分の `!VELOCITY, TYPE=INITIAL, GRPID=...` 1行に対応します。初速度の対象、自由度、接触グループは読み込んだ指定を保持します。CNTの二直線近似の塑性材料に密度の指定がない場合はMSHの密度を引き継ぎます。参照先の欠落や未対応の指定がある場合は書き出しを止めます。

### 静解析で熱応力を計算する

単一メッシュの **Static** で、節点温度と一定の等方線膨張係数を指定できます。温度変化による自由膨張が拘束されると応力が生じます。温度と線膨張係数の単位をそろえてください。

1. **Open Project** で `hecmw/tests/fixtures/thermal_stress/hecmw_ctrl.dat` を開きます。下面を固定した8節点の立方体です。
2. **Solve** の **THERMAL STRESS** で対象材料名と温度の行数を確認します。各欄は **Enter** で確定します。
3. **Run FrontISTR** で解析し、**Results** で変位と節点応力を確認します。次の表の変更例を入力し、もう一度実行すると比較できます。

| GUI | 入力ファイル | 元の値 | 変更例 |
|---|---|---|---|
| Ref. temp. | `!REFTEMP` 基準温度 | 20 | 10 |
| Initial temp. no. 1 → Group, temp. | `!INITIAL_CONDITION, TYPE=TEMPERATURE` 初期温度 | `ALL, 20` | `ALL, 10` |
| Applied temp. no. 1 → ID/group, temp. | `!TEMPERATURE` 下面 | `LOWER, 60` | 変更なし |
| Applied temp. no. 2 → ID/group, temp. | `!TEMPERATURE` 上面 | `UPPER, 120` | `UPPER, 150` |
| Expansion mat. no. 1 → Expansion coeff. | 材料MATの線膨張係数 | `1.2e-5` | `1.4e-5` |

| 解析結果 | 節点5のZ変位 | 節点1のミーゼス応力 |
|---|---:|---:|
| 元の値 | 0.000942857143 | 240 |
| 変更例 | 0.001480000000 | 380 |

適用温度には節点IDまたは節点グループ名を指定します。初期温度には節点グループ名を使います。各行番号は1から始まり、末尾の次の番号で追加し、選択した行に `-` を入力すると削除できます。基準温度の空欄はカードの省略、`0` は明示的なゼロです。

構造材料のMSHで弾性定数・密度・線膨張係数を与えた場合は `!ITEM=3` を保持します。CNTの `!MATERIAL` 内で `!ELASTIC` に続く一定の等方線膨張係数は `!EXPANSION_COEF` として出力します。温度依存の係数と直交異方性は再出力の対象外です。

#### 熱伝導解析のRESを使って熱応力を計算する

**Static → THERMAL STRESS** では、熱伝導解析の1フレームを節点温度として使えます。熱伝導と構造解析で同じメッシュと温度単位を使い、構造側に拘束、線膨張係数、基準温度を設定します。

1. **Open Project** で `hecmw/tests/fixtures/heat_sflux/hecmw_ctrl.dat` を開き、**Direct → Run FrontISTR** で専用の出力先に温度結果を作成します。
2. **Open Project** で `hecmw/tests/fixtures/stress_readresult/hecmw_ctrl.dat` を開きます。同梱の `heat.res.0.1` は時刻0.1の温度です。**Direct → Run FrontISTR** で熱伝導とは別の出力先に構造解析を実行します。
3. **Solve → Choose heat RES frame or series...** で手順1の `block.res.0.4`（時刻0.4）を選択して再実行します。**Heat RES path** に絶対パスを入力して **Enter** でも変更できます。
4. **Results** で節点変位と応力を比較します。時刻は元の温度結果のものです。構造解析はそれぞれ静解析の1ステップです。

| 熱伝導の時刻 | 節点5のZ変位 | 節点1のミーゼス応力 |
|---|---:|---:|
| 0.1 | 0.000211118733 | 52.885714 |
| 0.4 | 0.000229425246 | 57.771429 |

温度の直接指定とRESの参照は併用できません。直接指定から切り替えるには、**Applied temp. no.** の各行に `-` を入力して確定します。直接指定に戻すには **Heat RES path** を空欄または `-` にして確定します。初期温度と基準温度の設定は維持されます。

1フレーム指定（`READRESULT=1`、`SSTEP=1`）では、出力時に選択したRESを実行先の `bevyistr_temperature_番号.res.0.1` にコピーします。CNTに `!TEMPERATURE, READRESULT=1`、`hecmw_ctrl.dat` に `!RESULT, NAME=fstrTEMP, IO=IN` とファイル名の接頭部を書き出します。再読込には出力先の **hecmw_ctrl.dat** を使ってください。

対象は単一メッシュのDirectまたはMPI解析で出力したASCII形式のFrontISTR 2.0 RESです。節点場はスカラーの `TEMPERATURE` のみとし、要素数・使用節点数・節点IDの順序を照合します。RESだけでは座標や要素接続の一致までは確認できません。MPIでは熱伝導と熱応力で同じメッシュ、ランク数、分割設定を使用してください。

#### 複数時刻の温度結果を使う

**Solve → THERMAL STRESS** で温度RESを選択すると、次の4欄が表示されます。各欄は **Enter** で確定します。複数時刻を指定すると、同じ接頭部の `*.ランク番号.ステップ番号`（SUBDIR使用時は各STEP・TRUNK内） が対象になります。構造側の解析時刻と出力間隔は構造側の `!STEP` と `!WRITE` で決まります。

| 欄 | 内容 | 省略時 |
|---|---|---|
| READRESULT | 熱伝導結果を探す最終ステップ番号。欠番があっても最終番号を指定 | 必須 |
| SSTEP | 最初のステップ番号 | 1 |
| INTERVAL | STEPでの読み取り間隔 | 1 |
| READTYPE | `STEP` または `TIME` | STEP |

- **STEP** ではFrontISTRが荷重係数に応じて温度を補間します。`SSTEP` から `INTERVAL` ごとの結果と、その直前の結果が必要です。直前が0なら解析の初期温度を使います。負のステップを避けるため `SSTEP >= INTERVAL` とします。
- **TIME** ではFrontISTRが構造解析時刻と温度RESの `TOTALTIME` を使って線形補間します。範囲内の欠番は飛ばし、最初の時刻より前と最後の時刻より後では端の温度を使います。`INTERVAL` はCNTに保持されますが、ファイル選択には使われません。温度結果の時刻はステップ番号順に増加している必要があります。

**確認手順**

1. `hecmw/tests/fixtures/stress_series/hecmw_ctrl.dat` を開き、**Direct → Run FrontISTR** で別フォルダーに出力します。元の設定は `READRESULT=4, SSTEP=2, INTERVAL=2, READTYPE=STEP` で、熱伝導結果の第2・第4ステップを使います。
2. 元のプロジェクトで4欄を順に `3`、`1`、`3`、`TIME` に変更し、もう一度実行します。第1～第3ステップを使い、構造解析時刻0.15では時刻0.1と0.2の温度を補間します。
3. **Results** で初期状態と構造解析時刻0.075、0.15、0.225、0.3の計5フレームを確認します。再読込時は実行先の `hecmw_ctrl.dat` を開きます。実行先には参照した温度結果だけを元のステップ番号で保存するため、範囲を広げる場合は元の温度結果を選び直します。

#### MPIの温度結果を使う

1. **Open Project** で `hecmw/tests/fixtures/mpi_temperature/heat/hecmw_ctrl.dat` を開きます。**MPI** の2ランク、NODE-BASED、PMETISで **Run FrontISTR** を実行します。温度RESの出力先を控えます。
2. `mpi_temperature/stress/hecmw_ctrl.dat` を開きます。**Choose heat RES frame or series...** から手順1の出力先にある `fstrRES/STEP2/TRUNK1/heat.res.1.2` を選びます。どのランクを選んでも必要な全ランクを読み込みます。
3. STEPで第2・第4ステップを使う場合はサンプルの設定を保ちます。時刻で補間する場合は `READRESULT=3`、`SSTEP=1`、`INTERVAL=3`、`READTYPE=TIME` に変更します。
4. 熱伝導と同じMPI設定で **Run FrontISTR** を実行し、熱伝導とは別の出力先を選びます。**Results** で初期状態を含む5フレームを確認します。再度開くには熱応力側の出力先の `hecmw_ctrl.dat` を指定します。

分割後にゴースト節点を含む各ランクの節点IDの並びと要素数を照合します。分割結果が異なる場合はソルバー起動前に停止します。異なるランク数への再分配や座標からの温度補間は行いません。

#### 全体制御ファイルの設定

- **SUBDIR ON/OFF** に `OFF`、`ON` または `ON,LIMIT=1` などを入力し、Enterで確定します。ONでは温度入力を `fstrTEMP/STEP番号`、構造解析結果を `fstrRES/STEP番号` に配置します。ランク数がLIMIT（既定5000）を超える場合は、さらに `TRUNK番号` に分けます。入力元と出力先のフォルダー構成は変えられます。[FrontISTR !SUBDIR](https://source-docs.frontistr.com/keyword_reference/dat/subdir.html?h=subdir)
- **RESTART (DAT)** は `名前,IO,相対ファイル接頭部` の順です。例は `restart-in,IN,old;restart-out,OUT,new` または `restart-data,INOUT,state` です。複数指定は `;` で区切り、欄全体を消すには `-` を入力します。再出力先の外を指す絶対パスと親フォルダー参照は使用できません。[FrontISTR !RESTART](https://source-docs.frontistr.com/keyword_reference/dat/restart.html?h=restart)

#### !RESTART で解析を中断・再開する

**Stop はその時点の状態を保存しません。** FrontISTRが最後に書き終えた再開ファイルから計算を続けます。中断前に保存間隔を設定してください。RESの出力間隔は別の設定です。

1. **Solve → RESTART (DAT)** に `restart-out,INOUT,state` を入力します。**+Save / -Resume** に正の整数（例 `1024`）を入力し、Enterで確定します。DAT欄が空のときは `restart,INOUT,restart` が補われます。**Restart version** を空にするとFrontISTRの既定値を使います。
2. **Run FrontISTR** を押します。再開ファイルの保存が完了した後に **Stop** で停止します。ファイルの書き込み中に終了すると再開できない場合があります。
3. 再開元のファイルを残すには、**Open Project** で中断した実行先の `hecmw_ctrl.dat` を開き、**+Save / -Resume** に `-1024` を入力します。**Resume folder** が中断した実行先の絶対パスになっていることを確認します。空欄は今回の実行先を使います。
4. ランク数、分割方法、メッシュ、材料、解析履歴、VERSION、SUBDIRを維持し、**Run FrontISTR** で新しい空の出力先を指定します。再開データをコピーし、続きの計算を実行します。**Results** には今回新しく出力したフレームが読み込まれます。

**同じフォルダーでの再開** では、INOUTの再開ファイルは次の保存で更新されます。別々のファイルを使う場合はDAT欄に `restart-in,IN,old;restart-out,OUT,new` と入力し、入力側に対応するファイルをあらかじめ配置します。出力だけのOUT指定では再開できません。

| CNTの指定 | 動作 |
|---|---|
| `!RESTART,FREQUENCY=1024` | 1024増分ごとに保存 |
| `!RESTART,FREQUENCY=-1024,VERSION=6` | 保存状態を読み込んで再開し、以降も1024増分ごとに保存 |
| `FREQUENCY=0` または省略 | 再開も定期保存もしない |

[FrontISTR CNT !RESTART](https://source-docs.frontistr.com/keyword_reference/cnt/restart.html) の指定は非定常熱伝導、非線形静解析、時刻歴動解析で編集できます。再開データは同じFrontISTRビルドと分割条件で使用してください。バイナリから材料や境界条件の一致は確認できません。

#### 非線形静解析の再開

**増分の途中で停止した場合** は、最後に保存した増分を含む解析ステップの条件を保って再開します。例えば全10増分で保存間隔を `5` にし、第6増分で止めた場合、再開時に `-5` を指定すると第6増分から計算し直します。

**ステップの終わりで計算を分ける場合** は、前半で完了した `!STEP` を繰り返さないようにします。前半の実行後、残りのステップを記述したプロジェクトを **Open Project** で開き、**Resume folder** に前半の実行先を指定します。前半と同じメッシュ、材料、接触ペア、グループ定義を使用してください。bevyistrは完了したステップを自動で削除しません。

FrontISTR の `tests/feature/analysis` にある次の入力で、Direct と MPI 2ランクを確認しています。DAT は `restart-out,INOUT,state`、保存・再開の両方で VERSION は `7` を指定します。

| 公式入力 | 保存 → 再開 | 確認する状態 |
|---|---|---|
| `static/exI/I361` | 5 → -5 | 非線形静解析で Stop 後に同じステップを継続 |
| `static/reduced_integration/ri_solid` | 2 → -2 | 弾塑性材料と完全積分・低減積分の混在 |
| `interaction/contact_restart_fric/contact_restart_fric` | 1 → -1 | 摩擦接触の第2ステップ |

下の2例は `_half.cnt` と `_restart.cnt` を使います。低減積分では積分則を記録できる VERSION 7 以降が必要です。`!SECTION` の SECNUM はメッシュのセクション順を参照するため、FORM361/362 指定時は単一メッシュで順序を維持してください。再開前にファイルの形式と各ランクのステップ・増分を確認し、VERSION 7 では時刻と記録されたバージョンも照合します。

#### 非定常熱伝導の再開

**動作確認例** は `hecmw/tests/fixtures/mpi_temperature/heat` を使った非定常熱伝導です。時間増分を `0.0001220703125`、終了時刻を `1`、RES出力間隔を `1024` にします。Directでは `state.0`（SUBDIR OFF）、MPI 2ランクで `SUBDIR,ON,LIMIT=1` なら `restart-out/TRUNK0/state.0` と `restart-out/TRUNK1/state.1` が必要です。第1024増分からの再開では第2048～8192増分の7フレームを確認します。

### 16_heat_block の定常熱伝導解析

1. **Open Project** で例題16の `hecmw_ctrl.dat` を開き、**Solve → STEADY HEAT** を確認します。
2. **Group no.** に番号を入力し、Enterで対象を切り替えます。表示された節点群名を確認し、**Fixed temperature** で温度を変更します。元の `FTMPC` は100、`FTMPS1` ～ `FTMPS4` は20です。
3. **Property no.** で密度（1）、比熱（2）、熱伝導率（3）を選び、**Point no.** で表の行を指定します。**Temperature** は表の温度、**Property value** はその温度での物性値です。各欄はEnterで確定します。温度は昇順、物性値は正の値を入力してください。
4. **Direct → Run FrontISTR** で別の出力先を選びます。再出力したMSHには3つの温度依存表、CNTには `!HEAT` と `!FIXTEMP` が保存されます。解析後は **Results** で節点温度を確認できます。

単一メッシュで、節点IDまたは節点群を指定した複数の `!FIXTEMP` に対応します。定常解析では固定温度または正の熱伝達係数・放射係数のいずれかによる温度の基準が必要です。温度別の物性表は `ITEM=1,2,3` の順に各 `SUBITEM=1` で記述します。既存の行を編集できます。

### 固定温度の時間変化

**Open Project** で `hecmw/tests/fixtures/heat_fixtemp/hecmw_ctrl.dat` を開き、**Solve** で設定します。この例では同じメッシュに3種類の温度条件を設定しています。

| Group no. | ID, temp., AMP | 温度の決まり方 |
|---|---|---|
| 1 | `LOWER, 60, RAMP` | 節点群LOWERの基準温度60にMSHの相対振幅を掛けます。 |
| 2 | `5, 40, COOL` | 節点5にはCNTの絶対振幅表の温度をそのまま使用します。 |
| 3 | `6, 40` | 節点6の温度を40に保ちます。 |

**Group no.** は固定温度の行番号です。**ID, temp., AMP** に節点IDまたは節点群名、基準温度、必要に応じて振幅表名を入力し、**Enter** で確定します。3列目を省くとその行の振幅指定を外せます。温度だけを変更する場合は **Fixed temperature** を使用します。末尾の次の番号で行を追加し、既存の行を `-` に置き換えて削除します。同じ対象名や節点IDの重複は避けてください。

振幅付きの固定温度を選択すると、参照先の振幅表が開きます。**Table no.** で別の振幅表を選ぶこともできます。表示される表名、保存先（MSH／CNT）、相対・絶対の区別を確認します。表が1つの場合は選択不要です。**Point no.** で点を選び、**Value** と **Time** を編集します。時刻は昇順にしてください。同じ表を参照する全条件に変更が適用されます。

新しい振幅表は **New AMP (CSV)** に `表名, RELATIVE または ABSOLUTE, 値1, 時刻1, 値2, 時刻2, ...` の順に入力します。作成した表はCNTに保存されます。時刻表（`!TIME_POINTS`）と振幅表（`!AMPLITUDE`）は別の設定です。

#### 温度履歴を比較する手順

1. 未編集のまま **Run FrontISTR** を実行します。時刻0の温度は `!INITIAL_CONDITION` で指定しています。時刻0.2と0.4で節点1の温度は60と45、節点5は30と20、節点6はどちらも40です。
2. **Group no.** 1の基準温度を80に変更します。`RAMP` の2点目を値0.875、時刻0.25に、`COOL` の2点目を値24に変更します。
3. **New AMP (CSV)** で `BOOST, RELATIVE, 1, 0, 1.25, 0.4` を追加し、**Group no.** 3に `6, 40, BOOST` を設定します。
4. 再実行すると時刻0.4の節点1、5、6の温度はそれぞれ60、24、50になります。

### 非定常熱伝導と熱流束

1. 熱物性を持つプロジェクトを開き、**Solve → Heat conduction** で **Heat dt** に正の時間増分、**Duration** に増分以上の解析時間を入力します。各欄は **Enter** で確定します。定常に戻すときは増分を0にし、Durationを空欄にします。
2. **Beta** は0から1までの任意指定です。空欄ではFrontISTRの既定値を使います。
3. **Flux no.** で編集する行を選びます。行番号は1から始まり、末尾の次の番号で新規追加できます。**Type, target, value** に下表の形式で入力します。対象はIDまたはグループ名です。行全体を `-` に置き換えて確定するとその行を削除します。**Esc** は入力の取り消しです。
4. **Run FrontISTR** で解析します。連番の温度結果を確認するには **SAVE RESULTS** のRESを有効にし、出力間隔を指定します。

| 操作 | GUI入力例 | CNTへの出力 |
|---|---|---|
| 節点への集中熱流束 | `N, SOURCE, 1000` | `!CFLUX` の `SOURCE, 1000` |
| 要素の内部発熱 | `BF, INNER, 50` | `!DFLUX` の `INNER, BF, 50` |
| 要素面への熱流束 | `S1, 6646, -10` | `!DFLUX` の `6646, S1, -10` |
| 面グループへの熱流束 | `SF, TOP, 100, HT` | `!SFLUX, AMP=HT` の `TOP, 100` |

表のグループ名は例です。対象メッシュに存在する名前を指定してください。面番号はFrontISTRの要素ローカル面番号（S0～S6）で、使える番号は要素形式に従います。振幅表を使う場合は4列目に既存の表名を加えます。たとえば `N, SOURCE, 1000, AMP1` は `!CFLUX, AMP=AMP1` を出力します。

#### 面グループに熱流束を指定する

`SF` の対象にはMSHの `!SGROUP` 名を指定します。所属する各面には同じ単位面積当たりの熱流束が作用します。要素IDや節点・要素グループ名は使えません。振幅を使わない場合は `SF, BOTTOM, -20` のように3列で入力します。

1. `hecmw/tests/fixtures/heat_sflux/hecmw_ctrl.dat` を **Open Project** で開きます。上面の熱流束だけが振幅表 `HT` に従って変化します。
2. **Run FrontISTR** で解析し、時刻0.4の節点1（下面）と節点5（上面）の温度を確認します。
3. **Flux no.** の1行目を `SF, TOP, 150, HT`、2行目を `SF, BOTTOM, -30` に変更し、それぞれ **Enter** で確定して再実行します。

| 時刻0.4 | 節点1 | 節点5 |
|---|---:|---:|
| 変更前 | 30.587596 | 43.112404 |
| 変更後 | 30.361628 | 45.188372 |

### 複数の熱伝導区間と出力時刻

**Open Project** で `hecmw/tests/fixtures/heat_intervals/hecmw_ctrl.dat` を開くと、2区間の非定常熱伝導を試せます。1枚の `!HEAT` に区間ごとに1行を記述します。各行の **Duration** はその区間の長さです。例では0.5ずつ2区間を解き、累積時刻1で終了します。**Beta** と時刻表の参照は全区間に共通です。

1. **Solve → Heat row no.** で区間を選びます。**Heat dt** と **Duration** は選択した行だけに反映されます。追加するには末尾の次の番号を選び、**Interval (CSV)** に1行分を入力して **Enter** で確定します。
2. **Interval (CSV)** の列は時間増分、区間の長さ、最小時間増分、温度変化の上限、最大反復回数、収束許容値の順です。`0.25,0.5,0.001,100,,1e-6` は最大反復回数を省略します。行を削除する場合は `-` を入力します。最後の1行は残します。
3. **Time table no.** で時刻表を選び、**Time points (CSV)** に下表の形式で入力します。追加は末尾の次の番号を指定します。複数の表を保存できます。
4. **Use table** に使用する表名を入力します。使用中の表を改名すると参照名も更新されます。削除する場合は **Use table** を `-` で解除し、対象の **Time points (CSV)** に `-` を入力します。

| 指定方法 | Time points (CSV) の入力例 |
|---|---|
| 時刻を昇順で列挙 | `CHECK, TOTAL, LIST, 0.125, 0.375, 0.625, 0.875` |
| 開始・終了・間隔で生成 | `GRID, TOTAL, GENERATE, 0.25, 1, 0.25` |

時刻表の第2列には `STEP` または `TOTAL` を指定します。空欄の場合は `TIME` を省略します。CNTには `!TIME_POINTS,NAME=CHECK,TIME=TOTAL` のように定義し、`!HEAT,TIMEPOINTS=CHECK` から参照します。読込時は `!TIMEPOINTS` も受け付けます。`LIST` は画面用の表記で、CNTでは1行に1時刻を出力します。

FrontISTR 6.0の熱伝導では、最小時間増分が正の区間で指定時刻に合わせて時間刻みを調整します。温度変化の上限も適切に設定してください。bevyistrは両方の入力値を保持します。区間末尾や通常の結果出力間隔でも出力されるため、時刻表の件数と結果数は異なる場合があります。

例を **Run FrontISTR** で実行すると初期状態を含む7フレームになります。2行目を `0.125,0.5,0.001,100,30` に変更し、時刻表を上表の `GRID` に置き換えると、結果番号は `0, 1, 2, 4, 5`、時刻は `0, 0.25, 0.5, 0.75, 1` になります。

### 初期温度と熱伝達境界条件

**Open Project** から `hecmw/tests/fixtures/heat_film/hecmw_ctrl.dat` を開くと、六面体の上下で初期温度と熱伝達条件が異なる例を試せます。**Solve** で次の欄を編集し、**Enter** で確定します。

| 操作 | 行の選択 | 入力例 | 意味 |
|---|---|---|---|
| 初期温度 | Initial temp. no. | `LOWER, 30` | 解析開始時の節点群LOWERの温度 |
| 要素面の熱伝達（`!FILM`） | Film / rad. no. | `F1, BLOCK1, 5, 120, HT` | 要素群BLOCK1の面F1、熱伝達係数5、周囲温度120、係数用振幅HT |
| 面グループの熱伝達（`!SFILM`） | Film / rad. no. | `SF, TOP, 2, 10, , AIR` | 面群TOP、熱伝達係数2、周囲温度10、温度用振幅AIR |
| 要素面の放射（`!RADIATE`） | Film / rad. no. | `R1, BLOCK1, 4e-8, 120, HT` | 要素群BLOCK1の面R1、放射係数4e-8、周囲温度120、係数用振幅HT |
| 面グループの放射（`!SRADIATE`） | Film / rad. no. | `SR, TOP, 2e-8, 10, , AIR` | 面群TOP、放射係数2e-8、周囲温度10、温度用振幅AIR |

初期温度は `!INITIAL_CONDITION, TYPE=TEMPERATURE` の1カードに節点グループごとに記述します。解析中に温度を固定する場合は `!FIXTEMP` を使います。初期温度の対象には節点グループ名を指定します。複数のグループが同じ節点を含む場合は、指定順を保持します。

放射の確認には `hecmw/tests/fixtures/heat_radiation/hecmw_ctrl.dat` を開きます。放射係数は解析の単位系に合わせた値をそのまま入力します。bevyistrは放射率からの換算を行いません。MSHの `!ZERO` は絶対零度の指定です。例では -273.16 を使用しています。明示した 0 と省略を区別し、省略時はFrontISTRの既定値を使います。

**Film / rad. no.** は対流と放射で共通です。要素面はF0～F6またはR0～R6のうち要素形式に対応する面番号と、要素IDまたは要素グループ名で指定します。SFとSRはMSHの `!SGROUP` 名を指定します。第5列は係数用の `AMP1`、第6列は周囲温度用の `AMP2` です。振幅表が不要なら両列を省略し、AMP2だけを指定する場合は第5列を空けます。

末尾の次の番号を選ぶと行を追加できます。削除は対象行を選んで入力欄を `-` に置き換え、**Enter** で確定します。**Direct → Run FrontISTR** の出力先には別フォルダを指定します。**Results** で初期フレームと時刻0.4までの計5フレームを比較できます。

### 17_freq_beam の周波数応答解析

1. **Open Project** で **hecmw_ctrl_freq.dat** を開きます。隣の **hecmw_ctrl_eigen.dat**、共通の **beam.msh**、**beam_eigen.cnt** と **beam_freq.cnt** が必要です。スクリプトで事前に固有値を計算する必要はありません。固有値側の制御ファイルだけを開くと、通常の固有値解析になります。
2. **Solve** で **Frequency response** を確認します。固有値解析で10モードを求め、応答計算では1～5次を使用します。周波数範囲は14,000～16,000 Hz、20分割です。**History (Hz)** は時刻歴を計算する周波数（15,000 Hz）です。
3. **Load no.** を入力しEnterで確定します。対象の節点群、自由度、実部または虚部を確認して **Amplitude** を変更できます。例題の2つの荷重はともに虚部です。
4. **Direct → Run FrontISTR** で元の例題と異なる出力先を選びます。固有値解析で生成したモードと **eigen_0.log** が揃うと周波数応答解析に進みます。出力先の **hecmw_ctrl.dat** は周波数側を指します。再度プロジェクトとして開くこともできます。
5. **Results** に14,100～16,000 Hzの20フレームを読み込みます。変位などの実部と虚部はそれぞれの成分を選択します。時刻歴10件は **beam_dyna.res.0.1** から、固有モード10件は **eig_beam.res.0.1** から別途開けます。

例題17形式の単一メッシュ、共通の拘束・線形ソルバー・出力条件、線形弾性材料、ASCII形式のRESに対応します。周波数側は !DYNAMIC（11, 2）、!EIGENREAD、名前付き節点群への !FLOAD（LOAD CASE=1 または 2）を使用します。任意のスクリプトの実行やMPIでの2段階解析には対応していません。

### 18_cavity_flow をMPIで書き出し・実行する

**Solve → TIME INTEGRATION** で **Fallback substeps**、**Increment (t_delta)**、**Newmark gamma**、**Newmark beta** を確認します。例題の値は順に `10000`、`10`、`0.5`、`0.25` です。`!STEP` の DTIME は `10`、ETIME は `100000`、BOUNDARY はグループ1と2です。

1. **Model → Open Project** で `18_cavity_flow/hecmw_ctrl.dat` を開きます。
2. **Solve → FrontISTR Execution → MPI** を選びます。例題から読み込んだ **8 ranks** と **KMETIS** を確認します。
3. **Export** では `.msh`、`.cnt`、`hecmw_ctrl.dat`、`hecmw_part_ctrl.dat` を出力します。**Run FrontISTR** を選ぶと入力の出力に続けて領域分割とMPI実行を開始します。例題とは別の出力フォルダを選んでください。
4. 正常終了後、Resultsで **VELOCITY** または **PRESSURE** を選びます。

対象は単一の流体メッシュ（要素 `3414`）、非圧縮ニュートン流体、陰解法Newmarkと固定増分の `!STEP` 1件、速度の `!BOUNDARY` 指定です。`!STEP` の `DTIME` と `!DYNAMIC` の `t_delta`、および `ETIME` と開始・終了時刻の差は一致させます。構造と流体の混在、接触・MPC、集中・分布荷重は再出力制限の対象です。 [FrontISTRの並列実行手順](https://source-docs.frontistr.com/execution_guide/procedure/02_parallel.html)

自動検証では実例題を別フォルダにMPI用に書き出し、4ファイルを再読込して確認しています。実際にFrontISTRを呼ぶテストは、対応するMPIランチャーと `hecmw_part1` が動く端末で実行できます。

```powershell
$env:BEVYISTR_TUTORIAL_DIR = 'D:/Work/FrontISTR/tutorial'
cargo test -p bevyistr-ui --lib --locked installed_frontistr_cavity_flow_mpi -- --ignored --nocapture
```

### 入力エラーを修正する

**Export** や **Run FrontISTR** が入力検証で止まると、**Solve** の **INPUT VALIDATION ERRORS** に対象と理由が表示されます。該当する設定へのボタンがある場合は **Open Materials**、**Open Constraints**、**Open Loads**、**Open Contact** から修正します。モデルや設定を変更すると前回のエラー表示が消えるため、修正後に再度書き出しまたは実行して確認します。

### 元の解析条件で実行する（Run Original Project）

FrontISTRの例題などで **Input re-export blocked** が出た場合も、元のファイルを使って解析できます。信頼できるプロジェクトで使用してください。

1. **Model → Open Project** から `hecmw_ctrl.dat` を開きます。MSHだけを開いた場合や、別の部品を追加した場合は、元のプロジェクトを開き直してください。
2. **Solve → Run Original Project...** を押し、確認画面で元ファイルの場所と Direct／MPI の指定を確認します。**画面で編集した材料・荷重・ソルバー・出力設定は反映されません**。実行ファイルやOpenMPのスレッド数は画面の指定を使います。
3. 保存先の親フォルダを選びます。毎回新しい `bevyistr-original-…` フォルダに制御ファイル、MSH、CNTをそのままコピーして実行します。過去の解析結果はコピーしません。通常の **Export** と **Run FrontISTR** の出力先は変わりません。
4. 解析中は **Stop** で中止できます。完了後、元の設定で出力されたテキストRESを自動で読み込みます。実行先は **Full log** のパスで確認できます。

`fstrMSH` が `HECMW-ENTIRE` ならDirect、`HECMW-DIST` なら元の `part_in`、`part_out`、`hecmw_part_ctrl.dat` を使い、指定された領域数で分割してMPI実行します。例題04にはML、14にはMUMPSに対応したFrontISTRが必要です。利用できない解法を自動で置き換えることはありません。

例題12のように固定刻みを多数繰り返す陽解法では、FrontISTRのバージョンによっては最終結果の出力直後に `Number of substeps reached max number` で停止します。時刻の丸め誤差に対する修正（FrontISTR `e8d18b99`）を含む実行ファイルで再確認してください。異常終了時の結果は自動で読み込みません。

例題20のように制御ファイルが複数ある場合は、実行する `hecmw_ctrl_761.dat` などを **Open Project** で選びます。コピー先では選んだファイルを `hecmw_ctrl.dat` として使います。

単一の解析で、プロジェクト内の相対パスを使う構成が対象です。外部ファイルを読み込む `INPUT=`、再開始、例題17のような先行解析を伴う実行には対応していません。スクリプトは実行しません。読み込み後に入力ファイルのサイズや更新日時が変わった場合は再度 **Open Project** で開いてください。

### 読み込んだ設定に未対応項目がある場合

読み込んだCNT・MSH・DATで、保持できない設定や解決できない参照を検出すると、画面上部に **Input re-export blocked** と表示します。件数は再出力を止めた入力上の指摘数です。
Solveの最下部には元ファイル名・行番号・
キーワードと理由を表示し、Export／Run FrontISTRを停止します。
次の表はbevyistrが再出力できる範囲です。FrontISTRで使える構文とパラメータは、公式サイトの「キーワード → 解析制御データ (cnt)」で確認できます。 [FrontISTR公式ドキュメント](https://source-docs.frontistr.com/index.html)

| 項目 | 再出力できる代表例 | Export／Runが止まる代表例 |
| --- | --- | --- |
| 面グループ圧力 | [`!DLOAD` の `S`](../boundary-loads.md#面グループの圧力) は `!SGROUP` を参照します。圧力と `GRPID` を保持します。 | 参照先が不明、同名の面グループが複数ある、対象面が変わった場合 |
| 拘束・荷重の`GRPID` | 基本の静解析・固有値では`GRPID=1`。省略時は1。非線形静解析および対応する動解析の明示的な`!STEP`では、複数の`GRPID`と`BOUNDARY`／`LOAD`参照を保持します。 | 未定義グループの参照、明示的な`!STEP`がない場合のグループ1以外の指定 |
| `!SOLVER` | 上記の解法・前処理、標準の2データ行、ML AMG・SA-AMG・DIRECTmf の数値オプション、対応するヘッダー設定を保持します。 | 未対応の解法・前処理や、対応範囲を超えるデータ行・列 |
| 解析方式と`!STEP` | 静解析（単一メッシュの `!REFTEMP`・`!TEMPERATURE` 直接指定と `READRESULT` のSTEP／TIME参照 を含む）、非線形静解析の複数ステップ（固定増分、STATIC／VISCO、各ステップの時間とグループ参照を保持）、[固有値の4設定](eigen.md)、上記の構造・流体の時刻歴解析、定常・非定常熱伝導（複数区間・時刻表・初期温度・振幅付き固定温度・`!CFLUX`・`!DFLUX`・`!SFLUX`・`!FILM`・`!SFILM`・`!RADIATE`・`!SRADIATE`）、例題17の周波数応答 | 動解析の複数ステップ、構造解析の自動増分、時間行がない `TYPE=VISCO` |
| 材料 | 等方弾性・密度・静解析の一定等方線膨張係数。[Mooney-Rivlin・Arruda-Boyce・Neo-Hookean](../materials.md#超弾性材料)、[非圧縮ニュートン流体の一定粘度・密度](../materials.md#非圧縮ニュートン流体)、[Drucker-Pragerの二直線硬化](../materials.md#drucker-pragerの弾塑性)、[粘弾性とNortonクリープ](../materials.md#粘弾性とクリープ)と[von Misesの二直線・多直線硬化](../materials.md#von-misesの弾塑性)の読込・編集・再出力。 | 温度依存テーブル、異方弾性、その他の弾塑性・超弾性モデル |
| 接触 | `NODE-SURF`／`SURF-SURF`、`ALAGRANGE`（`AUGITER`を含む）／`SLAGRANGE`、`SSLID`／`FSLID`／`TIED`。固定増分の非線形静解析ではステップごとの接触グループ参照を保持します。動的接触は例題14の範囲に対応します。すべり接触では摩擦係数と第2行の摩擦ペナルティを保持します。 | 複数のSlave/Master行を持つ1枚の `!CONTACT PAIR`、`SLAGRANGE`での`AUGITER`、`NPENALTY`／`TPENALTY`、`!CONTACT_PARAM` |
| 保存間隔・出力項目 | 基本の`!WRITE`。`!OUTPUT_RES`／`!OUTPUT_VIS`のGROUP／ACTIONなどの拡張カードを保持し、複数部品の統合出力では一意の節点グループ参照を出力名に変換します。 | `!WRITE`の追加オプション、欠落・重複する名前付き出力GROUPの参照 |

FrontISTRの仕様を確認する際は、設定項目ごとのページを参照してください。 [拘束 `!BOUNDARY`](https://source-docs.frontistr.com/keyword_reference/cnt/boundary.html) · [集中荷重 `!CLOAD`](https://source-docs.frontistr.com/keyword_reference/cnt/cload.html) · [分布荷重 `!DLOAD`](https://source-docs.frontistr.com/keyword_reference/cnt/dload.html) · [線形ソルバー `!SOLVER`](https://source-docs.frontistr.com/keyword_reference/cnt/solver.html) · [ステップ `!STEP`](https://source-docs.frontistr.com/keyword_reference/cnt/step.html) · [固有値 `!EIGEN`](https://source-docs.frontistr.com/keyword_reference/cnt/eigen.html) · [弾性 `!ELASTIC`](https://source-docs.frontistr.com/keyword_reference/cnt/elastic.html) · [接触 `!CONTACT`](https://source-docs.frontistr.com/keyword_reference/cnt/contact.html)

`GRPID`を省略したときの既定値1は、FrontISTRソースの`fstr_setup.f90`にある`fstr_setup_BOUNDARY`、`fstr_setup_CLOAD`、`fstr_setup_DLOAD`の初期値で確認しています。

- Solverの選択欄は読み取れた部分のみであり、元入力全体を再現しているわけではありません。
  ドロップダウンの変更や別CNTの追加読込だけでは警告は解除されません。
- 元入力ファイルは変更しません。モデルの確認や **Open Results** での既存結果表示は可能です。
  元のプロジェクトを安全に複製できる場合は **Run Original Project** で原本の条件を実行できます。複製できない場合は原本を維持して外部で実行してください。
- 新しいモデルをOpen Model／Open Projectで開き直すと、そのモデルの設定として再評価します。
  警告を消す目的で原本から必要な設定を削除しないでください。

時刻歴解析のExport／Runには、解析種別に対応したメッシュ・材料・断面・時間積分・境界条件が必要です。
互換性検査は、対応する入力設定と参照を保持できるかを確認します。解析モデルの妥当性は別途確認してください。

`hecmw_ctrl.dat` の `REFINE=0` は細分化なしの既定値として扱います。単独可視化用の `mesh` と `result` は、計算用の全体メッシュと `fstrRES` と同じファイルを指す場合、書き出し先でも対応するファイルを参照します。`fstrDYNA`、`result-in`、`fstrTEMP` は再出力制限の対象です。 [結果ファイルの指定](https://source-docs.frontistr.com/en/keyword_reference/dat/result.html)

Open Projectで読み込んだ `fstrRES` と `vis_out` の出力ファイル名と相対フォルダを、ExportとRun FrontISTRで保持します。たとえば `results/hinge.res` は、選択した出力フォルダを基準に使われます。`!SUBDIR,ON` を使用する場合は、そのファイル名と相対フォルダがFrontISTRのステップ・ランク別のフォルダ配置に組み込まれます。テキスト結果の自動読込も `fstrRES` の指定に従います。絶対パスや `..` を含む出力指定は、Solveに再出力制限として表示されます。 [FrontISTRの結果ファイル指定](https://source-docs.frontistr.com/en/keyword_reference/dat/result.html) · [サブディレクトリ設定](https://source-docs.frontistr.com/en/keyword_reference/dat/subdir.html)

公式の`!OUTPUT_RES`と`!OUTPUT_VIS`は、物理量ごとのON／OFFを定義します。GROUP／ACTIONを含むカードや未知の項目を保持するのはbevyistrの再出力動作です。利用するFrontISTRの版で有効な指定は、その版の仕様を確認してください。 [RES出力の開始 `!WRITE, RESULT`](https://source-docs.frontistr.com/keyword_reference/cnt/write_result.html) · [RESの物理量 `!OUTPUT_RES`](https://source-docs.frontistr.com/keyword_reference/cnt/output_res.html) · [可視化の物理量 `!OUTPUT_VIS`](https://source-docs.frontistr.com/keyword_reference/cnt/output_vis.html)

`19_conrod`の`PRECOND=3`と、PSRの全外表面1面の可視化ブロックを保持します。`VTK`、`BIN_VTK`、`COMPLETE_MICROAVS`では、読み込んだ出力形式のまま再出力します。`BIN_VTK`を指定した例題では、生成されたPVTUをResultsから直接開けます。名前付き表面グループ、複数面、等値面、その他の出力形式を含む入力には再出力制限が適用されます。
保存済み結果は、対応形式であればResultsのコンター・変形・プローブで確認できます。

### 実行手順

1. 使用する`fistr1`と必要な実行環境を確認します。
2. 起動方式を確認し、MPIの場合は分割数とOpenMPスレッド数を確認します。
3. **Run FrontISTR**を押します。最初の実行では出力フォルダを選びます。
4. 事前検査と入力ファイル出力後、実行ログをSolve内で確認します。

**Open Project** で全体制御ファイルを開くと、解析用の `!MESH, NAME=fstrMSH` に合わせて起動方式が切り替わります。

| 解析用メッシュ | 起動方式 | 例 |
| --- | --- | --- |
| `TYPE=HECMW-ENTIRE` | Direct | 01、19 |
| `TYPE=HECMW-DIST` | MPI。分割制御ファイルの `DOMAIN` がランク数 | 02 は4ランク、18 は8ランク |

`part_in` と `part_out` は領域分割用です。たとえば19では `part_out` が DIST でも `fstrMSH` が ENTIRE のため Direct になります。読み込み後に手動で起動方式を変更できます。分割制御ファイルが必要なプロジェクトでは、同じフォルダに `hecmw_part_ctrl.dat` を用意します。

MPIでは`hecmw_part_ctrl.dat`を生成して`hecmw_part1`で領域分割し、`mpiexec -n N fistr1 -t T`で実行します。Nは領域分割数、TはOpenMPスレッド数で、独立した設定です。

**Solve → FRONTISTR EXECUTION → MPI** に実行ファイルの選択欄が表示されます。
**Choose hecmw_part1...** と **Choose mpiexec / mpirun...** で指定し、**Auto** で自動検索に戻せます。
分割ツールは`fistr1`と同じフォルダを先に調べ、その後PATHを検索します。ランチャーの **Auto** は、実行ファイルに含まれるライブラリ名や製品名などから `fistr1` と同じ MPI 実装の候補を探します。判別できない場合は、ビルドに使用した MPI のランチャーを明示します。明示したランチャーが別の MPI 実装だと判明した場合は、領域分割の前に停止します。

- Windows の MS-MPI 版では Microsoft MPI の `mpiexec.exe` を使用します。標準的な場所は `C:\Program Files\Microsoft MPI\Bin\mpiexec.exe` です。
- Intel MPI 版では `I_MPI_ROOT` 配下の `bin` や PATH を調べます。
- Linux の [Open MPI](https://docs.open-mpi.org/en/main/man-openmpi/man1/mpirun.1.html) では `mpiexec` と `mpirun` の両方を探します。複数の MPI がある環境では `mpiexec.openmpi` や `mpirun.openmpi` も候補になります。

実際の起動時に **Runtime** とログで判定された実装を確認できます。ログの `Solving` 行には起動コマンドも記録されます。

**Partition method** で **PMETIS**、**KMETIS**、**RCB** を選びます。新規プロジェクトの既定値は`NODE-BASED / PMETIS`です。既存プロジェクトでは、読み込んだ分割タイプ・方式・`DEPTH`・`UCD`・`CONTACT`・`CONTACT_OWNER`を引き継ぎます。例えば `18_cavity_flow` は8ランクの **KMETIS** です。

**MPI ranks** が `DOMAIN` になります。PMETISとKMETISにはMETISが有効な `hecmw_part1` が必要です。RCBのランク数は1、2、4、8などの2の累乗です。例えば8ランクでは3個の軸を指定します。番号付きの軸ボタンを押すと **X → Y → Z** の順で切り替わり、選んだ順に `hecmw_part_ctrl.dat` の2行目に書き出します。初めて設定する軸は X、Y、Z の順に割り当てます。 [FrontISTRの領域分割](https://source-docs.frontistr.com/functions_reference/10_partition.html#分割手法)
出力先フォルダに、分割と実行に必要な制御ファイルを生成します。

FrontISTRでは、`hecmw_ctrl.dat`の`part_in`／`part_out`で分割対象と出力先を指定し、`hecmw_part_ctrl.dat`の`!PARTITION`で分割数や手法を指定します。 [全体制御データと並列処理手順](https://source-docs.frontistr.com/execution_guide/procedure/02_parallel.html) · [領域分割 `!PARTITION`](https://source-docs.frontistr.com/keyword_reference/part/partition.html) · [4領域に分割するヒンジ例題](https://source-docs.frontistr.com/examples/tutorial_02.html)

実行ファイルなどのアプリ設定はTOMLに保持します。Windows／Linuxで実行ファイルとMPIランタイムをそれぞれの環境に合わせてください。設定例はリポジトリの`bevyistr.example.toml`を参照してください。

### Windowsで起動元の環境を使う

Windowsでは、Intel MPI 版の `fistr1` と判定し、`I_MPI_ROOT` が未設定で oneAPI が見つかった場合に `setvars.bat` で初期化します。MS-MPI 版では起動元の環境を引き継ぎます。

普段の端末で `fistr1` と `hecmw_part1` が動く場合や、Windows TerminalのoneAPIプロファイルを使う場合は、その端末から環境の引き継ぎを明示できます。起動中のbevyistrを閉じ、同じPowerShellで実行します。

```powershell
$env:FRONTISTR_RUNTIME = 'inherit'
bevyistr
```

MSI版では `& (Join-Path $env:LOCALAPPDATA 'Programs/bevyistr/bevyistr.exe')` で起動します。v0.5.0のZIP版では、展開先で `./bevyistr.exe` を実行します。MPIを使う場合は **Choose mpiexec / mpirun...** で、FrontISTRのビルドに対応するランチャーを選びます。**Runtime** に `inherited` と表示される場合、起動元の環境が使われます。

`setvars.bat` が「入力行が長すぎます」で止まる場合にも、実行環境を用意した端末から上記の方法で起動できます。

Windowsエラー623が出る場合は、同じ端末で `fistr1.exe -v` を実行して切り分けます。ここでも623になる場合は、Windowsのローダーが解析入力を読む前に起動を停止しています。配布版の実行ファイルにベース再配置情報がなく、こちらの検証環境で失敗する例を確認しました。再配置情報を含むビルドを用意し、**Choose fistr1 executable...** で指定すると、検証用のOpenMP版を **Direct** で実行できます。 [Microsoftのエラー定義](https://learn.microsoft.com/en-us/windows/win32/debug/system-error-codes--500-999-)

### 解析の終了と結果の確認

停止する場合は Solve の **Stop** を使います。通常の解析では終了コードと FrontISTR の完了メッセージを確認します。終了コードが0でも、致命的なエラーや、ログに出たプロセス数と要求数の不一致を検出すると **Failed** になります。

RES を要求した場合は、今回新たに出力または更新されたステップごとに全ランクの空でないファイルを確認します。出力がない場合やランクが欠ける場合は過去の結果を開きません。RES を無効にした場合と行列出力のみで終了する場合は、RES を要求しません。バイナリ RES はファイルの有無とサイズを確認し、自動読込を省略します。

結果の読み込みが失敗した場合は **Result read failed** と表示し、前の表示を保持します。解析が完了しても、収束状況とモデルの妥当性はログや解析結果から別途確認してください。

成功した実行の結果はResultsへ引き継ぎます。既存結果を手動で開く操作と、その実行のMPI所有情報を使う自動引き継ぎは異なります。[結果形式の対応範囲](../results/limitations.md)も確認してください。
