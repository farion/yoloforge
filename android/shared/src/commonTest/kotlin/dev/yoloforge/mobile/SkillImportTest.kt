package dev.yoloforge.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

class SkillImportTest {
    @Test
    fun metadataLimitsMatchFactoryUtf8ByteLimits() {
        val baseline =
            Json.parseToJsonElement(
                """{"id":"test","name":"Skill","description":"Example","current_version":0,"files":{"SKILL.md":"# Skill"}}"""
            ) as JsonObject
        val accepted =
            JsonObject(
                baseline +
                    mapOf(
                        "id" to JsonPrimitive("a".repeat(40)),
                        "name" to JsonPrimitive("界".repeat(26) + "ab"),
                        "description" to JsonPrimitive("界".repeat(120)),
                    )
            )
        SkillImport.request("accepted", accepted)
        listOf("id" to "a".repeat(41), "name" to "界".repeat(27), "description" to "界".repeat(121))
            .forEach { (field, value) ->
                assertFailsWith<IllegalArgumentException> {
                    SkillImport.request(
                        "rejected",
                        JsonObject(baseline + (field to JsonPrimitive(value))),
                    )
                }
            }
    }

    @Test
    fun requestPreservesFullBundleAndVersionGuard() {
        val input =
            Json.parseToJsonElement(
                """{"id":"test-skill","name":"Skill","description":"Example","current_version":2,"files":{"SKILL.md":"# Skill","scripts/run.py":"print('ok')"}}"""
            ) as JsonObject
        val output = SkillImport.request("request", input)
        assertEquals(input["files"], output["files"])
        assertEquals(input["current_version"], output["current_version"])
        assertEquals("request", output.string("request_id"))
    }

    @Test
    fun rejectsMissingMainFileTraversalHiddenFilesAndFileDirectoryCollisions() {
        val invalid =
            listOf(
                emptyMap(),
                mapOf("SKILL.md" to ""),
                mapOf("SKILL.md" to "# Skill", "../key" to "data"),
                mapOf("SKILL.md" to "# Skill", "a/.hidden" to "data"),
                mapOf("SKILL.md" to "# Skill", "a\\b" to "data"),
                mapOf("SKILL.md" to "# Skill", "a/SKILL.md" to "data"),
                mapOf("SKILL.md" to "# Skill", "a" to "file", "a/file" to "data"),
                mapOf("SKILL.md" to "# Skill", "a" to "\u0000"),
            )
        invalid.forEach { files ->
            assertFailsWith<IllegalArgumentException> { SkillImport.validateFiles(files) }
        }
    }

    @Test
    fun limitsCountUtf8BytesAndAllFiles() {
        SkillImport.validateFiles(mapOf("SKILL.md" to "a".repeat(SkillImport.MAX_BYTES)))
        assertFailsWith<IllegalArgumentException> {
            SkillImport.validateFiles(
                mapOf("SKILL.md" to "界".repeat(SkillImport.MAX_BYTES / 3 + 1))
            )
        }
        val files = (1..64).associate { "file-$it" to "text" } + ("SKILL.md" to "# Skill")
        assertFailsWith<IllegalArgumentException> { SkillImport.validateFiles(files) }
    }

    @Test
    fun autoLanguageUsesGermanOnlyForGermanSystemLanguage() {
        assertEquals("de", AppLanguage.Auto.resolved("de"))
        assertEquals("en", AppLanguage.Auto.resolved("fr"))
        assertEquals("en", AppLanguage.English.resolved("de"))
        assertEquals("de", AppLanguage.German.resolved("en"))
    }
}
