package dev.yoloforge.mobile

import java.io.StringWriter
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test


class ComponentLogTest {
    @Test
    fun paginationAndLiveUpdatesKeepChronologicalOrderAndAnchor() {
        val log = ComponentLog()
        assertEquals("/v1/events/history", log.latestPath())
        log.accept(
            ComponentLogTest.Companion.page(
                4,
                ComponentLogTest.Companion.event(4, 100, false),
                ComponentLogTest.Companion.event(5, 100, true)
            ), true
        )
        val initial = log.entries()
        assertEquals(5, initial.get(0).sequence())
        assertSame(initial, log.entries())
        assertFalse(
            log.accept(
                ComponentLogTest.Companion.page(
                    0,
                    ComponentLogTest.Companion.event(5, 20, false)
                ), false
            )
        )
        assertSame(initial, log.entries())
        assertEquals(4, log.before())
        log.accept(
            ComponentLogTest.Companion.page(
                0,
                ComponentLogTest.Companion.event(3, 120, true)
            ), true
        ) // older by cursor, newer by timestamp
        log.accept(
            ComponentLogTest.Companion.page(
                0,
                ComponentLogTest.Companion.event(6, 130, false)
            ), false
        )
        assertEquals(0, log.before())
        assertEquals("/v1/events?after=6", log.latestPath())
        val current = log.entries()
        assertEquals(4, current.size.toLong())
        assertEquals(2, ComponentLog.indexOf(current, initial.get(0)).toLong())
        assertEquals(5, initial.get(0).sequence())
    }

    @Test
    fun unrelatedUpdatesReuseFilteredRowsAndSources() {
        val log = ComponentLog()
        log.accept(
            ComponentLogTest.Companion.page(0, ComponentLogTest.Companion.event(1, 1, true)),
            true
        )
        log.selected = "runner:" + ComponentLogTest.Companion.RUNNER
        val selected = log.entries()
        val sources = log.sources()
        log.gui("local diagnostic")
        log.accept(
            ComponentLogTest.Companion.page(
                0,
                ComponentLogTest.Companion.event(2, 2, false)
            ), false
        )
        assertSame(selected, log.entries())
        assertEquals(sources, log.sources())
        log.accept(
            ComponentLogTest.Companion.page(0, ComponentLogTest.Companion.event(3, 3, true)),
            false
        )
        assertSame(log.sources(), log.sources())
        assertEquals(2, log.entries().size.toLong())
        log.selected = ComponentLog.ALL
        val combined = log.entries()
        assertEquals("local diagnostic", combined.get(0).message())
        assertEquals(3, combined.get(1).sequence())
        assertEquals(1, combined.get(3).sequence())
        log.gui("new local diagnostic")
        assertEquals("new local diagnostic", log.entries().get(0).message())
        assertSame(combined.get(1), log.entries().get(2))
        assertEquals(2, ComponentLog.indexOf(log.entries(), combined.get(1)).toLong())
    }

    @Test
    fun changingSignInKeepsLocalNoticesButDropsPreviousFactoryHistory() {
        val old = ComponentLog()
        old.accept(
            ComponentLogTest.Companion.page(
                4,
                ComponentLogTest.Companion.event(4, 100, true)
            ), true
        )
        old.gui("Factory-Verbindung unterbrochen")
        val log = ComponentLog(old)
        log.gui("Verbindung zur Factory hergestellt.")
        assertEquals("/v1/events/history", log.latestPath())
        assertEquals(0, log.before())
        assertEquals(
            mutableListOf<String>(
            "Verbindung zur Factory hergestellt.",
            "Factory-Verbindung unterbrochen"
        ),
            log.entries().stream().map { entry -> entry.message() }.toList())
        log.selected = ComponentLog.FACTORY
        assertTrue(log.entries().isEmpty())
        assertFalse(
            log.sources().stream()
                .anyMatch { source: ComponentLog.Source? -> requireNotNull(source).key().startsWith("runner:") })
    }

    @Test
    fun exportsLoadedSelectionAndOnlyAllowsSafeCategoriesInAnonymizedMode() {
        val secret =
            "Projekt Ähre · 198.51.100.4 · 2001:db8::4 · a@example.test · /home/Ada · token=private"
        val log = ComponentLog()
        val command = ComponentLogTest.Companion.event(2, 2, true).put("aggregate_id", secret)
        command.getJSONObject("payload").put("kind", secret)
            .put("agent_progress", JSONObject().put("phase", secret))
        log.accept(
            ComponentLogTest.Companion.page(
                0,
                ComponentLogTest.Companion.event(1, 1, false)
                    .put("kind", "command.updated." + secret),
                command
            ), true
        )
        log.observeRunners(
            JSONObject().put(
                "runners",
                JSONArray().put(
                    JSONObject().put("id", ComponentLogTest.Companion.RUNNER)
                        .put("name", "Ada's Runner")
                )
            )
        )
        log.gui("first line\n" + secret)
        val all = log.export(true)
        log.selected = "runner:" + ComponentLogTest.Companion.RUNNER
        val selected = StringWriter()
        log.export(true).writeTo(selected)
        assertEquals("[Runner]  command.accepted\n", selected.toString())
        val raw = StringWriter()
        log.export(false).writeTo(raw)
        assertTrue(
            raw.toString().contains("[Runner · Ada's Runner]  Auftrag angenommen · " + secret)
        )
        assertFalse(raw.toString().contains("first line"))
        log.selected = ComponentLog.ALL
        val allRaw = StringWriter()
        log.export(false).writeTo(allRaw)
        assertTrue(allRaw.toString().contains("[GUI]  first line\n" + AppLogPrivacy.clean(secret)))
        val anonymous = StringWriter()
        all.writeTo(anonymous)
        assertEquals(
            "[GUI]  log.message\n[Runner]  command.accepted\n[Factory]  factory.event\n",
            anonymous.toString()
        )
    }

    companion object {
        private const val RUNNER: String = "14617fb3-1479-47cd-8015-567d55ff4351"

        private fun event(sequence: Long, time: Long, runner: Boolean): JSONObject {
            return JSONObject().put("sequence", sequence).put("created_unix_ms", time)
                .put("aggregate_id", "fixture-" + sequence)
                .put("kind", if (runner) "command.updated" else "command.created")
                .put(
                    "payload",
                    JSONObject().put("state", "accepted")
                        .put("runner_id", ComponentLogTest.Companion.RUNNER)
                )
        }

        private fun page(before: Long, vararg events: JSONObject?): JSONObject {
            val rows = JSONArray()
            for (event in events) rows.put(event)
            return JSONObject().put("events", rows).put("next_before", before)
        }

    }
}
