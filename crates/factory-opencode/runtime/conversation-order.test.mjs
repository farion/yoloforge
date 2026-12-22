import {test} from "node:test";
import assert from "node:assert/strict";
import {orderQuery, orderPositions} from "./conversation-order.js";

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
