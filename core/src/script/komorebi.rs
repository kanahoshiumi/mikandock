use super::{Value, text_arg};
use crate::{Result, custom};

pub(super) const FUNCTIONS: &[&str] = &[
    "focus",
    "move",
    "cycle_focus",
    "cycle_workspace",
    "workspace",
    "move_to_workspace",
    "send_to_workspace",
    "named_workspace",
    "state",
    "query",
    "toggle_monocle",
    "focus_monitor",
    "stack",
    "cycle_stack",
    "unstack",
    "promote",
    "toggle_float",
    "resize_axis",
    "retile",
];

pub(super) fn executable(path: &str) -> Result<()> {
    custom::launch(path)?;
    if !path
        .rsplit(['/', '\\'])
        .next()
        .is_some_and(|n| n.eq_ignore_ascii_case("komorebic.exe"))
    {
        return Err("komorebic.exe のフルパスを指定してください".into());
    }
    Ok(())
}

fn index(value: &Value) -> Result<String> {
    match value {
        Value::Integer(n) if (0..=255).contains(n) => Ok(n.to_string()),
        _ => Err("ワークスペースとモニターの番号は 0〜255 の整数です".into()),
    }
}

fn direction(value: &Value, cyclic: bool) -> Result<String> {
    let s = text_arg(value, 16, false)?;
    let valid = if cyclic {
        matches!(s.as_str(), "next" | "previous")
    } else {
        matches!(s.as_str(), "left" | "right" | "up" | "down")
    };
    if !valid {
        return Err("komorebi の方向指定が不正です".into());
    }
    Ok(s)
}

// Return CLI arguments and whether stdout contains JSON state.
pub(super) fn command(name: &str, args: &[Value]) -> Result<(Vec<String>, bool)> {
    let mut out = Vec::new();
    match (name, args) {
        ("focus" | "move" | "cycle_focus" | "cycle_workspace" | "stack" | "cycle_stack", [dir]) => {
            out.push(name.replace('_', "-"));
            out.push(direction(
                dir,
                matches!(name, "cycle_focus" | "cycle_workspace" | "cycle_stack"),
            )?);
        }
        ("focus_monitor", [monitor]) => {
            out.push("focus-monitor".into());
            out.push(index(monitor)?);
        }
        ("resize_axis", [axis, sizing]) => {
            let axis = text_arg(axis, 16, false)?;
            let sizing = text_arg(sizing, 16, false)?;
            if !matches!(axis.as_str(), "horizontal" | "vertical")
                || !matches!(sizing.as_str(), "increase" | "decrease")
            {
                return Err("resize_axis の軸またはサイズ指定が不正です".into());
            }
            out.extend(["resize-axis".into(), axis, sizing]);
        }
        ("workspace", [workspace]) => {
            out.push("focus-workspace".into());
            out.push(index(workspace)?);
        }
        ("workspace", [workspace, monitor]) => {
            out.push("focus-monitor-workspace".into());
            out.push(index(monitor)?);
            out.push(index(workspace)?);
        }
        ("move_to_workspace" | "send_to_workspace", [workspace]) => {
            out.push(name.replace('_', "-"));
            out.push(index(workspace)?);
        }
        ("named_workspace", [workspace]) => {
            let name = text_arg(workspace, 128, false)?;
            if name.starts_with('-') || name.chars().any(char::is_control) {
                return Err("ワークスペース名が不正です".into());
            }
            out.push("focus-named-workspace".into());
            out.push(name);
        }
        ("state", []) => return Ok((vec!["state".into()], true)),
        ("query", [query]) => {
            let query = text_arg(query, 64, false)?;
            if !matches!(
                query.as_str(),
                "focused-monitor-index"
                    | "focused-workspace-index"
                    | "focused-container-index"
                    | "focused-window-index"
                    | "focused-workspace-name"
                    | "focused-workspace-layout"
                    | "focused-container-kind"
                    | "version"
            ) {
                return Err("未対応の komorebi query です".into());
            }
            out.extend(["query".into(), query]);
        }
        ("toggle_monocle" | "toggle_float" | "unstack" | "promote" | "retile", []) => {
            out.push(name.replace('_', "-"));
        }
        _ => return Err(format!("komorebi.{name} の引数が不正です")),
    }
    Ok((out, false))
}
