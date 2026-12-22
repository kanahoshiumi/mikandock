"use strict";
// Discord credentials are encrypted by Windows for the current user.
const fs = require("node:fs");
const path = require("node:path");
const { spawnSync } = require("node:child_process");

function protect(data, decrypt) {
  if (process.platform !== "win32")
    throw Error("認証情報の保護はWindowsのみ対応しています");
  const script = [
    "$ErrorActionPreference = 'Stop'",
    "Add-Type -AssemblyName System.Security",
    "$bytes = [Convert]::FromBase64String([Console]::In.ReadToEnd())",
    decrypt
      ? "$result = [Security.Cryptography.ProtectedData]::Unprotect($bytes, $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)"
      : "$result = [Security.Cryptography.ProtectedData]::Protect($bytes, $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)",
    "[Console]::Out.Write([Convert]::ToBase64String($result))",
  ].join("; ");
  const shell = path.join(
    process.env.SystemRoot,
    "System32",
    "WindowsPowerShell",
    "v1.0",
    "powershell.exe",
  );
  const result = spawnSync(
    shell,
    ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", script],
    {
      input: data.toString("base64"),
      encoding: "utf8",
      windowsHide: true,
      timeout: 10000,
      maxBuffer: 2 * 1024 * 1024,
    },
  );
  if (result.status !== 0 || result.error)
    throw Error("Discord認証情報の保護処理に失敗しました");
  return Buffer.from(result.stdout.trim(), "base64");
}

exports.read = (file) => {
  if (!fs.existsSync(file)) return {};
  return JSON.parse(protect(fs.readFileSync(file), true).toString("utf8"));
};
exports.save = (file, value) => {
  const json = Buffer.from(JSON.stringify(value), "utf8");
  if (json.length > 1048576) throw Error("Discord設定が大きすぎます");
  const encrypted = protect(json, false);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file + ".tmp", encrypted, { mode: 0o600 });
  fs.renameSync(file + ".tmp", file);
};
