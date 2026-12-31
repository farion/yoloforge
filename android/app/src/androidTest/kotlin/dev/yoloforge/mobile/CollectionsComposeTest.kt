package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class CollectionsComposeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun releaseFixIsInsideTheRightEdgeAndDoesNotOpenTheLog() {
        var opens = 0
        var fixes = 0
        compose.setContent {
            YoloTheme {
                ReleaseCard(
                    "v1.2.3",
                    "Fehlgeschlagen",
                    FactoryStyle.RED,
                    "27.12.2026 · 2 min",
                    canFix = true,
                    fixBlocked = null,
                    open = { opens++ },
                    fix = { fixes++ },
                )
            }
        }
        val action = compose.onNodeWithContentDescription("Release im Chat reparieren")
        val tile = compose.onNodeWithContentDescription("v1.2.3")
        assertTrue(action.getUnclippedBoundsInRoot().right <= tile.getUnclippedBoundsInRoot().right)
        val bounds = tile.getUnclippedBoundsInRoot()
        assertTrue(action.getUnclippedBoundsInRoot().left > (bounds.left + bounds.right) / 2)
        action.performClick()
        compose.runOnIdle {
            assertEquals(1, fixes)
            assertEquals(0, opens)
        }
    }

    @Test
    fun acceptingDoesNotAlsoOpenTheCardAndRecompositionDoesNothing() {
        var model by
            mutableStateOf(
                WorkCard("Titel", "DEMO-1", "Abnahme", FactoryStyle.PURPLE, canAccept = true)
            )
        var opens = 0
        var accepts = 0
        compose.setContent {
            YoloTheme { WorkCardScreen(model, open = { opens++ }, accept = { accepts++ }) }
        }
        compose.runOnIdle {
            model = model.copy(footer = "Neue Metadaten")
            assertEquals(0, opens)
            assertEquals(0, accepts)
        }
        compose.onNodeWithText("DEMO-1: Abnahme", useUnmergedTree = true).assertExists()
        compose.onNodeWithContentDescription(IntentAction.Accept.label).performClick()
        compose.runOnIdle {
            assertEquals(1, accepts)
            assertEquals(0, opens)
        }
        compose.onNodeWithContentDescription("Titel").performClick()
        compose.runOnIdle { assertEquals(1, opens) }
    }

    @Test
    fun blockedAcceptRemainsDisabledWhileTheCardCanStillBeOpened() {
        val card =
            WorkCard(
                "Titel",
                "",
                "Abnahme",
                FactoryStyle.PURPLE,
                canAccept = true,
                acceptBlocked = "Keine Verbindung zur Factory.",
            )
        var opens = 0
        compose.setContent {
            YoloTheme {
                WorkCardScreen(card, open = { opens++ }, accept = { fail("Blocked accept") })
            }
        }
        compose.onNodeWithContentDescription(IntentAction.Accept.label).assertIsNotEnabled()
        compose.onNodeWithContentDescription("Titel").performClick()
        compose.runOnIdle { assertEquals(1, opens) }
    }

    @Test
    fun filterChangesAndSearchRequireExplicitInputActions() {
        val searches = ArrayList<String>()
        val filters = ArrayList<Int>()
        compose.setContent {
            YoloTheme {
                CollectionFilters(
                    listOf(CollectionTab("Queue", 1), CollectionTab("Entwurf", 2)),
                    0,
                    filters::add,
                    "",
                    searches::add,
                )
            }
        }
        compose
            .onNodeWithContentDescription("Intents durchsuchen …")
            .performTextReplacement("letzte Eingabe")
        compose.runOnIdle {
            assertTrue(searches.isEmpty())
            assertTrue(filters.isEmpty())
        }
        compose.onNodeWithContentDescription("Intents durchsuchen …").performImeAction()
        compose.onNodeWithText("Entwurf (2)").performClick()
        compose.runOnIdle {
            assertEquals(listOf("letzte Eingabe"), searches)
            assertEquals(listOf(1), filters)
        }
    }

    @Test
    fun statusAndTokenPillsKeepTheirGapWithLongStatusOnNarrowCards() {
        var width by mutableStateOf(240.dp)
        var status by mutableStateOf("Wartet auf eine ausführliche Nutzerentscheidung")
        compose.setContent {
            YoloTheme {
                Box(Modifier.width(width)) {
                    WorkCardScreen(
                        WorkCard(
                            "Titel",
                            "DEMO-123",
                            status,
                            FactoryStyle.PURPLE,
                            tokens = "123.456 Tks",
                        ),
                        open = {},
                    )
                }
            }
        }
        for ((cardWidth, label) in
            listOf(
                240.dp to "Wartet auf eine ausführliche Nutzerentscheidung",
                360.dp to "Bereit",
            )) {
            compose.runOnIdle {
                width = cardWidth
                status = label
            }
            val statusBounds =
                compose
                    .onNode(
                        SemanticsMatcher.expectValue(
                            SemanticsProperties.StateDescription,
                            "DEMO-123: $label",
                        ),
                        useUnmergedTree = true,
                    )
                    .getUnclippedBoundsInRoot()
            val tokenBounds =
                compose
                    .onNode(
                        SemanticsMatcher.expectValue(
                            SemanticsProperties.StateDescription,
                            "123.456 Tks",
                        ),
                        useUnmergedTree = true,
                    )
                    .getUnclippedBoundsInRoot()
            assertTrue(
                "Pills need at least 8 dp gap: $statusBounds / $tokenBounds",
                tokenBounds.left - statusBounds.right >= 7.5.dp,
            )
        }
    }

    @Test
    fun searchFieldKeepsTwelveDpAboveTheClickableTabs() {
        compose.setContent {
            YoloTheme {
                CollectionFilters(
                    listOf(CollectionTab("Queue", 1), CollectionTab("Entwurf", 2)),
                    0,
                    {},
                    "",
                )
            }
        }
        val search =
            compose.onNodeWithContentDescription("Intents durchsuchen …").getUnclippedBoundsInRoot()
        val tab =
            compose
                .onNode(SemanticsMatcher.expectValue(SemanticsProperties.Selected, true))
                .getUnclippedBoundsInRoot()
        assertTrue(
            "Search and tab touch areas need 12 dp gap: $search / $tab",
            tab.top - search.bottom >= 11.5.dp,
        )
    }

    @Test
    fun intentShellKeepsUnsubmittedSearchAcrossTabReadsAndRowReplacement() {
        lateinit var shell: IntentListShell
        var bucket = 0
        var query = ""
        val searches = ArrayList<String>()
        compose.setContent {
            AndroidView(
                factory = { context ->
                    shell =
                        IntentListShell(
                            context,
                            { selected ->
                                bucket = selected
                                shell.filters(bucket, query, listOf(1, 2, 3))
                                shell.loading()
                            },
                            { submitted ->
                                query = submitted
                                searches.add(submitted)
                                shell.filters(bucket, query, listOf(1, 2, 3))
                                shell.loading()
                            },
                        )
                    shell.filters(bucket, query, listOf(1, 2, 3))
                    shell.view
                }
            )
        }
        val input = compose.onNodeWithContentDescription("Intents durchsuchen …")
        input.performTextReplacement("noch nicht abgeschickt")
        compose.onNodeWithText("Entwurf (2)").performClick()
        compose.onNodeWithText("Entwurf (2)").assertIsSelected()
        input.assertTextContains("noch nicht abgeschickt")
        compose.runOnIdle {
            assertTrue(searches.isEmpty())
            shell.rows.removeAllViews()
            shell.rows.addView(
                android.widget.TextView(shell.view.context).apply { text = "Ergebnis" }
            )
            shell.filters(bucket, query, listOf(4, 5, 6))
        }
        input.assertTextContains("noch nicht abgeschickt")
        compose.onNodeWithText("Archiv (6)").performClick()
        input.assertTextContains("noch nicht abgeschickt")
        input.performImeAction()
        compose.runOnIdle { assertEquals(listOf("noch nicht abgeschickt"), searches) }
        input.assertTextContains("noch nicht abgeschickt")
    }

    @Test
    fun nestedDrawerAddActionDoesNotNavigateAndBlockedRowsExplainTheirState() {
        var opens = 0
        var adds = 0
        val item =
            NavigationItem(
                "Intents",
                R.drawable.ic_list_checks,
                blocked = "Wähle zuerst ein Projekt aus.",
                addLabel = "+ Intent",
            )
        compose.setContent { YoloTheme { NavigationRowScreen(item, { opens++ }, { adds++ }) } }
        compose.onNodeWithContentDescription("Intents").assertIsNotEnabled()
        compose.onNodeWithText("+ Intent").performClick()
        compose.runOnIdle {
            assertEquals(0, opens)
            assertEquals(1, adds)
        }
    }

    @Test
    fun syncRepairActionDoesNotOpenTheRunnerAndFullCommitRemainsAccessible() {
        var opens = 0
        var repairs = 0
        val tile =
            SyncTile(
                "Runner",
                "/workspace",
                ProjectSync.Status.CURRENT,
                "123456789abcdef",
                "Referenzstand",
                messages = listOf("Literal **Text**"),
                open = { opens++ },
                action = SyncAction("Factory-Stand übernehmen") { repairs++ },
            )
        compose.setContent { YoloTheme { SyncTileScreen(tile) } }
        compose
            .onNodeWithContentDescription("123456789abcdef", useUnmergedTree = true)
            .assertExists()
        compose.onNodeWithText("Literal **Text**", useUnmergedTree = true).assertExists()
        compose.onNodeWithText("Factory-Stand übernehmen").performClick()
        compose.runOnIdle {
            assertEquals(1, repairs)
            assertEquals(0, opens)
        }
    }

    @Test
    fun boardCaptureKeepsDetachedComposeContentUntilTheLastAnimationOwnerReleasesIt() {
        lateinit var board: android.widget.FrameLayout
        lateinit var card: WorkCardView
        compose.setContent {
            AndroidView(
                factory = { context ->
                    android.widget.FrameLayout(context).also { root ->
                        board = root
                        card =
                            WorkCardView(context).also {
                                it.show(WorkCard("Titel", "", "Bereit", FactoryStyle.GREEN), {})
                                root.addView(it, android.widget.FrameLayout.LayoutParams(-1, -2))
                            }
                    }
                }
            )
        }
        compose.runOnIdle {
            val motion = OverviewMotion(board, 4)
            motion.track("card", 0)
            motion.add("card", 0, card)
            val snapshot = motion.capture()
            board.removeView(card)
            assertTrue(card.hasComposition)
            motion.playFrom(snapshot, board)
            snapshot.release()
            motion.finish()
            assertFalse(card.hasComposition)
        }
    }
}
