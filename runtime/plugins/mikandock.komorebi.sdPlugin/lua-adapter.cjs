"use strict";
const { execFile } = require("node:child_process");
const { executable } = require("./commands.cjs");
module.exports = class KomorebiLuaAdapter {
  constructor(_host, api) { this.api = api; }
  receive() {}
  call(op, request) {
    const reply = (value, error) => this.api.output({ luaReply: true, ...(error ? { error } : { value }) });
    if (op !== "command" || !request || !Array.isArray(request.args)) return reply(null, "komorebi の要求が不正です");
    const file = executable(request.path);
    if (!file) return reply(null, "komorebic.exe が見つかりません。komorebi.set_path で指定してください");
    execFile(file, request.args, { timeout: 3000, windowsHide: true, maxBuffer: 1024 * 1024 }, (error, stdout, stderr) => {
      if (error) return reply(null, `komorebic が失敗しました: ${(stderr || error.message).slice(0, 400)}`);
      const text = stdout.replace(/^\uFEFF/, "").trim();
      if (request.json) {
        try { return reply(JSON.parse(text)); } catch (_) { return reply(null, "komorebi の状態 JSON が不正です"); }
      }
      return reply(request.args[0] === "query" ? text : true);
    });
  }
};
