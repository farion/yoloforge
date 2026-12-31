package dev.yoloforge.mobile

import java.util.concurrent.ConcurrentHashMap
import org.json.JSONArray
import org.json.JSONObject

/** Artwork cache is scoped to the authenticated API client and revision. */
internal class ApiProjectArtwork {
    private data class Artwork(val revision: Long, val logo: JSONObject?)

    private val projects = ConcurrentHashMap<String, Artwork>()

    fun attach(rows: JSONArray, picker: JSONObject?, reader: Api.ProjectReader) {
        val visible = HashSet<String>()
        for (i in 0 until rows.length()) {
            val project = rows.getJSONObject(i)
            val id = project.getString("id")
            visible.add(id)
            val entry = picker?.optJSONObject(id)
            if (entry != null && !entry.isNull("has_logo") && !entry.optBoolean("has_logo")) {
                projects.remove(id)
                continue
            }
            if (project.optJSONObject("logo") != null) continue
            val revision = project.getLong("revision")
            var artwork = projects[id]
            if (artwork == null || artwork.revision != revision) {
                if (Thread.currentThread().isInterrupted) throw InterruptedException()
                try {
                    val detail = reader.read(id)
                    val logo = detail.optJSONObject("logo")
                    if (id != detail.optString("id") || detail.optLong("revision", -1) != revision)
                        continue
                    if (logo == null && entry != null && entry.optBoolean("has_logo")) continue
                    artwork = Artwork(revision, logo)
                    projects[id] = artwork
                } catch (cancelled: InterruptedException) {
                    throw cancelled
                } catch (_: Exception) {
                    continue
                }
            }
            project.put("logo", artwork.logo)
        }
        projects.keys.removeIf { it !in visible }
    }
}
