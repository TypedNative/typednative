import assert from "node:assert/strict";
import { test } from "node:test";
import { TestRunQueue } from "../testRunQueue";

test("continuous requests serialize and coalesce changes during an active run", async () => {
  let runs = 0;
  let release!: () => void;
  const queue = new TestRunQueue(async () => {
    runs++;
    if (runs === 1) await new Promise<void>((resolve) => { release = resolve; });
  });
  const first = queue.request();
  queue.request();
  queue.request();
  assert.equal(runs, 1);
  release();
  await first;
  assert.equal(runs, 2);
});

test("stopping continuous mode drops queued changes and ignores subsequent requests", async () => {
  let runs = 0;
  let release!: () => void;
  const queue = new TestRunQueue(async () => {
    runs++;
    await new Promise<void>((resolve) => { release = resolve; });
  });
  const first = queue.request();
  queue.request();
  queue.stop();
  release();
  await first;
  await queue.request();
  assert.equal(runs, 1);
});

test("a failed run rejects the caller and permits a later request", async () => {
  let fail = true;
  const queue = new TestRunQueue(async () => { if (fail) throw new Error("build failed"); });
  await assert.rejects(queue.request(), /build failed/);
  fail = false;
  await queue.request();
});
