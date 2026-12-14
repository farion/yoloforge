package dev.yoloforge.mobile;

import org.junit.Test;
import static org.junit.Assert.*;

public final class OpenCodeFileTargetTest {
    @Test public void acceptsOnlyLocalFileDestinations() {
        for(String target:new String[]{"docs/report.md#L1","README.md","file:///work/docs/report.md","C:\\work\\README.md"})
            assertTrue(target,OpenCodeTranscript.localFileTarget(target));
        for(String target:new String[]{"https://example.com/report.md","//example.com/share","#overview","javascript:alert(1)",""})
            assertFalse(target,OpenCodeTranscript.localFileTarget(target));
    }
}
