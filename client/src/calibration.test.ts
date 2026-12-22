import { test } from "node:test";
import assert from "node:assert/strict";
import { CLICK_COUNT, CLICK_SPACING_SECONDS, LEAD_SECONDS, clickSamples, detectRoundTrip } from "./calibration.ts";

const rate = 48_000;
const first = 1_000_000;
const clicks = Array.from({ length: CLICK_COUNT }, (_, k) => first + (LEAD_SECONDS + k * CLICK_SPACING_SECONDS) * rate);
const length = (LEAD_SECONDS + CLICK_COUNT * CLICK_SPACING_SECONDS) * rate;

function recording(roundTripSeconds: number, gain: number) {
  const x = Float32Array.from({ length }, (_, i) => 0.002 * Math.sin(i * 0.37)); // background noise
  const click = clickSamples(rate);
  for (const c of clicks) x.set(click.map((v) => v * gain), c - first + roundTripSeconds * rate);
  return x;
}

test("measures the round trip of clicks heard back", () => {
  const trip = detectRoundTrip(recording(0.172, 0.3), first, clicks, rate)!;
  assert.ok(Math.abs(trip - 0.172) < 0.0005, `got ${trip}`);
});

test("gives up when the clicks are not heard (e.g. closed headphones)", () => {
  assert.equal(detectRoundTrip(recording(0.172, 0), first, clicks, rate), undefined);
});

test("gives up on an empty recording or when too few clicks are heard", () => {
  assert.equal(detectRoundTrip(new Float32Array(0), first, clicks, rate), undefined);
  const x = recording(0.1, 0.3);
  // Silence every click but two: fewer than CLICK_COUNT - 1 remain.
  for (const c of clicks.slice(2)) x.fill(0, c - first, c - first + CLICK_SPACING_SECONDS * rate);
  assert.equal(detectRoundTrip(x, first, clicks, rate), undefined);
});

test("tolerates one click missed, but not clicks that disagree (echoes)", () => {
  const x = recording(0.1, 0.3);
  x.fill(0, clicks[3] - first, clicks[3] - first + CLICK_SPACING_SECONDS * rate);
  const trip = detectRoundTrip(x, first, clicks, rate)!;
  assert.ok(Math.abs(trip - 0.1) < 0.0005, `got ${trip}`);
  const y = new Float32Array(length);
  clicks.forEach((c, k) => y.set(clickSamples(rate).map((v) => v * 0.3), c - first + (0.1 + k * 0.01) * rate));
  assert.equal(detectRoundTrip(y, first, clicks, rate), undefined);
});

test("a click is a short, bounded burst at any sample rate", () => {
  for (const sr of [8000, 44_100, 96_000]) {
    const c = clickSamples(sr);
    assert.equal(c.length, Math.round(0.005 * sr));
    assert.ok(c.every((v) => Math.abs(v) <= 0.8 + 1e-6));
  }
});
