//! Lua yields validated operations and state queries to the platform worker.
use crate::{ACTIONS, Result, action, custom, err, shortcut};
mod komorebi;
use mlua::{
    ChunkMode, HookTriggers, Lua, LuaOptions, MultiValue, StdLib, Thread, ThreadStatus, Value,
    VmState,
};
use std::{
    cell::{Cell, RefCell},
    fs::File,
    io::Read,
    path::Path,
    rc::Rc,
};

const MAX_SOURCE: usize = 16384;
const MAX_ACTIONS: usize = 1024;

pub const EXAMPLE: &str = r#"-- 前面アプリと押した回数で分岐
if app == "Code.exe" then
    key("Ctrl+S")
elseif count % 2 == 1 then
    for i = 1, 3 do
        key("Right")
        if i < 3 then wait(100) end
    end
else
    key("Home")
end"#;
pub struct Env {
    pub app: String,
    pub profile: String,
    pub count: u32,
    pub slot: usize,
    pub brightness: Option<u8>,
}

pub fn read(path: &Path) -> Result<String> {
    let mut s = String::new();
    File::open(path)
        .map_err(err)?
        .take(MAX_SOURCE as u64 + 4)
        .read_to_string(&mut s)
        .map_err(err)?;
    let text = s.strip_prefix('\u{feff}').unwrap_or(&s);
    limit(text)?;
    Ok(text.replace("\r\n", "\n"))
}

fn limit(source: &str) -> Result<()> {
    if source.trim().is_empty() || source.len() > MAX_SOURCE || source.contains('\0') {
        return Err("Lua は空でない UTF-8 テキスト（最大16 KiB）で指定してください".into());
    }
    Ok(())
}
fn engine() -> mlua::Result<Lua> {
    let lua = Lua::new_with(
        StdLib::MATH
            | StdLib::STRING
            | StdLib::TABLE
            | StdLib::COROUTINE
            | StdLib::OS
            | StdLib::UTF8,
        LuaOptions::default(),
    )?;
    lua.set_memory_limit(2 * 1024 * 1024)?;
    Ok(lua)
}
// Bound work outside the Lua VM's instruction and memory limits.
fn regex_library(lua: &Lua) -> mlua::Result<mlua::Table> {
    fn compile_regex(pattern: &str, text: &str) -> mlua::Result<regex::Regex> {
        if pattern.len() > 4096 || text.len() > 65536 {
            return Err(mlua::Error::runtime(
                "正規表現は4096バイト、対象は65536バイトまでです",
            ));
        }
        regex::RegexBuilder::new(pattern)
            .size_limit(1024 * 1024)
            .dfa_size_limit(1024 * 1024)
            .build()
            .map_err(|e| mlua::Error::runtime(format!("正規表現が不正です: {e}")))
    }
    let lib = lua.create_table()?;
    lib.set(
        "is_match",
        lua.create_function(|_, (pattern, text): (String, String)| {
            Ok(compile_regex(&pattern, &text)?.is_match(&text))
        })?,
    )?;
    lib.set(
        "find",
        lua.create_function(|_, (pattern, text): (String, String)| {
            Ok(compile_regex(&pattern, &text)?
                .find(&text)
                .map(|m| m.as_str().to_owned()))
        })?,
    )?;
    lib.set(
        "captures",
        lua.create_function(|lua, (pattern, text): (String, String)| {
            let regex = compile_regex(&pattern, &text)?;
            let Some(captures) = regex.captures(&text) else {
                return Ok(Value::Nil);
            };
            let table = lua.create_table()?;
            for (i, group) in captures.iter().enumerate() {
                match group {
                    Some(m) => table.set(i + 1, m.as_str())?,
                    None => table.set(i + 1, false)?,
                }
            }
            Ok(Value::Table(table))
        })?,
    )?;
    lib.set(
        "replace",
        lua.create_function(
            |_, (pattern, text, replacement): (String, String, String)| {
                if replacement.len() > 256 {
                    return Err(mlua::Error::runtime("置換文字列は256バイトまでです"));
                }
                let regex = compile_regex(&pattern, &text)?;
                let mut output = String::new();
                let mut end = 0;
                for (count, captures) in regex.captures_iter(&text).enumerate() {
                    if count >= 4096 {
                        return Err(mlua::Error::runtime("一致件数が上限を超えました"));
                    }
                    let m = captures.get(0).unwrap();
                    output.push_str(&text[end..m.start()]);
                    captures.expand(&replacement, &mut output);
                    if output.len() > 262144 {
                        return Err(mlua::Error::runtime("置換結果が上限を超えました"));
                    }
                    end = m.end();
                }
                output.push_str(&text[end..]);
                if output.len() > 262144 {
                    return Err(mlua::Error::runtime("置換結果が上限を超えました"));
                }
                Ok(output)
            },
        )?,
    )?;
    Ok(lib)
}
fn compile<'a>(lua: &'a Lua, source: &'a str) -> mlua::Chunk<'a> {
    lua.load(source)
        .set_mode(ChunkMode::Text)
        .set_name("macro.lua")
}
pub fn check(source: &str) -> Result<()> {
    limit(source)?;
    let lua = engine().map_err(err)?;
    compile(&lua, source).into_function().map_err(err)?;
    Ok(())
}
pub fn binding(source: &str) -> Result<String> {
    check(source)?;
    Ok(format!("lua.{source}"))
}

fn step(kind: &str, arg: mlua::Value) -> Result<String> {
    if kind == "wait" {
        return match arg {
            mlua::Value::Integer(n @ 1..=60000) => Ok(format!("wait.{n}")),
            _ => Err("wait は1〜60000の整数（ミリ秒）です".into()),
        };
    }
    let mlua::Value::String(s) = arg else {
        return Err("操作を文字列で指定してください".into());
    };
    if s.as_bytes().len() > 4096 {
        return Err("操作名が長すぎます".into());
    }
    let name = s.to_str().map_err(err)?;
    if kind == "launch" {
        return custom::launch(&name);
    }
    if kind == "focus" {
        return custom::focus(&name);
    }
    if kind == "key" {
        let id = shortcut::binding_id(&name)?;
        if id.starts_with("hotkey.") {
            return Ok(id);
        }
        return Err("key にはキー名を指定してください".into());
    }
    match action(&name)? {
        i @ 1..=19 => Ok(ACTIONS[i].0.into()),
        _ => Err(
            "action は音量・メディア・編集・ページ・プロファイル・輝度の操作に対応しています"
                .into(),
        ),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    Operation(String),
    Integration {
        name: String,
        arg: i64,
    },
    CurrentApp,
    CurrentTitle,
    AppRunning(String),
    AppxInstallLocation(String),
    Windows,
    FocusWindow(String),
    Komorebi {
        path: Option<String>,
        args: Vec<String>,
        json: bool,
    },
    ClipboardGet,
    ClipboardSet(String),
    FileExists(String),
    ReadFile(String),
    WriteFile {
        path: String,
        content: String,
        append: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub id: String,
    pub title: String,
    pub app: String,
    pub app_id: Option<String>,
    pub pid: u32,
    pub focused: bool,
    pub minimized: bool,
}

pub enum Reply {
    None,
    Text(String),
    Bool(bool),
    Windows(Vec<WindowInfo>),
    Json(serde_json::Value),
}

fn json_value(
    lua: &Lua,
    value: &serde_json::Value,
    depth: usize,
    remaining: &mut usize,
) -> mlua::Result<Value> {
    if depth > 32 || *remaining == 0 {
        return Err(mlua::Error::runtime(
            "komorebi の状態が Lua の変換上限を超えました",
        ));
    }
    *remaining -= 1;
    Ok(match value {
        serde_json::Value::Null => Value::Nil,
        serde_json::Value::Bool(b) => Value::Boolean(*b),
        serde_json::Value::Number(n) => {
            if let Some(n) = n.as_i64() {
                Value::Integer(n)
            } else {
                Value::Number(n.as_f64().unwrap_or_default())
            }
        }
        serde_json::Value::String(s) => Value::String(lua.create_string(s)?),
        serde_json::Value::Array(items) => {
            if items.len() > *remaining {
                return Err(mlua::Error::runtime(
                    "komorebi の状態が Lua の変換上限を超えました",
                ));
            }
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for (i, item) in items.iter().enumerate() {
                table.set(i + 1, json_value(lua, item, depth + 1, remaining)?)?;
            }
            Value::Table(table)
        }
        serde_json::Value::Object(items) => {
            if items.len() > *remaining {
                return Err(mlua::Error::runtime(
                    "komorebi の状態が Lua の変換上限を超えました",
                ));
            }
            let table = lua.create_table_with_capacity(0, items.len())?;
            for (key, item) in items {
                table.set(key.as_str(), json_value(lua, item, depth + 1, remaining)?)?;
            }
            Value::Table(table)
        }
    })
}

fn text_arg(value: &Value, max: usize, empty: bool) -> Result<String> {
    let Value::String(value) = value else {
        return Err("文字列を指定してください".into());
    };
    let value = value.to_str().map_err(err)?;
    if (!empty && value.is_empty()) || value.len() > max || value.contains('\0') {
        return Err("文字列が長すぎるか、不正な文字を含みます".into());
    }
    Ok(value.to_string())
}
fn file_path_arg(value: &Value) -> Result<String> {
    let path = text_arg(value, 32768, false)?;
    if !Path::new(&path).is_absolute() {
        return Err("ファイルは絶対パスで指定してください".into());
    }
    Ok(path)
}

pub struct Runner {
    lua: Lua,
    thread: Thread,
    requests: usize,
    komorebi_path: Rc<RefCell<Option<String>>>,
}
impl Runner {
    pub fn new(source: &str, env: &Env) -> Result<Self> {
        limit(source)?;
        if env.count == 0 || env.slot >= 18 || env.brightness.is_some_and(|b| b > 60) {
            return Err("回数、操作位置、輝度を確認してください".into());
        }
        Self::create(source, env).map_err(err)
    }
    fn create(source: &str, env: &Env) -> mlua::Result<Self> {
        let lua = engine()?;
        let vars = lua.create_table()?;
        vars.set("regex", regex_library(&lua)?)?;
        for name in [
            "ipairs", "pairs", "next", "select", "type", "tonumber", "tostring", "assert", "math",
            "string", "table", "utf8",
        ] {
            vars.set(name, lua.globals().get::<Value>(name)?)?;
        }
        vars.get::<mlua::Table>("string")?.raw_remove("dump")?;
        let system = lua.globals().get::<mlua::Table>("os")?;
        let time = lua.create_table()?;
        for name in ["date", "time", "difftime", "clock", "getenv"] {
            time.set(name, system.get::<Value>(name)?)?;
        }
        vars.set("os", time)?;
        vars.set("app", env.app.as_str())?;
        vars.set("profile", env.profile.as_str())?;
        vars.set("count", env.count)?;
        vars.set("slot", env.slot + 1)?;
        vars.set("brightness", env.brightness.map(i32::from).unwrap_or(-1))?;
        let factory: mlua::Function = lua
            .load("return function(y,n) return function(...) return y(n,...) end end")
            .eval()?;
        let yield_fn: mlua::Function = lua
            .globals()
            .get::<mlua::Table>("coroutine")?
            .get("yield")?;
        let komorebi_path = Rc::new(RefCell::new(None));
        let configured_path = Rc::clone(&komorebi_path);
        let integration = lua.create_table()?;
        integration.set(
            "set_path",
            lua.create_function(move |_, value: Value| {
                let path = if matches!(value, Value::Nil) {
                    None
                } else {
                    let path = text_arg(&value, 4096, false).map_err(mlua::Error::runtime)?;
                    komorebi::executable(&path).map_err(mlua::Error::runtime)?;
                    Some(path)
                };
                *configured_path.borrow_mut() = path;
                Ok(())
            })?,
        )?;
        for &name in komorebi::FUNCTIONS {
            let function: mlua::Function =
                factory.call((yield_fn.clone(), format!("komorebi.{name}")))?;
            integration.set(name, function)?;
        }
        vars.set("komorebi", integration)?;
        for (app, functions) in [(
            "discord",
            &[
                "status",
                "toggle_mute",
                "toggle_deafen",
                "set_mute",
                "set_deafen",
                "answer_call",
                "disconnect_call",
            ][..],
        )] {
            let table = lua.create_table()?;
            for name in functions {
                let f: mlua::Function =
                    factory.call((yield_fn.clone(), format!("{app}.{name}")))?;
                table.set(*name, f)?;
            }
            vars.set(app, table)?;
        }
        for name in [
            "key",
            "action",
            "wait",
            "launch",
            "focus",
            "text",
            "mouse_move",
            "click",
            "scroll",
            "current_app",
            "current_title",
            "window_exists",
            "windows",
            "focus_window",
            "clipboard_get",
            "clipboard_set",
            "file_exists",
            "read_file",
            "write_file",
            "append_file",
            "open_url",
            "appx_install_location",
        ] {
            let function: mlua::Function = factory.call((yield_fn.clone(), name))?;
            vars.set(name, function)?;
        }
        let function = compile(&lua, source)
            .set_environment(vars)
            .into_function()?;
        let thread = lua.create_thread(function)?;
        let remaining = Cell::new(1000);
        thread.set_hook(
            HookTriggers::new().every_nth_instruction(500),
            move |_, _| {
                let n = remaining.get();
                if n <= 1 {
                    return Err(mlua::Error::runtime(
                        "実行上限に達しました。ループを確認してください",
                    ));
                }
                remaining.set(n - 1);
                Ok(VmState::Continue)
            },
        )?;
        Ok(Self {
            lua,
            thread,
            requests: 0,
            komorebi_path,
        })
    }
    pub fn next(&mut self, reply: Reply) -> Result<Option<Request>> {
        let args = match reply {
            Reply::None => Value::Nil,
            Reply::Text(s) => Value::String(self.lua.create_string(&s).map_err(err)?),
            Reply::Bool(b) => Value::Boolean(b),
            Reply::Json(value) => json_value(&self.lua, &value, 0, &mut 20000).map_err(err)?,
            Reply::Windows(windows) => {
                let table = self.lua.create_table().map_err(err)?;
                for (i, window) in windows.into_iter().enumerate() {
                    let item = self.lua.create_table().map_err(err)?;
                    item.set("id", window.id).map_err(err)?;
                    item.set("title", window.title).map_err(err)?;
                    item.set("app", window.app).map_err(err)?;
                    item.set("app_id", window.app_id).map_err(err)?;
                    item.set("pid", window.pid).map_err(err)?;
                    item.set("focused", window.focused).map_err(err)?;
                    item.set("minimized", window.minimized).map_err(err)?;
                    table.set(i + 1, item).map_err(err)?;
                }
                Value::Table(table)
            }
        };
        let values: MultiValue = self
            .thread
            .resume(args)
            .map_err(|e| e.to_string().chars().take(700).collect::<String>())?;
        if self.thread.status() == ThreadStatus::Finished {
            return Ok(None);
        }
        self.requests += 1;
        if self.requests > MAX_ACTIONS {
            return Err("操作と状態確認は合計1024件までです".into());
        }
        let mut values = values.into_iter();
        let Some(Value::String(kind)) = values.next() else {
            return Err("操作名が不正です".into());
        };
        let kind = kind.to_str().map_err(err)?;
        let args: Vec<Value> = values.collect();
        let request = match kind.as_ref() {
            "current_app" | "current_title" if args.is_empty() => {
                if kind == "current_app" {
                    Request::CurrentApp
                } else {
                    Request::CurrentTitle
                }
            }
            "open_url" if args.len() == 1 => {
                let url = text_arg(&args[0], 4096, false)?;
                custom::validate_url(&url)?;
                Request::Operation(format!("url.{url}"))
            }
            "clipboard_get" if args.is_empty() => Request::ClipboardGet,
            "clipboard_set" if args.len() == 1 => {
                Request::ClipboardSet(text_arg(&args[0], 1024 * 1024, true)?)
            }
            "file_exists" | "read_file" if args.len() == 1 => {
                let path = file_path_arg(&args[0])?;
                if kind == "read_file" {
                    Request::ReadFile(path)
                } else {
                    Request::FileExists(path)
                }
            }
            "write_file" | "append_file" if args.len() == 2 => {
                let path = file_path_arg(&args[0])?;
                let content = text_arg(&args[1], 1024 * 1024, true)?;
                Request::WriteFile {
                    path,
                    content,
                    append: kind == "append_file",
                }
            }
            "windows" if args.is_empty() => Request::Windows,
            "appx_install_location" if args.len() == 1 => {
                let Value::String(name) = &args[0] else {
                    return Err(
                        "appx_install_location はパッケージ名を文字列で指定してください".into(),
                    );
                };
                let name = name.to_str().map_err(err)?;
                if name.is_empty()
                    || name.len() > 256
                    || !name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
                {
                    return Err(
                        "appx_install_location のパッケージ名は英数字と . _ - で指定してください"
                            .into(),
                    );
                }
                Request::AppxInstallLocation(name.to_string())
            }
            "focus_window" if args.len() == 1 => {
                Request::FocusWindow(text_arg(&args[0], 80, false)?)
            }
            "window_exists" if args.len() == 1 => {
                let Value::String(name) = &args[0] else {
                    return Err("window_exists は .exe のファイル名を指定してください".into());
                };
                let name = name.to_str().map_err(err)?.to_string();
                custom::focus(&name)?;
                Request::AppRunning(name)
            }
            "mouse_move" if args.len() == 2 => {
                let (Value::Integer(x), Value::Integer(y)) = (&args[0], &args[1]) else {
                    return Err("mouse_move は画面座標の整数を2つ指定してください".into());
                };
                if !(-32768..=32767).contains(x) || !(-32768..=32767).contains(y) {
                    return Err("画面座標が範囲外です".into());
                }
                Request::Operation(format!("mouse.move.{x}.{y}"))
            }
            "click" if args.len() == 1 => {
                let Value::String(button) = &args[0] else {
                    return Err("click は left、right、middle のいずれかです".into());
                };
                let button = button.to_str().map_err(err)?;
                if !matches!(button.as_ref(), "left" | "right" | "middle") {
                    return Err("click は left、right、middle のいずれかです".into());
                }
                Request::Operation(format!("mouse.click.{button}"))
            }
            "scroll" if args.len() == 1 => {
                let Value::Integer(amount) = &args[0] else {
                    return Err("scroll は -10〜10 の整数です".into());
                };
                if *amount == 0 || !(-10..=10).contains(amount) {
                    return Err("scroll は 0 以外の -10〜10 の整数です".into());
                }
                Request::Operation(format!("mouse.scroll.{amount}"))
            }
            "text" if args.len() == 1 => {
                let Value::String(text) = &args[0] else {
                    return Err("text は文字列を指定してください".into());
                };
                let text = text.to_str().map_err(err)?;
                if text.is_empty() || text.len() > 4096 || text.contains('\0') {
                    return Err("text は空でない文字列（最大4096バイト）です".into());
                }
                Request::Operation(format!("text.{text}"))
            }
            "launch" if args.len() == 2 => {
                let Value::String(path) = &args[0] else {
                    return Err("launch は実行ファイルのパスを指定してください".into());
                };
                let path = path.to_str().map_err(err)?.to_string();
                custom::launch(&path)?;
                let Value::Table(params) = &args[1] else {
                    return Err("launch の引数は文字列の配列です".into());
                };
                let mut arguments = Vec::new();
                for value in params.clone().sequence_values::<String>() {
                    let value = value.map_err(err)?;
                    if value.len() > 1024 || value.contains('\0') || arguments.len() >= 32 {
                        return Err("アプリの引数は32件以内、各1024バイト以内です".into());
                    }
                    arguments.push(value);
                }
                Request::Operation(format!(
                    "launch_args.{}",
                    serde_json::to_string(&(path, arguments)).map_err(err)?
                ))
            }
            "key" | "action" | "wait" | "launch" | "focus" if args.len() == 1 => {
                Request::Operation(step(&kind, args.into_iter().next().unwrap())?)
            }
            name if name.starts_with("discord.") => {
                let op = name.split_once('.').unwrap().1;
                let arg = match (op, args.as_slice()) {
                    ("set_volume", [Value::Integer(n @ 0..=100)])
                    | ("adjust_volume", [Value::Integer(n @ -100..=100)])
                    | ("seek", [Value::Integer(n @ -86400..=86400)])
                    | ("seek_to", [Value::Integer(n @ 0..=86400)]) => *n,
                    ("set_mute" | "set_deafen", [Value::Boolean(v)]) => i64::from(*v),
                    (
                        "set_volume" | "adjust_volume" | "seek" | "seek_to" | "set_mute"
                        | "set_deafen",
                        _,
                    ) => return Err(format!("{name} の引数の型または範囲が不正です")),
                    (_, []) => 0,
                    _ => return Err(format!("{name} は引数を取りません")),
                };
                Request::Integration {
                    name: name.to_owned(),
                    arg,
                }
            }
            name if name.starts_with("komorebi.") => {
                let (args, json) = komorebi::command(&name["komorebi.".len()..], &args)?;
                Request::Komorebi {
                    path: self.komorebi_path.borrow().clone(),
                    args,
                    json,
                }
            }
            _ => return Err(format!("{kind} の引数が不正です")),
        };
        Ok(Some(request))
    }
}

pub fn plan(source: &str, env: &Env) -> Result<Vec<String>> {
    let mut runner = Runner::new(source, env)?;
    let mut result = Vec::new();
    let mut foreground = env.app.clone();
    let mut clipboard = String::new();
    let mut files = std::collections::HashMap::<String, String>::new();
    let mut reply = Reply::None;
    while let Some(request) = runner.next(reply)? {
        reply = match request {
            Request::Operation(id) => {
                if let Some(name) = id.strip_prefix("focus.") {
                    foreground = name.to_owned();
                }
                result.push(id);
                Reply::None
            }
            Request::Integration { name, arg } => match name.split_once('.').unwrap().1 {
                "status" => Reply::Json(serde_json::json!({"available":false,"playing":false})),
                "volume" => Reply::Json(serde_json::json!(50)),

                op => {
                    let value = match op {
                        "set_volume" | "adjust_volume" | "seek" | "seek_to" => {
                            format!("{name}({arg})")
                        }
                        "set_mute" | "set_deafen" => format!("{name}({})", arg != 0),
                        _ => format!("{name}()"),
                    };
                    result.push(value);
                    match op {
                        "adjust_volume" => Reply::Json(serde_json::json!((50 + arg).clamp(0, 100))),
                        "set_volume" => Reply::Json(serde_json::json!(arg)),
                        _ => Reply::Bool(true),
                    }
                }
            },
            Request::Windows => Reply::Windows(Vec::new()),
            Request::AppxInstallLocation(name) => {
                Reply::Text(format!("C:/Program Files/WindowsApps/{name}"))
            }
            Request::FocusWindow(_) => Reply::Bool(false),
            Request::Komorebi {
                args, json: true, ..
            } => {
                let _ = args;
                Reply::Json(serde_json::json!({}))
            }
            Request::Komorebi {
                args, json: false, ..
            } if args.first().is_some_and(|a| a == "query") => Reply::Text(String::new()),
            Request::Komorebi { args, .. } => {
                result.push(format!("komorebi.{}", args.join(".")));
                Reply::Bool(true)
            }
            Request::CurrentApp => Reply::Text(foreground.clone()),
            Request::CurrentTitle => Reply::Text(String::new()),
            Request::AppRunning(name) => Reply::Bool(custom::focus_matches(&name, &foreground)),
            Request::ClipboardGet => Reply::Text(clipboard.clone()),
            Request::ClipboardSet(value) => {
                clipboard = value;
                result.push("clipboard.set".into());
                Reply::None
            }
            Request::FileExists(path) => Reply::Bool(files.contains_key(&path)),
            Request::ReadFile(path) => Reply::Text(files.get(&path).cloned().unwrap_or_default()),
            Request::WriteFile {
                path,
                content,
                append,
            } => {
                let old = files.get(&path).map_or(0, String::len);
                let total: usize = files.values().map(String::len).sum();
                let added = if append {
                    content.len()
                } else {
                    content.len().saturating_sub(old)
                };
                if total.saturating_add(added) > 1024 * 1024 {
                    return Err("プレビューで保持できるファイル内容は合計1 MiBまでです".into());
                }
                if append {
                    files.entry(path.clone()).or_default().push_str(&content);
                } else {
                    files.insert(path.clone(), content);
                }
                result.push(format!(
                    "file.{}.{path}",
                    if append { "append" } else { "write" }
                ));
                Reply::None
            }
        };
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn env() -> Env {
        Env {
            app: "Code.exe".into(),
            profile: "作業".into(),
            count: 1,
            slot: 0,
            brightness: None,
        }
    }
    #[test]
    fn branches() {
        let mut e = env();
        assert_eq!(plan(EXAMPLE, &e).unwrap(), ["hotkey.ctrl+s"]);
        e.app.clear();
        assert_eq!(
            plan(EXAMPLE, &e).unwrap(),
            [
                "hotkey.right",
                "wait.100",
                "hotkey.right",
                "wait.100",
                "hotkey.right"
            ]
        );
        e.count = 2;
        assert_eq!(plan(EXAMPLE, &e).unwrap(), ["hotkey.home"]);
        assert_eq!(plan(r#"if profile=="作業" and slot==1 and brightness==-1 then action("brightness.up") end"#,&e).unwrap(),["brightness.up"]);
    }
    #[test]
    fn app_operations_and_lua_libraries() {
        let steps = plan(
            r#"local names = {"notepad.exe", "Code.exe"}
            table.sort(names)
            if string.lower(app) == string.lower(names[1]) then
                focus(names[2]); launch("C:/Windows/notepad.exe")
            end"#,
            &env(),
        )
        .unwrap();
        assert_eq!(
            steps,
            ["focus.notepad.exe", "launch.C:/Windows/notepad.exe"]
        );
        for src in [
            "focus('../bad.exe')",
            "focus('app.cmd')",
            "launch('relative.exe')",
            "focus('')",
        ] {
            assert!(plan(src, &env()).is_err(), "{src}");
        }
        assert!(plan("assert(string.dump == nil)", &env()).is_ok());
    }
    #[test]
    fn appx_lookup_preview_and_validation() {
        let steps = plan(
            r#"local dir = appx_install_location("OpenAI.Codex")
            if dir then launch(dir .. "/app/ChatGPT.exe") end"#,
            &env(),
        )
        .unwrap();
        assert_eq!(
            steps,
            ["launch.C:/Program Files/WindowsApps/OpenAI.Codex/app/ChatGPT.exe"]
        );
        for src in [
            "appx_install_location('')",
            "appx_install_location('../bad')",
            "appx_install_location('OpenAI Codex')",
            "appx_install_location(1)",
            "appx_install_location('a', 'b')",
        ] {
            assert!(plan(src, &env()).is_err(), "{src}");
        }
    }
    #[test]
    fn resumes_with_live_state_and_validates_operations() {
        let source = r#"focus("Editor.exe")
            if current_app() == "Editor.exe" and window_exists("Editor.exe") then
                if current_title() == "Document" then text("こんにちは"); mouse_move(-10, 20); click("left"); scroll(-2) end
            end"#;
        let mut runner = Runner::new(source, &env()).unwrap();
        assert_eq!(
            runner.next(Reply::None).unwrap(),
            Some(Request::Operation("focus.Editor.exe".into()))
        );
        assert_eq!(runner.next(Reply::None).unwrap(), Some(Request::CurrentApp));
        assert_eq!(
            runner.next(Reply::Text("Editor.exe".into())).unwrap(),
            Some(Request::AppRunning("Editor.exe".into()))
        );
        assert_eq!(
            runner.next(Reply::Bool(true)).unwrap(),
            Some(Request::CurrentTitle)
        );
        assert_eq!(
            runner.next(Reply::Text("Document".into())).unwrap(),
            Some(Request::Operation("text.こんにちは".into()))
        );
        assert_eq!(
            runner.next(Reply::None).unwrap(),
            Some(Request::Operation("mouse.move.-10.20".into()))
        );
        assert_eq!(
            runner.next(Reply::None).unwrap(),
            Some(Request::Operation("mouse.click.left".into()))
        );
        assert_eq!(
            runner.next(Reply::None).unwrap(),
            Some(Request::Operation("mouse.scroll.-2".into()))
        );
        assert_eq!(runner.next(Reply::None).unwrap(), None);
        for src in [
            "mouse_move(1.5,2)",
            "click('bad')",
            "scroll(0)",
            "scroll(11)",
            "text('')",
            "window_exists('../a.exe')",
            "launch('C:/x.exe', {'ok', false})",
        ] {
            assert!(plan(src, &env()).is_err(), "{src}");
        }
        let steps = plan(r#"launch("C:/x.exe", {"one two", "--test"})"#, &env()).unwrap();
        let (_, args) =
            custom::parse_launch_args(steps[0].strip_prefix("launch_args.").unwrap()).unwrap();
        assert_eq!(args, ["one two", "--test"]);
    }
    #[test]
    fn reject_unavailable_functions_and_limits() {
        for src in [
            "while true do end",
            "for i=1,1025 do key('A') end",
            "key('A');wait(0)",
            "key('A'); key('bad')",
            "wait(1.5)",
            "key('A','B')",
            "local t='x';for i=1,24 do t=t..t end",
        ] {
            assert!(plan(src, &env()).is_err(), "{src}");
        }
        plan("assert(io==nil and os.execute==nil and os.remove==nil and os.rename==nil and os.exit==nil and _G==nil and require==nil and dofile==nil and debug==nil and load==nil and package==nil)",&env()).unwrap();
        assert!(check("if true").is_err());
        assert!(check(&"x".repeat(MAX_SOURCE + 1)).is_err());
        assert_eq!(
            plan("for i=1,64 do key('A') end", &env()).unwrap().len(),
            64
        );
    }
}
