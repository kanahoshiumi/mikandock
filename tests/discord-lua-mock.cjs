const fs = require("node:fs"),
  path = require("node:path");
const marker = path.resolve("target/discord-lua-mock-starts");
fs.writeFileSync(marker, "");
process.env.MIKANDOCK_TEST_MARKER = marker;
const cp = require("node:child_process"),
  assert = require("node:assert");
const h = cp.spawn(process.execPath, ["runtime/host.cjs", "target/mock-data"], {
  stdio: ["pipe", "pipe", "inherit"],
});
const send = (v) => h.stdin.write(JSON.stringify(v) + "\n");
let step = 0;
const ops = [
  ["status", 0],
  ["set_mute", 1],
  ["status", 0],
  ["set_mute", 0],
  ["set_deafen", 1],
  ["set_mute", 0],
];
function next() {
  const [op, arg] = ops[step];
  send({ luaPlugin: { namespace: "discord", op, arg } });
}
require("node:readline")
  .createInterface({ input: h.stdout })
  .on("line", (line) => {
    const v = JSON.parse(line);
    if (!v.luaReply) return;
    if (step === 0)
      assert.deepStrictEqual(v.value, {
        available: true,
        muted: false,
        deafened: false,
      });
    if (step === 2) assert.equal(v.value.muted, true);
    if (step === 3) {
      send({
        plugins: [
          {
            path: "tests/fixtures/mock-discord.sdPlugin",
            slots: [
              {
                slot: 18,
                id: "me.amankhanna.oadiscord.togglemute",
                profile: "t",
              },
              {
                slot: 19,
                id: "me.amankhanna.oadiscord.toggledeafen",
                profile: "t",
              },
            ],
          },
        ],
      });
    }
    if (step === 5) assert(v.error.includes("区別"));
    if (++step === ops.length) {
      assert.equal(
        fs.readFileSync(marker, "utf8").trim().split("\n").length,
        1,
      );
      console.log("Lua RPC bridge and profile switching OK");
      h.stdin.end();
    } else next();
  });
send({
  plugins: [
    {
      path: "tests/fixtures/mock-discord.sdPlugin",
      slots: [
        { slot: 18, id: "me.amankhanna.oadiscord.togglemute", profile: "t" },
        { slot: 19, id: "me.amankhanna.oadiscord.toggledeafen", profile: "t" },
      ],
    },
  ],
});
setTimeout(next, 800);
setTimeout(() => {
  if (step !== ops.length) {
    console.error("timeout", step);
    h.kill();
    process.exitCode = 1;
  }
}, 5000);
