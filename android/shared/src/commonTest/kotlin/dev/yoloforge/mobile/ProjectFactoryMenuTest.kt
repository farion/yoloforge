package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class ProjectFactoryMenuTest {
    @Test
    fun pauseLabelFollowsConfirmedProjectState() {
        assertEquals("Projekt pausieren", ProjectFactoryMenuState(true, false, true).pauseLabel)
        assertEquals("Projekt fortsetzen", ProjectFactoryMenuState(true, true, true).pauseLabel)
    }

    @Test
    fun projectActionsRequireASelectedProjectAndConnection() {
        for (paused in listOf(false, true)) {
            assertNull(ProjectFactoryMenuState(true, paused, true).blocked)
            assertEquals(
                "Keine Verbindung zur Factory.",
                ProjectFactoryMenuState(true, paused, false).blocked,
            )
            for (online in listOf(false, true)) assertEquals(
                "Wähle zuerst ein Projekt aus.",
                ProjectFactoryMenuState(false, paused, online).blocked,
            )
        }
    }
}
