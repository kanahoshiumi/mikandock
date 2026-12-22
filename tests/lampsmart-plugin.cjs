"use strict";
const assert = require("node:assert/strict");
const child = require("node:child_process");
const path = require("node:path");
const plugin = path.resolve(__dirname, "../plugin-src/mikandock.lampsmart.sdPlugin");
const { argsFor } = require(path.join(plugin, "commands.cjs"));
assert.deepEqual(argsFor("white", { brightness: 0, cool: 100 }), ["white", "0", "100"]);
assert.deepEqual(argsFor("preset", { scene: "relax" }), ["preset", "relax"]);
assert.deepEqual(argsFor("rgb", { color: "ff7828" }), ["rgb", "ff7828"]);
assert.throws(() => argsFor("timer", { minutes: 0 }));
assert.throws(() => argsFor("rgb", { color: "ffffff;bad" }));
assert.throws(() => argsFor("unknown"));

let invocation, complete;
child.execFile = (file, args, options, callback) => { invocation = { file, args, options }; complete = callback; };
class Socket {
  constructor() { global.socket = this; this.readyState = 1; this.sent = []; }
  send(value) { this.sent.push(JSON.parse(value)); }
  receive(value) { this.onmessage({ data: JSON.stringify(value) }); }
}
global.WebSocket = Socket;
process.argv = ["node", "plugin.cjs", "-port", "123", "-pluginUUID", "id", "-registerEvent", "registerPlugin"];
require(path.join(plugin, "plugin.cjs"));
socket.onopen();
const event = (name, action = "on", settings = {}) => socket.receive({ event: name, action: "mikandock.lampsmart." + action, context: "ctx", payload: { settings } });
event("keyDown");
assert.equal(socket.sent.at(-1).event, "getGlobalSettings");
socket.receive({ event: "didReceiveGlobalSettings", payload: { settings: {} } });
assert.equal(socket.sent.at(-1).event, "showAlert");
event("keyDown", "white", { brightness: 20, cool: 80 });
socket.receive({ event: "didReceiveGlobalSettings", payload: { settings: { cliPath: "C:\\Lamp Smart\\lampsmart.exe" } } });
assert.deepEqual(invocation.args, ["white", "20", "80"]);
assert.equal(invocation.file, "C:\\Lamp Smart\\lampsmart.exe");
event("keyDown", "off");
assert.equal(socket.sent.at(-1).event, "showAlert");
complete(null);
assert.equal(socket.sent.at(-1).event, "showOk");
event("keyDown", "off");
socket.receive({ event: "didReceiveGlobalSettings", payload: { settings: { cliPath: "C:\\Lamp Smart\\lampsmart.exe" } } });
complete(Error("failed"));
assert.equal(socket.sent.at(-1).event, "showAlert");
console.log("LampSmart plugin tests passed");
