import { test } from "node:test";
import assert from "node:assert/strict";
import { estimateOffset } from "./clock.ts";

test("picks the shortest round trip and assumes a symmetric path", () => {
  const { offsetMs, rttMs } = estimateOffset([
    { clientSend: 0, clientReceive: 100, coordinatorTime: 1090 }, // slow, asymmetric
    { clientSend: 200, clientReceive: 210, coordinatorTime: 1205 }, // best
  ]);
  assert.equal(rttMs, 10);
  assert.equal(offsetMs, 1000);
});

test("with no samples there is nothing to estimate", () => {
  assert.throws(() => estimateOffset([]), /no clock samples/);
});

test("a single sample is used as is, and a tie keeps the first", () => {
  assert.deepEqual(estimateOffset([{ clientSend: 100, clientReceive: 140, coordinatorTime: 5120 }]), {
    offsetMs: 5000,
    rttMs: 40,
  });
  const first = { clientSend: 0, clientReceive: 10, coordinatorTime: 1005 };
  const second = { clientSend: 0, clientReceive: 10, coordinatorTime: 9999 };
  assert.equal(estimateOffset([first, second]).offsetMs, 1000);
});

test("a negative offset and a zero round trip are fine", () => {
  assert.deepEqual(estimateOffset([{ clientSend: 5000, clientReceive: 5000, coordinatorTime: 1000 }]), {
    offsetMs: -4000,
    rttMs: 0,
  });
});
