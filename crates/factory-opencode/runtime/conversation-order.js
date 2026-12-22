// The pinned SessionStore uses session_message.seq, NOT clocks or IDs, for
// message pagination. Expose that existing key without changing native JSON.
// Only the runner's background archive adapter calls this private route.
export function orderQuery(session, ids) {
  if (!/^ses_[A-Za-z0-9_-]+$/u.test(session) || session.length > 200 ||
      !Array.isArray(ids) || ids.length > 32 ||
      ids.some(id => typeof id !== "string" || !id.length || Buffer.byteLength(id) > 200)) {
    throw new Error("Invalid native order lookup");
  }
  // Session identities have a closed alphabet. Message identities are UTF-8
  // hex literals, so arbitrary native IDs survive without becoming SQL syntax.
  return `SELECT id,seq FROM session_message WHERE session_id='${session}' AND id IN (${ids.map(id => `CAST(X'${Buffer.from(id).toString("hex")}' AS TEXT)`).join(",") || "NULL"})`;
}

export function orderPositions(rows) {
  const positions = {};
  for (const row of rows) {
    if (!Number.isSafeInteger(row.seq) || row.seq < 0) throw new Error("Invalid native message sequence");
    positions[row.id] = row.seq;
  }
  return positions;
}
