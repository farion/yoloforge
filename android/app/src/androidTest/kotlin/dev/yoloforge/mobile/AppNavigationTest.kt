package dev.yoloforge.mobile

import org.junit.runner.RunWith

import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.util.Base64
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.ByteArrayOutputStream
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

@RunWith(AndroidJUnit4::class)
class AppNavigationTest : AppFlowFixture() {
    @Test
    fun connectionMovesToMenuAndCanBeDisconnectedWhileRetrying() {
        withDelayedFactory(FactoryFlow { factory: DelayedFactory, vault: Vault ->
            factory.reply(
                SNAPSHOT,
                200,
                JSONObject(snapshot(false)).put("server_version", "1.2.3-test").toString()
            )
            factory.reply("GET /v1/me", 200, "{\"role\":\"operator\"}")
            click("Anmelden")
            waitView("Navigation öffnen", false)
            instrument.runOnMainSync(Runnable {
                val decor = activity.getWindow().getDecorView()
                assertNull(find(decor, "App-Einstellungen", false))
                assertNull(findLabel(decor, "Verbunden"))
                assertNull(
                    findLabel(
                        decor,
                        "Verbunden · " + Uri.parse(factory.endpoint()).getAuthority()
                    )
                )

            })
            click("Navigation öffnen")
            val status = waitLabel("Factory")
            val settings = waitView("App-Einstellungen", false)
            instrument.runOnMainSync(Runnable {
                val strip = status as ConnectionHeaderView
                val rows = strip.getParent() as ViewGroup
                assertSame(rows.getChildAt(0), strip)
                assertTrue(strip.getY() < settings.getY())

            })
            compose.clickText("Factory")
            waitLabel("Factory-Verbindung")
            compose.waitForText("Dieses Gerät")
            compose.waitForText("Factory-Server")
            waitLabel(factory.endpoint())
            waitLabel("1.2.3-test")
            waitLabel("operator")
            waitView("Trennen", false)
            click("Zurück")
            click("Navigation öffnen")

            val health = "GET /v1/health"
            factory.reply(health, 503, "{}")
            compose.clickText("Factory")
            waitLabel("Verbinde...")
            waitLabel("1.2.3-test")
            val draftKey = "draft:" + factory.endpoint() + ":demo"
            try {
                vault.put(draftKey, JSONObject().put("prompt", "Lokaler Entwurf"))
                vault.put("pending", JSONObject().put("base", factory.endpoint()))
                click("Trennen")
                compose.openLogin()
                assertEquals(factory.endpoint(), compose.namedInputText("Factory-Adresse (HTTPS)"))
                assertNull(vault.get("credentials"))
                assertEquals("Lokaler Entwurf", requireNotNull(vault.get(draftKey)).getString("prompt"))
                assertEquals(factory.endpoint(), requireNotNull(vault.get("pending")).getString("base"))
            } finally {
                vault.put(draftKey, null)
            }

        })
    }

    @Test
    fun factoryMenuSitsRightOfProjectChooserAndLoadsUsageOnlyOnSelection() {
        withDelayedFactory(FactoryFlow { factory: DelayedFactory, vault: Vault ->
            factory.reply(
                "GET " + PROJECT + "/usage", 200,
                "{\"project_id\":\"demo\",\"first_observed_unix_ms\":null,\"groups\":[]}"
            )
            selectDemo()
            val menu = windowControl("Factory-Menü", false)
            val chooser = compose.taggedBounds("project-chooser")
            val position = IntArray(2)
            instrument.runOnMainSync(Runnable { menu.getLocationInWindow(position) })
            assertTrue("Factory menu must be right of project dropdown", position[0] >= chooser[2])
            assertTrue(menu.getWidth() >= FactoryStyle.dp(activity, 48))
            click("Factory-Menü")
            compose.assertActionEnabled("Projekt pausieren", true)
            compose.assertActionEnabled("Verbrauch", true)
            assertEquals(0, factory.count("GET " + PROJECT + "/usage").toLong())
            assertEquals(0, factory.count("POST " + PROJECT + "/pause").toLong())
            instrument.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
            assertEquals(0, factory.count("GET " + PROJECT + "/usage").toLong())
            click("Factory-Menü")
            click("Verbrauch")
            waitLabel("Verbrauch - Testprojekt")
            compose.waitForText("Noch kein Tokenverbrauch erfasst.")
            assertEquals(1, factory.count("GET " + PROJECT + "/usage").toLong())
            assertEquals(0, factory.count("POST " + PROJECT + "/pause").toLong())
            click("Zurück")
            waitView("Factory-Menü", false)
            compose.assertProjectChooserLabel("Testprojekt")

        })
    }

    @Test
    fun projectChooserUsesNativeDropdownAndPreservesSelectionOnBack() {
        withDelayedFactory(FactoryFlow { factory: DelayedFactory, vault: Vault ->
            val sample = JSONObject(snapshot(false))
            sample.getJSONArray("projects")
                .put(demo(true).put("id", "other").put("name", "Anderes Projekt").put("key", "AND"))
            factory.reply(SNAPSHOT, 200, sample.toString())
            click("Anmelden")
            click("Navigation öffnen")
            selectProject("Projekt auswählen", "Anderes Projekt")
            compose.assertProjectChooserLabel("Anderes Projekt")
            assertEquals("other", requireNotNull(vault.get("project-choice:" + factory.endpoint())).getString("id"))

            compose.openProjectChooser()
            compose.waitForProjectOption("Anderes Projekt")
            instrument.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
            compose.waitForProjectPopupClosed()
            compose.assertProjectChooserLabel("Anderes Projekt")
            assertEquals("other", requireNotNull(vault.get("project-choice:" + factory.endpoint())).getString("id"))
            click("Factory-Menü")
            compose.assertActionEnabled("Projekt fortsetzen", true)
            instrument.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)

        })
    }

    @Test
    fun projectIdentityAndDialogBackFollowAndroidNavigation() {
        withDelayedFactory(FactoryFlow { factory: DelayedFactory, vault: Vault ->
            val sample = JSONObject(snapshot(false))
            val projects = sample.getJSONArray("projects")
            projects.getJSONObject(0).put("key", "DEMO")
            val image = Bitmap.createBitmap(128, 128, Bitmap.Config.ARGB_8888)
            image.eraseColor(-0xbd5501)
            val png = ByteArrayOutputStream()
            assertTrue(image.compress(Bitmap.CompressFormat.PNG, 100, png))
            projects.put(
                JSONObject().put("id", "logo").put("name", "Logoprojekt").put("key", "LOGO")
                    .put(
                        "logo",
                        JSONObject().put(
                            "png_base64",
                            Base64.encodeToString(png.toByteArray(), Base64.NO_WRAP)
                        )
                    )
            )
            factory.reply(SNAPSHOT, 200, sample.toString())

            click("Anmelden")
            waitLabel("Overview")
            assertFalse(controlExists("Zurück"))
            click("Navigation öffnen")
            compose.openProjectChooser()
            compose.waitForProjectOption("Logoprojekt")
            assertEquals(
                image.getPixel(64, 64).toLong(),
                compose.imageCenterColor("Projektlogo: Logoprojekt").toLong()
            )
            compose.clickText("Logoprojekt")
            compose.waitForProjectPopupClosed()
            val overviewLogo = waitLabel("Projektlogo: Logoprojekt")
            assertEquals(
                image.getPixel(64, 64).toLong(),
                compose.imageCenterColor("Projektlogo: Logoprojekt").toLong()
            )
            instrument.runOnMainSync(Runnable {
                assertFalse(
                    hasLabel(
                        activity.getWindow().getDecorView(), "LOGO"
                    )
                )
            })
            compose.assertProjectChooserLabel("Logoprojekt")
            compose.assertNavigationAddControls()
            click("+ Intent")
            val heading = waitLabel("neuer Intent")
            val projectLogo = waitLabel("Projektlogo: Logoprojekt")
            instrument.waitForIdleSync()
            instrument.runOnMainSync(Runnable {
                val slot = projectLogo.getParent() as ViewGroup
                val header = heading.getParent() as ViewGroup
                assertSame(header, slot.getParent())
                assertSame(heading, header.getChildAt(header.indexOfChild(slot) + 1))
                assertTrue(projectLogo.getWidth() > 0 && slot.getRight() <= heading.getLeft())

            })
            click("Zurück")
            waitLabel("Overview")
            click("Navigation öffnen")
            selectProject("LOGO · Logoprojekt", "Testprojekt")
            assertLabel("Projektlogo: Testprojekt")
            click("+ Intent")
            assertLabel("neuer Intent")
            assertLabel("Projektlogo: Testprojekt")
            assertFalse(controlExists("Navigation öffnen"))
            assertFalse(controlExists("Entwurf schließen"))
            val back = windowControl("Zurück", false)
            instrument.runOnMainSync(Runnable {
                assertSame(
                    back,
                    (back.getParent() as ViewGroup).getChildAt(0)
                )
            })
            fill("Was soll bearbeitet werden?", "Lokaler Testentwurf")
            click("Zurück")
            waitLabel("Overview")
            assertFalse(controlExists("Zurück"))
            click("Navigation öffnen")
            click("+ Intent")
            assertEquals("Lokaler Testentwurf", compose.intentText())
            instrument.runOnMainSync(Runnable { (activity as MainActivity).onBackPressedDispatcher.onBackPressed() })
            waitLabel("Overview")
            assertFalse(controlExists("Zurück"))
            click("Navigation öffnen")
            click("App-Einstellungen")
            compose.clickText("Android-Benachrichtigungen")
            assertFalse(controlExists("Navigation öffnen"))
            click("Zurück")
            waitLabel("App-Einstellungen")
            click("Zurück")
            waitLabel("Overview")

        })
    }

    @Test
    fun intentAndSessionListsShowProjectCounts() {
        withDelayedFactory(FactoryFlow { factory: DelayedFactory, vault: Vault ->
            val sample = JSONObject(snapshot(false))
            sample.getJSONArray("tickets")
                .put(JSONObject("{\"id\":\"draft\",\"project_id\":\"demo\",\"status\":\"draft\",\"draft\":true,\"prompt\":\"Testentwurf\",\"intent_title\":\"Testentwurf\"}"))
                .put(JSONObject("{\"id\":\"done\",\"project_id\":\"demo\",\"status\":\"cancelled\",\"prompt\":\"Testarchiv\",\"intent_title\":\"Testarchiv\"}"))
                .put(JSONObject("{\"id\":\"other\",\"project_id\":\"other\",\"prompt\":\"Anderes Projekt\"}"))
            factory.reply(SNAPSHOT, 200, sample.toString())
            click("Anmelden")
            click("Navigation öffnen")
            selectProject("Projekt auswählen", "Testprojekt")
            compose.assertNavigationCount("Intents", "1")
            click("Intents")
            assertFilterTabs(0, "Queue (1)", "Entwurf (1)", "Archiv (1)")
            assertLabel("Testintent")
            click("Entwurf (1)")
            assertFilterTabs(1, "Queue (1)", "Entwurf (1)", "Archiv (1)")
            assertLabel("Testentwurf")
            click("Archiv (1)")
            assertLabel("Testarchiv")
            fill("Intents durchsuchen …", "ohne Treffer")
            assertLabel("Keine passenden Intents.")
            assertFilterTabs(2, "Queue (1)", "Entwurf (1)", "Archiv (1)")
            click("Navigation öffnen")
            click("Chats")
            assertFilterTabs(0, "Offen (1)", "Archiviert (0)")
            click("Archiviert (0)")
            assertFilterTabs(1, "Offen (1)", "Archiviert (0)")
            click("Offen (1)")
            factory.reply(
                "/v1/projects/demo/agents",
                200,
                "{\"implementer\":[],\"reviewer\":[],\"sessions\":[],\"cleanup\":{}}"
            )
            click("Navigation öffnen")
            click("Agenten")
            click("Implementer")
            assertNotNull(windowControl("Keine aktiven Intents.", false, true))

        })
    }

    @Test
    fun chatsHeaderShowsDirectCreateAndRefreshActions() {
        withDelayedFactory(FactoryFlow { factory: DelayedFactory, vault: Vault ->
            selectDemo()
            click("Navigation öffnen")
            click("Chats")
            val create = windowControl("Neuer Chat", false)
            val refresh = windowControl("Aktualisieren", false)
            instrument.runOnMainSync(Runnable {
                assertTrue(create is NavigationActionView)
                assertTrue(refresh is NavigationActionView)
                assertSame(create.getParent(), refresh.getParent())
                val header = create.getParent() as ViewGroup
                assertEquals(
                    (header.indexOfChild(create) + 1).toLong(),
                    header.indexOfChild(refresh).toLong()
                )
                assertNull(find(header, "Weitere Aktionen", false))

            })

        })
    }

    @Test
    fun chatsMenuShowsInputIndicatorWithoutWorkingChats() {
        withDelayedFactory(FactoryFlow { factory: DelayedFactory, vault: Vault ->
            val sample = JSONObject(snapshot(false))
            sample.put(
                "directs", JSONArray(
                    """
                [{"id":"question","project_id":"demo","state":"open","current_command_id":"waiting"}]
                
                """.trimIndent()
                )
            )
            sample.getJSONArray("commands").put(
                JSONObject(
                    """
                {"id":"waiting","kind":"run_agent","state":"accepted","agent_progress":{"phase":"waiting_input"}}
                
                """.trimIndent()
                )
            )
            val navigation = JSONObject().put("project_id", "demo").put("working_agents", 0)
                .put("activity_working", 0)
            factory.reply(
                SNAPSHOT,
                200,
                JSONObject().put("snapshot", sample).put("navigation", navigation).toString()
            )
            selectDemo()
            click("Navigation öffnen")
            compose.assertActionReason("Chats", "Eingabe nötig")

        })
    }

    @Test
    fun agentsMenuShowsWhiteCountAndHidesItWhenWorkEnds() {
        withDelayedFactory(FactoryFlow { factory: DelayedFactory, vault: Vault ->
            val reply = JSONObject().put("snapshot", JSONObject(snapshot(false)))
            val navigation = JSONObject().put("project_id", "demo").put("working_agents", 4)
                .put("activity_working", 1).put("activity_open", 2)
            factory.reply(SNAPSHOT, 200, reply.put("navigation", navigation).toString())
            selectDemo()
            click("Navigation öffnen")
            compose.assertNavigationCount("Agenten", "4")
            factory.reply(
                SNAPSHOT,
                200,
                reply.put("navigation", navigation.put("working_agents", 0)).toString()
            )
            compose.waitForNavigationCountAbsent("Agenten", "4")

        })
    }

    @Test
    fun agentsMenuHasNoRoleShortcutsAfterReattachment() {
        withDelayedFactory(FactoryFlow { factory: DelayedFactory, vault: Vault ->
            val agents = JSONObject(
                """
                {"sessions":[
                    {"role":"engineer","state":"accepted"},
                    {"role":"merger","state":"finalizing"},
                    {"role":"orchestrator","state":"waiting_input"},
                    {"role":"memorizer","state":"pending"},
                    {"role":"supervisor","state":"succeeded"}]}
                
                """.trimIndent()
            )
            factory.reply("/v1/projects/demo/agents", 200, agents.toString())
            selectDemo()
            click("Navigation öffnen")
            val roles = arrayOf<String?>(
                "Engineer",
                "Integrator",
                "Orchestrator",
                "Memorizer",
                "Supervisor"
            )
            for (role in roles) assertFalse(controlExists(requireNotNull(role)))
            compose.reattachAgentsRow(requireNotNull(activity as MainActivity?))
            for (role in roles) assertFalse(controlExists(requireNotNull(role)))
            click("Agenten")
            assertTrue(controlExists("Navigation öffnen"))

        })
    }

    @Test
    fun directsKeepTheirListLayoutAndAgentTilesOpenAssignments() {
        withDelayedFactory(FactoryFlow { factory: DelayedFactory, vault: Vault ->
            val sample = JSONObject(snapshot(false))
            sample.put(
                "directs", JSONArray(
                    """
                [{"id":"direct","project_id":"demo","reference":"DEMO-D1","state":"open"}]
                
                """.trimIndent()
                )
            )
            sample.getJSONArray("streams").put(
                JSONObject(
                    """
                {"id":"activity-stream","project_id":"demo","goal":"Projekt prüfen"}
                
                """.trimIndent()
                )
            )
            sample.getJSONArray("commands").put(
                JSONObject(
                    """
                {"id":"activity","stream_id":"activity-stream","kind":"run_agent","state":"accepted",
                 "agent_spec":{"role":"supervisor"},"agent_progress":{"phase":"starting","summary":"Projektstand lesen"}}
                
                """.trimIndent()
                )
            )
            val reply = JSONObject().put("snapshot", sample)
                .put("activity_counts", JSONObject().put("active", 32).put("archive", 0))
                .put("direct_counts", JSONObject().put("active", 5).put("archive", 8))
            factory.reply(SNAPSHOT, 200, reply.toString())

            selectDemo()
            click("Navigation öffnen")
            val chatsY = center(windowControl("Chats", false))[1]
            val intentsY = center(windowControl("Intents", false))[1]
            val overviewY = center(windowControl("Overview", false))[1]
            assertTrue(chatsY < intentsY && intentsY < overviewY)
            click("Chats")
            assertFilterTabs(0, "Offen (5)", "Archiviert (8)")
            assertIntentPill("Chat", "DEMO-D1: Bereit für Prompt", FactoryStyle.BLUE)
            sample.getJSONArray("directs").getJSONObject(0).put("state", "archived")
                .put("root_command_id", "direct-run")
            sample.put(
                "session_titles",
                JSONObject().put("ses_factory_directrun", "Suche verbessern")
            )
            factory.reply(SNAPSHOT, 200, reply.toString())
            click("Archiviert (8)")
            assertFilterTabs(1, "Offen (5)", "Archiviert (8)")
            assertIntentPill("Suche verbessern", "DEMO-D1: Archiviert", FactoryStyle.MUTED)
            sample.getJSONArray("directs").getJSONObject(0).put("state", "open")
            factory.reply(SNAPSHOT, 200, reply.toString())
            click("Offen (5)")
            assertFilterTabs(0, "Offen (5)", "Archiviert (8)")
            factory.reply(
                "/v1/projects/demo/agents", 200, """
                {"implementer":[{"id":"intent","title":"Testintent","key":"DEMO-1"},
                  {"id":"legacy","title":"Ohne Nummer"}],"reviewer":[],"sessions":[],"cleanup":{}}
                
                """.trimIndent()
            )
            click("Navigation öffnen")
            click("Agenten")
            compose.assertTextBelow("Implementer", "2 aktiv · im Rahmen eines Intents")
            compose.clickText("2 aktiv · im Rahmen eines Intents")
            assertNotNull(windowControl("Ohne Nummer", false, true))
            val assigned = windowControl("DEMO-1: Testintent", false, true)
            tap(center(assigned))
            waitLabel("Testintent")

        })
    }

    @Test
    fun intentDetailKeepsNavigationAvailableAlongsideBack() {
        withDelayedFactory(FactoryFlow { factory: DelayedFactory, vault: Vault ->
            click("Anmelden")
            click("Navigation öffnen")
            click("Intents")
            click("Testintent")
            waitLabel("Testintent")
            val back = windowControl("Zurück", false)
            instrument.runOnMainSync(Runnable {
                assertSame(
                    back,
                    (back.getParent() as ViewGroup).getChildAt(0)
                )
            })
            click("Navigation öffnen")
            click("Overview")
            waitLabel("Overview")
            assertFalse(controlExists("Zurück"))
            click("Navigation öffnen")
            click("Intents")
            click("Testintent")
            waitLabel("Testintent")
            click("Zurück")
            waitLabel("Intents")

        })
    }

    @Test
    fun syncStatusUpdatesKeepTheScreenAndViewportAttached() {
        withDelayedFactory(FactoryFlow { factory: DelayedFactory, vault: Vault ->
            val sample = JSONObject(snapshot(false)).put("boot_id", "sync-boot")
            sample.getJSONArray("server_capabilities").put(ProjectSync.STATUS_CAPABILITY)
                .put(ProjectSync.CAPABILITY)
            sample.getJSONArray("projects").getJSONObject(0).put("_metadata", true)
            val status = JSONObject().put("boot_id", "sync-boot")
                .put(
                    "state", JSONObject().put("head", "a".repeat(40)).put(
                        "integration",
                        JSONObject().put(
                            "check",
                            JSONObject().put("integration", 380).put("state", "running")
                        )
                    )
                )
            factory.reply(SNAPSHOT, 200, sample.toString())
            factory.reply("GET /v1/projects/demo/sync-status?compare=false", 200, status.toString())
            factory.reply("GET /v1/projects/demo/sync-status?compare=true", 200, status.toString())
            click("Anmelden")
            click("Navigation öffnen")
            selectProject("Projekt auswählen", "Testprojekt")
            val detailReads = factory.count("GET /v1/projects/demo")
            click("Synchronisierung")
            waitLabel("Projektstand")
            instrument.runOnMainSync(Runnable {
                try {
                    val type = MainActivity::class.java
                    val generation = type.getDeclaredField("generation")
                    generation.setAccessible(true)
                    val body = type.getDeclaredField("pageBody")
                    body.setAccessible(true)
                    val snapshot = type.getDeclaredField("snapshot")
                    snapshot.setAccessible(true)
                    val header = type.getDeclaredField("screenHeader")
                    header.setAccessible(true)
                    val controls = requireNotNull(header.get(activity) as ViewGroup?)
                    val action = controls.findViewWithTag<View>("sync-header-integrator")
                    assertTrue(
                        "Integrator content must be icon-only agent navigation",
                        action is AgentNavigationView
                    )
                    val integrator = action as AgentNavigationView
                    assertEquals(1, integrator.agents.size.toLong())
                    assertEquals("Integrator", integrator.agents.get(0).label)
                    assertSame(controls, integrator.getParent())
                    assertSame(integrator, controls.getChildAt(controls.getChildCount() - 1))
                    val before = generation.getInt(activity)
                    val viewport = body.get(activity)
                    val root =
                        (activity.findViewById<View>(android.R.id.content) as ViewGroup).getChildAt(0)
                    // A fresh metadata event and a sync-status reply must both
                    // update this screen, not navigate through "Projekt laden".
                    (snapshot.get(activity) as JSONObject).getJSONArray("projects").getJSONObject(0)
                        .put("_metadata", true)
                    (activity as MainActivity).renderProjectSync()
                    (activity as MainActivity).projectSync()
                    assertSame(integrator, controls.findViewWithTag<View>("sync-header-integrator"))
                    assertEquals(before.toLong(), generation.getInt(activity).toLong())
                    assertSame(viewport, body.get(activity))
                    assertSame(
                        root,
                        (activity.findViewById<View>(android.R.id.content) as ViewGroup).getChildAt(0)
                    )
                    assertTrue((viewport as View).isAttachedToWindow())
                } catch (failure: ReflectiveOperationException) {
                    throw AssertionError(failure)
                } catch (failure: JSONException) {
                    throw AssertionError(failure)
                }
            })
            assertEquals(detailReads.toLong(), factory.count("GET /v1/projects/demo").toLong())
            assertFalse(
                "Sync Integrator must not have a visible text label",
                compose.hasText("Integrator")
            )
            assertFalse(controlExists("Zum Integrator"))
            assertFalse(controlExists("Go to Integrator"))
            click("Integrator")
            instrument.runOnMainSync(Runnable {
                try {
                    val title = MainActivity::class.java.getDeclaredField("screenTitle")
                    title.setAccessible(true)
                    assertEquals("Integrator", title.get(activity))
                } catch (failure: ReflectiveOperationException) {
                    throw AssertionError(failure)
                }
            })

        })
    }

    @Test
    fun componentLogFiltersAndLoadsOlderAndLiveEntries() {
        withDelayedFactory(FactoryFlow { factory: DelayedFactory, vault: Vault ->
            val runner = "870ec41a-9099-4bba-af29-c02753bdc6c2"
            val other = "870ec41a-9099-4bba-af29-c02753bdc6c3"
            factory.reply(
                SNAPSHOT, 200, JSONObject(snapshot(false)).put(
                    "runners", JSONArray()
                        .put(JSONObject().put("id", runner).put("name", "Test-Runner"))
                        .put(JSONObject().put("id", other).put("name", "Zweiter Runner"))
                ).toString()
            )
            val history = "GET /v1/events/history"
            val live = "GET /v1/events?after=12"
            val scheduling = logEvent(10, "command.created", "planung", runner, "pending")
            val accepted = logEvent(11, "command.updated", "ausführung", runner, "accepted")
            val failed = logEvent(12, "command.updated", "zweiter-lauf", other, "failed")
            factory.reply(
                history,
                200,
                "{\"events\":[" + scheduling + "," + accepted + "," + failed + "],\"next_before\":10}"
            )
            factory.reply(
                history + "?before=10",
                200,
                "{\"events\":[" + logEvent(
                    9,
                    "question.created",
                    "alt",
                    runner,
                    ""
                ) + "],\"next_before\":null}"
            )
            factory.reply(live, 503, "{}")
            click("Anmelden")
            click("Navigation öffnen")
            assertFalse(controlExists("Diagnose"))
            click("Log")
            val first =
                compose.waitForTextContaining("[Runner · Zweiter Runner]  Auftrag fehlgeschlagen")
            val second =
                compose.waitForTextContaining("[Runner · Test-Runner]  Auftrag angenommen · run_agent · starting · ausführung")
            compose.waitForTextContaining("[Factory]  Auftrag eingeplant")
            assertTrue(first[1] < second[1])
            click("Aktualisieren")
            compose.waitForTextContaining("[GUI]  GET /v1/events · HTTP 503")
            chooseLogSource("GUI", "GUI")
            compose.waitForTextContaining("[GUI]  GET /v1/events · HTTP 503")
            assertFalse(compose.hasText("Ältere Einträge laden"))
            assertNoLogLine("Auftrag eingeplant")
            chooseLogSource("Test-Runner", "Runner · Test-Runner")
            compose.waitForTextContaining("[Runner · Test-Runner]  Auftrag angenommen")
            assertNoLogLine("Zweiter Runner")
            assertNoLogLine("Auftrag eingeplant")
            assertNoLogLine("HTTP 503")
            chooseLogSource("Factory", "Factory")
            compose.waitForTextContaining("[Factory]  Auftrag eingeplant")
            compose.clickText("Ältere Einträge laden")
            compose.waitForTextContaining("[Factory]  question.created · starting · alt")
            assertFalse(compose.hasText("Ältere Einträge laden"))
            assertEquals(1, factory.count(history + "?before=10").toLong())
            factory.reply(
                live,
                200,
                "{\"events\":[" + logEvent(
                    13,
                    "command.created",
                    "live",
                    runner,
                    "pending"
                ) + "],\"next_cursor\":13}"
            )
            factory.reply("GET /v1/events?after=13", 200, "{\"events\":[],\"next_cursor\":13}")
            compose.waitForTextContaining("[Factory]  Auftrag eingeplant · run_agent · starting · live")
            compose.waitForTextContaining("question.created · starting · alt")

        })
    }

    @Test
    fun infrastructureUpdatesObservationsWithoutLeavingTheList() {
        withDelayedFactory(FactoryFlow { factory: DelayedFactory, vault: Vault ->
            val before = JSONObject(snapshot(false)).put("server_version", "1.2.3")
                .put("protocol_version", 1)
            factory.reply(SNAPSHOT, 200, before.toString())
            val clients = "GET /v1/desktop/clients"
            factory.reply(clients, 200, "[]")
            click("Anmelden")
            click("Navigation öffnen")
            click("Infrastructure")
            waitLabel("Factory-Server")
            waitLabel("v1.2.3 · Protokoll 1")
            waitLabel("Dieses Gerät")
            val desktop = JSONObject().put("id", "test:desktop").put("name", "Desktop-Testclient")
                .put("ip", "192.0.2.5").put("observed_unix_ms", System.currentTimeMillis())
                .put("protocol_version", 1)
            factory.reply(clients, 200, JSONArray().put(desktop).toString())
            factory.reply(SNAPSHOT, 200, before.put("server_version", "1.2.4").toString())
            waitLabel("v1.2.4 · Protokoll 1")
            val client = waitLabel("Desktop-Testclient")
            assertLabel("192.0.2.5")
            assertLabel("Infrastructure")
            compose.clickAction("Desktop-Testclient")
            waitLabel("Client")
            assertFalse(controlExists("Navigation öffnen"))
            click("Zurück")
            waitLabel("Desktop-Testclient")
            waitLabel("Infrastructure")

        })
    }
}

