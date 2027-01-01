import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { wholeLog } from "./match-log.ts";
import { apply_event, initSync, replay_match } from "../engine/fishers_wasm.js";

initSync({ module: readFileSync(new URL("../engine/fishers_wasm_bg.wasm", import.meta.url)) });

const ev = (seq, kind) => ({ seq, client_event_id: `00000000-0000-4000-8000-${String(seq).padStart(12, "0")}`, kind });
const log = [
  ev(1, { type: "match_prepared", overs_limit: 20, home_name: "Riverside", away_name: "Millfield" }),
  ev(2, { type: "match_prepared", overs_limit: 20, home_name: "Riverside", away_name: "Oakhurst" }),
];
const undo = ev(3, { type: "undo_last" });

test("an undo is refused on a state and taken on the whole log", () => {
  const state = replay_match(JSON.stringify(log));
  assert.throws(() => apply_event(state, JSON.stringify(undo)), (e) => /nothing to undo/.test(String(e)));
  assert.equal(JSON.parse(replay_match(JSON.stringify([...log, undo]))).last_seq, 3);
});

test("the log is what was kept and what is waiting, once each and in order", () => {
  assert.deepEqual(wholeLog([log[0]], [log[1], undo], 3).map((e) => e.seq), [1, 2, 3]);
  assert.deepEqual(wholeLog(log, [log[1], undo], 2).map((e) => e.seq), [1, 2]);
});

test("a log with a hole in it is no log", () => {
  assert.equal(wholeLog([log[0]], [undo], 3), null);
  assert.equal(wholeLog(log, [], 3), null);
});
