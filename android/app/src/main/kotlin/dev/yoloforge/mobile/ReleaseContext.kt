package dev.yoloforge.mobile

import org.json.JSONObject

/** Read-only defaults for the existing manifest editor, never a release request. */
internal object ReleaseContext {
    private fun pending(line: String): Boolean =
        listOf(
                "noch nicht ausgerollt",
                "noch ausgerollt werden",
                "not yet deployed",
                "not yet rolled out",
                "rollout pending",
            )
            .any { line.lowercase().contains(it) }

    private fun targets(text: String): Set<String> {
        val words = text.lowercase().split(Regex("[^\\p{L}\\p{N}]+")).toSet()
        return setOf("factory", "runner", "android", "desktop").intersect(words)
    }

    private fun prose(text: String): String {
        var fence: String? = null
        return text
            .lines()
            .filter { line ->
                val marker = DirectAction.FENCE.matcher(line)
                if (marker.matches()) {
                    val token = requireNotNull(marker.group(1))
                    if (fence == null) fence = token
                    else if (
                        token.startsWith(requireNotNull(fence)) &&
                            marker.group(2).orEmpty().isBlank()
                    )
                        fence = null
                    false
                } else
                    fence == null && !line.trimStart().startsWith(">") && !line.startsWith("    ")
            }
            .joinToString("\n")
            .replace("`", "")
            .replace("**", "")
    }

    fun pendingRollout(text: String): Boolean = prose(text).lines().any(::pending)

    fun definition(source: JSONObject, text: String, history: List<JSONObject>): JSONObject {
        val definition = JSONObject(source.toString())
        val fields =
            definition.optJSONObject("manifest")?.optJSONArray("attributes") ?: return definition
        val context = prose(text)
        val requested = context.lines().filter(::pending).flatMap { targets(it) }.toSet()
        val words = context.split(Regex("[^\\p{L}\\p{N}.\\-]+")).map { it.trimEnd('.') }.toSet()
        val versionKeys = setOf("RESUME_TAG", "RELEASE_TAG", "TAG", "VERSION")
        val available =
            history.map { ProjectRelease.title(it) } +
                (0 until fields.length())
                    .map { fields.getJSONObject(it) }
                    .filter { it.optString("key") in versionKeys }
                    .flatMap { ReleaseFormState.options(it) }
        val tags = available.filter { it.isNotEmpty() && it in words }.toSet()
        for (i in 0 until fields.length()) {
            val field = fields.getJSONObject(i)
            val key = field.optString("key")
            val description = key.replace('_', ' ') + " " + field.optString("label")
            val affected = targets(description)
            if (
                requested.isNotEmpty() &&
                    field.optString("kind") == "checkbox" &&
                    affected.isNotEmpty() &&
                    listOf("deploy", "rollout", "ausrollen").any {
                        description.lowercase().contains(it)
                    }
            ) {
                field.put("default", affected.intersect(requested).isNotEmpty())
            }
            if (tags.size == 1 && key in setOf("RESUME_TAG", "RELEASE_TAG", "TAG", "VERSION")) {
                val tag = tags.single()
                if (
                    field.optString("kind") == "text" ||
                        field.optString("kind") == "choice" &&
                            ReleaseFormState.options(field).contains(tag)
                )
                    field.put("default", tag)
            }
        }
        return definition
    }
}
