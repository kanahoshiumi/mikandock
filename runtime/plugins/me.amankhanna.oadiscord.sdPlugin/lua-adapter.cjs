"use strict";
// Discord-specific translation of Lua requests into OpenAction key events.
module.exports = class DiscordLuaAdapter {
  constructor(host, api) { this.host = host; this.api = api; }
  receive(name, c) {
    if (!this.pending || this.pending.context !== c.id) return;
    if (name === "showOk" && this.pending.action) {
      clearTimeout(this.pending.timer); this.pending = null;
      return this.api.output({ luaReply: true, value: true });
    }
    if (name === "setState" && c.state === this.pending.target) {
      clearTimeout(this.pending.timer); this.pending = null;
      this.api.output({ luaReply: true, value: true });
    } else if (name === "showAlert") {
      clearTimeout(this.pending.timer); this.pending = null;
      this.api.output({ luaReply: true, error: "Discord が操作を受け付けませんでした" });
    }
  }
  call(op, arg) {
    if (op === "answer_call" || op === "disconnect_call") {
      if (this.pending) return this.api.output({ luaReply: true, error: "Discord の操作が進行中です" });
      const slot = op === "answer_call" ? 20 : 21;
      const c = [...this.host.contexts.values()].find((item) => item.slots.includes(slot));
      if (!this.host.plugin || !c) return this.api.output({ luaReply: true, error: "Discord プラグインが起動していません" });
      const timer = setTimeout(() => {
        this.pending = null;
        this.api.output({ luaReply: true, error: "Discord の応答を確認できません" });
      }, 5000);
      this.pending = { context: c.id, action: true, timer };
      this.api.send(this.host.plugin, this.api.event(c, "keyDown"));
      this.api.send(this.host.plugin, this.api.event(c, "keyUp"));
      return;
    }
    const mute = [...this.host.contexts.values()].find((c) => c.slots.includes(18));
    const deaf = [...this.host.contexts.values()].find((c) => c.slots.includes(19));
    if (!mute || !deaf)
      return this.api.output({
        luaReply: true,
        error: "Discord のLua操作を開始できません",
      });
    if (op === "status") {
      if (!this.host.plugin || !mute.known || !deaf.known)
        return this.api.output({ luaReply: true, value: { available: false } });
      return this.api.output({
        luaReply: true,
        value: {
          available: true,
          muted: deaf.state === 1 ? null : mute.state === 1,
          deafened: deaf.state === 1,
        },
      });
    }
    if (!this.host.plugin || !mute.known || !deaf.known)
      return this.api.output({
        luaReply: true,
        error: "Discord が未認可か、音声状態を取得できません",
      });
    if (
      !["toggle_mute", "toggle_deafen", "set_mute", "set_deafen"].includes(op)
    )
      return this.api.output({
        luaReply: true,
        error: "このDiscord操作はRPCに対応していません",
      });
    if (this.pending)
      return this.api.output({
        luaReply: true,
        error: "Discord の操作が進行中です",
      });
    const c = op.endsWith("mute") ? mute : deaf;
    if ((op === "set_mute" || op === "toggle_mute") && deaf.state === 1)
      return this.api.output({
        luaReply: true,
        error: "スピーカーミュート中はマイクの状態を区別できません",
      });
    const target = op.startsWith("toggle_") ? 1 - c.state : Number(!!arg);
    if (c.state === target) return this.api.output({ luaReply: true, value: true });
    const timer = setTimeout(() => {
      this.pending = null;
      this.api.output({
        luaReply: true,
        error: "Discord の状態更新を確認できません",
      });
    }, 5000);
    this.pending = { context: c.id, target, timer };
    this.api.send(this.host.plugin, this.api.event(c, "keyDown"));
    this.api.send(this.host.plugin, this.api.event(c, "keyUp"));
  }
}
