package dev.yoloforge.mobile

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ReleaseFixChatTest {
    @Test
    fun promptIncludesFullUnmodifiedLogAndRepairScope() {
        val log = "compiler detail\n".repeat(1000) + "last failure\n```"
        val detail =
            JSONObject()
                .put(
                    "release",
                    JSONObject()
                        .put("id", "release-id")
                        .put("status", "failed")
                        .put("tag", "v1.2.3"),
                )
                .put("log", log)
        val prompt = ReleaseFixChat.prompt(detail)
        assertTrue(prompt.endsWith(log))
        assertTrue(prompt.contains("Release: v1.2.3\nRelease-ID: release-id"))
        assertTrue(prompt.contains("Regressionstests"))
        assertTrue(prompt.contains("Kein Release, Deployment, Push oder Ändern von Tags."))
        for (status in listOf("running", "succeeded", "cancelled")) {
            detail.getJSONObject("release").put("status", status)
            assertThrows(IllegalArgumentException::class.java) { ReleaseFixChat.prompt(detail) }
        }
    }
}
