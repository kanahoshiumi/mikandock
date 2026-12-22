"use strict";
const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const readline = require("node:readline");

const host = spawn(process.execPath, ["runtime/host.cjs", "target/mock-image-settings"], {
  stdio: ["pipe", "pipe", "inherit"],
});
const configure = (profile) => host.stdin.write(JSON.stringify({
  plugins: [{ path: "tests/fixtures/mock-discord.sdPlugin", slots: [
    { slot: 0, id: "me.amankhanna.oadiscord.togglemute", profile },
  ] }],
}) + "\n");
let stage = 0;
const timer = setTimeout(() => { host.kill(); process.exitCode = 1; console.error("image test timed out"); }, 5000);
readline.createInterface({ input: host.stdout }).on("line", (line) => {
  const msg = JSON.parse(line);
  if (!msg.image) return;
  assert.equal(msg.slot, 0);
  if (stage === 0) {
    assert.equal(msg.profile, "first");
    stage = 1;
    configure("second");
  } else if (msg.profile === "second") {
    clearTimeout(timer);
    host.stdin.end();
    console.log("plugin images retain their profile identity");
  }
});
configure("first");
