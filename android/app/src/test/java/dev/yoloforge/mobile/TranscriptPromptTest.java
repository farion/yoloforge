package dev.yoloforge.mobile;

import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public final class TranscriptPromptTest {
    @Test public void separatesWorktreeInstructionsAndRunnerAppendixWithoutLosingWhitespace()throws Exception{
        String original="Intent";
        String factory="\n\nProject execution profile:\nTest command: ./test\n\nComplete this Intent.\n";
        String handoff="\nFactory workflow handoff:\nReturn this Intent.\n";
        var metadata=TranscriptPrompt.Metadata.from(new JSONObject().put("prompt",original+factory).put("user_prompt",original));
        assertEquals(new TranscriptPrompt.Parts(original,factory+handoff),metadata.split(original+factory+handoff));
    }

    @Test public void leavesUnmatchedAndAmbiguousTextVisible(){
        var metadata=new TranscriptPrompt.Metadata("Full prompt","Original",false);
        for(String text:new String[]{"User quotes Factory workflow handoff:","Original quoted twice: Original"})
            assertEquals(new TranscriptPrompt.Parts(text,""),metadata.split(text));
    }
}
