"use strict";
const { execFile } = require("node:child_process");
const path = require("node:path");
const connect = require("./client.cjs");
const { argsFor } = require("./commands.cjs");

let busy = false;
let pending = null;
connect((msg, send) => {
  if (msg.event === "didReceiveGlobalSettings") {
    if (!pending) return;
    const request = pending;
    pending = null;
    clearTimeout(request.timer);
    try {
      const file = msg.payload.settings?.cliPath?.trim();
      if (!file || !path.isAbsolute(file) || !/\.exe$/i.test(file))
        throw Error("設定で lampsmart.exe の絶対パスを指定してください");
      execFile(file, request.args, { timeout: 15000, windowsHide: true, maxBuffer: 65536 }, (error) => {
        busy = false;
        request.send(error ? "showAlert" : "showOk");
      });
    } catch (_) {
      busy = false;
      request.send("showAlert");
    }
    return;
  }
  if (!["keyDown", "dialDown", "dialRotate"].includes(msg.event)) return;
  try {
    if (busy) throw Error("送信中です");
    const args = argsFor(msg.action.split(".").pop(), msg.payload.settings || {});
    busy = true;
    const timer = setTimeout(() => {
      pending = null;
      busy = false;
      send("showAlert");
    }, 2000);
    pending = { args, send, timer };
    send("getGlobalSettings");
  } catch (_) {
    send("showAlert");
  }
});
