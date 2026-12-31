package dev.yoloforge.mobile

import org.junit.Assert.*
import org.junit.Test

class OpenCodeFileTargetTest {
    @Test
    fun acceptsOnlyLocalFileDestinations() {
        for (target in
            arrayOf<String>(
                "docs/report.md#L1",
                "README.md",
                "file:///work/docs/report.md",
                "C:\\work\\README.md",
            )) assertTrue(target, TranscriptMarkdown.localFileTarget(target))
        for (target in
            arrayOf<String>(
                "https://example.com/report.md",
                "//example.com/share",
                "#overview",
                "javascript:alert(1)",
                "",
            )) assertFalse(target, TranscriptMarkdown.localFileTarget(target))
    }
}
