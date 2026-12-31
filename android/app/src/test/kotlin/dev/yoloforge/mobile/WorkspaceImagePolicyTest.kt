package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class WorkspaceImagePolicyTest {
    @Test
    fun originalImageRoutesDoNotDependOnTheRunnersThumbnailDecodeBudget() {
        for (mime in listOf("image/png", "image/jpeg", "image/gif", "image/webp")) {
            assertTrue(mime, WorkspaceImagePolicy.supports(mime))
        }
        for (mime in listOf("model/gltf-binary", "text/plain", "image/svg+xml")) {
            assertFalse(mime, WorkspaceImagePolicy.supports(mime))
        }
        assertEquals(256L * 1024 * 1024, WorkspaceImagePolicy.MAX_BYTES)
    }
}
