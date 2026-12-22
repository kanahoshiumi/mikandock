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
#[test]
fn plugin_state_can_control_lua_branches() {
    let mut r = Runner::new(
        r#"
        if discord.status().muted==false then discord.set_mute(true) end
        komorebi.cycle_workspace("next")
    "#,
        &env(),
    )
    .unwrap();
    for (reply, name, arg) in [
        (Reply::None, "discord.status", 0),
        (Reply::Json(json!({"muted":false})), "discord.set_mute", 1),
    ] {
        assert_eq!(
            r.next(reply).unwrap(),
            Some(Request::Integration {
                name: name.into(),
                arg
            })
        );
    }
    assert!(
        matches!(r.next(Reply::Bool(true)).unwrap(),Some(Request::Komorebi{args,..}) if args==["cycle-workspace","next"])
    );
}
#[test]
fn preview_rejects_invalid_integrations() {
    for src in [
        "spotify.set_volume(101)",
        "spotify.adjust_volume()",
        "discord.set_mute(1)",
        "discord.disconnect(true)",
        "discord.answer_call(true)",
        "discord.disconnect_call(1)",
        "komorebi.cycle_workspace('left')",
    ] {
        assert!(script::plan(src, &env()).is_err(), "{src}");
    }
}

#[test]
fn discord_call_actions_are_forwarded_to_plugin() {
    let mut runner =
        Runner::new("discord.answer_call(); discord.disconnect_call()", &env()).unwrap();
    for (reply, name) in [
        (Reply::None, "discord.answer_call"),
        (Reply::Bool(true), "discord.disconnect_call"),
    ] {
        assert_eq!(
            runner.next(reply).unwrap(),
            Some(Request::Integration {
                name: name.into(),
                arg: 0,
            })
        );
    }
    assert!(runner.next(Reply::Bool(true)).unwrap().is_none());
}
