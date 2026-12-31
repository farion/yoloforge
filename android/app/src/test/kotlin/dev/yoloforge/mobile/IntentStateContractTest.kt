package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

/** Executes the generated Kotlin enum against every independently read shared contract row. */
class IntentStateContractTest {
    private fun resource(name: String) =
        requireNotNull(javaClass.classLoader?.getResourceAsStream(name))
            .bufferedReader(Charsets.UTF_8)
            .use { it.readLines() }

    @Test
    fun allCompiledStatesMatchEverySharedAttributeAndExplanation() {
        val lines = resource("intent-states.tsv")
        val settings =
            lines
                .filter { it.startsWith("# ") && '=' in it }
                .associate { it.removePrefix("# ").substringBefore('=') to it.substringAfter('=') }
        val rows = lines.filter { it.isNotBlank() && !it.startsWith('#') }.map { it.split('\t') }
        val codes = rows.associate { it[1] to it[0] }
        val details = buildMap {
            for (line in
                resource("intent-state-details.tsv").filter {
                    it.isNotBlank() && !it.startsWith('#')
                }) {
                val fields = line.split('\t')
                for (variant in fields[0].split(',')) put(variant, fields[1] to fields[2])
            }
        }
        fun contains(key: String, value: String) = value in settings.getValue(key).split(',')
        assertEquals(rows.size, IntentState.entries.size)
        assertEquals(settings.getValue("capability"), IntentState.CAPABILITY)
        for (row in rows) {
            val code = row[0]
            val variant = row[1]
            val parent = row[2]
            val column = row[3]
            val de = row[4]
            val en = row[5]
            val actions = row[6]
            val state = IntentState.parse(code)
            assertEquals(variant, state.name)
            assertEquals(code, state.code)
            assertEquals(codes.getValue(parent), state.lifecycle)
            assertEquals(column, state.column)
            assertEquals(de, state.label(true))
            assertEquals(en, state.label(false))
            assertEquals(actions, state.actions)
            val composer =
                settings.keys.single { it.startsWith("composer_") && contains(it, variant) }
            assertEquals(
                code,
                composer.removePrefix("composer_"),
                IntentHistoryPolicy.mode(state).name.lowercase(),
            )
            val attention =
                contains("attention_lifecycles", parent) ||
                    contains("attention_states", variant) ||
                    contains("pill_error", variant) ||
                    actions.split(',').any { contains("attention_actions", it) }
            assertEquals(code, attention, state.requiresAttention())
            val tone =
                listOf("neutral", "warning", "error").firstOrNull { contains("tone_$it", variant) }
                    ?: if (contains("pill_error", variant)) "error"
                    else if (contains("pill_user", variant)) "warning" else "info"
            assertEquals(code, tone, state.tone())
            val pill =
                listOf("ready", "working", "technical", "user", "error", "inactive").single {
                    contains("pill_$it", variant)
                }
            assertEquals(code, pill, state.pillStatus())
            val limit =
                listOf(60, 300, 900)
                    .firstOrNull { contains("wait_yellow_$it", variant) }
                    ?.times(1000L) ?: -1L
            assertEquals(code, limit, state.waitYellowAfterMs)
            val since = 1_000_000L
            if (pill == "technical") {
                assertFalse(state.milestoneWorking)
                assertFalse(state.requiresAttention())
                assertEquals(code, "waiting", state.presentationStatus(since, since - 1))
                if (limit >= 0) {
                    assertEquals(
                        code,
                        "waiting",
                        state.presentationStatus(since, since + limit - 1),
                    )
                    repeat(3) {
                        assertEquals(
                            code,
                            "technical",
                            state.presentationStatus(since, since + limit),
                        )
                    }
                } else {
                    assertTrue(contains("wait_always_blue", variant))
                    assertEquals(code, "waiting", state.presentationStatus(since, Long.MAX_VALUE))
                }
            } else assertEquals(code, pill, state.presentationStatus(since, Long.MAX_VALUE))
            val completed =
                listOf(0, 2, 3, 4, 5).firstOrNull { contains("progress_$it", variant) }
                    ?: if (column == "Validation") {
                        if (parent == "InProgress") 3 else 2
                    } else 1
            assertEquals(code, completed, state.completedMilestones)
            assertEquals(code, contains("progress_active", variant), state.milestoneWorking)
            assertEquals(
                code,
                (0..4).firstOrNull { contains("progress_input_$it", variant) } ?: -1,
                state.milestoneInput,
            )
            assertEquals(details.getValue(variant).first, state.explanation(true))
            assertEquals(details.getValue(variant).second, state.explanation(false))
            for (action in actions.split(',')) assertTrue("$code/$action", state.permits(action))
            assertFalse(state.permits("future_action"))
        }
    }

    @Test
    fun blueWaitsKeepClockIconsAndIgnoreRetryNoteAndUpdateTimes() {
        val since = 1_000_000L
        for (state in IntentState.entries.filter { it.pillStatus == "technical" }) {
            val ticket =
                org.json.JSONObject().put("status", state.code).put("state_changed_unix_ms", since)
            for (german in listOf(true, false)) {
                assertEquals(
                    state.code,
                    R.drawable.ic_clock,
                    FactoryStyle.labeledStatusIcon(state.label(german), FactoryStyle.BLUE),
                )
                assertEquals(
                    state.code,
                    R.drawable.ic_clock,
                    FactoryStyle.labeledStatusIcon(state.label(german), FactoryStyle.AMBER),
                )
            }
            assertEquals(state.code, FactoryStyle.BLUE, IntentFlow.intentColorAt(ticket, since))
            val limit = state.waitYellowAfterMs
            if (limit >= 0) {
                assertEquals(
                    state.code,
                    FactoryStyle.BLUE,
                    IntentFlow.intentColorAt(ticket, since + limit - 1),
                )
                repeat(3) { retry ->
                    ticket
                        .put("updated_unix_ms", since + limit + retry)
                        .put("routing_note", "Retry $retry")
                    assertEquals(
                        state.code,
                        FactoryStyle.AMBER,
                        IntentFlow.intentColorAt(ticket, since + limit),
                    )
                }
            } else
                assertEquals(
                    state.code,
                    FactoryStyle.BLUE,
                    IntentFlow.intentColorAt(ticket, Long.MAX_VALUE),
                )
        }
    }

    @Test
    fun overviewMenuUsesTheSameWaitDeadlinesWithoutNewStatusReads() {
        val since = 1_000_000L
        val entry = org.json.JSONObject().put("overview_attention", "waiting")
        for (state in IntentState.entries.filter { it.pillStatus == "technical" }) {
            val limit = state.waitYellowAfterMs
            entry.put(
                "overview_wait_yellow_at_ms",
                if (limit < 0) org.json.JSONObject.NULL else since + limit,
            )
            for (now in
                listOf(
                    since - 1,
                    since,
                    since + (if (limit < 0) 900_000 else limit) - 1,
                    since + maxOf(limit, 0),
                    Long.MAX_VALUE,
                )) {
                val ticket =
                    org.json
                        .JSONObject()
                        .put("status", state.code)
                        .put("state_changed_unix_ms", since)
                val attention = IntentFlow.indexedOverviewAttention(entry, now)!!
                assertEquals(state.code, IntentFlow.intentColorAt(ticket, now), attention.color)
                assertEquals(state.code, R.drawable.ic_clock, attention.icon())
            }
        }
    }
}
