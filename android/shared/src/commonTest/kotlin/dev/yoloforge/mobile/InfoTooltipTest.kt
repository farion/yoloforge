package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class InfoTooltipTest {
    @Test
    fun keepsOriginalTextAndSkipsEmptySections() {
        val info =
            InfoTooltip("Title", "**literal**, <data>\nsecond line")
                .section("Details", "first\n\nlast")
                .section("Empty", " ")
        assertEquals(
            "Title\n**literal**, <data>\nsecond line\n\nDetails\nfirst\n\nlast",
            info.plainText(),
        )
        assertEquals(1, info.sections.size)
    }

    @Test
    fun sectionBuilderDoesNotMutateExistingTooltip() {
        val base = InfoTooltip("Title", "Description")
        assertEquals(0, base.sections.size)
        assertEquals(1, base.section("Status", "Ready").sections.size)
        assertEquals(0, base.sections.size)
        assertEquals(base, InfoTooltip("Title", "Description"))
    }

    @Test
    fun componentSectionsKeepAllDetailsAndSkipEmptyGroups() {
        val info =
            InfoTooltip(
                "Runner",
                "v1.2.3",
                mutableListOf<InfoTooltip.Section>(),
                InfoTooltip.Component(
                    "Online",
                    0,
                    "Sync aktuell",
                    mutableListOf<String>("CPU 12 %", "RAM 98 MiB"),
                    "Reviewer",
                    "Example notice",
                ),
            )
        assertEquals(
            mutableListOf<String>("Sync", "Ressourcen", "Aktivität", "Hinweise"),
            info.componentSections().map { it.title },
        )
        assertEquals(
            "Runner\nOnline\nv1.2.3\n\nSync\nSync aktuell\n\nRessourcen\nCPU 12 %\nRAM 98 MiB\n\nAktivität\nReviewer\n\nHinweise\nExample notice",
            info.plainText(),
        )
        val empty =
            InfoTooltip(
                "Factory",
                "v1.2.3",
                mutableListOf<InfoTooltip.Section>(),
                InfoTooltip.Component("Online", 0, "", mutableListOf<String>(), "", ""),
            )
        assertTrue(empty.componentSections().isEmpty())
        assertEquals("Factory\nOnline\nv1.2.3", empty.plainText())
    }
}
