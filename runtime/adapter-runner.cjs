"use strict";
// The adapter is plugin code and runs in its own process, separate from the host.
const Adapter = require(process.argv[2]);
const host = { contexts: new Map(), plugin: null };
const api = {
  output: (value) => process.send?.({ type: "output", value }),
  event: (c, name) => ({ context: c.id, event: name }),
  send: (_plugin, message) => process.send?.({ type: "dispatch", message }),
};
const adapter = new Adapter(host, api);
process.on("message", (msg) => {
  try {
    host.contexts = new Map(msg.contexts.map((c) => [c.id, c]));
    host.plugin = msg.connected ? true : null;
    if (msg.type === "call") adapter.call(msg.op, msg.arg);
    else if (msg.type === "receive") {
      const context = host.contexts.get(msg.context);
      if (context) adapter.receive(msg.event, context);
    }
  } catch (e) {
    api.output({ luaReply: true, error: String(e.message || e).slice(0, 400) });
  }
});
process.on("disconnect", () => process.exit(0));
