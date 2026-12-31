package dev.yoloforge.mobile

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NavigationPaletteTest {
    @Test
    fun neutralNavigationCountersUseTheDarkDesktopReferenceSurfaceNotAStatusFill() {
        assertEquals(0xff2a2f38.toInt(), NAVIGATION_COUNT_FILL)
        assertTrue(NAVIGATION_COUNT_FILL != FactoryStyle.pillFill(FactoryStyle.MUTED))
        assertEquals(0xff1e3045.toInt(), FactoryStyle.SELECTED)
        assertEquals(0xff2d70b4.toInt(), FactoryStyle.PRIMARY)
    }

    @Test
    fun releaseRefreshKeepsTheDesktopPackageIconAndUsesASeparateActivityIndicator() {
        val running =
            NavigationItem("Releases", R.drawable.ic_play, selected = true)
                .withReleaseActivity(true, null)
        assertEquals(R.drawable.ic_package, running.icon)
        assertEquals(R.drawable.ic_gear_six, running.indicator)
        assertEquals(FactoryStyle.BLUE, running.indicatorColor)
        assertTrue(running.working)
        assertTrue(running.selected)
        val idle = running.withReleaseActivity(false, "Keine Verbindung zur Factory.")
        assertEquals(R.drawable.ic_package, idle.icon)
        assertEquals(0, idle.indicator)
        assertFalse(idle.working)
        assertEquals("Keine Verbindung zur Factory.", idle.blocked)
    }
}
