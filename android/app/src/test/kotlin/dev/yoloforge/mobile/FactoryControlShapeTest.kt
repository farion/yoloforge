package dev.yoloforge.mobile

import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import org.junit.Assert.assertEquals
import org.junit.Test

class FactoryControlShapeTest {
    @Test
    fun buttonsKeepFourDpCornersAcrossSizesDensitiesAndDirections() {
        for (density in listOf(1f, 2f, 3f)) {
            for (height in listOf(32f, 48f, 64f)) {
                for (direction in LayoutDirection.entries) {
                    val outline =
                        FactoryControlShape.createOutline(
                            Size(200f * density, height * density),
                            direction,
                            Density(density),
                        ) as Outline.Rounded
                    val expected = CornerRadius(4f * density)
                    assertEquals(expected, outline.roundRect.topLeftCornerRadius)
                    assertEquals(expected, outline.roundRect.topRightCornerRadius)
                    assertEquals(expected, outline.roundRect.bottomLeftCornerRadius)
                    assertEquals(expected, outline.roundRect.bottomRightCornerRadius)
                }
            }
        }
    }
}
