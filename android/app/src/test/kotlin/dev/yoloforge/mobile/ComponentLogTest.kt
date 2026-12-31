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
            ComponentLogTest.page(
                4,
                ComponentLogTest.event(4, 100, false),
                ComponentLogTest.event(5, 100, true),
            ),
            true,
        )
        val initial = log.entries()
        assertEquals(5, initial.get(0).sequence)
        assertSame(initial, log.entries())
        assertFalse(
            log.accept(ComponentLogTest.page(0, ComponentLogTest.event(5, 20, false)), false)
        )
        assertSame(initial, log.entries())
        assertEquals(4, log.before)
        log.accept(
            ComponentLogTest.page(0, ComponentLogTest.event(3, 120, true)),
            true,
        ) // older by cursor, newer by timestamp
        log.accept(ComponentLogTest.page(0, ComponentLogTest.event(6, 130, false)), false)
        assertEquals(0, log.before)
        assertEquals("/v1/events?after=6", log.latestPath())
        val current = log.entries()
        assertEquals(4, current.size.toLong())
        assertSame(initial[0], current[2])
        assertEquals(5, initial.get(0).sequence)
    }

    @Test
    fun unrelatedUpdatesReuseFilteredRowsAndSources() {
        val log = ComponentLog()
        log.accept(ComponentLogTest.page(0, ComponentLogTest.event(1, 1, true)), true)
        log.selected = "runner:" + ComponentLogTest.RUNNER
        val selected = log.entries()
        val sources = log.sources()
        log.gui("local diagnostic")
        log.accept(ComponentLogTest.page(0, ComponentLogTest.event(2, 2, false)), false)
        assertSame(selected, log.entries())
        assertEquals(sources, log.sources())
        log.accept(ComponentLogTest.page(0, ComponentLogTest.event(3, 3, true)), false)
        assertSame(log.sources(), log.sources())
        assertEquals(2, log.entries().size.toLong())
        log.selected = ComponentLog.ALL
        val combined = log.entries()
        assertEquals("local diagnostic", combined.get(0).message)
        assertEquals(3, combined.get(1).sequence)
        assertEquals(1, combined.get(3).sequence)
        log.gui("new local diagnostic")
        assertEquals("new local diagnostic", log.entries().get(0).message)
        assertSame(combined.get(1), log.entries().get(2))
    }

    @Test
    fun equalTimestampsOrderGuiFirstThenServerBySequenceWithoutReplacingRows() {
        val log = ComponentLog()
        val local = ComponentLog.Entry(100, ComponentLog.GUI, "local", 4, "log.message")
        log.restoreGui(listOf(local))
        log.accept(page(3, event(4, 100, true), event(3, 100, false)), true)
        val initial = log.entries()
        val runner = initial[1]

        log.accept(page(0, event(2, 101, false)), true)
        log.accept(page(0, event(5, 100, false), event(6, 99, true)), false)

        val current = log.entries()
        assertEquals(listOf(2L, 4L, 5L, 4L, 3L, 6L), current.map { it.sequence })
        assertSame(local, current[1])
        assertSame(runner, current[3])
        assertEquals(listOf(4L, 4L, 3L), initial.map { it.sequence })
    }

    @Test
    fun runnerRenameKeepsRowIdentityAndRawExportsRetainTheirOwnSelectionAndLabels() {
        val log = ComponentLog()
        val command = event(2, 0, true)
        command.getJSONObject("payload").put("runner_id", RUNNER.uppercase())
        log.accept(page(0, command, event(1, 0, false)), true)
        log.selected = "runner:$RUNNER"
        val rows = log.entries()
        val original = log.export(false)

        assertTrue(
            log.observeRunners(
                JSONObject()
                    .put(
                        "runners",
                        JSONArray().put(JSONObject().put("id", RUNNER).put("name", "Ada")),
                    )
            )
        )
        assertSame(rows, log.entries())
        val renamed = log.export(false)
        val anonymous = log.export(true)
        log.selected = ComponentLog.FACTORY

        assertEquals("yoloforge-log.txt", original.fileName())
        assertEquals("yoloforge-log-anonymized.txt", anonymous.fileName())
        assertEquals("—  [Runner · $RUNNER]  Auftrag angenommen · fixture-2\n", original.written())
        assertEquals("—  [Runner · Ada]  Auftrag angenommen · fixture-2\n", renamed.written())
        assertEquals("[Runner]  command.accepted\n", anonymous.written())
    }

    private fun ComponentLog.Export.written() = StringWriter().also(::writeTo).toString()

    @Test
    fun changingSignInKeepsLocalNoticesButDropsPreviousFactoryHistory() {
        val old = ComponentLog()
        old.accept(ComponentLogTest.page(4, ComponentLogTest.event(4, 100, true)), true)
        old.gui("Factory-Verbindung unterbrochen")
        val log = ComponentLog(old)
        log.gui("Verbindung zur Factory hergestellt.")
        assertEquals("/v1/events/history", log.latestPath())
        assertEquals(0, log.before)
        assertEquals(
            mutableListOf<String>(
                "Verbindung zur Factory hergestellt.",
                "Factory-Verbindung unterbrochen",
            ),
            log.entries().stream().map { entry -> entry.message }.toList(),
        )
        log.selected = ComponentLog.FACTORY
        assertTrue(log.entries().isEmpty())
        assertFalse(
            log.sources().stream().anyMatch { source: ComponentLog.Source? ->
                requireNotNull(source).key.startsWith("runner:")
            }
        )
    }

    @Test
    fun exportsLoadedSelectionAndOnlyAllowsSafeCategoriesInAnonymizedMode() {
        val secret =
            "Projekt Ähre · 198.51.100.4 · 2001:db8::4 · a@example.test · /home/Ada · token=private"
        val log = ComponentLog()
        val command = ComponentLogTest.event(2, 2, true).put("aggregate_id", secret)
        command
            .getJSONObject("payload")
            .put("kind", secret)
            .put("agent_progress", JSONObject().put("phase", secret))
        log.accept(
            ComponentLogTest.page(
                0,
                ComponentLogTest.event(1, 1, false).put("kind", "command.updated." + secret),
                command,
            ),
            true,
        )
        log.observeRunners(
            JSONObject()
                .put(
                    "runners",
                    JSONArray()
                        .put(
                            JSONObject()
                                .put("id", ComponentLogTest.RUNNER)
                                .put("name", "Ada's Runner")
                        ),
                )
        )
        log.gui("first line\n" + secret)
        val all = log.export(true)
        log.selected = "runner:" + ComponentLogTest.RUNNER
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
            anonymous.toString(),
        )
    }

    companion object {
        private const val RUNNER: String = "14617fb3-1479-47cd-8015-567d55ff4351"

        private fun event(sequence: Long, time: Long, runner: Boolean): JSONObject {
            return JSONObject()
                .put("sequence", sequence)
                .put("created_unix_ms", time)
                .put("aggregate_id", "fixture-" + sequence)
                .put("kind", if (runner) "command.updated" else "command.created")
                .put(
                    "payload",
                    JSONObject().put("state", "accepted").put("runner_id", ComponentLogTest.RUNNER),
                )
        }

        private fun page(before: Long, vararg events: JSONObject?): JSONObject {
            val rows = JSONArray()
            for (event in events) rows.put(event)
            return JSONObject().put("events", rows).put("next_before", before)
        }
    }
}
