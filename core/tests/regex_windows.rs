use mikandock_core::script::{self, Env, Reply, Request, Runner, WindowInfo};

fn env() -> Env {
    Env {
        app: "Editor.exe".into(),
        profile: "test".into(),
        count: 1,
        slot: 0,
        brightness: None,
    }
}

#[test]
fn window_app_id_can_be_unavailable() {
    let mut runner = Runner::new("assert(windows()[1].app_id == nil)", &env()).unwrap();
    assert_eq!(runner.next(Reply::None).unwrap(), Some(Request::Windows));
    assert_eq!(
        runner
            .next(Reply::Windows(vec![WindowInfo {
                id: "window-1".into(),
                title: "Document".into(),
                app: "Editor.exe".into(),
                app_id: None,
                pid: 123,
                focused: false,
                minimized: false,
            }]))
            .unwrap(),
        None
    );
}

#[test]
fn regex_matches_finds_and_replaces() {
    let source = r#"
        assert(regex.is_match("[0-9]+", "item 123"))
        assert(not regex.is_match("^[0-9]+$", "item 123"))
        assert(regex.find("[0-9]+", "item 123") == "123")
        assert(regex.find("[0-9]+", "item") == nil)
        local groups = regex.captures("([a-z]+)([0-9]+)", "a1")
        assert(groups[1] == "a1" and groups[2] == "a" and groups[3] == "1")
        assert(regex.replace("[0-9]+", "item 123", "456") == "item 456")
        assert(regex.replace("([a-z]+)([0-9]+)", "a1 b2", "$2-$1") == "1-a 2-b")
    "#;
    script::plan(source, &env()).unwrap();
}

#[test]
fn windows_preview_returns_a_table() {
    script::plan(
        "assert(#windows() == 0); assert(not focus_window('missing'))",
        &env(),
    )
    .unwrap();
}

#[test]
fn window_requests_pass_info_and_focus_result_to_lua() {
    let mut runner = Runner::new(
        r#"
        local list = windows()
        assert(#list == 1)
        local w = list[1]
        assert(w.id == "window-1" and w.title == "Document" and w.app == "Editor.exe")
        assert(w.app_id == "Example.Editor")
        assert(w.pid == 123 and not w.focused and w.minimized)
        assert(focus_window(w.id))
        key("A")
        "#,
        &env(),
    )
    .unwrap();
    assert_eq!(runner.next(Reply::None).unwrap(), Some(Request::Windows));
    assert_eq!(
        runner
            .next(Reply::Windows(vec![WindowInfo {
                id: "window-1".into(),
                title: "Document".into(),
                app: "Editor.exe".into(),
                app_id: Some("Example.Editor".into()),
                pid: 123,
                focused: false,
                minimized: true,
            }]))
            .unwrap(),
        Some(Request::FocusWindow("window-1".into()))
    );
    assert_eq!(
        runner.next(Reply::Bool(true)).unwrap(),
        Some(Request::Operation("hotkey.a".into()))
    );
    assert_eq!(runner.next(Reply::None).unwrap(), None);
}

#[test]
fn failed_focus_can_be_handled_without_sending_keys() {
    let mut runner = Runner::new("if focus_window('missing') then key('A') end", &env()).unwrap();
    assert_eq!(
        runner.next(Reply::None).unwrap(),
        Some(Request::FocusWindow("missing".into()))
    );
    assert_eq!(runner.next(Reply::Bool(false)).unwrap(), None);
}

#[test]
fn invalid_regex_and_window_arguments_are_rejected() {
    for source in [
        "regex.is_match('(', 'text')",
        "regex.find('(?=a)', 'a')",
        "regex.is_match('x', string.rep('x', 65537))",
        "regex.replace('x', 'x', string.rep('x', 257))",
        "windows('extra')",
        "focus_window('')",
        "focus_window('a' .. string.char(0))",
    ] {
        assert!(script::plan(source, &env()).is_err(), "{source}");
    }
}
