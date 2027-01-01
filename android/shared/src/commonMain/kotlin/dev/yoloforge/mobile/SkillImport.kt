package dev.yoloforge.mobile

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** The same bounded UTF-8 Skill bundle contract used by the desktop and Factory. */
object SkillImport {
    const val MAX_BYTES = 256 * 1024
    const val MAX_FILES = 64

    fun validateFiles(files: Map<String, String>) {
        require(files.isNotEmpty() && files.size <= MAX_FILES) {
            "1 bis 64 Skill-Dateien auswählen."
        }
        require(!files["SKILL.md"].isNullOrBlank()) { "SKILL.md fehlt oder ist leer." }
        require(files.values.sumOf { it.encodeToByteArray().size.toLong() } <= MAX_BYTES) {
            "Skill-Dateien dürfen zusammen höchstens 256 KiB enthalten."
        }
        files.forEach { (name, body) ->
            require(
                name.encodeToByteArray().size <= 200 &&
                    '\\' !in name &&
                    name.split('/').none { part ->
                        part.isEmpty() || part.startsWith('.') || part.any(Char::isISOControl)
                    } &&
                    !(name != "SKILL.md" && name.endsWith("/SKILL.md")) &&
                    '\u0000' !in body
            ) {
                "Ungültiger relativer Skill-Dateiname oder Dateiinhalt."
            }
            val segments = name.split('/')
            for (end in 1 until segments.size) {
                require(segments.take(end).joinToString("/") !in files) {
                    "Datei und Verzeichnis haben denselben Namen."
                }
            }
        }
    }

    fun request(requestId: String, input: JsonObject): JsonObject {
        val id = input.string("id")
        val name = input.string("name").trim()
        val description = input.string("description").trim()
        require(id.length <= 40 && id.matches(Regex("[a-z0-9]+(?:-[a-z0-9]+)*"))) {
            "Ungültige Skill-ID."
        }
        require(
            name.isNotEmpty() &&
                name.encodeToByteArray().size <= 80 &&
                name.none(Char::isISOControl)
        ) {
            "Ungültiger Skill-Name."
        }
        require(
            description.isNotEmpty() &&
                description.encodeToByteArray().size <= 360 &&
                description.none(Char::isISOControl)
        ) {
            "Beschreibung fehlt oder ist zu lang."
        }
        val files =
            input.objectAt("files").mapValues { (_, value) ->
                require(value is JsonPrimitive && value.isString) {
                    "Skill-Dateien müssen UTF-8-Text enthalten."
                }
                value.content
            }
        validateFiles(files)
        return buildJsonObject {
            put("request_id", requestId)
            put("id", id)
            put("name", name)
            put("description", description)
            put("current_version", input.getValue("current_version"))
            put("files", JsonObject(files.mapValues { JsonPrimitive(it.value) }))
        }
    }
}
