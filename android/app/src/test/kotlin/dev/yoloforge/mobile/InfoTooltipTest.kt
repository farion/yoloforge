package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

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
        assertEquals(1, info.sections.size.toLong())
    }

    @Test
    fun sectionBuilderDoesNotMutateExistingTooltip() {
        val base = InfoTooltip("Title", "Description")
        assertEquals(0, base.sections.size.toLong())
        assertEquals(1, base.section("Status", "Ready").sections.size.toLong())
        assertEquals(0, base.sections.size.toLong())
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
            info.componentSections().stream().map { section -> section.title }.toList(),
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
