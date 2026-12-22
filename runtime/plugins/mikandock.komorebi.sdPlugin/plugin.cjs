"use strict";
const { execFile } = require("node:child_process");
const connect = require("./client.cjs");
const { executable, argsFor } = require("./commands.cjs");
connect((msg, send) => {
  if (!["keyDown", "dialDown", "dialRotate"].includes(msg.event)) return;
  try {
    const file = executable();
    if (!file) throw Error("komorebic.exe が見つかりません");
    const args = argsFor(msg.action.split(".").pop(), msg.payload.ticks, msg.payload.settings || {});
    execFile(file, args, { timeout: 3000, windowsHide: true, maxBuffer: 1024 * 1024 }, (error) => {
      if (error) send("showAlert");
      else send("showOk");
    });
  } catch (_) {
    send("showAlert");
  }
});

