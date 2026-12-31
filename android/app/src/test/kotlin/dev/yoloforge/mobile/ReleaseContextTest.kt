package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ReleaseContextTest {
    private fun definition() =
        JSONObject(
            """{"script":"script","manifest_blob":"blob","manifest":{"attributes":[
        {"key":"DEPLOY_RS9TM","label":"Deploy factory and runner on rs9tm","kind":"checkbox","default":false},
        {"key":"DEPLOY_RUNNER_LOCAL","label":"Deploy runner local","kind":"checkbox","default":false},
        {"key":"DEPLOY_PLAY_INTERNAL","label":"Deploy android app to google play","kind":"checkbox","default":true},
        {"key":"SKIP_TESTS","label":"skipTests","kind":"checkbox","default":false},
        {"key":"RESUME_TAG","label":"Existing tag","kind":"text"}
    ]}}"""
        )

    private fun form(text: String, history: List<JSONObject> = emptyList()): ReleaseFormState {
        val source = definition()
        val next = ReleaseContext.definition(source, text, history)
        assertEquals(
            false,
            source
                .getJSONObject("manifest")
                .getJSONArray("attributes")
                .getJSONObject(0)
                .getBoolean("default"),
        )
        assertTrue(ProjectRelease.sameDefinition(source, next))
        val fields = next.getJSONObject("manifest").getJSONArray("attributes")
        return ReleaseFormState(
            (0 until fields.length()).map { fields.getJSONObject(it) },
            emptyList(),
            false,
            null,
        )
    }

    @Test
    fun rolloutContextOpensEditableDefaultsWithoutConsumingTheAction() {
        assertNotNull(DirectAction.parse("Diese Änderungen müssen noch ausgerollt werden."))
        val text = "Noch nicht ausgerollt: Factory und Runner benötigen die neue Version."
        val action = requireNotNull(DirectAction.parse(text))
        assertEquals(DirectAction.Kind.RELEASE, action.kind)
        assertEquals(text, action.brief)
        assertEquals(text, DirectAction.visible(text, action))
        assertFalse(action.consumeOnOpen())
        val form = form(action.brief)
        val values = requireNotNull(form.values())
        assertTrue(values.getBoolean("DEPLOY_RS9TM"))
        assertTrue(values.getBoolean("DEPLOY_RUNNER_LOCAL"))
        assertFalse(values.getBoolean("DEPLOY_PLAY_INTERNAL"))
        assertFalse(values.getBoolean("SKIP_TESTS"))
        form.choices["DEPLOY_RS9TM"] = false
        assertFalse(requireNotNull(form.values()).getBoolean("DEPLOY_RS9TM"))
    }

    @Test
    fun onlyAnExplicitUnambiguousAvailableVersionIsUsed() {
        val history = listOf(JSONObject("""{"tag":"v1.2.3"}"""), JSONObject("""{"tag":"v1.2.4"}"""))
        assertEquals(
            "v1.2.3",
            form("Noch nicht ausgerollt: Factory benötigt `v1.2.3`.", history)
                .text["RESUME_TAG"]!!
                .text
                .toString(),
        )
        for (text in listOf("Neue Version.", "Version v9.9.9", "v1.2.3 oder v1.2.4")) assertEquals(
            "",
            form(text, history).text["RESUME_TAG"]!!.text.toString(),
        )
    }

    @Test
    fun completedRolloutAndCodeOrQuoteDoNotOfferARelease() {
        for (text in
            listOf(
                "Factory und Runner sind ausgerollt.",
                "```\nNoch nicht ausgerollt: Factory und Runner.\n```",
                "> Noch nicht ausgerollt: Factory und Runner.",
            )) assertNull(DirectAction.parse(text))
    }
}
