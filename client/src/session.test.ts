import { test } from "node:test";
import assert from "node:assert/strict";
import { clockTime, micProblem, parsePendingUploads, partPlan } from "./session.ts";

test("timers read h:mm:ss and never go below zero", () => {
  assert.equal(clockTime(-300), "0:00:00");
  assert.equal(clockTime(59_999), "0:00:59");
  assert.equal(clockTime(3_723_000), "1:02:03");
  assert.equal(clockTime(36_000_000), "10:00:00");
});

test("a part starts at T, or a moment from now when joining late", () => {
  // T is at Coordinator 10 000 ms; this clock runs 1000 ms behind it.
  assert.deepEqual(partPlan(10_000, 1000, 5000, 300), { localStartMs: 9000, late: false });
  assert.deepEqual(partPlan(10_000, 1000, 8800, 300), { localStartMs: 9100, late: true });
  assert.deepEqual(partPlan(10_000, 1000, 20_000, 300), { localStartMs: 20_300, late: true });
});

test("the worst microphone problem wins", () => {
  const ok = { ended: false, muted: false, silent: false };
  assert.equal(micProblem(undefined, true), null);
  assert.equal(micProblem(ok, false), null);
  assert.equal(micProblem({ ...ok, silent: true }, false), "silent");
  assert.equal(micProblem({ ...ok, silent: true }, true), "hidden");
  assert.equal(micProblem({ ...ok, muted: true, silent: true }, true), "muted");
  assert.equal(micProblem({ ended: true, muted: true, silent: true }, true), "ended");
});

test("pending uploads survive bad storage", () => {
  const one = { "t01_ana_1.ogg": { uploadUrl: "/uploads/x", take: 1, invite: "abc" } };
  assert.deepEqual(parsePendingUploads(JSON.stringify(one)), one);
  for (const bad of [null, "", "{", "null", "5", "[]"]) assert.deepEqual(parsePendingUploads(bad), {});
});

test("timers survive fractions, huge values and bad numbers", () => {
  assert.equal(clockTime(0), "0:00:00");
  assert.equal(clockTime(999), "0:00:00");
  assert.equal(clockTime(1000), "0:00:01");
  assert.equal(clockTime(3_599_999), "0:59:59");
  assert.equal(clockTime(3_600_000), "1:00:00");
  assert.equal(clockTime(360_000_000), "100:00:00");
  assert.equal(clockTime(-Infinity), "0:00:00");
  assert.equal(clockTime(1500.7), "0:00:01");
});

test("a timer given NaN or Infinity does not claim a time", () => {
  assert.equal(clockTime(NaN), "0:00:00");
  assert.equal(clockTime(Infinity), "0:00:00");
});

test("joining exactly at the lead boundary is not late; a negative clock offset moves T later", () => {
  assert.deepEqual(partPlan(10_000, 0, 9_700, 300), { localStartMs: 10_000, late: false });
  assert.deepEqual(partPlan(10_000, 0, 9_701, 300), { localStartMs: 10_001, late: true });
  assert.deepEqual(partPlan(10_000, -500, 5000, 300), { localStartMs: 10_500, late: false });
  assert.deepEqual(partPlan(10_000, 0, 5000, 0), { localStartMs: 10_000, late: false });
});

test("the microphone: nothing wrong stays null whatever the page does", () => {
  const ok = { ended: false, muted: false, silent: false };
  assert.equal(micProblem(ok, false), null);
  assert.equal(micProblem({ ...ok, muted: true }, false), "muted");
  assert.equal(micProblem({ ...ok, ended: true }, true), "ended");
});

test("pending uploads of other shapes are ignored rather than thrown", () => {
  for (const odd of ['"text"', "true", "0", "[1,2]", "{}"]) {
    const got = parsePendingUploads(odd);
    assert.ok(typeof got === "object" && !Array.isArray(got), odd);
  }
  assert.deepEqual(parsePendingUploads("{}"), {});
});
