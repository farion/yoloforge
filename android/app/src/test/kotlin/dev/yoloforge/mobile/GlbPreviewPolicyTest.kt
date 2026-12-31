package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class GlbPreviewPolicyTest {
    @Test
    fun selectsOnlyReadableGlbLinks() {
        for (path in
            listOf(
                "model.glb",
                "assets/My Model.GLB",
                "file:///tmp/model.glb#scene",
                "model.glb?x=1",
            )) {
            for (status in listOf("file", "image", "text", "not_text", "too_large")) {
                assertTrue("$path $status", GlbPreviewPolicy.select(path, status))
            }
        }
        for (status in listOf("runner_unavailable", "workspace_unavailable", "file_unavailable")) {
            assertFalse(GlbPreviewPolicy.select("model.glb", status))
        }
        for (path in listOf("model.gltf", "model.glb.png", "archive.zip", "notes.md")) {
            assertFalse(GlbPreviewPolicy.select(path, "file"))
        }
    }
}
