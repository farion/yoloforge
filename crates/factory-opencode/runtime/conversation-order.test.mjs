import {test} from "node:test";
import assert from "node:assert/strict";
import {orderQuery, orderPositions, archiveInput, archivePage} from "./conversation-order.js";

test("native order is the existing sequence, independent of IDs, clocks and transfer order", () => {
  assert.deepEqual(orderPositions([{id:"late",seq:47},{id:"early",seq:0}]), {late:47,early:0});
  const query = orderQuery("ses_test", ["late", "early"]);
  assert.match(query, /SELECT id,seq FROM session_message/);
  assert.doesNotMatch(query, /time|created|ORDER BY id/);
  assert.match(query, /session_id='ses_test'/);
});
test("private indexed lookup is bounded and native IDs cannot become SQL syntax", () => {
  for (const [session, ids] of [["ses_x'",["msg_x"]],["ses_x",[""]],["ses_x",Array(33).fill("msg_x")]]) {
    assert.throws(() => orderQuery(session, ids));
  }
  const identity = "msg_中文'; DROP TABLE session_message;--";
  const query = orderQuery("ses_x", [identity]);
  assert.ok(query.includes(Buffer.from(identity).toString("hex")));
  assert.ok(!query.includes("DROP TABLE"));
  assert.throws(() => orderPositions([{id:"msg_x",seq:-1}]));
  assert.throws(() => orderPositions([{id:"msg_x",seq:NaN}]));
  assert.match(orderQuery("ses_x", []), /IN \(NULL\)/);
});

test("archive source delivers content and stable native positions in one bounded page", () => {
  for (const order of ["asc", "desc"]) {
    const input = archiveInput("ses_x", new URLSearchParams({order}));
    assert.equal(input.limit, 17);
    const rows = Array.from({length: 17}, (_, i) => ({
      id: `msg_${i}`, type: "assistant", metadata: {native: "unchanged"},
      time: {created: 100 - i}, content: [{type: "text", text: `Original ${i}`}],
    }));
    const positions = Object.fromEntries(rows.slice(0, 16).map((m, i) => [m.id, i * 7]));
    const page = archivePage(input, rows, positions);
    assert.deepEqual(page.data, rows.slice(0, 16));
    assert.equal(page.positions.msg_15, 105);
    assert.equal(rows[0].metadata.native, "unchanged");
    const next = archiveInput("ses_x", new URLSearchParams({cursor: page.cursor.next}));
    assert.deepEqual(next.cursor, {id: "msg_15", direction: "next"});
    assert.equal(next.order, order);
    assert.equal(archivePage(next, [], {}).cursor.next, null);
    assert.throws(() => archivePage(input, rows, {}), /no source position/);
  }
});

test("archive source accepts durable native cursors and rejects malformed boundaries", () => {
  const cursor = Buffer.from(JSON.stringify({id: "msg_old", order: "asc", direction: "next"})).toString("base64url");
  assert.deepEqual(archiveInput("ses_x", new URLSearchParams({cursor})), {
    sessionID: "ses_x", order: "asc", limit: 17, cursor: {id: "msg_old", direction: "next"},
  });
  for (const params of [{cursor: "invalid"}, {cursor, order: "desc"}, {order: "random"}])
    assert.throws(() => archiveInput("ses_x", new URLSearchParams(params)));
  assert.throws(() => orderPositions([{id: "msg_x", seq: 2147483647}]));
  assert.equal(Object.hasOwn(orderPositions([{id: "__proto__", seq: 0}]), "__proto__"), true);
});
