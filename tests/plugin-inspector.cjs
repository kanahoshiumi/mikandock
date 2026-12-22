"use strict";
const cp = require("node:child_process"), assert = require("node:assert/strict"), http = require("node:http");
const h = cp.spawn(process.execPath, ["runtime/host.cjs", "target/mock-settings"], { stdio: ["pipe", "pipe", "inherit"] });
const timer = setTimeout(() => { h.kill(); throw Error("inspector timeout"); }, 8000);
h.stdout.setEncoding("utf8");
require("node:readline").createInterface({ input: h.stdout }).on("line", (line) => {
  const msg = JSON.parse(line);
  if (msg.error) { clearTimeout(timer); h.kill(); throw Error(msg.error); }
  if (!msg.url) return;
  http.get(msg.url, (res) => {
    let html = ""; res.setEncoding("utf8"); res.on("data", (part) => html += part);
    res.on("end", () => {
      assert.equal(res.statusCode, 200);
      assert.ok(html.includes("Test inspector"));
      assert.ok(html.includes("registerPropertyInspector"));
      clearTimeout(timer); h.stdin.end();
      console.log("inspector starts without a USB session");
    });
  }).on("error", (e) => { clearTimeout(timer); h.kill(); throw e; });
});
h.stdin.write(JSON.stringify({ plugins: [{ path: "tests/fixtures/mock-discord.sdPlugin", slots: [{ slot: 0, id: "me.amankhanna.oadiscord.togglemute", profile: "test" }] }] }) + "\n");
h.stdin.write(JSON.stringify({ inspectWhenReady: 0 }) + "\n");
