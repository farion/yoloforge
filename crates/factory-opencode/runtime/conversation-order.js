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
  return Object.fromEntries(rows.map(row => {
    if (!Number.isSafeInteger(row.seq) || row.seq < 0 || row.seq >= 2147483647)
      throw new Error("Invalid native message sequence");
    return [row.id, row.seq];
  }));
}

// Retain the pinned native cursor encoding so persisted outboxes can continue
// across the upgrade. It names a source identity, never an arrival timestamp.
export function archiveInput(session, params) {
  orderQuery(session, []);
  const cursor = params.get("cursor");
  let order = params.get("order") ?? "asc";
  let anchor;
  if (cursor) {
    if (cursor.length > 4096) throw new Error("Invalid archive cursor");
    const value = JSON.parse(Buffer.from(cursor, "base64url").toString("utf8"));
    if (params.has("order") || value.direction !== "next" || typeof value.id !== "string" ||
        !value.id.length || Buffer.byteLength(value.id) > 200)
      throw new Error("Invalid archive cursor");
    order = value.order;
    anchor = {id: value.id, direction: "next"};
  }
  if (!["asc", "desc"].includes(order)) throw new Error("Invalid archive order");
  return {sessionID: session, order, limit: 17, ...(anchor ? {cursor: anchor} : {})};
}

export function archivePage(input, rows, positions) {
  const data = rows.slice(0, 16);
  if (data.some(message => !Object.hasOwn(positions, message.id)))
    throw new Error("Archive message has no source position");
  const next = rows.length > 16 ? Buffer.from(JSON.stringify({
    order: input.order, id: data.at(-1).id, direction: "next",
  })).toString("base64url") : null;
  return {data, positions, cursor: {next}};
}
