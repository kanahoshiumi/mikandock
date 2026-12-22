use mikandock_core::script::{self, Env, Reply, Request, Runner};
use serde_json::json;

fn env() -> Env {
    Env {
        app: "Editor.exe".into(),
        profile: "test".into(),
        count: 1,
        slot: 0,
        brightness: None,
    }
}

fn request(path: Option<&str>, args: &[&str], json: bool) -> Request {
    Request::Komorebi {
        path: path.map(str::to_owned),
        args: args.iter().map(|s| (*s).to_owned()).collect(),
        json,
    }
}

#[test]
fn komorebi_operations_yield_cli_arguments() {
    let mut runner = Runner::new(
        r#"
        komorebi.focus("left")
        komorebi.move("right")
        komorebi.cycle_focus("previous")
        komorebi.workspace(2)
        komorebi.workspace(3, 1)
        komorebi.move_to_workspace(4)
        komorebi.send_to_workspace(5)
        komorebi.named_workspace("Work")
        komorebi.toggle_monocle()
        komorebi.focus_monitor(1)
        komorebi.stack("left")
        komorebi.cycle_stack("next")
        komorebi.unstack()
        komorebi.promote()
        komorebi.toggle_float()
        komorebi.resize_axis("horizontal", "increase")
        komorebi.retile()
        local state = komorebi.state()
        assert(state.monitor == 2)
        assert(komorebi.query("version") == "1.0")
    "#,
        &env(),
    )
    .unwrap();
    let mut reply = Reply::None;
    for expected in [
        request(None, &["focus", "left"], false),
        request(None, &["move", "right"], false),
        request(None, &["cycle-focus", "previous"], false),
        request(None, &["focus-workspace", "2"], false),
        request(None, &["focus-monitor-workspace", "1", "3"], false),
        request(None, &["move-to-workspace", "4"], false),
        request(None, &["send-to-workspace", "5"], false),
        request(None, &["focus-named-workspace", "Work"], false),
        request(None, &["toggle-monocle"], false),
        request(None, &["focus-monitor", "1"], false),
        request(None, &["stack", "left"], false),
        request(None, &["cycle-stack", "next"], false),
        request(None, &["unstack"], false),
        request(None, &["promote"], false),
        request(None, &["toggle-float"], false),
        request(None, &["resize-axis", "horizontal", "increase"], false),
        request(None, &["retile"], false),
    ] {
        assert_eq!(runner.next(reply).unwrap(), Some(expected));
        reply = Reply::Bool(true);
    }
    assert_eq!(
        runner.next(reply).unwrap(),
        Some(request(None, &["state"], true))
    );
    assert_eq!(
        runner.next(Reply::Json(json!({"monitor": 2}))).unwrap(),
        Some(request(None, &["query", "version"], false))
    );
    assert_eq!(runner.next(Reply::Text("1.0".into())).unwrap(), None);
}

#[test]
fn komorebi_path_is_scoped_to_runner_and_can_be_reset() {
    let path = std::env::temp_dir().join("komorebic.exe");
    assert!(path.is_absolute());
    let path = path.to_str().unwrap();
    let escaped: String = path.bytes().map(|b| format!("\\{b:03}")).collect();
    let source = format!(
        r#"komorebi.set_path("{escaped}"); komorebi.focus("up"); komorebi.set_path(nil); komorebi.focus("down")"#
    );
    let mut runner = Runner::new(&source, &env()).unwrap();
    assert_eq!(
        runner.next(Reply::None).unwrap(),
        Some(request(Some(path), &["focus", "up"], false))
    );
    assert_eq!(
        runner.next(Reply::Bool(true)).unwrap(),
        Some(request(None, &["focus", "down"], false))
    );
    assert_eq!(runner.next(Reply::Bool(true)).unwrap(), None);
}

#[test]
fn komorebi_rejects_invalid_arguments() {
    for source in [
        "komorebi.set_path('relative.exe')",
        "komorebi.focus('diagonal')",
        "komorebi.move('invalid')",
        "komorebi.cycle_focus('invalid')",
        "komorebi.workspace(-1)",
        "komorebi.workspace(256)",
        "komorebi.workspace(1, 256)",
        "komorebi.move_to_workspace(1.5)",
        "komorebi.named_workspace('')",
        "komorebi.query('invalid')",
        "komorebi.focus_monitor(-1)",
        "komorebi.focus_monitor(256)",
        "komorebi.stack('next')",
        "komorebi.cycle_stack('left')",
        "komorebi.unstack(1)",
        "komorebi.promote(1)",
        "komorebi.toggle_float(1)",
        "komorebi.resize_axis('diagonal', 'increase')",
        "komorebi.resize_axis('vertical', 'invalid')",
        "komorebi.retile(1)",
    ] {
        assert!(script::plan(source, &env()).is_err(), "{source}");
    }
}
