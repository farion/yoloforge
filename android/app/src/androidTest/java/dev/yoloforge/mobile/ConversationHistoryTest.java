package dev.yoloforge.mobile;

import java.util.List;
import org.junit.Test;

import static org.junit.Assert.*;

public final class ConversationHistoryTest {
    private static final String WINDOW="GET /v1/commands/run/archive/window?conversation=true";
    private static final String EXCERPT="GET /v1/commands/run/excerpt";
    private static final String EMPTY="{\"next_after\":0,\"entries\":[]}";
    private static final String CLOSED_EMPTY="{\"status\":{\"final_scan_complete\":true},\"next_after\":0,\"entries\":[]}";
    private static final String COMPLETE="""
        {"next_after":1,"latest_sequence":1,"status":{"final_scan_complete":true},"entries":[
            {"sequence":1,"message":{"id":"result","type":"assistant","text":"Vollständige Nachricht"}}]}
        """;

    @Test public void conversationReplacesExcerptOnceArchiveMessagesArrive()throws Exception{
        try(var factory=new DelayedFactory()){
            factory.reply(WINDOW,200,EMPTY);
            factory.reply(EXCERPT,200,
                "{\"messages\":[{\"id\":\"excerpt-id\",\"kind\":\"assistant\",\"text\":\"Auszug\"}]}");
            factory.reply(WINDOW+"&after=0",200,COMPLETE);
            var history=new ConversationHistory.Reader();
            var client=new Api(factory.endpoint(),"test-key");
            var sources=List.of("run");
            var excerpt=history.read(client,sources,false,"");
            assertEquals("Auszug",excerpt.messages().get(0).value().getString("text"));
            var archived=history.read(client,sources,false,"");
            assertEquals(1,archived.messages().size());
            assertEquals("Vollständige Nachricht",archived.messages().get(0).value().getString("text"));
            assertEquals(1,factory.count(WINDOW+"&after=0"));
        }
    }

    @Test public void conversationConfirmsEmptyOnlyAfterExcerptSucceeds()throws Exception{
        try(var factory=new DelayedFactory()){
            factory.reply(WINDOW,200,CLOSED_EMPTY);
            factory.reply(EXCERPT,503,"{}");
            var history=new ConversationHistory.Reader();
            var client=new Api(factory.endpoint(),"test-key");
            var sources=List.of("run");
            assertFalse(history.read(client,sources,false,"").confirmedEmpty());
            factory.reply(EXCERPT,200,"null");
            assertTrue(history.read(client,sources,false,"").confirmedEmpty());
            assertEquals(1,factory.count(WINDOW));
            assertEquals(2,factory.count(EXCERPT));
        }
    }

    @Test public void emptyContinuationUsesPreviousWindowWithMessages()throws Exception{
        try(var factory=new DelayedFactory()){
            factory.reply("GET /v1/commands/tail/archive/window?conversation=true",200,CLOSED_EMPTY);
            factory.reply("GET /v1/commands/tail/excerpt",200,"null");
            factory.reply(WINDOW,200,COMPLETE);
            var page=new ConversationHistory.Reader().read(new Api(factory.endpoint(),"test-key"),List.of("run","tail"),false,"");
            assertFalse(page.confirmedEmpty());
            assertFalse(page.hasOlder());
            assertEquals(1,page.messages().size());
            assertEquals("run",page.messages().get(0).source());
        }
    }

    @Test public void rearchivedPromptLoadsItsOwnCommandDetailsAndRetriesTemporaryFailure()throws Exception{
        try(var factory=new DelayedFactory()){
            String context="GET /v1/commands/run/execution-context";
            factory.reply("GET /v1/commands/tail/archive/window?conversation=true",200,"""
                {"next_after":2,"latest_sequence":2,"status":{"final_scan_complete":true},"entries":[
                    {"sequence":1,"message":{"id":"msg_factory_run","type":"user","text":"Original instructions runner"}},
                    {"sequence":2,"message":{"id":"native","type":"user","text":"Original instructions runner"}}]}
                """);
            factory.reply(context,503,"{}");
            var history=new ConversationHistory.Reader(true);
            var client=new Api(factory.endpoint(),"test-key");
            var sources=List.of("run","tail");
            var initial=history.read(client,sources,false,"");
            assertEquals(2,initial.messages().size());
            assertTrue(initial.prompts().isEmpty());
            factory.reply(context,200,"""
                {"command":{"id":"run","agent_spec":{"prompt":"Original instructions","user_prompt":"Original"}}}
                """);
            var recovered=history.read(client,sources,false,"");
            assertEquals(1,recovered.prompts().size());
            assertEquals(new TranscriptPrompt.Parts("Original"," instructions runner"),
                recovered.prompts().get("msg_factory_run").split(recovered.messages().get(0).value().getString("text")));
            assertEquals(recovered.prompts(),history.read(client,sources,false,"").prompts());
            assertEquals(2,factory.count(context));
            assertEquals(0,factory.count("GET /v1/commands/tail/execution-context"));
        }
    }
}
