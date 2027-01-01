package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "de")
class IntentTooltipDependenciesTest {
    @Test
    @Config(qualifiers = "en")
    fun englishDependenciesIncludeTheEnglishStatus() {
        val flow =
            IntentFlow(
                JSONObject(
                    """{"tickets":[
            {"id":"known","key":"TEST-6","intent_title":"Prerequisite","status":"accepted"}
        ]}"""
                )
            )
        assertEquals(
            "Dependencies: TEST-6 · Prerequisite · Completed",
            RuntimeEnvironment.getApplication()
                .intentTooltipDependencies(flow, JSONObject("""{"depends_on":["known"]}""")),
        )
    }

    @Test
    fun dependenciesShowReferenceTitleStatusAndPreserveMissingIds() {
        val flow =
            IntentFlow(
                JSONObject(
                    """{"tickets":[
            {"id":"known","key":"TEST-6","intent_title":"Voraussetzung","status":"accepted"}
        ]}"""
                )
            )
        val ticket = JSONObject("""{"depends_on":["known","missing"]}""")
        val context = RuntimeEnvironment.getApplication()
        assertEquals(
            "Abhängigkeiten: TEST-6 · Voraussetzung · Abgeschlossen, missing",
            context.intentTooltipDependencies(flow, ticket),
        )
    }

    @Test
    fun emptyDependenciesAreExplicitAndLocalized() {
        val context = RuntimeEnvironment.getApplication()
        for (ticket in listOf(JSONObject(), JSONObject("""{"depends_on":[]}"""))) assertEquals(
            "Abhängigkeiten: Keine",
            context.intentTooltipDependencies(IntentFlow(null), ticket),
        )
    }
}
