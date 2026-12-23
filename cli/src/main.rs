use clap::{Parser, Subcommand};
use dock::{ACTIONS, Result, err, slot};
use platform::{Notice, Session};
use serde_json::{Value, json};
use std::{
    io::{self, IsTerminal, Write},
    path::PathBuf,
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[derive(Parser)]
#[command(
    name = "mikandock-cli",
    version,
    about = "Stream Dock N3 の設定と操作",
    after_help = "例\n  mikandock-cli bind key 2 media.play-pause\n  mikandock-cli bind knob 1 left audio.down\n  mikandock-cli bind button 1 Ctrl+Shift+K\n  mikandock-cli run"
)]
struct Cli {
    /// JSON で出力し、入力を待たない
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Command>,
}
#[derive(Subcommand)]
enum Command {
    /// 設定輝度の表示・変更。0〜60 / up / down / reset
    Brightness { value: Option<String> },
    /// N3 の接続台数を確認
    Status,
    /// 現在の割り当てを一覧表示
    Show,
    /// 操作名を検索
    Actions { search: Option<String> },
    /// 操作を設定。対象は key、button、knob。ノブは press、left、right を指定
    Bind {
        #[arg(num_args=0..=4)]
        args: Vec<String>,
    },
    /// 液晶キーの画像を設定。ファイルの代わりに - で解除
    Icon { key: usize, file: PathBuf },
    /// 対象にアプリ起動を割り当てる。対象は "key 1" など
    Launch { target: String, file: PathBuf },
    /// 例  mikandock-cli macro "key 1" Ctrl+A wait.100 Ctrl+C（待機はミリ秒）
    Macro {
        target: String,
        #[arg(required = true)]
        steps: Vec<String>,
    },
    /// 割り当てとキー画像をコピー。対象は "key 1" など
    Copy { source: String, destination: String },
    /// プラグインの一覧、導入、有効化、割り当て
    Plugin {
        #[command(subcommand)]
        op: Plugins,
    },
    /// Lua スクリプトを検証・プレビュー・割り当て
    Script {
        #[command(subcommand)]
        op: Scripts,
    },
    /// mikandock のプロファイル JSON を読み込む
    Restore { file: PathBuf },
    /// 現在のプロファイルを JSON に書き出す
    Export { file: PathBuf },
    /// VSD Craft の N3 ZIP を別プロファイルとして取り込む
    Import { file: PathBuf },
    /// プロファイルを管理
    Profile {
        #[command(subcommand)]
        op: Profiles,
    },
    /// 本体を制御。Ctrl+C で終了し消灯
    Run {
        /// 操作を表示するだけで割り当てを実行しない
        #[arg(long)]
        monitor: bool,
    },
}
#[derive(Subcommand)]
enum Plugins {
    List,
    /// manifest.json、フォルダー、ZIP 形式をコピー（初期状態は無効）
    Install {
        file: PathBuf,
    },
    /// 信頼するプラグインの実行を許可
    Enable {
        id: String,
    },
    Disable {
        id: String,
    },
    /// 例  mikandock-cli plugin bind "key 1" mikandock.spotify.toggle
    Bind {
        target: String,
        action: String,
    },
}
fn plugin(op: Plugins, j: bool) -> Result<()> {
    use dock::plugins;
    match op {
        Plugins::List => {
            let list = plugins::list()?;
            let mut lines = Vec::new();
            for p in &list {
                lines.push(format!(
                    "{}  {}  {}",
                    p.name,
                    p.id,
                    if p.enabled { "有効" } else { "無効" }
                ));
                for a in &p.actions {
                    lines.push(format!("  {}  {}", a.id, a.name))
                }
            }
            emit(j, json!(list), lines.join("\n"));
        }
        Plugins::Install { file } => {
            let id = plugins::install(&file)?;
            emit(
                j,
                json!({"installed":id}),
                format!("追加しました。信頼する場合は mikandock-cli plugin enable {id}"),
            );
        }
        Plugins::Enable { id } => plugins::enable(&id, true)?,
        Plugins::Disable { id } => plugins::enable(&id, false)?,
        Plugins::Bind { target, action } => {
            let i = target_index(&target)?;
            if !plugins::list()?
                .iter()
                .any(|p| p.enabled && p.actions.iter().any(|a| a.id == action && a.accepts(i)))
            {
                return Err("操作が無効・未登録または対象外です".into());
            }
            let mut cfg = dock::load()?;
            cfg.edit().bindings[i] = format!("plugin.{action}");
            dock::save(&mut cfg)?;
            emit(j, json!({"saved":true}), "割り当てを保存しました");
        }
    }
    Ok(())
}
#[derive(Subcommand)]
enum Scripts {
    /// ファイルの構文を検証
    Check { file: PathBuf },
    /// 実行せずに操作の一覧を確認
    Preview {
        file: PathBuf,
        #[arg(long, default_value = "")]
        app: String,
        #[arg(long, default_value_t = 1)]
        count: u32,
        #[arg(long)]
        brightness: Option<u8>,
        #[arg(long, default_value = "key 1")]
        target: String,
    },
    /// 対象に Lua を割り当てる
    Bind { target: String, file: PathBuf },
    /// 対象に割り当てた Lua を表示
    Get { target: String },
}
#[derive(Subcommand)]
enum Profiles {
    /// 前面アプリにプロファイルを関連付ける
    App { file: PathBuf },
    /// 前面アプリとの関連付けを解除
    NoApp,
    /// 一覧を表示
    List,
    /// 空の設定を作成して選択
    New { name: String },
    /// 名前で切り替え
    Use { name: String },
    /// 現在の名前を変更
    Rename { name: String },
    /// 現在のプロファイルを並べ替える（up / down）
    Move { direction: String },
}
fn emit(machine: bool, value: Value, human: impl std::fmt::Display) {
    if machine {
        println!("{value}")
    } else {
        println!("{human}")
    }
}
fn choose(list: &[String]) -> Result<usize> {
    for (i, s) in list.iter().enumerate() {
        eprintln!("{:>2}  {}", i + 1, s)
    }
    eprint!("番号を選択 > ");
    io::stderr().flush().map_err(err)?;
    let mut line = String::new();
    io::stdin().read_line(&mut line).map_err(err)?;
    line.trim()
        .parse::<usize>()
        .ok()
        .filter(|i| (1..=list.len()).contains(i))
        .map(|i| i - 1)
        .ok_or("一覧の番号を入力してください".into())
}
fn binding(args: &[String], json: bool) -> Result<(usize, String)> {
    let ask = !json && io::stdin().is_terminal() && io::stderr().is_terminal();
    let (i, rest) = match args {
        [] if ask => (choose(&(0..18).map(slot).collect::<Vec<_>>())?, args),
        [kind, num, tail @ ..] => {
            let n = num.parse::<usize>().unwrap_or_default();
            match (kind.as_str(), n) {
                ("key", 1..=6) => (n - 1, tail),
                ("button", 1..=3) => (n + 8, tail),
                ("knob", 1..=3) => {
                    let (dir, rest) = tail
                        .split_first()
                        .ok_or("ノブは press / left / right を指定してください")?;
                    (
                        match dir.as_str() {
                            "press" => 5 + n,
                            "left" => 10 + 2 * n,
                            "right" => 11 + 2 * n,
                            _ => return Err("方向は press / left / right です".into()),
                        },
                        rest,
                    )
                }
                _ => return Err("対象は key 1〜6、button 1〜3、knob 1〜3 です".into()),
            }
        }
        _ => return Err("例  mikandock-cli bind key 2 media.play-pause".into()),
    };
    let a = match rest {
        [s] => dock::shortcut::binding_id(s)?,
        [] if ask => ACTIONS[choose(
            &ACTIONS
                .iter()
                .map(|&(id, l)| format!("{l}  {id}"))
                .collect::<Vec<_>>(),
        )?]
        .0
        .into(),
        _ => return Err("操作を1つ指定してください。mikandock-cli actions で確認できます".into()),
    };
    Ok((i, a))
}
fn target_index(target: &str) -> Result<usize> {
    let mut args: Vec<String> = target.split_whitespace().map(str::to_owned).collect();
    args.push("none".into());
    let (index, _) = binding(&args, true)?;
    Ok(index)
}
fn script(op: Scripts, j: bool) -> Result<()> {
    use dock::script::{self, Env};
    match op {
        Scripts::Check { file } => {
            let source = script::read(&file)?;
            script::check(&source)?;
            emit(j, json!({"valid":true}), "構文を確認しました");
        }
        Scripts::Preview {
            file,
            app,
            count,
            brightness,
            target,
        } => {
            if count == 0 || brightness.is_some_and(|v| v > 60) {
                return Err("count は1以上、brightness は0〜60です".into());
            }
            let slot = target_index(&target)?;
            let source = script::read(&file)?;
            let env = Env {
                app,
                profile: dock::load()?.current().name.clone(),
                count,
                slot,
                brightness,
            };
            let steps = script::plan(&source, &env)?;
            let labels = steps
                .iter()
                .map(|s| dock::custom::label(s))
                .collect::<Vec<_>>()
                .join("\n");
            let message =
                format!("仮の状態でのプレビューです。実行結果は異なる場合があります。\n{labels}");
            emit(j, json!({"steps":steps,"simulation":true}), message);
        }
        Scripts::Bind { target, file } => {
            let slot = target_index(&target)?;
            let source = script::read(&file)?;
            let id = script::binding(&source)?;
            let mut cfg = dock::load()?;
            cfg.edit().bindings[slot] = id;
            dock::save(&mut cfg)?;
            emit(j, json!({"saved":true}), "スクリプトを保存しました");
        }
        Scripts::Get { target } => {
            let slot = target_index(&target)?;
            let cfg = dock::load()?;
            let source = cfg.current().bindings[slot]
                .strip_prefix("lua.")
                .ok_or("Lua が割り当てられていません")?;
            emit(j, json!({"source":source}), source);
        }
    }
    Ok(())
}
fn run(cli: Cli) -> Result<()> {
    let j = cli.json;
    let Some(cmd) = cli.command else {
        emit(
            j,
            json!({"commands":["status","brightness","show","actions","bind","icon","launch","macro","script","plugin","copy","export","restore","import","profile","run"]}),
            "mikandock   Stream Dock N3\n\n  status       接続を確認\n  brightness   輝度を確認・変更\n  show         割り当てを表示\n  bind         対話形式で設定\n  actions      操作を検索\n  profile      プロファイルを管理\n  icon         キー画像を設定\n  launch       アプリを割り当てる\n  macro        マクロを割り当てる\n  plugin       プラグインを管理・割り当てる\n  script       Lua を検証・割り当てる\n  copy         操作と画像をコピー\n  export       mikandock の設定を書き出す\n  restore      mikandock の設定を読み込む\n  import       VSD Craft の ZIP を取り込む\n  run          本体で使用開始\n\nはじめに  mikandock-cli status\n使い方    mikandock-cli --help",
        );
        return Ok(());
    };
    if let Command::Plugin { op } = cmd {
        return plugin(op, j);
    }
    if let Command::Script { op } = cmd {
        return script(op, j);
    }
    if matches!(cmd, Command::Status) {
        let n = platform::count()?;
        emit(
            j,
            json!({"devices":n}),
            match n {
                0 => "N3  未接続   USB ケーブルを確認してください",
                1 => "N3  接続済み   1台",
                _ => "N3  複数接続   1台だけ接続してください",
            },
        );
        return Ok(());
    }
    if let Command::Actions { search } = cmd {
        let rows: Vec<_> = ACTIONS
            .iter()
            .filter(|(id, l)| {
                search
                    .as_ref()
                    .is_none_or(|s| id.contains(s) || l.contains(s))
            })
            .collect();
        emit(
            j,
            json!(rows),
            rows.iter()
                .map(|(id, l)| format!("{id:<20} {l}"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        return Ok(());
    }

    if let Command::Brightness { value } = cmd {
        use dock::brightness::{self, Change};
        let change = match value.as_deref() {
            None => None,
            Some("up") => Some(Change::Up),
            Some("down") => Some(Change::Down),
            Some("reset") => Some(Change::Set(None)),
            Some(raw) => Some(Change::Set(Some(
                raw.parse()
                    .map_err(|_| "輝度は 0〜60 / up / down / reset です")?,
            ))),
        };
        let level = if let Some(c) = change {
            brightness::update(c)?
        } else {
            brightness::load()?
        };
        emit(
            j,
            json!({"brightness":level,"max":brightness::MAX,"saved":change.is_some()}),
            format!(
                "設定輝度  {}  {}",
                brightness::label(level),
                if change.is_none() {
                    ""
                } else if level.is_none() {
                    "指定を解除しました。現在の明るさは維持します"
                } else {
                    "保存しました。稼働中または次回開始時に反映します"
                }
            ),
        );
        return Ok(());
    }
    let mut c = dock::load()?;
    let msg = match cmd {
        Command::Show => {
            let p = c.current();
            let mut text = format!("{}   割り当て\n", p.name);
            let mut rows = vec![];
            for i in [0, 1, 2, 3, 4, 5, 9, 10, 11, 6, 12, 13, 7, 14, 15, 8, 16, 17] {
                let icon = i < 6 && p.icons[i].is_some();
                text.push_str(&format!(
                    "\n  {}  ·  {}{}",
                    slot(i),
                    p.label(i),
                    if icon { "  [画像]" } else { "" }
                ));
                if let Some(path) = p.bindings[i].strip_prefix("launch.") {
                    text.push_str(&format!("\n      {path}"));
                } else if let Ok(steps) = dock::custom::steps(&p.bindings[i]) {
                    for (n, id) in steps.iter().enumerate() {
                        let name = id
                            .strip_prefix("launch.")
                            .map(str::to_owned)
                            .unwrap_or_else(|| dock::custom::label(id));
                        text.push_str(&format!("\n      {}. {name}", n + 1))
                    }
                }
                rows.push(json!({"slot":i+1,"name":slot(i),"action":p.bindings[i],"icon":icon}));
            }
            emit(j, json!({"profile":p.name,"bindings":rows}), text);
            return Ok(());
        }
        Command::Launch { target, file } => {
            let i = target_index(&target)?;
            c.edit().bindings[i] = dock::custom::launch(file.to_str().ok_or("パスが不正です")?)?;
            format!("{} にアプリを割り当てました", slot(i))
        }
        Command::Macro { target, steps } => {
            let i = target_index(&target)?;
            c.edit().bindings[i] = dock::custom::macro_id(&steps)?;
            format!("{} にマクロを割り当てました", slot(i))
        }
        Command::Copy {
            source,
            destination,
        } => {
            let from = target_index(&source)?;
            let to = target_index(&destination)?;
            c.edit().bindings[to] = c.current().bindings[from].clone();
            if to < 6 {
                c.edit().animations[to] = if from < 6 {
                    c.current().animations[from].clone()
                } else {
                    None
                };
                c.edit().icons[to] = if from < 6 {
                    c.current().icons[from].clone()
                } else {
                    None
                };
            }
            format!("{} を {} にコピーしました", slot(from), slot(to))
        }
        Command::Export { file } => {
            dock::custom::export(c.current(), &file)?;
            emit(
                j,
                json!({"exported":file}),
                format!("書き出しました  {}", file.display()),
            );
            return Ok(());
        }
        Command::Restore { file } => {
            dock::custom::import(&mut c, &file)?;
            "mikandock のプロファイルを読み込みました".into()
        }
        Command::Import { file } => dock::import::load(&file)?.apply(&mut c)?,
        Command::Profile { op } => match op {
            Profiles::List => {
                let names: Vec<_> = c.profiles.iter().map(|p| &p.name).collect();
                emit(
                    j,
                    json!({"active":c.current().name,"profiles":names}),
                    names
                        .iter()
                        .enumerate()
                        .map(|(i, s)| {
                            format!(
                                "{} {s}{}",
                                if i == c.active { "*" } else { " " },
                                c.profiles[i]
                                    .app
                                    .as_ref()
                                    .map(|a| format!("  [{a}]"))
                                    .unwrap_or_default()
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                return Ok(());
            }
            Profiles::App { file } => {
                dock::custom::set_app(&mut c, Some(file.to_str().ok_or("パスが不正です")?.into()))?;
                "前面アプリに関連付けました".into()
            }
            Profiles::NoApp => {
                dock::custom::set_app(&mut c, None)?;
                "関連付けを解除しました".into()
            }
            Profiles::New { name } => {
                c.add(name)?;
                "作成しました".into()
            }
            Profiles::Rename { name } => {
                c.edit().name = name;
                "名前を変更しました".into()
            }
            Profiles::Move { direction } => {
                let up = match direction.as_str() {
                    "up" => true,
                    "down" => false,
                    _ => return Err("方向は up または down です".into()),
                };
                c.move_current(up)?;
                format!(
                    "「{}」を{}へ移動しました",
                    c.current().name,
                    if up { "上" } else { "下" }
                )
            }
            Profiles::Use { name } => {
                c.active = c
                    .profiles
                    .iter()
                    .position(|p| p.name == name)
                    .ok_or("名前を確認してください。mikandock-cli profile list")?;
                "切り替えました".into()
            }
        },
        Command::Icon { key, file } => {
            if !(1..=6).contains(&key) {
                return Err("キーは1〜6です".into());
            }
            let (icon, animation) = if file.as_os_str() == "-" {
                (None, None)
            } else {
                let (icon, animation) = dock::protocol::load_icon(&file)?;
                (Some(icon), animation)
            };
            c.edit().icons[key - 1] = icon;
            c.edit().animations[key - 1] = animation;
            format!("キー {key} の画像を更新しました")
        }
        Command::Bind { args } => {
            let (i, a) = binding(&args, j)?;
            let previous = c.current().label(i);
            c.edit().bindings[i] = a;
            let changes = format!("{}   {} → {}", slot(i), previous, c.current().label(i));
            if !j
                && args
                    .last()
                    .is_none_or(|v| dock::shortcut::binding_id(v).is_err())
            {
                eprint!("{changes}\n保存しますか？ [y/N] ");
                io::stderr().flush().map_err(err)?;
                let mut line = String::new();
                io::stdin().read_line(&mut line).map_err(err)?;
                if !line.trim().eq_ignore_ascii_case("y") {
                    return Ok(());
                }
            }

            changes
        }
        Command::Run { monitor } => {
            let stop = Arc::new(AtomicBool::new(false));
            let signal = stop.clone();
            ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed)).map_err(err)?;
            let mut s = Session::start(c, monitor);
            loop {
                if stop.load(Ordering::Relaxed) {
                    s.stop()
                }
                match s.notices.recv_timeout(Duration::from_millis(80)) {
                    Ok(Notice::Active(name)) => emit(
                        j,
                        json!({"active":name,"monitor":monitor}),
                        format!(
                            "{name}   {}   Ctrl+C で停止・消灯",
                            if monitor {
                                "入力確認中"
                            } else {
                                "稼働中"
                            }
                        ),
                    ),
                    Ok(Notice::Brightness(v)) => emit(
                        j,
                        json!({"brightness":v}),
                        format!("輝度  {}", dock::brightness::label(v)),
                    ),
                    Ok(Notice::Error(e)) => {
                        if j {
                            eprintln!("{}", json!({"error":e}));
                        } else {
                            eprintln!("操作エラー  {e}");
                        }
                    }
                    Ok(Notice::PluginIcon(..)) => {}
                    Ok(Notice::Input(i)) => emit(j, json!({"input":i+1}), slot(i)),
                    Ok(Notice::Closed(result)) => return result,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                        return Err("通信処理が終了しました".into());
                    }
                    _ => {}
                }
            }
        }
        _ => unreachable!(),
    };
    dock::save(&mut c)?;
    emit(
        j,
        json!({"saved":true,"profile":c.current().name}),
        format!("{}   {msg}   保存済み", c.current().name),
    );
    Ok(())
}
fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(args) => args,
        Err(e) if e.use_stderr() && std::env::args_os().any(|v| v == "--json") => {
            eprintln!("{}", json!({"error":e.to_string(),"code":2}));
            return ExitCode::from(2);
        }
        Err(e) => e.exit(),
    };
    let j = cli.json;
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let code = if e.contains("使用中") {
                4
            } else if e.contains("N3 が見つかりません") {
                3
            } else if e.contains("os error 5)") {
                5
            } else {
                1
            };
            if j {
                eprintln!("{}", json!({"error":e,"code":code}))
            } else {
                eprintln!("エラー  {e}")
            }
            ExitCode::from(code)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slots() {
        for (k, expected) in [
            ("key 6 none", 5),
            ("button 1 none", 9),
            ("knob 3 right none", 17),
            ("knob 1 press none", 6),
        ] {
            assert_eq!(
                binding(
                    &k.split_whitespace().map(String::from).collect::<Vec<_>>(),
                    true
                )
                .unwrap(),
                (expected, "none".into())
            )
        }
        assert!(binding(&[], true).is_err());
        assert_eq!(target_index("knob 2 right").unwrap(), 15);
        assert!(target_index("key 7").is_err());
    }
}
