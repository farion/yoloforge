package dev.yoloforge.mobile

import android.content.res.Configuration
import android.widget.LinearLayout
import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ReleaseCardLayoutTest {
    @get:Rule val compose = createComposeRule()

    @Test fun releaseCardsEndAfterMetadataWithoutAnEmptyFooter() = checkCards(1f)

    @Test fun largeTextKeepsContentDrivenHeightAndRepairAction() = checkCards(1.6f)

    private fun checkCards(fontScale: Float) {
        var opens = 0
        var fixes = 0
        compose.setContent {
            AndroidView(
                modifier = Modifier.width(320.dp),
                factory = { base ->
                    val context =
                        base.createConfigurationContext(
                            Configuration(base.resources.configuration).apply {
                                this.fontScale = fontScale
                            }
                        )
                    LinearLayout(context).apply {
                        orientation = LinearLayout.VERTICAL
                        fun addCard(card: WorkCard) {
                            addView(
                                WorkCardView(context).apply { show(card, { opens++ }) },
                                LinearLayout.LayoutParams(-1, -2),
                            )
                        }
                        for ((title, status, color) in
                            listOf(
                                Triple("Laufend", "Läuft", FactoryStyle.BLUE),
                                Triple("Fehler", "Fehlgeschlagen", FactoryStyle.RED),
                                Triple("Fertig", "Abgeschlossen", FactoryStyle.GREEN),
                            )) {
                            addView(
                                CollectionContent(context).apply {
                                    show(listOf(title, status, "$title Datum")) {
                                        ReleaseCard(
                                            title,
                                            status,
                                            color,
                                            "$title Datum",
                                            canFix = title == "Fehler",
                                            fixBlocked = null,
                                            open = { opens++ },
                                            fix = { fixes++ },
                                        )
                                    }
                                },
                                LinearLayout.LayoutParams(-1, -2),
                            )
                        }
                        addCard(
                            WorkCard(
                                "Mit Footer",
                                "",
                                "Bereit",
                                FactoryStyle.GREEN,
                                metadata = "Footer Datum",
                                footer = "Runner · Modell",
                            )
                        )
                        addCard(
                            WorkCard(
                                "Mit Meilenstein",
                                "",
                                "Bereit",
                                FactoryStyle.GREEN,
                                milestones =
                                    listOf(
                                        WorkMilestone(
                                            WorkMilestone.Icon.ACCEPTED,
                                            "Schritt",
                                            FactoryStyle.GREEN,
                                            false,
                                        )
                                    ),
                            )
                        )
                    }
                },
            )
        }
        for (title in listOf("Laufend", "Fehler", "Fertig")) {
            val card = compose.onNodeWithContentDescription(title).assertIsDisplayed()
            val bounds = card.fetchSemanticsNode().boundsInRoot
            val metadata =
                compose
                    .onNodeWithText("$title Datum", useUnmergedTree = true)
                    .fetchSemanticsNode()
                    .boundsInRoot
            assertTrue(
                "Only compact padding may follow metadata",
                bounds.bottom - metadata.bottom <= with(compose.density) { 14.dp.toPx() },
            )
        }
        compose.onNodeWithText("Runner · Modell", useUnmergedTree = true).assertExists()
        compose.onNodeWithContentDescription("Schritt", useUnmergedTree = true).assertExists()
        compose.onNodeWithContentDescription("Fertig").performClick()
        compose.onNodeWithContentDescription("Release im Chat reparieren").performClick()
        compose.runOnIdle {
            assertEquals(1, opens)
            assertEquals(1, fixes)
        }
    }
}
