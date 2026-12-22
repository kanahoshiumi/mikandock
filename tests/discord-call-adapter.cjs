"use strict";
const assert = require("node:assert/strict");
const Adapter = require("../runtime/plugins/me.amankhanna.oadiscord.sdPlugin/lua-adapter.cjs");

const contexts = new Map([
  ["answer", { id: "answer", slots: [20] }],
  ["disconnect", { id: "disconnect", slots: [21] }],
]);
const sent = [], replies = [];
const host = { plugin: {}, contexts };
const adapter = new Adapter(host, {
  event: (context, event) => ({ context: context.id, event }),
  send: (_, event) => sent.push(event),
  output: (reply) => replies.push(reply),
});

for (const [op, id] of [["answer_call", "answer"], ["disconnect_call", "disconnect"]]) {
  sent.length = replies.length = 0;
  adapter.call(op);
  assert.deepEqual(sent, [
    { context: id, event: "keyDown" },
    { context: id, event: "keyUp" },
  ]);
  adapter.call(op);
  assert.match(replies.pop().error, /進行中/);
  adapter.receive("showOk", { id: "other" });
  assert.equal(replies.length, 0);
  adapter.receive("showOk", { id });
  assert.deepEqual(replies.pop(), { luaReply: true, value: true });
  adapter.call(op);
  adapter.receive("showAlert", { id });
  assert.match(replies.pop().error, /受け付けません/);
}
host.plugin = null;
adapter.call("answer_call");
assert.match(replies.pop().error, /起動していません/);
console.log("Discord call adapter tests passed");
