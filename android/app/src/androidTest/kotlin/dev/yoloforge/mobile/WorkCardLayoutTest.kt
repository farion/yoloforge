package dev.yoloforge.mobile

import android.text.SpannableString
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class WorkCardLayoutTest {
    @get:Rule val compose = createComposeRule()

    @Test fun narrowOverviewReservesTheEntireAcceptanceButton() = checkLayout(240, 1f, false)

    @Test
    fun largeTextAndBlockedAcceptanceKeepTheButtonInsideTheLane() = checkLayout(280, 1.6f, true)

    @Test
    fun overviewWithMilestonesKeepsAcceptanceSeparateFromTheCard() = checkLayout(360, 1f, false)

    @Test
    fun previewAndMilestonesKeepTheEntireActionBesideTheCard() = checkLayout(240, 1f, false, true)

    @Test
    fun cardsWithoutAcceptanceUseTheWholeLane() = checkLayout(240, 1f, false, canAccept = false)

    private fun checkLayout(
        width: Int,
        fontScale: Float,
        blocked: Boolean,
        preview: Boolean = false,
        canAccept: Boolean = true,
    ) {
        var density = 1f
        var accepts = 0
        var opens = 0
        compose.setContent {
            density = LocalDensity.current.density
            AndroidView(
                modifier = Modifier.width(width.dp).height(600.dp),
                factory = { base ->
                    val configuration =
                        android.content.res.Configuration(base.resources.configuration)
                    configuration.fontScale = fontScale
                    val context = base.createConfigurationContext(configuration)
                    OverviewLane(context).apply {
                        cards.addView(
                            WorkCardView(context).apply {
                                show(
                                    WorkCard(
                                        "Abnahme-Kachel",
                                        "DEMO-123",
                                        "Wartet auf Abnahme",
                                        FactoryStyle.PURPLE,
                                        compact = true,
                                        canAccept = canAccept,
                                        footer = "Runner · Modell",
                                        milestones =
                                            List(5) {
                                                WorkMilestone(
                                                    WorkMilestone.Icon.ACCEPTED,
                                                    "Meilenstein $it",
                                                    FactoryStyle.GREEN,
                                                    false,
                                                )
                                            },
                                        acceptBlocked =
                                            if (blocked) "Keine Verbindung zur Factory." else null,
                                    ),
                                    { opens++ },
                                    { accepts++ },
                                )
                                if (preview)
                                    preview(
                                        listOf(
                                            OpenCodeTranscript.PreviewLine(
                                                SpannableString("Aktueller Session-Text").apply {
                                                    setSpan(
                                                        ForegroundColorSpan(FactoryStyle.GREEN),
                                                        0,
                                                        9,
                                                        Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                                                    )
                                                },
                                                FactoryStyle.TEXT,
                                                false,
                                            ),
                                            OpenCodeTranscript.PreviewLine(
                                                "Zweite Zeile",
                                                FactoryStyle.TEXT,
                                                false,
                                            ),
                                            OpenCodeTranscript.PreviewLine(
                                                "Dritte Zeile",
                                                FactoryStyle.TEXT,
                                                false,
                                            ),
                                            OpenCodeTranscript.PreviewLine(
                                                "Vierte Zeile",
                                                FactoryStyle.TEXT,
                                                false,
                                            ),
                                        )
                                    )
                            },
                            android.widget.LinearLayout.LayoutParams(-1, -2),
                        )
                        cards.addView(
                            WorkCardView(context).apply {
                                show(
                                    WorkCard("Nächste Kachel", "", "Bereit", FactoryStyle.GREEN),
                                    {},
                                )
                            },
                            android.widget.LinearLayout.LayoutParams(-1, -2),
                        )
                    }
                },
            )
        }
        if (preview) {
            val line =
                compose
                    .onNodeWithText("Aktueller Session-Text", useUnmergedTree = true)
                    .fetchSemanticsNode()
                    .config[SemanticsProperties.Text]
                    .single()
            assertEquals(
                listOf(Triple(0, 9, Color(FactoryStyle.GREEN))),
                line.spanStyles.map { Triple(it.start, it.end, it.item.color) },
            )
            compose.onNodeWithText("Dritte Zeile", useUnmergedTree = true).assertExists()
            compose.onNodeWithText("Vierte Zeile", useUnmergedTree = true).assertDoesNotExist()
        }
        val card = compose.onNodeWithContentDescription("Abnahme-Kachel").assertIsDisplayed()
        // Each WorkCardView owns a Compose root; compare different cards in window coordinates.
        val body = card.fetchSemanticsNode().boundsInWindow
        val next =
            compose
                .onNodeWithContentDescription("Nächste Kachel")
                .fetchSemanticsNode()
                .boundsInWindow
        val action = compose.onNodeWithContentDescription(IntentAction.Accept.label)
        if (!canAccept) {
            action.assertDoesNotExist()
            assertEquals(next.left, body.left, 1f)
            assertEquals(next.right, body.right, 1f)
            return
        }
        action.assertIsDisplayed()
        val button = action.fetchSemanticsNode().boundsInWindow
        val unclipped = action.getUnclippedBoundsInRoot()
        assertEquals((unclipped.right - unclipped.left).value * density, button.width, 1f)
        assertEquals((unclipped.bottom - unclipped.top).value * density, button.height, 1f)
        assertEquals(48f * density, button.width, 1f)
        assertEquals(8f * density, button.left - body.right, 1f)
        assertEquals(body.top, button.top, 1f)
        assertEquals(body.bottom, button.bottom, 1f)
        assertTrue("Action extends past the lane", button.right <= next.right + 1f)
        assertTrue(
            "Next card overlaps the acceptance action: body=$body button=$button next=$next",
            next.top >= button.bottom - 1f,
        )
        assertTrue("Card content has no remaining width", body.width > 100f * density)
        if (blocked) action.assertIsNotEnabled()
        else {
            action.performClick()
            compose.runOnIdle {
                assertEquals(1, accepts)
                assertEquals(0, opens)
            }
        }
    }
}
