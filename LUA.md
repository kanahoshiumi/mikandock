# Lua 操作リファレンス

Lua は「割り当て」から編集し、「割り当てに反映」した後に「変更を保存」で保存します。`Ctrl+Enter` でプレビューできます。

エディターは Lua の関数、標準ライブラリ、ローカル名を補完します。Ctrl+Space で候補を表示し、↑↓ で選択、Tab または Enter で挿入、Esc で閉じます。

## Discord・komorebi

Windows で使用します。プラグインを有効にし、Discord は「プラグイン」タブで開発者アプリと認可を設定してください。Lua のプレビューは実際のアプリにはアクセスしません。
~~~lua
local voice = discord.status()
if voice.muted == false then
    discord.set_mute(true)
end

komorebi.cycle_workspace("next")
~~~

| 関数 | 動作 |
| --- | --- |
| discord.status() | RPCから最後に通知された状態を返す。available、muted、deafened。未認可では available=false。スピーカーミュート中の muted は nil |
| discord.toggle_mute() / discord.toggle_deafen() | Discord RPC でマイク、スピーカーを切り替え |
| discord.answer_call() / discord.disconnect_call() | 着信に応答 / 現在の通話を切断。応答は着信通知の取得後15秒以内のみ有効。着信が終了した直後は判定が遅れる場合がある |
| discord.set_mute(true) / discord.set_deafen(false) | true でミュート、false で解除。スピーカーミュート中のマイク操作は状態を区別できないためエラー |
| komorebi.cycle_workspace("previous") | previous または next でワークスペースを巡回。既存の komorebi API も利用可能 |

Discord の操作はプラグインの状態更新を確認してから true を返します。プラグインの情報は最後に通知された状態です。接続が失われた直後は古い値が残る場合があります。discord.disconnect、focus、voice、channel_next、channel_prev、global_mute、global_deafen、shortcut_mute、shortcut_deafen のLua連携はRPCでは未対応です。GUIのRPCプラグインには別途音声チャンネル等の操作があります。

## 日時と環境変数

`os.date()` と `os.time()` は呼び出した時点の日時を取得します。PC のローカル時刻が使われます。

```lua
local now = os.date("*t")
if now.hour < 12 then
    text("おはようございます")
else
    text("こんにちは")
end

-- 年月日と時刻を文字列にする
local timestamp = os.date("%Y-%m-%d %H:%M:%S")
```

`os.date("!*t")` の `!` は UTC を指定します。`os.time()` は現在時刻を数値で返し、`os.time({year=2026, month=1, day=1})` は指定したローカル日時を数値に変換します。`os.difftime(t2, t1)` は秒単位の差を返します。`os.clock()` はアプリが使った CPU 時間の目安です。`os.getenv("USERPROFILE")` で環境変数を取得でき、存在しない場合は nil です。日時と環境変数はプレビューでもその PC の実際の値が使われます。

Lua の標準 `utf8`、`math`、`string`、`table` も利用できます。`math.random()` は一般的な乱数で、秘密情報の生成には使わないでください。

## 正規表現

`regex` は Unicode 対応の正規表現を提供します。引数はパターン、対象文字列の順です。

| 関数 | 動作 |
| --- | --- |
| `regex.is_match(pattern, text)` | 一致する箇所があれば true を返します。 |
| `regex.find(pattern, text)` | 最初の一致文字列を返します。一致しなければ nil です。 |
| `regex.captures(pattern, text)` | 最初の一致とキャプチャを配列で返します。1番目が全体、2番目以降が各グループです。参加しなかったグループは false、一致なしは nil です。 |
| `regex.replace(pattern, text, replacement)` | 一致箇所をすべて置換した文字列を返します。置換には `$1` や `${name}` を使えます。文字としての `$` は `$$` です。 |

```lua
local title = current_title()
if regex.is_match([[^.*\.pdf$]], title) then
    key("Ctrl+S")
end
local number = regex.find([=[[0-9]+]=], "item 123") -- 123
local parts = regex.captures([[^(.*) - (.+)$]], "note - Editor")
local result = regex.replace([[([0-9]+)]], "a12 b34", "[$1]")
```

Lua の `[[...]]` を使うとバックスラッシュの二重記述を避けられます。Rust regex の構文を使用し、後読み・先読み・後方参照は非対応です。`(?i)` で大文字小文字を区別せず検索できます。パターンは4096バイト、対象は65536バイト、置換文字列は256バイトまでです。置換は最大4096件、結果は256 KiBまでです。Lua のメモリ制限も適用されます。

## komorebi 連携

Windows で `komorebic.exe` を直接実行します。既定では PATH の絶対ディレクトリから検索します。見つからない場合はスクリプトの先頭でフルパスを指定してください。設定はそのスクリプトの実行中だけ有効です。

~~~lua
komorebi.set_path("C:/Tools/komorebic.exe") -- PATH にあれば省略可能
komorebi.focus("left")
~~~

| 関数 | 操作 |
| --- | --- |
| `komorebi.focus("left")` / `komorebi.move("right")` | フォーカス移動、ウィンドウ移動。方向は left / right / up / down |
| `komorebi.cycle_focus("next")` | next / previous でフォーカスを循環 |
| `komorebi.workspace(0)` | ワークスペースに切り替え |
| `komorebi.workspace(2, 1)` | モニター1のワークスペース2に切り替え |
| `komorebi.focus_monitor(1)` | モニターを切り替え |
| `komorebi.move_to_workspace(1)` / `komorebi.send_to_workspace(1)` | ウィンドウを移動。move は移動先へ切り替え、send は元の場所に残ります |
| `komorebi.named_workspace("Work")` | 名前でワークスペースを切り替え |
| `komorebi.stack("left")` / `komorebi.unstack()` | スタックへの追加、解除 |
| `komorebi.cycle_stack("next")` | スタック内を循環 |
| `komorebi.promote()` | フォーカス中のウィンドウを最大タイルへ移動 |
| `komorebi.resize_axis("horizontal", "increase")` | horizontal / vertical、increase / decrease でサイズ変更 |
| `komorebi.toggle_float()` / `komorebi.toggle_monocle()` | フロート、モノクルの切り替え |
| `komorebi.retile()` | タイルを再配置 |
| `komorebi.state()` | komorebic state の JSON を Lua テーブルとして取得 |
| `komorebi.query("focused-workspace-index")` | CLI の query 出力を文字列として取得 |

番号はすべて0始まりです。query は focused-monitor-index、focused-workspace-index、focused-container-index、focused-window-index、focused-workspace-name、focused-workspace-layout、focused-container-kind、version に対応します。

~~~lua
local index = tonumber(komorebi.query("focused-workspace-index"))
if index == 0 then
    komorebi.workspace(1)
end

local state = komorebi.state()
local monitors = state.monitors
if monitors and monitors.elements then
    -- JSON 配列は Lua では1始まり
    local first = monitors.elements[1]
end
~~~

操作は成功時に true を返します。起動失敗、CLI エラー、3秒のタイムアウトではスクリプトを中止します。状態出力は最大1 MiB、Lua のメモリ上限は2 MiBです。大きな状態は変換に失敗する場合があります。JSON の null は nil になります。状態のフィールドは komorebi のバージョンに依存します。

プレビューは CLI を実行せず、状態を空テーブル、query を空文字列として扱います。実行中に komorebi が前面を切り替える場合、アプリ専用プロファイルの切り替えにより残りの処理が中止されることがあります。

## クリップボードとファイル

| 関数 | 動作 |
| --- | --- |
| `clipboard_get()` | クリップボードの Unicode テキストを返します。 |
| `clipboard_set("文字列")` | クリップボードを指定したテキストに置き換えます。 |
| `file_exists(path)` | 指定した通常のファイルが存在すれば true を返します。 |
| `read_file(path)` | UTF-8 テキストファイルを読み込みます。 |
| `write_file(path, text)` | UTF-8 テキストを保存します。既存ファイルは上書きします。 |
| `append_file(path, text)` | UTF-8 テキストを末尾に追記します。ファイルがなければ作成します。 |
| `open_url("https://example.com")` | 既定のブラウザーで HTTP または HTTPS の URL を開きます。 |

ファイルは絶対パスを指定してください。読み込みは最大1 MiB、1回の書き込みも最大1 MiBです。Windows のクリップボードは UTF-16 で最大524288単位です。Lua のメモリ上限により、それより短いデータでもメモリ不足になることがあります。ファイルやクリップボードを書き換えると元の内容は自動的には復元されません。ファイル読み込みは UTF-8 のみです。操作が失敗した場合はそこでスクリプトを中止します。

```lua
local previous = clipboard_get()
clipboard_set(os.date("%Y-%m-%d %H:%M"))
-- ここに貼り付けなどの操作を記述できます
-- clipboard_set(previous) でテキストを戻せます
```

## アプリとウィンドウ

| 関数 | 動作 |
| --- | --- |
| `focus("Code.exe")` | 表示可能なウィンドウを実行ファイル名で探して前面にします。最小化されていれば復元します。 |
| `launch("C:/Windows/System32/notepad.exe")` | 指定した実行ファイルを起動します。完了は待ちません。 |
| `launch("C:/Windows/System32/notepad.exe", {"C:/work/note.txt"})` | 文字列の配列を引数として起動します。シェルを介さず、各要素を独立した引数として渡します。 |
| `current_app()` | 現在前面にあるアプリの実行ファイル名を返します。取得できない場合は空文字列です。 |
| `current_title()` | 現在前面にあるウィンドウのタイトルを返します。取得できない場合は空文字列です。 |
| `window_exists("Code.exe")` | アプリに表示可能でタイトルのあるウィンドウがあれば true を返します。ウィンドウを持たないプロセスの存在は判定しません。 |
| `appx_install_location("OpenAI.Codex")` | 現在のユーザーにインストールされた Appx / Microsoft Store アプリのインストール先を返します。パッケージ名、パッケージファミリー名、パッケージフルネームに対応します。見つからない場合は nil です。Windows のみ対応します。 |

`focus` と `window_exists` は .exe のファイル名を大文字と小文字を区別せず比較します。同じアプリのウィンドウが複数ある場合、`focus` は表示順で最初の対象を選びます。個別のウィンドウには `windows()` と `focus_window(id)` を使用してください。Windows の制限で前面にできない場合はエラーになり、後続の操作を中止します。起動パスはドライブから始まる絶対パスで指定します。引数は32個まで、各1024バイトまでです。起動直後に対象アプリが前面になった場合は30秒以内なら継続します。起動完了は保証しないため、続けて操作する場合は状態を確認してください。

`appx_install_location` は更新でバージョン付きフォルダーが変わっても、実行時に現在のインストール先を解決します。名前は英数字と `.` `_` `-`、256バイトまでです。返されたパスに実行ファイルの相対パスを連結して `launch` に渡します。プレビューでは実際のパッケージを参照せず、`C:/Program Files/WindowsApps/<名前>` を仮のパスとして返します。

```lua
local dir = appx_install_location("OpenAI.Codex")
if dir then
    launch(dir .. "/app/ChatGPT.exe")
end
```

```lua
if window_exists("notepad.exe") then
    focus("notepad.exe")
    wait(200)
    if current_app() == "notepad.exe" then
        text("こんにちは")
    end
end
```

### ウィンドウを ID で選ぶ

`windows()` は表示可能でタイトルのあるトップレベルウィンドウを前面順に最大512件返します。各要素には `id`（文字列）、`title`、`app`（実行ファイル名、取得できなければ空文字列）、`app_id`（Windows のウィンドウ単位の AppUserModelID、取得できない場合は nil）、`pid`、`focused`、`minimized` が入ります。`app_id` はアプリやプロフィールによって異なり、設定されていないこともあります。`focus_window(id)` は対象を復元して前面にし、成功時は true を返します。対象が消えた場合や Windows が前面表示を拒否した場合はスクリプトを中止します。

```lua
for _, w in ipairs(windows()) do
    if w.app == "Code.exe" and regex.is_match("(?i)project", w.title) then
        focus_window(w.id)
        break
    end
end
```

ID はウィンドウが存在する間だけ使ってください。閉じた後に再利用される可能性があります。実行時に一覧を取得して選択してください。ウィンドウの切り替えによってアプリ専用プロファイルが変わる場合、残りの操作は中止されます。

## キーとマウス

| 関数 | 動作 |
| --- | --- |
| `key("Ctrl+S")` | キーを押して離します。 |
| `text("こんにちは")` | 前面の入力先に Unicode の文字列を送ります。最大4096バイトです。 |
| `mouse_move(100, 200)` | マウスを画面座標の位置へ移動します。整数で -32768〜32767 を指定します。 |
| `click("left")` | 現在位置でクリックします。`left`、`right`、`middle` を指定します。 |
| `scroll(-2)` | 現在位置で縦にスクロールします。正は上、負は下で、0以外の -10〜10 を指定します。 |
| `wait(250)` | ミリ秒で待ちます。1〜60000 の整数を指定します。 |
| `action("audio.up")` | 組み込みの音量・メディア・編集・輝度・ページ・プロファイル操作を送ります。CLI の `mikandock actions` で操作名を確認できます。アプリ専用プロファイルの表示中はページ・プロファイルの手動切り替えは行いません。 |

入力先のアプリや権限によって、Unicode 入力やキー送信が受け付けられない場合があります。画面座標はディスプレイ配置や表示倍率に依存します。クリックにより前面アプリが変わった場合は、意図しない操作を避けるため残りのスクリプトを中止します。

## 変数と制限

`app`、`profile`、`slot`、`count`、`brightness` は実行開始時の値です。`current_app()` と `current_title()` は呼び出し時に取得します。各操作は都度実行するため、後の行でエラーが起きてもそれ以前の操作は取り消せません。別の本体操作、設定更新、停止、予期しない前面アプリの変更で残りの処理を中止します。

スクリプトは最大16 KiB、Lua メモリは2 MiB、命令は約50万、操作と状態確認の合計は1024件までです。Lua の状態は呼び出しをまたいで保存されません。`string.dump`、任意のネットワーク通信、シェル、モジュール読み込みは提供していません。

## プレビュー

プレビューは操作を送らず、仮の値で分岐を計算します。`windows()` は空配列、`focus_window(id)` は false を返します。`current_app()` は試す条件の前面アプリ、またはプレビュー中に `focus` したアプリの名前になります。`current_title()` は空文字列、`window_exists()` は仮の前面アプリと名前が一致するときだけ true です。`launch` は成功したものとして扱い、実際のアプリの起動や前面変更は再現しません。クリップボードとファイルは最初は空として扱い、プレビュー中の書き込みは模擬状態だけに反映します。プレビュー内で保持できるファイル内容は合計1 MiBです。存在しないファイルの読み込みは空文字列として模擬します。日時と環境変数は実際の値を使います。実行時は状態に応じて異なる結果になります。

Windows 以外の入力やウィンドウ操作は、この版では未対応または未検証です。
