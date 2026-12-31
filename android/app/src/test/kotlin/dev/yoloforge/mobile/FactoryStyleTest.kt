package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class FactoryStyleTest {
    @Test
    fun allPillColorsMatchTheOpaqueLightDesktopPalette() {
        val palette =
            arrayOf<IntArray>(
                intArrayOf(FactoryStyle.GREEN, -0xc4889a),
                intArrayOf(FactoryStyle.BLUE, -0xd6a56f),
                intArrayOf(FactoryStyle.PURPLE, -0x9da36d),
                intArrayOf(FactoryStyle.AMBER, -0x808eb1),
                intArrayOf(FactoryStyle.RED, -0x7eafa7),
                intArrayOf(FactoryStyle.MUTED, -0xa09281),
            )
        for (entry in palette) assertEquals(
            entry[1].toLong(),
            FactoryStyle.pillFill(entry[0]).toLong(),
        )
    }
}
