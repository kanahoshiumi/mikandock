"use strict";
const fs = require("node:fs");
const path = require("node:path");

function executable(configured) {
  if (configured) return configured;
  return (process.env.PATH || "").split(path.delimiter)
    .filter((dir) => path.isAbsolute(dir))
    .map((dir) => path.join(dir, "komorebic.exe"))
    .find((file) => fs.existsSync(file));
}
function argsFor(action, ticks, settings) {
  const dials = { workspace: "toggle_monocle", focus: "promote", stack: "unstack" };
  if (action.endsWith("-dial")) {
    const kind = action.slice(0, -5);
    if (!(kind in dials)) throw Error("不明な操作");
    action = ticks ? "cycle_" + kind + (ticks < 0 ? "_previous" : "_next") : dials[kind];
  }
  if (["workspace", "move_to_workspace", "send_to_workspace", "focus_monitor"].includes(action)) {
    const number = Number(settings.number ?? 0);
    if (!Number.isInteger(number) || number < 0 || number > 255) throw Error("番号が不正です");
    return [action === "workspace" ? "focus-workspace" : action.replaceAll("_", "-"), String(number)];
  }
  if (["toggle_monocle", "toggle_float", "retile", "promote", "unstack"].includes(action))
    return [action.replaceAll("_", "-")];
  const match = /^(focus|move|stack|cycle_focus|cycle_workspace|cycle_stack)_(left|right|up|down|previous|next)$/.exec(action);
  if (!match || (match[1].startsWith("cycle_") !== ["previous", "next"].includes(match[2])))
    throw Error("不明な操作");
  return [match[1].replaceAll("_", "-"), match[2]];
}
module.exports = { executable, argsFor };
