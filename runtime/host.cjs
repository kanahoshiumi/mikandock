"use strict";
const fs = require("node:fs");
const path = require("node:path");
const http = require("node:http");
const { spawn, fork } = require("node:child_process");
const { randomUUID } = require("node:crypto");
const { WebSocketServer } = require("ws");
const { createCanvas, loadImage } = require("@napi-rs/canvas");
const protectedSettings = require("./protected-settings.cjs");
const root = process.argv[2];
const output = (data) => process.stdout.write(JSON.stringify(data) + "\n");
const error = (e) => output({ error: String(e.message || e).slice(0, 400) });
const token = () => randomUUID().replaceAll("-", "");
const device = token();
const info = {
  application: {
    language: "ja",
    platform:
      process.platform === "win32"
        ? "windows"
        : process.platform === "darwin"
          ? "mac"
          : "linux",
    platformVersion: require("node:os").release(),
    version: "7.1.0.0",
    font: "Segoe UI",
  },
  colors: {},
  devicePixelRatio: 1,
  devices: [
    {
      id: device,
      name: "mikandock N3",
      size: { columns: 3, rows: 2 },
      type: 7,
    },
  ],
};
function read(file, fallback) {
  if (!fs.existsSync(file)) return fallback;
  return JSON.parse(fs.readFileSync(file, "utf8").replace(/^\uFEFF/, ""));
}
function save(file, value) {
  const data = JSON.stringify(value);
  if (data.length > 1048576) throw Error("設定が1 MiBを超えています");
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file + ".tmp", data);
  fs.renameSync(file + ".tmp", file);
}
function local(dir, name) {
  const file = path.resolve(dir, name);
  if (!file.startsWith(dir + path.sep)) throw Error("プラグイン外のパスです");
  return file;
}
function send(ws, obj) {
  if (ws?.readyState === 1 && ws.bufferedAmount < 4194304)
    ws.send(JSON.stringify(obj));
}
function event(c, name, extra = {}) {
  return {
    event: name,
    action: c.action.UUID,
    context: c.id,
    device,
    payload: {
      settings: c.settings,
      controller: c.controller,
      coordinates: c.coordinates,
      state: c.state,
      isInMultiAction: false,
      ...extra,
    },
  };
}
async function draw(c) {
  if (c.slot >= 6 || c.timer) return;
  c.timer = setTimeout(async () => {
    c.timer = null;
    const rev = ++c.revision;
    try {
      const canvas = createCanvas(144, 144),
        ctx = canvas.getContext("2d");
      ctx.fillStyle = "#172639";
      ctx.fillRect(0, 0, 144, 144);
      const state = c.action.States?.[c.state] || {};
      const override = c.overrides?.[c.state];
      let src = override?.image || c.image || state.Image || c.action.Icon;
      if (src) {
        if (src.startsWith("data:image/")) {
          const [head, ...body] = src.split(",");
          src = head.endsWith(";base64")
            ? Buffer.from(body.join(","), "base64")
            : Buffer.from(decodeURIComponent(body.join(",")));
        } else {
          const file = local(c.host.dir, src);
          const found = ["", ".png", ".svg", ".jpg", "@2x.png"]
            .map((ext) => file + ext)
            .find((f) => fs.existsSync(f) && fs.statSync(f).isFile());
          src = found && fs.readFileSync(found);
        }
        if (src) ctx.drawImage(await loadImage(src), 0, 0, 144, 144);
      }
      const title =
        c.alert ||
        (override?.title ?? c.title ?? state.Title ?? (!src && c.action.Name));
      if (title && (state.ShowTitle !== false || c.alert)) {
        const lines = String(title).split("\n").slice(0, 4);
        const size = Math.min(36, Math.max(18, (state.FontSize || 14) * 2));
        ctx.font = "bold " + size + 'px "Segoe UI","Yu Gothic UI",sans-serif';
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillStyle = state.TitleColor || "white";
        ctx.shadowColor = "black";
        ctx.shadowBlur = 5;
        const y =
          state.TitleAlignment === "top"
            ? 6
            : state.TitleAlignment === "bottom"
              ? 138 - size * lines.length
              : 72 - (size * lines.length) / 2;
        lines.forEach((line, i) =>
          ctx.fillText(line, 72, y + (i + 0.5) * size, 138),
        );
      }
      if (rev === c.revision && c.host.live && c.active) {
        const image = canvas.toBuffer("image/png").toString("base64");
        if (image !== c.last) {
          output({ slot: c.slot, profile: c.profile, image });
          c.last = image;
        }
      }
    } catch (e) {
      error(e);
    }
  }, 20);
}
class Host {
  constructor(spec) {
    this.dir = path.resolve(spec.path);
    this.bundled = spec.bundled === true;
    this.manifest = read(local(this.dir, "manifest.json"));
    const m = this.manifest;
    this.uuid = token();
    this.info = {
      ...info,
      plugin: { uuid: m.UUID, version: m.Version || "1.0.0.0" },
    };
    this.protectedGlobal = m.Mikandock?.ProtectGlobalSettings === true;
    if (m.Mikandock?.LuaAdapter) {
      const adapterPath = local(this.dir, m.Mikandock.LuaAdapter);
      this.luaAdapter = fork(path.join(__dirname, "adapter-runner.cjs"), [adapterPath], {
        cwd: this.dir, windowsHide: true, stdio: ["ignore", "ignore", "ignore", "ipc"],
      });
      this.luaAdapter.on("error", error);
      this.luaAdapter.on("message", (message) => {
        if (message.type === "output") output(message.value);
        if (message.type === "dispatch") {
          const c = this.contexts.get(message.message.context);
          if (c && ["keyDown", "keyUp"].includes(message.message.event))
            send(this.plugin, event(c, message.message.event));
        }
      });
    }
    this.global = path.join(
      root,
      m.UUID,
      this.protectedGlobal ? "global.dpapi" : "global.json",
    );
    this.contexts = new Map();
    this.queue = [];
    this.pressed = [];
    this.live = true;
    this.restartCount = 0;
    this.setSlots(spec.slots);
    this.server = http.createServer((req, res) => this.page(req, res));
    this.wss = new WebSocketServer({
      server: this.server,
      maxPayload: 4194304,
    });
    this.wss.on("connection", (ws) => this.connect(ws));
    this.server.on("error", error);
    this.server.listen(0, "127.0.0.1", () => {
      if (!this.live) return;
      this.port = this.server.address().port;
      try {
        this.start();
      } catch (e) {
        error(e);
      }
    });
  }
  setSlots(slots) {
    const kept = new Set();
    this.queue = [];
    for (const { slot, id, profile } of slots) {
      const action = this.manifest.Actions.find((a) => a.UUID === id);
      if (!action) continue;
      const dial = slot >= 12 || (slot >= 6 && slot < 9);
      const controller =
        dial && action.Controllers?.some((x) => x.toLowerCase() === "encoder")
          ? "Encoder"
          : "Keypad";
      const column = dial
        ? slot >= 12
          ? Math.floor((slot - 12) / 2)
          : slot - 6
        : slot % 3;
      const key = controller === "Encoder" ? "dial" + column : "key" + slot;
      let c = [...this.contexts.values()].find(
        (x) => x.key === key && x.action.UUID === id && x.profile === profile,
      );
      if (c) {
        if (!kept.has(c.id)) c.slots = [];
        kept.add(c.id);
        c.slots.push(slot);
        c.slot = c.slots[0];
        c.last = null;
        draw(c);
        continue;
      }
      const profileId = require("node:crypto")
        .createHash("sha256")
        .update(String(profile))
        .digest("hex")
        .slice(0, 24);
      const file = path.join(
        root,
        this.manifest.UUID,
        profileId + "-" + key + "-" + id + ".json",
      );
      c = {
        id: token(),
        key,
        profile,
        active: true,
        slot,
        slots: [slot],
        host: this,
        action,
        file,
        controller,
        coordinates: { column, row: dial ? 0 : Math.floor(slot / 3) },
        state: 0,
        settings: read(file, action.Settings || {}),
        revision: 0,
      };
      this.contexts.set(c.id, c);
      kept.add(c.id);
      if (this.plugin) send(this.plugin, event(c, "willAppear"));
      draw(c);
    }
    for (const c of this.contexts.values()) {
      if (kept.has(c.id)) continue;
      c.active = false;
      clearTimeout(c.timer);
      clearTimeout(c.reset);
      send(this.plugin, event(c, "willDisappear"));
      if (this.selected === c) {
        this.pi?.terminate();
        this.pi = null;
        this.selected = null;
        this.secret = null;
      }
      this.contexts.delete(c.id);
    }
  }
  start() {
    const m = this.manifest;
    const target = {
      "win32:x64": "x86_64-pc-windows-msvc",
      "darwin:x64": "x86_64-apple-darwin",
      "darwin:arm64": "aarch64-apple-darwin",
      "linux:x64": "x86_64-unknown-linux-gnu",
      "linux:arm64": "aarch64-unknown-linux-gnu",
    }[process.platform + ":" + process.arch];
    const file = local(
      this.dir,
      m.CodePaths?.[target] ||
        (process.platform === "win32" ? m.CodePathWin : process.platform === "darwin" ? m.CodePathMac : m.CodePathLin) || m.CodePath,
    );
    if (!fs.statSync(file).isFile()) throw Error("CodePath が不正です");
    const js = /\.[cm]?js$/i.test(file);
    if (
      !js &&
      (process.platform === "win32"
        ? !/\.exe$/i.test(file)
        : /\.html?$/i.test(file))
    )
      throw Error("未対応の実行形式 " + path.basename(file));
    const args = [
      "-port",
      String(this.port),
      "-pluginUUID",
      this.uuid,
      "-registerEvent",
      "registerPlugin",
      "-info",
      JSON.stringify(this.info),
    ];
    this.child = spawn(
      js ? process.execPath : file,
      js ? [file, ...args] : args,
      { cwd: this.dir, windowsHide: true, stdio: "ignore" },
    );
    this.child.on("error", error);
    this.child.on("exit", () => {
      if (!this.live) return;
      error(m.Name + " が終了しました");
      if (this.protectedGlobal && this.restartCount < 3) {
        this.restartCount++;
        this.restartTimer = setTimeout(() => {
          if (!this.live) return;
          try {
            this.start();
          } catch (e) {
            error(e);
          }
        }, 1500);
      }
    });
  }
  connect(ws) {
    const timeout = setTimeout(() => ws.terminate(), 5000);
    ws.on("error", () => ws.terminate());
    ws.on("close", () => {
      clearTimeout(timeout);
      if (this.plugin === ws) this.plugin = null;
      if (this.plugin === null) {
        for (const c of this.contexts.values()) c.known = false;
      }
      if (this.pi === ws) {
        this.pi = null;
        send(
          this.plugin,
          event(this.selected, "propertyInspectorDidDisappear"),
        );
      }
    });
    ws.on("message", (buf) => {
      try {
        const msg = JSON.parse(buf);
        if (ws !== this.plugin && ws !== this.pi) {
          if (
            msg.event === "registerPlugin" &&
            msg.uuid === this.uuid &&
            !this.plugin
          ) {
            this.plugin = ws;
            send(ws, {
              event: "deviceDidConnect",
              device,
              deviceInfo: info.devices[0],
            });
            for (const c of this.contexts.values())
              send(ws, event(c, "willAppear"));
            this.queue.splice(0).forEach((v) => send(ws, v));
          } else if (
            msg.event === "registerPropertyInspector" &&
            this.selected &&
            msg.uuid === this.selected.id
          ) {
            this.pi?.terminate();
            this.pi = ws;
            send(
              this.plugin,
              event(this.selected, "propertyInspectorDidAppear"),
            );
            send(ws, event(this.selected, "didReceiveSettings"));
          } else return ws.terminate();
          clearTimeout(timeout);
        } else this.receive(ws, msg);
      } catch (e) {
        error(e);
      }
    });
  }
  receive(ws, msg) {
    const { event: name, payload: p, context } = msg;
    if (name === "getGlobalSettings" || name === "setGlobalSettings") {
      if (name === "setGlobalSettings") {
        if (this.protectedGlobal && p.error) {
          for (const c of this.contexts.values()) c.known = false;
        }
        if (this.protectedGlobal) protectedSettings.save(this.global, p);
        else save(this.global, p);
      }
      const reply = {
        event: "didReceiveGlobalSettings",
        id: msg.id,
        payload: {
          settings: this.protectedGlobal
            ? protectedSettings.read(this.global)
            : read(this.global, {}),
        },
      };
      send(ws, reply);
      if (name === "setGlobalSettings")
        send(ws === this.pi ? this.plugin : this.pi, reply);
      return;
    }
    if (name === "openUrl" && /^https?:\/\//i.test(p.url))
      return output({ url: p.url });
    const c = this.contexts.get(context);
    if (!c || (ws === this.pi && c !== this.selected)) return;
    if (
      (name === "setImage" || name === "setTitle") &&
      Number.isInteger(p.state)
    ) {
      if (p.state < 0 || p.state >= c.action.States?.length || p.target === 2)
        return;
      const override = ((c.overrides ??= {})[p.state] ??= {});
      if (name === "setImage") override.image = p.image;
      else override.title = p.title;
      return draw(c);
    }
    switch (name) {
      case "getSettings":
        return send(ws, { ...event(c, "didReceiveSettings"), id: msg.id });
      case "setSettings":
        save(c.file, p);
        c.settings = p;
        if (ws !== this.plugin)
          send(this.plugin, event(c, "didReceiveSettings"));
        if (c === this.selected) send(this.pi, event(c, "didReceiveSettings"));
        return;
      case "sendToPlugin":
        return send(this.plugin, { ...msg, action: c.action.UUID, device });
      case "sendToPropertyInspector":
        if (c === this.selected) send(this.pi, msg);
        return;
      case "setState":
        if (
          !Number.isInteger(p.state) ||
          p.state < 0 ||
          p.state >= c.action.States?.length
        )
          return;
        c.state = p.state;
        c.known = true;
        this.adapterMessage({ type: "receive", event: name, context: c.id });
        break;
      case "setImage":
        if (p.target === 2) return;
        c.image = p.image;
        break;
      case "setTitle":
        if (p.target === 2) return;
        c.title = p.title;
        break;
      case "showAlert":
      case "showOk":
        this.adapterMessage({ type: "receive", event: name, context: c.id });
        c.alert = name === "showOk" ? "OK" : "!";
        clearTimeout(c.reset);
        c.reset = setTimeout(() => {
          c.alert = null;
          draw(c);
        }, 1000);
        break;
      default:
        return;
    }
    draw(c);
  }
  input(slot, down) {
    const c = [...this.contexts.values()].find((x) => x.slots.includes(slot));
    if (slot >= 6 && slot < 9) this.pressed[slot - 6] = down;
    if (!c) return;
    const dial = c.controller === "Encoder";
    const rotate = dial && slot >= 12;
    const name = rotate
      ? "dialRotate"
      : (dial ? "dial" : "key") + (down ? "Down" : "Up");
    const extra = rotate
      ? {
          ticks: slot % 2 ? 1 : -1,
          pressed: !!this.pressed?.[c.coordinates.column],
        }
      : {};

    if (!dial && c.action.States?.length === 2) {
      extra.userDesiredState = 1 - c.state;
      if (!down && !c.action.DisableAutomaticStates) {
        c.state = extra.userDesiredState;
        draw(c);
      }
    }
    const message = event(c, name, extra);
    if (this.plugin) send(this.plugin, message);
    else if (this.queue.length < 64) this.queue.push(message);
    if (slot >= 12 && !dial && down) this.input(slot, false);
  }
  adapterMessage(message) {
    if (!this.luaAdapter?.connected) return false;
    this.luaAdapter.send({ ...message, connected: !!this.plugin,
      contexts: [...this.contexts.values()].map(({ id, slots, known, state }) => ({ id, slots, known, state })) });
    return true;
  }
  inspect(slot) {
    const c = [...this.contexts.values()].find((x) => x.slots.includes(slot));
    if (!c) return false;
    const file =
      c.action.PropertyInspectorPath || this.manifest.PropertyInspectorPath;
    if (!file || !this.port) throw Error("設定画面がないか、起動中です");
    this.pi?.terminate();
    this.pi = null;
    this.selected = c;
    this.secret = token();
    this.pagePath = path
      .relative(this.dir, local(this.dir, file))
      .split(path.sep)
      .join("/");
    output({
      url:
        "http://127.0.0.1:" +
        this.port +
        "/" +
        this.secret +
        "/" +
        this.pagePath,
    });
    return true;
  }
  page(req, res) {
    try {
      const prefix = "/" + this.secret + "/";
      if (
        !this.secret ||
        req.headers.host !== "127.0.0.1:" + this.port ||
        !req.url.startsWith(prefix)
      )
        throw Error();
      const name = decodeURIComponent(
        req.url.split("?")[0].slice(prefix.length),
      );
      const file = local(this.dir, name);
      const type =
        {
          ".html": "text/html",
          ".js": "text/javascript",
          ".mjs": "text/javascript",
          ".css": "text/css",
          ".svg": "image/svg+xml",
          ".json": "application/json",
          ".png": "image/png",
        }[path.extname(file)] || "application/octet-stream";
      let data = fs.readFileSync(file);
      if (name === this.pagePath) {
        const c = this.selected;
        const args = [
          String(this.port),
          c.id,
          "registerPropertyInspector",
          JSON.stringify(this.info),
          JSON.stringify(event(c, "willAppear")),
        ];
        data =
          data.toString() +
          '<script>addEventListener("load",()=>connectElgatoStreamDeckSocket(...' +
          JSON.stringify(args).replaceAll("<", "\\u003c") +
          "))</script>";
      }
      res.writeHead(200, {
        "Content-Type": type + "; charset=utf-8",
        "Cache-Control": "no-store",
        "Referrer-Policy": "no-referrer",
      });
      res.end(data);
    } catch {
      res.writeHead(404);
      res.end();
    }
  }
  stop() {
    this.live = false;
    clearTimeout(this.restartTimer);
    for (const c of this.contexts.values())
      send(this.plugin, event(c, "willDisappear"));
    send(this.plugin, { event: "deviceDidDisconnect", device });
    this.luaAdapter?.kill();
    this.server.close();
    this.server.closeAllConnections();
    for (const ws of this.wss.clients) ws.close();
    setTimeout(() => {
      for (const ws of this.wss.clients) ws.terminate();
      this.child?.kill();
    }, 250);
  }
}
const hosts = [];
const lines = require("node:readline").createInterface({
  input: process.stdin,
});
lines.on("line", (line) => {
  try {
    const msg = JSON.parse(line);
    if (msg.plugins) {
      const keep = new Set();
      for (const spec of msg.plugins) {
        try {
          let h = hosts.find((h) => h.dir === path.resolve(spec.path));
          if (h) h.setSlots(spec.slots);
          else {
            h = new Host(spec);
            hosts.push(h);
          }
          keep.add(h);
        } catch (e) {
          error(e);
        }
      }
      for (let i = hosts.length - 1; i >= 0; i--) {
        if (!keep.has(hosts[i])) {
          hosts[i].stop();
          hosts.splice(i, 1);
        }
      }
    } else if (msg.luaPlugin) {
      const h = hosts.find((h) => h.manifest.Mikandock?.LuaNamespace === msg.luaPlugin.namespace);
      if (!h?.adapterMessage({ type: "call", op: msg.luaPlugin.op, arg: msg.luaPlugin.arg }))
        output({ luaReply: true, error: "プラグインが起動していません" });
    } else if (msg.inspectWhenReady !== undefined) {
      const deadline = Date.now() + 10000;
      const open = () => {
        const h = hosts.find((h) => [...h.contexts.values()].some((c) => c.slots.includes(msg.inspectWhenReady)));
        if (!h?.live) return;
        if (h.port && h.plugin) {
          try { h.inspect(msg.inspectWhenReady); } catch (e) { error(e); }
        } else if (Date.now() < deadline) setTimeout(open, 100);
        else error("プラグインの設定画面を起動できませんでした");
      };
      open();
    } else if (msg.inspect !== undefined) {
      if (!hosts.some((h) => h.inspect(msg.inspect)))
        error("現在表示中の操作を選択してください");
    } else for (const host of hosts) host.input(msg.slot, msg.down);
  } catch (e) {
    error(e);
  }
});
lines.on("close", () => {
  for (const host of hosts) host.stop();
});
process.stdout.on("error", () => lines.close());
