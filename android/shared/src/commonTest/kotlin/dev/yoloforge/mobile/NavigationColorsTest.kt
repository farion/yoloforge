package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals

class NavigationColorsTest {
    @Test
    fun neutralNavigationCountersUseTheDarkDesktopReferenceSurfaceNotAStatusFill() {
        assertEquals(0xff2a2f38.toInt(), NAVIGATION_COUNT_FILL)
        assertEquals(0xff1e3045.toInt(), FactoryColors.SELECTED)
        assertEquals(0xff2d70b4.toInt(), FactoryColors.PRIMARY)
    }
}
