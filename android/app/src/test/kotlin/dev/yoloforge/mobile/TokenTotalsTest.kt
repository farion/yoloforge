package dev.yoloforge.mobile

import java.io.IOException
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class TokenTotalsTest {
    @Test
    fun acceptanceCardsKeepMeasuredZerosAndIndependentTokenTotals() {
        val ticket = JSONObject().put("id", "a").put("status", "waiting_acceptance")
        val snapshot = JSONObject("""{"token_totals":{"by_intent":{"a":1234}}}""")
        assertEquals(
            AcceptanceStats("", "", "1.234 Tks"),
            TokenTotals.acceptanceStats(snapshot, ticket),
        )
        snapshot.put("intent_line_counts", JSONObject("""{"a":{"added":"0","removed":"37"}}"""))
        for (status in listOf("waiting_acceptance", "target_main_confirmed")) {
            ticket.put("status", status)
            assertEquals(
                AcceptanceStats("+0", "-37", "1.234 Tks"),
                TokenTotals.acceptanceStats(snapshot, ticket),
            )
        }
        assertEquals(
            AcceptanceStats("+0", "-37", "1.234 Tks"),
            TokenTotals.acceptanceStats(snapshot, ticket.put("status", "accepted")),
        )
    }

    @Test
    fun intentTotalsIgnoreCurrentExecutionAndLifecycle() {
        val snapshot =
            JSONObject(
                "{\"token_totals\":{\"by_intent\":{\"intent\":123456},\"by_execution\":{\"latest\":1}}}"
            )
        for (status in arrayOf<String>("implementing", "done", "cancelled", "draft")) {
            val ticket =
                JSONObject()
                    .put("id", "intent")
                    .put("execution_command", "latest")
                    .put("status", status)
            assertEquals("123.456 Tks", TokenTotals.intent(snapshot, ticket))
            assertEquals(
                status + "\n" + TokenTotals.intent(snapshot, ticket),
                TokenTotals.intentTooltip(snapshot, ticket, status),
            )
            ticket.remove("execution_command")
            assertEquals("123.456 Tks", TokenTotals.intent(snapshot, ticket))
        }
    }

    @Test
    fun chatTotalsKeepUnsignedPrecisionAndNeverInventMissingValues() {
        val snapshot =
            JSONObject(
                "{\"token_totals\":{\"by_session\":{\"root\":18446744073709551615,\"zero\":0}}}"
            )
        assertEquals(
            "18.446.744.073.709.551.615 Tks",
            TokenTotals.label(snapshot, "by_session", "root"),
        )
        assertEquals("", TokenTotals.label(snapshot, "by_session", "missing"))
        assertEquals("0 Tks", TokenTotals.label(snapshot, "by_session", "zero"))
        assertEquals("", TokenTotals.intent(snapshot, JSONObject().put("id", "missing")))
    }

    @Test
    fun completeOverviewKeepsExactTotals() {
        val query = JSONObject().put("view", "overview")
        val response =
            Api.readView(
                query,
                Api.ViewReader { request: JSONObject? ->
                    assertFalse(requireNotNull(request).has("before_key"))
                    try {
                        return@ViewReader JSONObject()
                            .put(
                                "rows",
                                JSONArray()
                                    .put(JSONObject().put("id", "a"))
                                    .put(JSONObject().put("id", "b")),
                            )
                            .put(
                                "snapshot",
                                JSONObject()
                                    .put("boot_id", "factory")
                                    .put(
                                        "token_totals",
                                        JSONObject()
                                            .put(
                                                "by_intent",
                                                JSONObject().put("a", 1234).put("b", 5678),
                                            )
                                            .put("by_session", JSONObject().put("chat", 90)),
                                    ),
                            )
                            .put("next", JSONObject.NULL)
                    } catch (error: Exception) {
                        throw IOException(error)
                    }
                },
            )
        val snapshot = response.getJSONObject("snapshot")
        assertEquals("1.234 Tks", TokenTotals.intent(snapshot, JSONObject().put("id", "a")))
        assertEquals("5.678 Tks", TokenTotals.intent(snapshot, JSONObject().put("id", "b")))
        assertEquals("90 Tks", TokenTotals.label(snapshot, "by_session", "chat"))
    }
}
