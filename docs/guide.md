# mikandock 1.2.0

Stream Dock N3 のキーやノブにショートカット、Lua、アプリ起動、プラグイン操作を割り当てる Windows 向けアプリです。GUI は `mikandock.exe`、CLI は `mikandock-cli.exe` です。

## プラグイン

Windows x64 配布版はフォルダーごと展開します。左側の「プラグイン」から追加、有効化、無効化と設定ができます。操作は「割り当て」でキーやノブを選び、「プラグイン」からプラグインごとに展開して選びます。「ノブ全体に設定」は押下と左右回転の3枠を置き換えます。

- Discord は OpenActionPlugins の Discord プラグインを同梱します。「プラグイン」→「Discord」→「設定を開く」で本体未接続でも開発者アプリを設定できます。Client ID と Client Secret を設定すると Discord が認可を要求します。音声権限は Discord の承認またはテスター資格が必要です。Client Secret とアクセストークンを含む共通設定は Windows DPAPI のユーザー保護で保存します。設定画面を使い終えたら mikandock の「設定を閉じる」を押してください。Discord の音声 RPC は接続終了時にミュート状態が戻る場合があります。認可時は要求される権限を確認してください。
- komorebi はプラグインから PATH 上の komorebic.exe を呼び出します。ワークスペースやモニター番号は0始まりで、操作別に設定します。ノブ全体にはワークスペース、フォーカス、スタックの巡回と押下操作を設定できます。

両プラグインの Lua 操作は [LUA.md](../LUA.md) を参照してください。旧 Spotify および旧 Discord の操作は削除されました。旧プロファイルの該当する割り当ては別の操作に変更してください。

### 連携方式の選定


Discord の [OAuthスコープ](https://docs.discord.com/developers/topics/oauth2) では RPC の音声設定読み書きに承認が必要です。使用者の認可に加えてアプリ側の利用資格が必要です。OpenAction Discord 0.5.2 は GPL-3.0 で、ソースとライセンスを同梱しています。認証情報は %APPDATA%\mikandock\plugin-settings\me.amankhanna.oadiscord\global.dpapi に保存し、Windows の同じユーザーで復号できます。共有・移動先の別アカウントでは使えません。

外部プラグインは「プラグインを追加」から .sdPlugin 内の manifest.json または通常の ZIP 形式の .streamDeckPlugin を選択します。フォルダー内のファイルをコピーします。追加時は無効です。作者と内容を確認して「信頼して有効化」を選択してください。外部プログラムはユーザー権限で実行され、サンドボックスによる隔離はありません。保存した操作があるプロファイルで実行され、自動接続時にも起動します。

~~~powershell
.\mikandock-cli.exe plugin list
.\mikandock-cli.exe plugin bind "key 2" me.amankhanna.oadiscord.togglemute
.\mikandock-cli.exe plugin install C:\Plugins\example.sdPlugin
.\mikandock-cli.exe plugin enable org.example.plugin
.\mikandock-cli.exe plugin disable org.example.plugin
~~~

CLI の変更は実行中のセッションを停止し、設定を再読込して反映します。追加先は %APPDATA%\mikandock\plugins、操作別設定と通常の共通設定は plugin-settings に保存されます。Discord の共通設定は暗号化されます。操作別設定はプロファイル名・配置・操作IDに紐づき、改名時は新規扱いです。プロファイルの書き出しには割り当てIDのみ含まれます。

Stream Deck SDK の一部に対応します。Node.js と Windows EXE の起動、WebSocket 登録、デバイス通知、表示・非表示、押下・解放、ノブ回転、タイトル・画像、状態、設定、HTML Property Inspector との通信、HTTP(S) URL を扱います。画像は N3 の64×64に変換します。DRM保護された配布版、HTMLをメインにする旧式プラグイン、専用タッチ画面、Marketplace、ディープリンク、プラグイン同梱プロファイルの切り替えは対象外です。ブラウザー側の制約や依存アプリにより動作は変わります。

開発時は fnm で Node.js 24 を選び、pnpm install --frozen-lockfile を実行します。デバッグ版はソースの runtime を参照します。リリース版では実行ファイルの隣に runtime を配置します。配布版は Node.js と ws、@napi-rs/canvas を同梱します。


## Windows の自動起動とトレイ

GUI の「設定」からログイン時の自動起動を有効にできます。ログイン時はトレイに常駐し、N3 が1台接続されると保存済み設定で接続します。切断後は再接続を待機します。手動で停止すると、その起動中の自動接続を停止します。

ウィンドウの × はトレイへ格納します。トレイアイコンのクリックで表示、右クリックで接続操作または終了を選べます。終了時は未保存の変更を確認します。自動起動は現在のユーザーの Run レジストリに GUI のパスと `--background` を登録します。移動後は設定を一度無効にしてから再度有効にしてください。

アイコンは `gui/assets/mikandock.ico` と `mikandock.png` にあります。生成元は `generate_icon.py` です。ICO を変更した場合は Windows SDK の `rc.exe` で同じディレクトリの `mikandock.rc` を再コンパイルして `mikandock.res` を更新してください。Windows MSVC ビルドはこのリソースを実行ファイルに埋め込みます。


Stream Dock N3 の液晶キー6個、専用ボタン3個、ノブ3個の割り当てを編集する Rust 製のアプリです。Windows x64 向け。VSD Craft のインストールや管理者権限は不要です。

## Windows で使う

1. ZIP を展開して `mikandock.exe` を開きます。最初は停止中で、全操作が未設定です。機器が手元になくても編集できます。
2. 「割り当て」で液晶キー、専用ボタン、ノブの左回転・押す・右回転を選び、右側で操作を選びます。狭い画面では「プロファイル管理」で編集先を選んで「割り当て」に戻ります。
3. 「画像を選択」で PNG、JPEG、BMP、GIF、WebP、ICO、TIFF、SVG を指定できます。GIF と APNG はフレーム、表示時間、繰り返し回数を読み取り、本体で再生します。画面上のプレビューは先頭フレームです。WebP と SVG のアニメーションは再生されません。透過部分は黒背景に合成し、中央を正方形に切り抜いて64×64に縮小します。SVG の外部ファイルや埋め込みラスター画像は読み込みません。AVIF は対応していません。向きは自動補正するので事前の回転は不要です。画像がなければメディア・音量は操作アイコン、それ以外は番号を表示します。プラグインの操作でも画像を指定でき、指定中はプラグイン側の画像より優先されます。
4. 「変更を保存」または Ctrl+S で保存します。保存後に「開始」を押すと N3 に画像を送り、操作を受け付けます。自動起動を有効にするとログイン時に自動接続します。稼働中の保存は本体にも反映します。
5. 「停止」またはトレイからの終了で切断指示を送ります。× はトレイに格納します。実機試験では待機画面が一瞬表示され、その後消灯しました。切断中は割り当てを実行しません。

開始中のショートカットはそのとき手前にあるアプリに届きます。PC に見える N3 のキーボード機能は OS 側で有効なままです。mikandock は専用 HID だけを開きます。別の機器制御ソフトと同時に使用しないでください。自動接続が有効な場合は通信エラー後も再接続を試みます。

## プロファイルの動画モード

「プロファイル」→対象を選択→「動画モード」→「動画を選択…」で、動画を6キー全体に分割して繰り返し表示できます。設定後は「変更を保存」を押してください。個別画像を設定したキーはその画像を優先し、それ以外では動画をプラグインの標準画像より優先します。操作の割り当ては変わりません。

「隙間を補正」を選ぶと、隣接する画面の間に相当する映像部分を省きます。左右と上下は別々に調整でき、各値は画面1個の幅・高さを64としたときの隙間です。実際の寸法からは `隙間 ÷ 画面幅（または高さ） × 64` で求め、最も近い整数に合わせます。初期値36は実機での目視確認に基づく目安です。

FFmpeg の `ffmpeg` コマンドが PATH に必要です。音声は再生せず、縦横比を保って黒い余白を追加します。最大15 fps で送信し、PC や本体の速度によってフレームを間引きます。キーは順に書き換えるため完全な同時更新ではありません。GUI のキー一覧には動画のプレビューは表示されません。動画ファイルはコピーせず元のパスを参照します。移動・削除した場合は選び直してください。プロファイルの書き出しには動画のパスだけが含まれます。動画モードを解除すると元の操作アイコンに戻ります。

## Lua で操作をプログラムする

「割り当て」でキー、専用ボタン、ノブのいずれかを選び、右の「Lua スクリプトを作成」を開きます。最初は example.lua と同じサンプルが表示されます。既存の手順マクロは引き続き使えます。Lua への自動変換は行いません。

1. 前面のアプリ名を notepad.exe にして「実行手順をプレビュー」を押します。1回目は右矢印を100ミリ秒間隔で3回、2回目は Home を1回送る予定が表示されます。Code.exe にすると回数に関係なく Ctrl+S になります。
2. コードを編集して、それぞれの条件で再度試します。プレビューでは仮の状態を使って Lua を実行し、待機、キー送信、輝度変更、アプリの起動や前面表示は実行しません。実際の状態に応じて異なる分岐になる場合があります。すでに稼働中の割り当ては停止しないので、編集前に本体を停止すると安心です。
3. 「割り当てに反映」で構文を確認して編集画面に戻ります。「変更を保存」で確定します。スクリプトもプロファイルの JSON に含まれます。Lua を含む設定は旧版では読み込めません。

### 編集とプレビューの操作

「試す条件」ではアプリ名、操作回数（1以上）、輝度（0〜60、空なら未指定）を直接入力します。アプリ名の大文字と小文字は区別されます。Tab / Shift+Tab で欄を移動し、Enter でプレビューします。ここで入力した数値は本体の設定を変更しません。

| 操作 | キーまたはマウス |
| --- | --- |
| 手順をプレビュー | Ctrl+Enter |
| 範囲選択 | ドラッグ、Shift+矢印 |
| 単語選択・行選択 | ダブルクリック・行番号をクリック |
| 単語ごとに移動・削除 | Ctrl+左右、Ctrl+Backspace / Delete |
| 字下げ・字下げを戻す | Tab / Shift+Tab。複数行選択にも対応 |
| コメント化・解除 | Ctrl+/ または「コメント」 |
| 元に戻す・やり直す | Ctrl+Z / Ctrl+Y または Ctrl+Shift+Z |
| 検索・置換 | Ctrl+F または Ctrl+H。Enter で次、Shift+Enter で前、Esc で閉じる |
| ひな形を挿入 | ツールバーから選択。条件分岐・繰り返し・関数・キー・待機・操作から選択 |

入力中に Lua の関数、標準ライブラリ、ローカル名の補完候補が表示されます。Ctrl+Space で手動表示、↑↓ で選択、Tab または Enter で挿入、Esc で閉じます。

検索は大文字と小文字を区別する文字列一致です。ひな形は選択範囲を置き換え、編集する部分が選択されます。入力中の Lua 構文エラーはコード欄の下に表示されます。コードの実行時エラーはプレビューで確認してください。

### 例　明るさを判定して、低いときだけ2段上げる

~~~lua
local function brighter(n)
    for i = 1, n do
        action("brightness.up")
    end
end

if brightness == -1 then
    brighter(1)
elseif brightness < 30 then
    brighter(2)
else
    action("brightness.down")
end
~~~

### 例　起動中のアプリを前面にする

~~~lua
focus("Code.exe")
wait(200)
key("Ctrl+S")
~~~

`focus` は実行中のアプリのウィンドウを前面にします。アプリの起動は行いません。対象が見つからない場合や Windows に拒否された場合、後続の操作は中止します。複数ウィンドウがある場合は表示順で最初の対象を選びます。タスクバーのアイコン順には依存しません。GUI のプレビューでは対象の有無や前面表示の成否は検証しません。

### 入力値

| 変数 | 起動時に渡される値 |
| --- | --- |
| app | Windows の前面アプリのファイル名。パスは含みません。取得できない場合は空文字列です。文字の大小を区別します。 |
| count | このプロファイル・操作位置での呼び出し回数。1から始まり、停止・再開始または設定の反映でリセットします。 |
| profile | 現在のプロファイル名 |
| slot | 1〜6 は液晶キー、7〜9 はノブ押下、10〜12 は専用ボタン、13〜18 はノブ1左・右、2左・右、3左・右の順です。 |
| brightness | 0〜60 の設定値。未指定は −1。実機からの測定値ではありません。 |

### 関数と制限

- key("Space") や key("Ctrl+Shift+K") はキーの押下と解放を1組追加します。
- wait(250) は1〜60000ミリ秒の待機を追加します。実際の間隔には機器との通信時間も加わります。
- action("audio.up") は組み込み操作を追加します。mikandock actions に出る media、audio、edit、brightness、profile、page 系の名前が使えます。
- focus("Code.exe") は Windows の表示可能なウィンドウを実行ファイル名で探し、前面にします。名前の大小は区別しません。最小化されていれば復元します。Windows の制限により前面にできない場合があります。
- launch("C:/Windows/System32/notepad.exe") は指定したアプリを起動します。launch("C:/Windows/System32/notepad.exe", {"C:/work/note.txt"}) のように引数も指定できます。ドライブからの絶対パスが必要です。起動の完了やウィンドウの表示は待ちません。
- os.date("%Y-%m-%d %H:%M:%S") で現在日時、os.getenv("USERPROFILE") で環境変数を取得します。
- clipboard_get() / clipboard_set("文字列")、file_exists(path) / read_file(path) / write_file(path, text) / append_file(path, text)、open_url("https://example.com") を使えます。ファイルの保存は既存の内容を上書きします。
- current_app()、current_title()、window_exists("Code.exe") は実行中にウィンドウの状態を取得します。
- text("こんにちは")、mouse_move(100, 200)、click("left")、scroll(-1) で文字入力とマウス操作ができます。詳細と制限は [Lua 操作リファレンス](../LUA.md) を参照してください。
- Lua 5.4 の変数、テーブル、関数、条件分岐、ループに対応。標準機能は ipairs、pairs、type、tonumber、tostring、assert、math、string（dump を除く）、table、utf8、日時や環境変数の取得 を公開します。シェルとモジュール読み込みは提供しません。
- 1操作ごとに新しい環境でスクリプトを順に実行します。app、brightness などの変数は開始時の値です。実行中のアプリやタイトルは current_app()、current_title() で取得できます。Lua 内の変数は次の呼び出しには残りません。
- UTF-8 で16 KiB、Lua メモリ2 MiB、約50万命令、操作と状態確認を合わせて1024件が上限です。実行途中のエラーより前に行われた操作は取り消せません。別の操作や意図しない前面アプリの変更を検知した場合、残りは中止します。focus や、直前に launch したアプリによる前面変更は対象を確認した上で続行します。
- 信頼できるコードだけを登録してください。キー操作は手前のアプリに作用します。構文検査だけでは未実行の分岐の誤りを検出できません。

### CLI でファイルを使う

~~~powershell
.\mikandock-cli.exe script check example.lua
.\mikandock-cli.exe script preview example.lua --app notepad.exe --count 1
.\mikandock-cli.exe script preview example.lua --app Code.exe --count 2 --brightness 30 --target "knob 1 left" --json
.\mikandock-cli.exe script bind "key 1" example.lua
.\mikandock-cli.exe script get "key 1"
~~~

bind はその時点のソースを保存します。外部エディタでファイルを書き換えたときは、もう一度 bind してください。

## よく使う操作

- **キー**　「キー・ショートカット」→「キーボードから入力」で次のキーを登録します。Esc で中止します。Windows が先に処理するショートカット、Esc 単体、修飾キー単体などは下の一覧から指定してください。Ctrl / Alt / Shift / Win を選び、最後のキーを押すと組み合わせになります。記号は配列に依存します。キーは押下・解放の1組で、長押しはできません。
- **アプリ**　「アプリを開く」で Windows の .exe を指定します。登録時に起動しません。引数や .lnk は扱いません。実行ファイルの安全性を判定する機能はありません。
- **マクロ**　「手順マクロを作成」で Ctrl+A を追加し、100 ms を選び、次に Ctrl+C を追加すると全選択してコピーします。↑↓で順序を変更でき、個別に削除できます。最初の追加で既存の割り当てを置き換えます。最大64手順。USB 読み取りなどで指定時間より遅れる場合があります。次の操作、前面アプリの変更、設定の反映、停止、エラーで残りを中止します。起動した別アプリへ続けてキーを送る用途には向きません。
- **コピー**　割り当てを選んで Ctrl+C、別の場所を選んで Ctrl+V で画像ごと置き換えます。GUI 内だけの一時コピーで、別プロファイルにも貼り付けられます。画像は液晶キーだけに適用します。
- **自動切り替え**　「プロファイル管理」で通常用を複製し「アプリを選択」から対象の .exe を指定します。そのプロセスが前面にある間だけ切り替えます。通常用にしたいプロファイルを選んで保存してください。アプリ専用を選んで開始した場合、最初の通常用が戻り先です。自動選択で編集中の画面は切り替わりません。
- **プロファイル**　左下から作成します。管理画面では名前の変更・複製・削除・並べ替えができます。「↑ 上へ移動」「↓ 下へ移動」で一覧とプロファイル切り替えの順序を変更し、保存すると本体にも反映されます。ページのグループはまとめて移動します。保存前なら「変更を破棄」で未保存の変更全体を元に戻せます。最後の通常用は削除できません。
- **ファイル**　「このプロファイルを書き出す」で1件を新しい JSON に保存します。画像、マクロ、アプリのフルパスを含みます。輝度・外観・ページのグループは含みません。JSON 読み込みでは同名を連番にし、登録済みの自動切り替え先は解除します。外部ファイルには任意のキー操作やアプリ起動が含まれ得ます。信頼できるファイルだけを選び、稼働前に確認してください。
- **外観**　「設定」でライト、ダーク、システム連動を選べます。外観は theme に即時保存します。

~~~powershell
.\mikandock-cli.exe bind key 2 Space
.\mikandock-cli.exe bind key 3 Win+Shift+S
.\mikandock-cli.exe launch "key 4" "C:\Windows\System32\notepad.exe"
.\mikandock-cli.exe macro "key 1" Ctrl+A wait.100 Ctrl+C
.\mikandock-cli.exe copy "key 1" "button 1"
.\mikandock-cli.exe export "work.mikandock.json"
.\mikandock-cli.exe restore "work.mikandock.json"
.\mikandock-cli.exe profile app "C:\Windows\System32\notepad.exe"
.\mikandock-cli.exe profile no-app
.\mikandock-cli.exe profile move up
.\mikandock-cli.exe profile move down
~~~

CLI のマクロにはキー、wait.1〜wait.60000（ミリ秒）、launch. に続く .exe フルパス、音量・メディア・編集の操作名を指定できます。

## 本体の輝度

「設定」→「N3 の画面の明るさ」の＋と−は5刻みです。値は0〜60の機器用数値で、パーセント表示ではありません。起動時は「指定なし」で、最初に＋または−を押すと基準25から変更します。初期値は実機から読み取っていません。

輝度は割り当てと別に brightness.json へ即時保存します。停止中は次回開始時、通常稼働中は次の確認時（通常約0.5秒以内）に反映します。画像転送中は完了を待ちます。入力確認モードでは送信しません。「指定を解除」は現在の明るさを維持し、以降の自動送信を止めます。以前の値への復元は行いません。公開ファームウェアには低い値を内部で補正する処理があり、0でも消灯を保証しません。

ノブを選び、左回転に「輝度を下げる」、右回転に「輝度を上げる」を選んで保存します。1報告につき5ずつ変更します。N3 の公式設定から取り込んだ輝度ノブも同じ動作で、押下は未設定です。既存の取込済み設定には手動で割り当ててください。

~~~powershell
.\mikandock-cli.exe brightness
.\mikandock-cli.exe brightness 30
.\mikandock-cli.exe brightness up
.\mikandock-cli.exe brightness down
.\mikandock-cli.exe brightness reset
.\mikandock-cli.exe bind knob 3 left brightness.down
.\mikandock-cli.exe bind knob 3 right brightness.up
~~~

## CLI

展開先で PowerShell を開きます。引数なしで案内、bind だけで対話式の割り当て、--help で詳細を表示します。

~~~powershell
.\mikandock-cli.exe
.\mikandock-cli.exe status
.\mikandock-cli.exe actions 音量
.\mikandock-cli.exe profile new 音楽
.\mikandock-cli.exe bind key 1 media.previous
.\mikandock-cli.exe bind key 2 media.play-pause
.\mikandock-cli.exe bind key 3 media.next
.\mikandock-cli.exe bind key 4 audio.mute
.\mikandock-cli.exe bind key 5 audio.down
.\mikandock-cli.exe bind key 6 audio.up
.\mikandock-cli.exe bind knob 1 left audio.down
.\mikandock-cli.exe bind knob 1 press audio.mute
.\mikandock-cli.exe bind knob 1 right audio.up
.\mikandock-cli.exe bind button 2 Ctrl+Shift+K
.\mikandock-cli.exe show
.\mikandock-cli.exe show --json
~~~

- `run --monitor` は画面を更新し、押下・回転の受信だけを表示します。割り当ては実行しません。`run` は操作を実行します。どちらも Ctrl+C で停止します。
- `bind key 2 none` で割り当てを解除します。`icon 2 cover.png` で画像を指定し、`icon 2 -` で解除します。単一キー、矢印、テンキー、F1〜F24、修飾キーの組み合わせに対応しています。
- `profile list` で一覧、`profile use 音楽` で選択、`profile rename 作業用` で現在の名前を変更します。`profile move up` / `profile move down` で現在のプロファイルを並べ替えます。ページのグループはまとめて移動します。CLI で変更した設定は、停止中の GUI で「再読込」するか開き直して反映します。実行中の CLI は停止してから再開します。
- `--json` は対話せず機械可読の結果を返します。実行中の通知は1行1件です。診断は標準エラーに出ます。
- GUI の `--offline` は機器の列挙を行わない編集モードです。

## 設定と移行

Windows は `%APPDATA%\mikandock\config.json` を共有します。キー画像は64×64の JPEG としてこのファイル内に保存します。元の画像や透過情報は保存されません。GIF と APNG は最大600フレーム、入力16 MiB以下、各辺4096ピクセル以下、全フレーム合計128 Mi画素以下です。表示時間は20〜60000 msに収めます。本体への更新は最大約15回/秒で、間に合わないフレームは飛ばします。GIF の繰り返し指定がない場合は1回、0の場合は無限、正の値は初回に加えた繰り返し回数として扱います。APNG の再生回数は総回数で、0は無限です。別の画面で先に保存されていた場合は競合を通知します。稼働中は同じ設定ディレクトリの別プロセスによる二重制御を拒否します。

「プロファイル管理」の「VSD Craft の N3 プロファイル（ZIP）を変換」または `mikandock-cli import "profile.zip"` は N3 用 ZIP 内の manifest.json と個別ページを別の設定として読み込みます。元ファイルは変更しません。GUI では内容を確認してから保存します。CLI では直ちに設定を保存します。インポートは機能の一部を移行するためのものです。原本は保管してください。

- メディア、音量、ノブによる輝度変更、前後ページ、プロファイル切替を変換します。ページ移動は同じ ZIP の範囲、プロファイル移動はグループ単位です。ルートも独立したページとして保持するため、公式のページ順や既定位置と異なる場合があります。ノブのプロファイル切替を押すと先頭の設定へ戻ります。
- VSD の ZIP からの外部アプリ起動、URL、天気、時計、メモ、カレンダーなどは実行せず未設定にします。最初の状態の内部画像のみ変換を試みます。未知フィールドや全状態を保持した再エクスポート、プラグイン、ファーム更新、起動ロゴの変更は未対応です。
- 動作対象は有線 N3 1台。Windows は 5548:1001、MI_00、FFA0/0001、入力513・出力1025バイト、Feature 0、版は V3.VSDN3_PXL.02.010、PXL.02.015、FTC.02.015 のみ許可します。公開版と手元の版の区別は検証記録を参照してください。

## 開発

Rust 2024、Cargo workspace。Windows MSVC で Rust 1.98.1 を使用しました。GPUI はこの環境でビルドできた 0.2.2 を使用し、起動処理も同クレートで行います。CLI 単体は GPUI を必要としません。

~~~powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked --no-deps -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
cargo build --release --locked -p mikandock --bin mikandock-cli
~~~

- core は設定、割り当て、画像、取込、プロトコルと実測イベントの再生。platform は機器の排他、入出力、10秒周期の維持、OS 操作。cli と gui はこれらを共有します。
- macOS と Linux は未検証のソース対応です。アプリ起動・前面アプリによる切り替えと拡張キーは Windows 向けです。macOS は Music、音量、System Events 経由のキー操作を使用し、OS の権限が必要な場合があります。Linux は hidapi のビルド環境と HID 利用権限のほか、機能に応じて /usr/bin 内の playerctl、wpctl、xdotool が必要です。Wayland のキー送信は未対応です。これらの OS 用の実行ファイルは同梱していません。


Lua の正規表現とウィンドウ ID による操作は [LUA.md](../LUA.md) を参照してください。

komorebi の Lua 連携は [LUA.md](../LUA.md#komorebi-連携) を参照してください。

## Windows のビルドと GitHub Actions

開発環境は Rust 1.98.1（Windows x64 MSVC、C++ ビルドツールと Windows SDK）、fnm で管理する Node.js 24.22.3、pnpm 11.24.0 です。配布物の作成には依存取得時のネットワーク接続が必要です。動画モードは別途 PATH 上の FFmpeg が必要です。

```powershell
fnm use 24.22.3
pnpm install --frozen-lockfile
cargo test --workspace --locked
cargo build --workspace --release --locked
cargo test --manifest-path plugin-src/discord/Cargo.toml --locked
cargo build --manifest-path plugin-src/discord/Cargo.toml --release --locked
./packaging/windows.ps1
```

ZIP は `target/mikandock-windows-x64.zip` に作成されます。Discord の改変版とそのソース、Node.js、プラグインの実行に必要な依存物を含みます。実行ファイルは未署名です。旧バージョンは CLI が `mikandock.exe`、GUI が `mikandock-gui.exe` だったため、ショートカットや自動起動を新しい GUI のパスに更新してください。設定とインストール済みプラグインは従来どおり `%APPDATA%\mikandock` に残ります。

GitHub Actions の **Build and release Windows** は手動実行時にテスト・ビルドし、ZIP を7日間アーティファクトとして保存します。`v` と Cargo のバージョンが一致するタグの push では、成功後に GitHub Releases へ公開します。手動実行では公開しません。ライセンスと同梱物については [ライセンス](../THIRD_PARTY.md) を参照してください。

main への push ではワークフローを実行しません。キャッシュは既定ブランチで手動実行したビルドが成功すると保存され、次の手動ビルドやタグのビルドはそのキャッシュを再利用します。タグを push する前に、GitHub の Actions 画面で既定ブランチの **Build and release Windows** を一度手動実行してキャッシュを保存しておくと、タグのビルド時間を短縮できます。初回、キャッシュ失効後、依存関係や Rust の変更時には再ビルドが発生します。キャッシュ保存と復元にも時間と GitHub Actions のストレージを使います。
