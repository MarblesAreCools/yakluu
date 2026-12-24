import { test } from "node:test";
import assert from "node:assert/strict";
import { deal } from "../../src/lib/games/deck.ts";
import { found, together, type Draft } from "../../src/lib/drafts.ts";

const draft = (x: Partial<Draft>): Draft => ({ text: "", chips: [], replyTo: null, editing: null, aside: null, ...x });
const m = (id: string) => ({ id }) as Draft["editing"];

test("an edit that couldn't be saved isn't lost in the next edit", () => {
  const d = together(draft({ text: "new A", editing: m("a") }), draft({ text: "half of B", editing: m("b"), aside: { text: "hello", replyTo: null } }));
  assert.equal(d.text, "half of B");
  assert.equal(d.aside?.text, "new A\nhello");
});

test("what an edit put aside comes back if the edited message is gone", () => {
  const d = found(draft({ text: "new A", editing: m("a"), aside: { text: "hello", replyTo: null } }), () => null);
  assert.deepEqual([d.text, d.editing, d.aside], ["new A\nhello", null, null]);
  const same = draft({ text: "new A", editing: m("a"), aside: { text: "hello", replyTo: null } });
  assert.deepEqual(found(same, (x) => x), same);
});

test("a start with nonsense for its place in the questions doesn't spoil the next game", async () => {
  for (const bad of ['"x"', "null", "1e99", "[]"]) {
    const lens = (await deal("truth", { mode: "friends", rounds: 10 }, [], 7)).lens;
    const start = `{"g":"truth","seed":1,"players":["a","b"],"opt":{"mode":"friends","rounds":10,"lens":"${lens}","key":${bad},"at":${bad}}}`;
    const next = await deal("truth", { mode: "friends", rounds: 10 }, [{ id: "1", start, moves: 3 }], 7);
    assert.equal(next.key, 7, bad);
    assert.equal(next.at, 0, bad);
  }
});
