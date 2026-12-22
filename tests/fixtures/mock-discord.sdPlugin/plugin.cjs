if (process.env.MIKANDOCK_TEST_MARKER)
  require("node:fs").appendFileSync(
    process.env.MIKANDOCK_TEST_MARKER,
    "start\n",
  );
const a = process.argv;
const w = new WebSocket("ws://127.0.0.1:" + a[3]);
const state = {};
w.onopen = () => w.send(JSON.stringify({ event: a[7], uuid: a[5] }));
w.onmessage = (e) => {
  const m = JSON.parse(e.data);
  if (m.event === "willAppear") {
    state[m.context] = 0;
    w.send(
      JSON.stringify({
        event: "setState",
        context: m.context,
        payload: { state: 0 },
      }),
    );
  }
  if (m.event === "keyUp") {
    state[m.context] = 1 - state[m.context];
    w.send(
      JSON.stringify({
        event: "setState",
        context: m.context,
        payload: { state: state[m.context] },
      }),
    );
  }
};
