"use strict";

const simple = new Set([
  "on", "off", "night", "auto_on", "auto_off", "mode_next", "mode_prev",
  "aux_on", "aux_off", "pot_auto", "pot_up", "pot_down",
]);
function number(settings, key, fallback, min, max) {
  const value = settings[key] ?? fallback;
  if (!Number.isInteger(value) || value < min || value > max)
    throw Error(`${key} must be ${min}–${max}`);
  return String(value);
}
function argsFor(action, settings = {}) {
  if (simple.has(action)) return [action];
  switch (action) {
    case "white": return [action, number(settings, "brightness", 75, 0, 100), number(settings, "cool", 50, 0, 100)];
    case "timer": return [action, number(settings, "minutes", 30, 1, 255)];
    case "aux_brightness": case "speed": return [action, number(settings, "level", 128, 0, 255)];
    case "preset": {
      const scene = settings.scene ?? "read";
      if (!["focus", "read", "relax", "evening"].includes(scene)) throw Error("invalid preset");
      return [action, scene];
    }
    case "rgb": {
      const color = settings.color ?? "FF7828";
      if (typeof color !== "string" || !/^[0-9a-f]{6}$/i.test(color)) throw Error("invalid color");
      return [action, color];
    }
    default: throw Error("unknown action");
  }
}
module.exports = { argsFor };
