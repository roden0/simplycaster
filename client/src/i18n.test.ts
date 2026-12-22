import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { list, pickLocale, t } from "./i18n.ts";

test("the first browser language with a catalog wins, by tag or by language", () => {
  assert.equal(pickLocale(["es-ES", "en"], ["en", "es"]), "es");
  assert.equal(pickLocale(["pt-BR", "pt", "es"], ["en", "es", "pt-br"]), "pt-br");
  assert.equal(pickLocale(["fr-FR", "de"], ["en", "es"]), "en");
  assert.equal(pickLocale([], ["en"]), "en");
});

test("composed lines come from templates", () => {
  assert.equal(t("whoAmI", { name: "ana", role: "Guest" }), "ana · Guest");
  assert.equal(list(["connected", "syncing"]), "connected · syncing");
  assert.equal(t("errorRoomFull", { max: 5 }), "A Room holds at most 5 Participants.");
});

test("the camera lines exist and fill their placeholders", () => {
  assert.equal(t("startCamera"), "Start camera");
  assert.equal(t("stopCamera"), "Stop camera");
  assert.equal(t("disableVideo"), "Disable video");
  assert.equal(t("enableVideo"), "Enable video");
  assert.equal(t("cameraOf", { name: "ana" }), "Camera of ana");
  assert.match(t("cameraError", { error: "NotAllowedError" }), /\(NotAllowedError\)$/);
});

test("a missing parameter stays visible and extra ones are ignored", () => {
  assert.equal(t("cameraOf"), "Camera of {name}");
  assert.equal(t("cameraOf", { nombre: "ana" }), "Camera of {name}");
  assert.equal(t("cameraOf", { name: "ana", other: "x" }), "Camera of ana");
  assert.equal(t("takeStopped", { take: 0 }), "Take 0 stopped");
  assert.equal(t("cameraOf", { name: "" }), "Camera of ");
});

test("a parameter is not read as a template itself", () => {
  assert.equal(t("cameraOf", { name: "{name}" }), "Camera of {name}");
  assert.equal(t("cameraOf", { name: "$&" }), "Camera of $&");
  assert.equal(t("chatUnread", { from: "{text}", text: "hi" }), "{text}: hi");
});

test("every catalog entry has a unique key and a non-empty text with balanced placeholders", () => {
  const source = readFileSync(new URL("./i18n.ts", import.meta.url), "utf8");
  const body = source.slice(source.indexOf("const en = {"), source.indexOf("export type MessageKey"));
  const entries = [...body.matchAll(/^ {2}(\w+):\s*("(?:[^"\\]|\\.)*"),?$/gm)];
  assert.ok(entries.length > 100);
  const keys = entries.map((e) => e[1]);
  assert.equal(new Set(keys).size, keys.length, "duplicate keys");
  for (const camera of ["startCamera", "stopCamera", "cameraOf", "cameraError", "disableVideo", "enableVideo"])
    assert.ok(keys.includes(camera), camera);
  for (const [, key, quoted] of entries) {
    const text: string = JSON.parse(quoted);
    assert.notEqual(text.trim(), "", key);
    assert.equal(text.split("{").length, text.split("}").length, `${key}: unbalanced braces`);
    assert.ok(!/\{\W|\{\}/.test(text) || key === "listSeparator", `${key}: odd placeholder`);
  }
});

test("pickLocale ignores case and region, and an empty catalog list falls back to en", () => {
  assert.equal(pickLocale(["ES-es"], ["en", "es"]), "es");
  assert.equal(pickLocale(["es-MX", "en"], ["en", "es-mx"]), "es-mx");
  assert.equal(pickLocale(["es"], []), "en");
  assert.equal(pickLocale([""], ["en"]), "en");
});
