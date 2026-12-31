package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import kotlinx.serialization.SerializationException

class FactoryModelSettingsTest {
    @Test
    fun catalogUsesStableIdsAndOrderedNativeVariants() {
        val settings =
            FactoryModelSettings.decode(
                """{
                "revision":7,"future":true,
                "accesses":[{"id":"a","name":"Account","models":["x/fast","x"],
                  "transports":{"x":"chat"},"details":{
                    "x/fast":{"name":"Fast","variants":["low","high"],"future":1},
                    "x":{"name":"Base"}}}],
                "roles":{"implementer":{"access_id":"a","model_id":"x/fast"},"reviewer":null},
                "default_model":{"access_id":"a","model_id":"x"},
                "reasoning":{"default":{"mode":"variant","id":"high"},
                    "implementer":{"mode":"model_default"},"reviewer":{"mode":"inherit"}}
            }"""
            )!!
        val access = settings.accesses.single()
        assertEquals(listOf("x/fast", "x"), access.models)
        assertEquals("Fast / Account", access.label("x/fast"))
        assertEquals(listOf("low", "high"), access.details["x/fast"]?.variants)
        assertEquals(emptyList(), access.details["x"]?.variants)
        assertEquals(ModelSelection("a", "x/fast"), settings.model("implementer"))
        assertEquals(ModelSelection("a", "x"), settings.model("reviewer"))
        assertEquals(ModelReasoning.ModelDefault, settings.preference("implementer"))
        assertEquals(ModelReasoning.Variant("high"), settings.preference("reviewer"))
    }

    @Test
    fun unconfiguredAndLegacyCatalogs() {
        assertNull(FactoryModelSettings.decode("null"))
        val settings =
            FactoryModelSettings.decode(
                """{"accesses":[{"id":"local","models":["x"]}],"default_model":null}"""
            )!!
        assertEquals("x / local", settings.accesses.single().label("x"))
        assertNull(settings.model("implementer"))
        assertEquals(ModelReasoning.ModelDefault, settings.preference("implementer"))
    }

    @Test
    fun incompleteOrMalformedCatalogIsNotAnExplicitDeletion() {
        for (input in
            listOf(
                "{}",
                """{"accesses":null}""",
                """{"accesses":{}}""",
                """{"accesses":[{"id":"a"}]}""",
                """{"accesses":[{"id":"a","models":[1]}]}""",
                """{"accesses":[{"id":"a","models":[],"details":{"x":{"name":"X","variants":false}}}]}""",
                """{"accesses":[],"default_model":{"access_id":"a"}}""",
                """{"accesses":[],"reasoning":{"default":{"mode":"variant"}}}""",
                """{"accesses":[]} garbage""",
            )) assertFailsWith<SerializationException>(input) { FactoryModelSettings.decode(input) }
    }
}
