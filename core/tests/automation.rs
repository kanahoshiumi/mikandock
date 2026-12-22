use mikandock_core::script::{self, Env, Reply, Request, Runner};

fn env() -> Env {
    Env {
        app: "Editor.exe".into(),
        profile: "test".into(),
        count: 1,
        slot: 0,
        brightness: None,
    }
}

fn test_path(name: &str) -> String {
    let path = std::env::temp_dir()
        .join("mikandock-preview-test")
        .join(name);
    assert!(path.is_absolute());
    path.to_str().unwrap().to_owned()
}

fn lua_paths(source: &str) -> String {
    let mut source = source.to_owned();
    for name in ["note.txt", "a.txt", "b.txt"] {
        let escaped: String = test_path(name)
            .bytes()
            .map(|b| format!("\\{b:03}"))
            .collect();
        source = source.replace(&format!("C:/work/{name}"), &escaped);
    }
    source
}

#[test]
fn clipboard_and_file_requests_use_replies() {
    let mut runner = Runner::new(
        &lua_paths(
            r#"
        local value = clipboard_get()
        clipboard_set(value .. "!")
        if file_exists("C:/work/note.txt") then
            local content = read_file("C:/work/note.txt")
            write_file("C:/work/note.txt", content)
            append_file("C:/work/note.txt", value)
        end
        "#,
        ),
        &env(),
    )
    .unwrap();
    assert_eq!(
        runner.next(Reply::None).unwrap(),
        Some(Request::ClipboardGet)
    );
    assert_eq!(
        runner.next(Reply::Text("hello".into())).unwrap(),
        Some(Request::ClipboardSet("hello!".into()))
    );
    assert_eq!(
        runner.next(Reply::None).unwrap(),
        Some(Request::FileExists(test_path("note.txt")))
    );
    assert_eq!(
        runner.next(Reply::Bool(true)).unwrap(),
        Some(Request::ReadFile(test_path("note.txt")))
    );
    assert_eq!(
        runner.next(Reply::Text("contents".into())).unwrap(),
        Some(Request::WriteFile {
            path: test_path("note.txt"),
            content: "contents".into(),
            append: false,
        })
    );
    assert_eq!(
        runner.next(Reply::None).unwrap(),
        Some(Request::WriteFile {
            path: test_path("note.txt"),
            content: "hello".into(),
            append: true,
        })
    );
    assert_eq!(runner.next(Reply::None).unwrap(), None);
}

#[test]
fn preview_simulates_clipboard_and_files() {
    let source = r#"
        assert(clipboard_get() == "")
        assert(not file_exists("C:/work/note.txt"))
        assert(read_file("C:/work/note.txt") == "")
        clipboard_set("hello")
        assert(clipboard_get() == "hello")
        write_file("C:/work/note.txt", "one")
        assert(file_exists("C:/work/note.txt"))
        append_file("C:/work/note.txt", "two")
        assert(read_file("C:/work/note.txt") == "onetwo")
        key("A")
    "#;
    assert_eq!(
        script::plan(&lua_paths(source), &env())
            .unwrap()
            .last()
            .unwrap(),
        "hotkey.a"
    );
}

#[test]
fn date_and_utf8_are_available_without_os_commands() {
    let source = r#"
        assert(os.execute == nil and os.remove == nil and os.rename == nil)
        assert(os.exit == nil and os.tmpname == nil)
        local t = os.time({year=2024, month=1, day=15, hour=12})
        assert(type(t) == "number")
        assert(os.difftime(t, t) == 0)
        assert(type(os.clock()) == "number")
        assert(os.date("%Y", t) == "2024")
        assert(utf8.len("日本語") == 3)
        assert(utf8.char(0x3042) == "あ")
    "#;
    script::plan(source, &env()).unwrap();
}

#[test]
fn invalid_clipboard_and_file_arguments_are_rejected() {
    for source in [
        "clipboard_get('extra')",
        "clipboard_set(123)",
        "clipboard_set('a' .. string.char(0))",
        "file_exists('relative.txt')",
        "read_file('')",
        "write_file('C:/work/note.txt', false)",
        "append_file('C:/work/note.txt', 'a' .. string.char(0))",
    ] {
        assert!(
            script::plan(&lua_paths(source), &env()).is_err(),
            "{source}"
        );
    }
}

#[test]
fn lua_getenv_in_isolated_process() {
    const NAME: &str = "MIKANDOCK_AUTOMATION_TEST_VALUE_7F3C";
    if std::env::var_os(NAME).as_deref() == Some(std::ffi::OsStr::new("test-value")) {
        script::plan(
            r#"assert(os.getenv("MIKANDOCK_AUTOMATION_TEST_VALUE_7F3C") == "test-value")"#,
            &env(),
        )
        .unwrap();
        return;
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "lua_getenv_in_isolated_process"])
        .env(NAME, "test-value")
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn open_url_preview_validates_input() {
    for url in ["https://example.com", "http://example.com/path"] {
        let source = format!("open_url('{url}')");
        assert_eq!(
            script::plan(&source, &env()).unwrap(),
            [format!("url.{url}")]
        );
    }
    for source in [
        "open_url('file:///C:/note.txt')",
        "open_url('javascript:alert(1)')",
        "open_url('https://example.com/a b')",
        "open_url('https://example.com' .. string.char(0))",
        "open_url('https://')",
        "open_url('https://?x')",
        "open_url('')",
        "open_url(123)",
    ] {
        assert!(script::plan(source, &env()).is_err(), "{source}");
    }
}

#[test]
fn current_time_and_date_table_match_system_clock() {
    use std::time::{SystemTime, UNIX_EPOCH};

    let source = r#"
        local d = os.date("*t")
        assert(type(d.year) == "number" and d.year >= 1970)
        assert(type(d.month) == "number" and d.month >= 1 and d.month <= 12)
        assert(type(d.day) == "number" and d.day >= 1 and d.day <= 31)
        assert(type(d.hour) == "number" and d.hour >= 0 and d.hour <= 23)
        assert(type(d.min) == "number" and d.min >= 0 and d.min <= 59)
        assert(type(d.sec) == "number" and d.sec >= 0 and d.sec <= 60)
        assert(type(d.wday) == "number" and d.wday >= 1 and d.wday <= 7)
        assert(type(d.yday) == "number" and d.yday >= 1 and d.yday <= 366)
        text(tostring(os.time()) .. "," .. tostring(os.time(d)))
    "#;
    let before = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let operations = script::plan(source, &env()).unwrap();
    let after = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    for value in operations[0].strip_prefix("text.").unwrap().split(',') {
        let timestamp: u64 = value.parse().unwrap();
        assert!(
            (before..=after).contains(&timestamp),
            "{before} <= {timestamp} <= {after}"
        );
    }
}

#[test]
fn preview_file_limit_accounts_for_replacement_and_append() {
    let fill = r#"
        local chunk = string.rep("x", 8192)
        write_file("C:/work/a.txt", chunk)
        for i = 1, 127 do append_file("C:/work/a.txt", chunk) end
    "#;
    assert!(script::plan(&lua_paths(fill), &env()).is_ok());
    let append_over = format!("{fill}\nappend_file('C:/work/a.txt', 'y')");
    assert!(script::plan(&lua_paths(&append_over), &env()).is_err());
    let new_file_over = format!("{fill}\nwrite_file('C:/work/b.txt', 'y')");
    assert!(script::plan(&lua_paths(&new_file_over), &env()).is_err());
    let replace = format!(
        r#"{fill}
        write_file("C:/work/a.txt", "x")
        write_file("C:/work/b.txt", string.rep("y", 8192))
        append_file("C:/work/a.txt", "z")
        assert(read_file("C:/work/a.txt") == "xz")
    "#
    );
    assert!(script::plan(&lua_paths(&replace), &env()).is_ok());
}

#[test]
fn preview_recognizes_profile_and_page_actions() {
    let steps = script::plan(
        r#"action("profile.next"); action("page.next"); key("A")"#,
        &env(),
    )
    .unwrap();
    assert_eq!(steps, ["profile.next", "page.next", "hotkey.a"]);
}
