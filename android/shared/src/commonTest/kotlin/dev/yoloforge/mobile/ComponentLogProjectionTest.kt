package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotEquals

class ComponentLogProjectionTest {
    @Test
    fun sourceOptionsCombineObservedAndLoggedRunnersInIdOrder() {
        val sources =
            ComponentLogProjection.sources(
                mapOf("c" to "Ada", "b" to "Zoe"),
                setOf("Factory", "runner:c", "runner:a"),
            )

        assertEquals(
            listOf(
                "" to "Alle Komponenten",
                "GUI" to "GUI",
                "Factory" to "Factory",
                "runner:a" to "Runner · a",
                "runner:b" to "Runner · Zoe",
                "runner:c" to "Runner · Ada",
            ),
            sources.map { it.key to it.label },
        )
    }

    @Test
    fun rawLinesUseTheHostClockAndAnonymousLinesUseOnlyKnownCategories() {
        val accepted =
            ComponentLogProjection.event(
                100,
                4,
                "command.updated",
                "accepted",
                "private command",
                "private phase",
                "private id",
            ) {
                "private runner"
            }
        val other =
            ComponentLogProjection.event(
                0,
                5,
                "command.updated",
                "private state",
                "private command",
                "",
                "private id",
            ) {
                error("Unknown states do not look up a runner")
            }

        assertEquals(
            "100 ms  [Runner · private label]  Auftrag angenommen · private command · private phase · private id",
            ComponentLogProjection.rawLine(accepted, "Runner · private label") { "$it ms" },
        )
        assertEquals("[Runner]  command.accepted", ComponentLogProjection.anonymousLine(accepted))
        assertEquals("[Factory]  command.updated", ComponentLogProjection.anonymousLine(other))
        assertEquals(
            "—  [Factory]  command.updated · private command · private id",
            ComponentLogProjection.rawLine(other, "Factory") { error("No timestamp") },
        )
        assertNotEquals(accepted.key, accepted.copy(source = "GUI").key)
        assertEquals(accepted.key, accepted.copy(message = "a different message").key)
    }
}
