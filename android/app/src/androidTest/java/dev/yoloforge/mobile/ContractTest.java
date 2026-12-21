package dev.yoloforge.mobile;

import android.app.Instrumentation;
import androidx.test.platform.app.InstrumentationRegistry;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;
import java.io.*;
import java.net.ServerSocket;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.concurrent.*;
import java.util.stream.Collectors;
import org.json.JSONArray;
import org.json.JSONObject;

@RunWith(AndroidJUnit4.class)
public final class ContractTest {
    @Test public void reviewedDiagnosisLeavesImplementerWithoutGitPublication()throws Exception{
        var snapshot=new JSONObject("""
            {"tickets":[{"id":"diagnosis","project_id":"project","status":"waiting_acceptance",
                          "execution_command":"source","state_changed_unix_ms":1000000,"updated_unix_ms":1000000},
                        {"id":"follow-up","project_id":"project","status":"in_progress","execution_command":"next"}],
             "streams":[{"id":"shared","project_id":"project","ticket_ids":["diagnosis","follow-up"]}],
             "commands":[{"id":"source","stream_id":"shared","kind":"run_agent","state":"succeeded",
                           "agent_spec":{},"workspace_spec":{"setup":{"repository_source":"/repo"}},
                           "result":{"agent":{"phase":"succeeded","summary":"[yoloforge:publication-prepared]"}}},
                         {"id":"next","stream_id":"shared","kind":"run_agent","state":"accepted",
                          "agent_spec":{"continuation":{"root_command_id":"source","previous_command_id":"source"}},
                          "agent_progress":{"phase":"running"}}],"questions":[]}
            """);
        var flow=new IntentFlow(snapshot);
        var diagnosis=flow.find("tickets","diagnosis");
        assertEquals(IntentFlow.CURRENT,flow.bucket(diagnosis));
        assertEquals("Warten auf Abnahme",flow.status(diagnosis));
        assertEquals(IntentFlow.RESULT,flow.stage(diagnosis));
        assertEquals(IntentFlow.EXECUTION,flow.stage(flow.find("tickets","follow-up")));

        diagnosis.put("status","in_progress");
        assertEquals(IntentFlow.CURRENT,flow.bucket(diagnosis));
        assertEquals(IntentFlow.EXECUTION,flow.stage(diagnosis));
        diagnosis.put("status","accepted");
        var questions=snapshot.getJSONArray("questions");
        questions.put(new JSONObject("{\"command_id\":\"source\",\"state\":\"pending\"}"));
        assertEquals(IntentFlow.ARCHIVE,flow.bucket(diagnosis));
        questions.remove(0);
        var result=flow.command(diagnosis).getJSONObject("result").getJSONObject("agent");
        result.put("summary","[yoloforge:publication-blocked]");
        assertEquals(IntentFlow.ARCHIVE,flow.bucket(diagnosis));
        assertEquals(-1,flow.stage(diagnosis));
    }

    @Test public void completedDiscussionAwaitsHandoffRatherThanAReply()throws Exception{
        var ticket=new JSONObject("""
            {"status":"discussion_running","routing_note":"Diskussion offen","execution_command":"turn"}
            """);
        var snapshot=new JSONObject("""
            {"commands":[{"id":"turn","kind":"run_agent","state":"accepted",
                "agent_spec":{"discussion":true,"read_only":true},"agent_progress":{"phase":"waiting_input"}}],
             "questions":[{"command_id":"old-turn","state":"pending"}],"tickets":[]}
            """);
        var flow=new IntentFlow(snapshot);
        var turn=flow.command(ticket);
        var questions=snapshot.getJSONArray("questions");
        snapshot.getJSONArray("tickets").put(ticket);
        String input=IntentState.DiscussionNeedsReply.label(true), running=IntentState.DiscussionRunning.label(true);

        assertEquals("",IntentFlow.visibleRoutingNote(ticket));
        assertEquals(running,flow.status(ticket)); // WaitingInput alone is not an Inbox question.
        var question=new JSONObject("{\"command_id\":\"turn\",\"state\":\"pending\"}");
        questions.put(question);
        ticket.put("status","discussion_needs_reply");
        assertEquals(input,flow.status(ticket));
        assertEquals(IntentFlow.color("Braucht Antwort"),IntentFlow.color(input));
        question.put("orchestration_note","automation pending");
        ticket.put("status","discussion_running");
        assertEquals(running,flow.status(ticket));
        question.remove("orchestration_note");
        question.put("state","rejected");
        ticket.put("status","discussion_needs_reply");
        assertEquals(input,flow.status(ticket));
        assertNotNull(flow.discussionQuestionBlocker(turn));
        question.put("state","answer_queued");
        ticket.put("status","discussion_running");
        assertEquals(running,flow.status(ticket));
        assertNotNull(flow.discussionQuestionBlocker(turn));
        question.put("state","unknown");
        ticket.put("status","discussion_waiting_runner");
        assertEquals(IntentState.DiscussionWaitingRunner.label(true),flow.status(ticket));
        assertNotNull(flow.discussionQuestionBlocker(turn));
        questions.remove(1);
        turn.getJSONObject("agent_progress").put("phase","running");
        ticket.put("status","discussion_running");
        assertEquals(running,flow.status(ticket));
        questions.put(question);
        turn.put("state","succeeded");
        turn.getJSONObject("agent_progress").put("phase","succeeded");
        ticket.put("status","discussion_needs_decision");
        assertEquals(IntentState.DiscussionNeedsDecision.label(true),flow.status(ticket));
        assertNull(flow.discussionQuestionBlocker(turn));
        question.put("state","pending");
        assertNotNull(flow.discussionQuestionBlocker(turn));
        questions.remove(1);
        assertEquals(IntentState.DiscussionNeedsDecision.label(true),flow.conversationStatus(turn,null));
        assertEquals(0,flow.attention(ticket));
        assertEquals("Fertig",flow.conversationStatus(new JSONObject("{\"id\":\"other\",\"kind\":\"run_agent\",\"state\":\"succeeded\"}"),null));
        snapshot.put("session_closures",new org.json.JSONArray().put(new JSONObject().put("root_command_id","turn")));
        assertEquals(IntentState.DiscussionNeedsDecision.label(true),flow.conversationStatus(turn,ticket));
        snapshot.remove("session_closures");
        assertEquals(IntentFlow.CURRENT,flow.bucket(ticket));
        turn.put("state","pending");
        turn.remove("agent_progress");
        ticket.put("status","discussion_queued");
        assertEquals(IntentState.DiscussionQueued.label(true),flow.status(ticket));
        ticket.remove("execution_command");
        ticket.put("status","backlog");
        assertEquals("Eingereiht",flow.status(ticket));
    }

    @Test public void implementationWaitsForANewEnoughTicketAndStartedAgent()throws Exception{
        var ticket=new JSONObject("{\"id\":\"t\",\"status\":\"discussion_needs_decision\",\"revision\":4,\"execution_command\":\"discussion\",\"routing_note\":\"Diskussion offen\"}");
        var snapshot=new JSONObject("""
            {"commands":[{"id":"discussion","kind":"run_agent","state":"succeeded","agent_spec":{"discussion":true}},
              {"id":"prep","kind":"prepare_workspace","state":"accepted"},
              {"id":"queued","kind":"run_agent","state":"pending"},
              {"id":"work","kind":"run_agent","state":"accepted"}]}
            """);
        var flow=new IntentFlow(snapshot);
        assertNull(flow.implementationAfter(ticket,5));
        ticket.put("revision",5).remove("routing_note");
        assertNull(flow.implementationAfter(ticket,5));
        ticket.put("status","implementation_queued");
        assertNull(flow.implementationAfter(ticket.put("execution_command","prep"),5));
        assertNull(flow.implementationAfter(ticket.put("execution_command","queued"),5));
        assertEquals("work",flow.implementationAfter(ticket.put("execution_command","work"),5).getString("id"));
    }

    @Test public void foregroundFeedDeduplicatesAndSignalsReconnect()throws Exception{
        String path="GET /v1/desktop/events/stream";
        try(var factory=new DelayedFactory();var first=factory.hold(path,200,
            ": heartbeat\n\nid: 5\ndata: {\"sequence\":5}\n\ndata: {\"sequence\":6}\n\n")){
            var invalidations=new java.util.concurrent.CountDownLatch(2);
            var total=new java.util.concurrent.atomic.AtomicInteger();
            factory.reply(path,200,": heartbeat\n\ndata: {\"sequence\":6}\n\n");
            try(var feed=new SnapshotEvents(new Api(factory.endpoint(),"test"),5,()->{
                total.incrementAndGet();invalidations.countDown();
            })){
                first.await();first.close();
                assertTrue(invalidations.await(5,java.util.concurrent.TimeUnit.SECONDS));
                assertEquals(6,feed.cursor());
                assertEquals("One new event and one reconnect, without replay",2,total.get());
            }
        }
    }

    @Test public void implementationTurnsShareAnUnnumberedEntry()throws Exception{
        var ticket=new JSONObject("{\"id\":\"intent\",\"project_id\":\"project\",\"execution_command\":\"implementation-turn\"}");
        var snapshot=new JSONObject("""
            {"streams":[{"id":"discussion-stream","project_id":"project","ticket_ids":["intent"]},
                        {"id":"work-stream","project_id":"project","ticket_ids":["intent"]}],
             "commands":[
                {"id":"discussion","stream_id":"discussion-stream","kind":"run_agent","created_unix_ms":1,"agent_spec":{"discussion":true,"read_only":true}},
                {"id":"discussion-reply","stream_id":"discussion-stream","kind":"run_agent","created_unix_ms":2,"agent_spec":{"discussion":true,"continuation":{"root_command_id":"discussion"}}},
                {"id":"implementation","stream_id":"work-stream","kind":"run_agent","created_unix_ms":3},
                {"id":"implementation-turn","stream_id":"work-stream","kind":"run_agent","created_unix_ms":4,"agent_spec":{"continuation":{"root_command_id":"implementation"}}}
             ]}
            """);
        var flow=new IntentFlow(snapshot);
        var choices=flow.runChoices(ticket);
        assertEquals(List.of("Diskussion","Implementierung"),choices.stream().map(IntentFlow.RunChoice::label).collect(Collectors.toList()));
        assertEquals("discussion-reply",choices.get(0).run().getString("id"));
        assertEquals("implementation-turn",choices.get(1).run().getString("id"));
        assertTrue(choices.get(0).matches(flow.find("commands","discussion")));
        assertTrue(choices.get(1).matches(flow.find("commands","implementation")));
        assertFalse(choices.get(1).matches(flow.find("commands","discussion-reply")));

        snapshot.getJSONArray("commands").put(new JSONObject("""
            {"id":"retry","stream_id":"work-stream","kind":"run_agent","created_unix_ms":5,"agent_spec":{"discussion":false}}
            """));
        ticket.put("execution_command","retry");
        choices=new IntentFlow(snapshot).runChoices(ticket);
        assertEquals(List.of("Diskussion","Implementierung","Implementierung"),
            choices.stream().map(IntentFlow.RunChoice::label).collect(Collectors.toList()));
    }

    @Test public void reviewTurnsShareAnUnnumberedEntryAcrossSnapshots()throws Exception{
        var snapshot=new JSONObject("""
            {"commands":[
                {"id":"first","kind":"run_agent","created_unix_ms":1,"agent_spec":{"role":"reviewer","review_of":"intent","review_source":"work-1"}},
                {"id":"other","kind":"run_agent","created_unix_ms":2,"agent_spec":{"role":"reviewer","review_of":"other-intent"}},
                {"id":"second","kind":"run_agent","created_unix_ms":3,"agent_spec":{"role":"reviewer","review_of":"intent","review_source":"work-2","continuation":{"root_command_id":"first"}}}
            ]}
            """);
        var flow=new IntentFlow(snapshot);
        var choices=flow.runChoices(new JSONObject("{\"id\":\"intent\"}"));
        assertEquals(1,choices.size());
        assertEquals("Reviewer",choices.get(0).label());
        assertEquals("second",choices.get(0).run().getString("id"));
        assertTrue(choices.get(0).matches(flow.find("commands","first")));
    }

    @Test public void gitMergeDoesNotCountAsAMergerAttempt()throws Exception{
        var ticket=new JSONObject("{\"id\":\"intent\",\"project_id\":\"project\",\"execution_command\":\"agent-2\"}");
        var snapshot=new JSONObject("""
            {"streams":[{"id":"work","project_id":"project","ticket_ids":["intent"]}],
             "commands":[
                {"id":"git","stream_id":"work","kind":"run_agent","created_unix_ms":1,"agent_spec":{"role":"merger","prompt":"factory_direct_merge=95a463dc-1dc4-4924-a43b-9136e645cfa0"}},
                {"id":"agent-1","stream_id":"work","kind":"run_agent","created_unix_ms":2,"agent_spec":{"role":"merger","prompt":"factory_merge_parent=git"}},
                {"id":"agent-2","stream_id":"work","kind":"run_agent","created_unix_ms":3,"agent_spec":{"role":"merger","prompt":"factory_merge_parent=git"}}
             ]}
            """);
        var choices=new IntentFlow(snapshot).runChoices(ticket);
        assertEquals(List.of("Git Merge","Integrator Versuch 1","Integrator Versuch 2"),
            choices.stream().map(IntentFlow.RunChoice::label).collect(Collectors.toList()));
        assertEquals("Integrator Versuch 1",choices.get(1).selectedLabel());
    }

    @Test public void internetRouteDoesNotLabelPrivateMixedOrSpecialAddresses()throws Exception{
        var v4=java.net.InetAddress.getByName("8.8.8.8");var v6=java.net.InetAddress.getByName("2606:4700::1");
        assertTrue(FactoryRoute.allPublic(v4,v6));assertFalse(FactoryRoute.allPublic());
        for(String ip:Arrays.asList("127.0.0.1","10.0.2.2","192.168.1.20","100.64.1.2","169.254.1.2","192.0.2.1","::1","::ffff:192.168.1.20","fc00::1","2001:db8::1","3fff::1")){
            var address=java.net.InetAddress.getByName(ip);
            assertFalse(ip,FactoryRoute.publicAddress(address));assertFalse(ip,FactoryRoute.allPublic(v4,address));
        }
        assertFalse(FactoryRoute.internet("http://127.0.0.1:1234"));
    }

    @Test public void apiReportsOnlyAnInternetRoute()throws Exception{
        var publicRequest=new Api("https://8.8.8.8","test").open("/v1/health");
        var localRequest=new Api("http://127.0.0.1:7432","test").open("/v1/health");
        try{
            assertEquals("true",publicRequest.getRequestProperty("x-factory-client-internet"));
            assertNull(localRequest.getRequestProperty("x-factory-client-internet"));
        }finally{publicRequest.disconnect();localRequest.disconnect();}
    }

    @Test public void directOptionsLoadOnlyReadyModelsAndProjectGrantedMcps()throws Exception{
        Map<String,String> responses=new LinkedHashMap<>();
        responses.put("/v1/model-settings/setup","{\"managed\":true}");
        responses.put("/v1/model-settings","{\"accesses\":[{\"id\":\"ready\",\"name\":\"Fixture Provider\",\"models\":[\"fixture-model\"]},{\"id\":\"unready\",\"models\":[\"unavailable\"]}]}");
        responses.put("/v1/model-settings/accesses/ready/status","{\"state\":\"ready\"}");
        responses.put("/v1/model-settings/accesses/unready/status","{\"state\":\"disconnected\"}");
        responses.put("/v1/projects/demo/mcp/local","{\"required\":[\"req\"],\"optional\":[\"opt\",\"remote\"]}");
        responses.put("/v1/mcp/local/choices","[{\"id\":\"req\",\"name\":\"Required\"},{\"id\":\"opt\",\"name\":\"Optional\"},{\"id\":\"remote\",\"name\":\"Remote\",\"remote\":true},{\"id\":\"hidden\",\"name\":\"Not granted\"}]");
        try(ServerSocket server=new ServerSocket(0)){
            var executor=Executors.newSingleThreadExecutor();
            Future<?> responder=executor.submit(()->{try{
                for(var entry:responses.entrySet())try(var socket=server.accept()){
                    socket.setSoTimeout(10000);var input=new BufferedReader(new InputStreamReader(socket.getInputStream(),StandardCharsets.UTF_8));
                    assertEquals("GET "+entry.getKey()+" HTTP/1.1",input.readLine());
                    String line;while((line=input.readLine())!=null&&!line.isEmpty()){}
                    byte[] body=entry.getValue().getBytes(StandardCharsets.UTF_8);
                    socket.getOutputStream().write(("HTTP/1.1 200 OK\r\nContent-Length: "+body.length+"\r\nConnection: close\r\n\r\n").getBytes(StandardCharsets.UTF_8));
                    socket.getOutputStream().write(body);
                }
            }catch(IOException error){throw new UncheckedIOException(error);}});
            try{
                DirectOptions options=DirectOptions.load(new Api("http://127.0.0.1:"+server.getLocalPort(),"fixture"),"demo");
                responder.get(20,TimeUnit.SECONDS);
                assertEquals(2,options.models.size());assertEquals("fixture-model / Fixture Provider",options.models.get(1).label());
                assertEquals(3,options.mcps.size());assertTrue(options.mcps.get(0).required());
                var defaults=options.selection("runner",0,Arrays.asList("opt","remote"));
                assertTrue(defaults.isNull("model"));assertTrue(defaults.isNull("optional_mcps"));
                var selection=options.selection("runner",1,Arrays.asList("req","remote","hidden"));
                assertEquals("ready",selection.getJSONObject("model").getString("access_id"));
                assertEquals("fixture-model",selection.getJSONObject("model").getString("model_id"));
                assertEquals("[\"remote\"]",selection.getJSONArray("optional_mcps").toString());
                assertEquals(0,options.selection("runner",0,Collections.emptyList()).getJSONArray("optional_mcps").length());
            }finally{executor.shutdownNow();}
        }
    }
    @Test public void releaseValuesKeepFalseZeroAndOptionalNullDistinct()throws Exception{
        JSONObject checkbox=new JSONObject().put("kind","checkbox").put("required",true);
        assertEquals(Boolean.FALSE,ProjectRelease.value(checkbox,false));
        JSONObject number=new JSONObject().put("kind","number");
        assertEquals(0L,ProjectRelease.value(number,"0"));
        assertSame(JSONObject.NULL,ProjectRelease.value(number,""));
        try{ProjectRelease.value(number,"Infinity");fail("Not a JSON number");}catch(IllegalArgumentException expected){}
        JSONObject pin=new JSONObject().put("script","one").put("manifest_blob","manifest");
        JSONObject ready=new JSONObject().put("configuration",new JSONObject().put("state","ready").put("definition",pin));
        JSONObject changed=new JSONObject().put("configuration",new JSONObject().put("state","ready")
            .put("definition",new JSONObject().put("script","one").put("manifest_blob","other")));
        assertTrue(ProjectRelease.sameDefinition(pin,ProjectRelease.definition(ready)));
        assertFalse(ProjectRelease.sameDefinition(pin,ProjectRelease.definition(changed)));
    }
    @Test public void openCodeRendersArchivedMessagesAndCollapsesToolActivity()throws Exception {
        JSONObject user=new JSONObject("{\"type\":\"user\",\"text\":\"Zeige den Status\"}");
        JSONObject assistant=new JSONObject("""
            {"type":"assistant","content":[
              {"type":"tool","name":"read","state":{"input":{"path":"notes.md"},"content":[{"text":"Dateiinhalt"}]}},
              {"type":"tool","tool":"list"},
              {"type":"text","text":"**Ergebnis**"}]}
            """);
        Throwable[] failure={null};
        getInstrumentation().runOnMainSync(()->{
            try{
                var rows=new android.widget.LinearLayout(getInstrumentation().getTargetContext());
                var renderer=new OpenCodeTranscript(rows);
                renderer.append(user);renderer.append(assistant);renderer.finish();
                var prompt=(android.widget.LinearLayout)rows.getChildAt(0);
                assertEquals("\nZeige den Status\n",((android.widget.TextView)prompt.getChildAt(1)).getText().toString());
                var group=(android.widget.LinearLayout)rows.getChildAt(2);
                var button=(android.widget.Button)group.getChildAt(0);
                var details=(android.widget.LinearLayout)group.getChildAt(1);
                assertEquals("2 Tools",button.getText().toString());
                assertEquals(android.view.View.GONE,details.getVisibility());
                button.performClick();
                assertEquals(2,details.getChildCount());
                var first=(android.widget.LinearLayout)details.getChildAt(0);
                assertEquals("Dateiinhalt",((android.widget.TextView)first.getChildAt(1)).getText().toString());
                assertEquals("<b>Ergebnis</b> &lt;img&gt;",OpenCodeTranscript.markdownHtml("**Ergebnis** <img>"));
            }catch(Throwable error){failure[0]=error;}
        });
        if(failure[0]!=null)throw new AssertionError(failure[0]);
    }
    @Test public void assistantMarkdownRendersLongWebLinksWithoutExposingTheDestination()throws Exception {
        String url="https://github.com/example/project/blob/main/"+"long-path".repeat(35)+"/shell.rs?a=1&b=2#L317-L334";
        String source="### Tool-Aufrufe eindeutig anzeigen\n\nDie [native OpenCode-TUI]("+url+") zeigt `Writing command…`.\n\n**Ziel:**\n- [Text](file:///tmp/test)";
        var archive=new JSONObject().put("type","assistant").put("content",new JSONArray()
            .put(new JSONObject().put("type","text").put("text",source)));
        Throwable[] failure={null};
        getInstrumentation().runOnMainSync(()->{try{
            var rows=new android.widget.LinearLayout(getInstrumentation().getTargetContext());
            var renderer=new OpenCodeTranscript(rows);
            renderer.append(archive);renderer.finish();
            var labels=new ArrayList<android.widget.TextView>();collectLabels(rows,labels);
            var view=labels.stream().filter(label->label.getText().toString().startsWith("Tool-Aufrufe")).findFirst().orElseThrow();
            var prose=(android.text.Spanned)view.getText();
            assertEquals("Tool-Aufrufe eindeutig anzeigen\n\nDie native OpenCode-TUI zeigt Writing command….\n\nZiel:\n• Text",prose.toString());
            var links=prose.getSpans(0,prose.length(),android.text.style.URLSpan.class);
            assertEquals(1,links.length);
            assertEquals(url,links[0].getURL());
            assertEquals("native OpenCode-TUI",prose.subSequence(prose.getSpanStart(links[0]),prose.getSpanEnd(links[0])).toString());
            assertEquals(2,prose.getSpans(0,prose.length(),android.text.style.StyleSpan.class).length);
            assertEquals(android.text.method.LinkMovementMethod.getInstance(),view.getMovementMethod());
            assertTrue(OpenCodeTranscript.isPromptMarkdown("[Dokumentation]("+url+")"));
            assertEquals(1,prose.getSpans(0,prose.length(),android.text.style.ClickableSpan.class).length);
            assertFalse(OpenCodeTranscript.markdownHtml("![Bild]("+url+") [Script](javascript:alert)").contains("<a "));
        }catch(Throwable error){failure[0]=error;}});
        if(failure[0]!=null)throw new AssertionError(failure[0]);
    }
    @Test public void archivedAndSubmittedPromptsRenderMarkdown()throws Exception {
        String source="Projektauftrag\n\n## Ziel\n\n- **Prüfen** mit `cargo test`";
        var archive=new JSONObject().put("type","user").put("parts",new JSONArray()
            .put(new JSONObject().put("type","text").put("text",source)));
        Throwable[] failure={null};
        getInstrumentation().runOnMainSync(()->{try{
            for(boolean archived:new boolean[]{false,true}){
                var rows=new android.widget.LinearLayout(getInstrumentation().getTargetContext());
                var renderer=new OpenCodeTranscript(rows);
                if(archived)renderer.append(archive);else renderer.submittedPrompt(source,FactoryStyle.BLUE);
                renderer.finish();
                var labels=new ArrayList<android.widget.TextView>();collectLabels(rows,labels);
                var prose=(android.text.Spanned)labels.stream().map(android.widget.TextView::getText)
                    .filter(text->text.toString().startsWith("Projektauftrag")).findFirst().orElseThrow();
                assertTrue(prose.toString().contains("Ziel\n\n• Prüfen mit cargo test"));
                assertFalse(prose.toString().contains("##"));
                assertEquals(2,prose.getSpans(0,prose.length(),android.text.style.StyleSpan.class).length);
            }
        }catch(Throwable error){failure[0]=error;}});
        if(failure[0]!=null)throw new AssertionError(failure[0]);
    }
    @Test public void openCodeRendersNativeCompactionStatusSummaryAndError()throws Exception {
        var completed=new JSONObject("""
            {"type":"compaction","status":"completed","reason":"auto","metadata":{"keepID":"msg_keep"},
            "summary":"## Objective\\n\\n- Fix the **sync indicator**.\\n\\n## Next Move\\n\\nCheck the green mark."}
            """);
        var running=new JSONObject("""
            {"type":"compaction","status":"running","reason":"manual","summary":"Partial summary"}
            """);
        var failed=new JSONObject("""
            {"type":"compaction","status":"failed","reason":"manual","error":{"message":"Model timed out"}}
            """);
        var unknown=new JSONObject("""
            {"type":"compaction","status":"new-status","reason":"auto","summary":{"body":"Future payload"}}
            """);
        var excerpt=new JSONObject().put("kind","compaction").put("text","**Excerpt summary**");
        Throwable[] failure={null};
        getInstrumentation().runOnMainSync(()->{try{
            var context=getInstrumentation().getTargetContext();
            var rows=new android.widget.LinearLayout(context);
            var renderer=new OpenCodeTranscript(rows);
            for(var message:List.of(completed,running,failed,unknown,excerpt))renderer.append(message);
            renderer.finish();
            var labels=new java.util.ArrayList<android.widget.TextView>();
            collectLabels(rows,labels);
            var text=labels.stream().map(label->label.getText().toString()).collect(java.util.stream.Collectors.joining("\n"));
            for(var expected:List.of(context.getString(R.string.open_code_compacted)+" · "+context.getString(R.string.open_code_compaction_auto),
                "Objective","sync indicator","Next Move","Check the green mark.",context.getString(R.string.open_code_compacting),"Partial summary",
                context.getString(R.string.open_code_compaction_failed),"Model timed out","new-status","Future payload","Excerpt summary")){
                assertTrue("Missing "+expected+": "+text,text.contains(expected));
            }
            assertFalse(text.contains("keepID"));
            assertFalse(text.contains("**sync indicator**"));
            assertFalse(text.contains("**Excerpt summary**"));
        }catch(Throwable error){failure[0]=error;}});
        if(failure[0]!=null)throw new AssertionError(failure[0]);
    }
    @Test public void encryptedReasoningRendersOnlyANonExpandableLabel()throws Exception {
        var message=new JSONObject("""
            {"type":"assistant","content":[{"type":"reasoning","text":"",
              "native":{"itemId":"native-reasoning-item","reasoningEncryptedContent":"synthetic-ciphertext"}}]}
            """);
        String original=message.toString();
        Throwable[] failure={null};
        getInstrumentation().runOnMainSync(()->{try{
            var context=getInstrumentation().getTargetContext();
            var rows=new android.widget.LinearLayout(context);
            var renderer=new OpenCodeTranscript(rows);
            renderer.append(message);renderer.finish();
            assertEquals(1,rows.getChildCount());
            var status=(android.widget.TextView)rows.getChildAt(0);
            assertEquals(context.getString(R.string.open_code_thinking),status.getText().toString());
            assertFalse(status.isClickable());
            assertFalse(status.performClick());
            assertEquals(1,rows.getChildCount());
            assertEquals(original,message.toString());
        }catch(Throwable error){failure[0]=error;}});
        if(failure[0]!=null)throw new AssertionError(failure[0]);
    }
    @Test public void encryptedReasoningDoesNotSplitActivityOrRemainBeforeAReply()throws Exception {
        var tool=new JSONObject("""
            {"type":"assistant","content":[{"type":"tool","name":"read"}]}
            """);
        var reasoning=new JSONObject("""
            {"type":"assistant","content":[{"type":"reasoning","text":"","native":{"reasoningEncryptedContent":"synthetic"}}]}
            """);
        var message=new JSONObject("""
            {"type":"assistant","content":[
              {"type":"reasoning","text":"","native":{"reasoningEncryptedContent":"synthetic"}},
              {"type":"tool","name":"grep"},
              {"type":"reasoning","text":"","native":{"reasoningEncryptedContent":"synthetic"}},
              {"type":"reasoning","text":"","native":{"reasoningEncryptedContent":"synthetic"}}]}
            """);
        var replyMessage=new JSONObject("""
            {"type":"assistant","content":[{"type":"text","text":"Antwort im Verlauf"}]}
            """);
        Throwable[] failure={null};
        getInstrumentation().runOnMainSync(()->{try{
            var rows=new android.widget.LinearLayout(getInstrumentation().getTargetContext());
            rows.setOrientation(android.widget.LinearLayout.VERTICAL);
            for(boolean answered:new boolean[]{false,true}){
                rows.removeAllViews();
                var renderer=new OpenCodeTranscript(rows);
                renderer.append(tool);renderer.append(reasoning);renderer.append(message);
                if(answered)renderer.append(replyMessage);
                renderer.finish();
                assertEquals(3,rows.getChildCount());
                var group=(android.widget.LinearLayout)rows.getChildAt(0);
                var toggle=(android.widget.Button)group.getChildAt(0);
                assertTrue(toggle.getText().toString().contains("2"));
                if(!answered){
                    var status=(android.widget.TextView)rows.getChildAt(2);
                    assertEquals(rows.getContext().getString(R.string.open_code_thinking),status.getText().toString());
                }
            }
            rows.measure(android.view.View.MeasureSpec.makeMeasureSpec(640,android.view.View.MeasureSpec.EXACTLY),
                android.view.View.MeasureSpec.UNSPECIFIED);
            rows.layout(0,0,640,rows.getMeasuredHeight());
            var group=(android.widget.LinearLayout)rows.getChildAt(0);
            var toggle=(android.widget.Button)group.getChildAt(0);
            var reply=(android.widget.LinearLayout)rows.getChildAt(2);
            var text=(android.widget.TextView)reply.getChildAt(0);
            int marker=group.getLeft()+toggle.getLeft()+toggle.getPaddingLeft();
            assertTrue(marker>0);
            assertEquals("Antwort im Verlauf",text.getText().toString());
            assertEquals(marker,reply.getLeft()+text.getLeft()+text.getTotalPaddingLeft());
        }catch(Throwable error){failure[0]=error;}});
        if(failure[0]!=null)throw new AssertionError(failure[0]);
    }
    @Test public void intentDetailsPreserveOriginalPromptAndFormatModel()throws Exception {
        JSONObject intent=new JSONObject().put("title","Kurztitel").put("description","Alter Prompt")
            .put("prompt","Erste Zeile\n\n  Zweite Zeile");
        assertEquals("Erste Zeile\n\n  Zweite Zeile",MainActivity.intentPrompt(intent));
        intent.put("prompt",JSONObject.NULL);
        assertEquals("Alter Prompt",MainActivity.intentPrompt(intent));
        assertEquals("Model / Provider",ModelLabels.label(
            new JSONObject().put("model_id","Model").put("provider_id","Provider"),"provider_id",null));
    }
    @Test public void releaseFailureNoticesSkipHistoryAndDuplicatesButSurviveRestart()throws Exception{
        var notices=new ReleaseFailureNotices();
        assertTrue(notices.observe("factory-a",releaseSnapshot("boot-a",10,9)).isEmpty());
        var fresh=releaseSnapshot("boot-a",14,14,12,12,15,9);
        assertEquals(List.of(12L,14L),notices.observe("factory-a",fresh).stream()
            .map(event->event.optLong("sequence")).collect(java.util.stream.Collectors.toList()));
        assertTrue(notices.observe("factory-a",fresh).isEmpty());
        assertTrue(notices.observe("factory-a",releaseSnapshot("boot-a",13,13)).isEmpty());
        assertEquals(1,notices.observe("factory-a",releaseSnapshot("boot-b",16,16)).size());
        assertTrue(notices.observe("factory-b",fresh).isEmpty());
    }
    private static JSONObject releaseSnapshot(String boot,long cursor,long... sequences)throws Exception{
        var failures=new org.json.JSONArray();
        for(long sequence:sequences)failures.put(new JSONObject().put("sequence",sequence).put("project","demo"));
        return new JSONObject().put("boot_id",boot).put("event_cursor",cursor).put("release_failures",failures);
    }
    @Test public void transcriptWrapsTableAndRendersTypedPatchAndPublication()throws Exception{
        var answer=new JSONObject().put("type","assistant").put("text", """
            | Feld | Wert |
            | --- | --- |
            | Pfad | `a|b` mit einem längeren Text für den Umbruch |

            ~~~diff
            --- a/demo.py
            +++ b/demo.py
            @@ -20 +30 @@
            -old = True
            +new = False
            ~~~

            ```text
            return 123
            ```
            """).put("time",new JSONObject().put("created",0).put("completed",1000));
        var publication=new JSONObject().put("type","factory_publication").put("publication",new JSONObject().put("outcome","managed"));
        var spec=new JSONObject().put("prompt","Original\n\nInterne Vorgabe").put("user_prompt","Original");
        String instructions="\n\nInterne Vorgabe\n\nFactory workflow handoff:\nRunner-Zusatz";
        var prompt=new JSONObject().put("type","user").put("id","msg_factory_run").put("parts",new org.json.JSONArray()
            .put(new JSONObject().put("type","text").put("text","Original"+instructions))
            .put(new JSONObject().put("type","file").put("name","Sichtbarer Anhang")));
        Throwable[] failure={null};
        getInstrumentation().runOnMainSync(()->{try{
            for(int width:new int[]{220,900}){
                var rows=new android.widget.LinearLayout(getInstrumentation().getTargetContext());
                rows.setOrientation(android.widget.LinearLayout.VERTICAL);
                var renderer=new OpenCodeTranscript(rows,new JSONObject().put("prompt","\n").put("factory_handoff",true));
                renderer.append(prompt,"msg_factory_run",List.of(),TranscriptPrompt.Metadata.from(spec));
                renderer.append(answer);renderer.append(publication);renderer.finish();
                var labels=new ArrayList<android.widget.TextView>();collectLabels(rows,labels);
                assertFalse(labels.stream().anyMatch(v->v.getText().toString().contains("Interne Vorgabe")));
                var original=labels.stream().filter(v->v.getText().toString().startsWith("Original\n")
                    &&v.getText().toString().contains("Sichtbarer Anhang")).findFirst().orElseThrow();
                var toggle=labels.stream().filter(v->v instanceof android.widget.Button&&"Factory Prompt".contentEquals(v.getText()))
                    .findFirst().orElseThrow(()->new AssertionError("Missing Factory Prompt toggle"));
                var factory=(android.widget.LinearLayout)toggle.getParent();
                var content=(android.widget.LinearLayout)factory.getParent();
                var promptBox=(android.widget.LinearLayout)rows.getChildAt(0);
                assertSame(promptBox.getChildAt(1),content);
                assertSame(content,original.getParent());
                assertSame(factory,content.getChildAt(0));
                assertNotNull(promptBox.getBackground());
                var details=factory.getChildAt(1);
                assertEquals(android.view.View.GONE,details.getVisibility());
                assertEquals("Factory Prompt · ausklappen",toggle.getContentDescription());
                layoutTranscript(rows,width);
                int collapsedHeight=promptBox.getHeight();
                assertEquals(android.view.View.VISIBLE,original.getVisibility());
                assertTrue(original.getHeight()>0);
                assertEquals(collapsedHeight,promptBox.getChildAt(0).getHeight());
                assertTrue(toggle.performClick());
                assertEquals(android.view.View.VISIBLE,details.getVisibility());
                assertEquals("Factory Prompt · einklappen",toggle.getContentDescription());
                var expanded=new ArrayList<android.widget.TextView>();collectLabels(details,expanded);
                assertTrue(expanded.stream().anyMatch(v->instructions.contentEquals(v.getText())));
                layoutTranscript(rows,width);
                assertTrue(promptBox.getHeight()>collapsedHeight);
                assertEquals(promptBox.getHeight(),promptBox.getChildAt(0).getHeight());
                assertTrue(original.getTop()>=factory.getBottom());
                assertTrue(toggle.performClick());
                assertEquals(android.view.View.GONE,details.getVisibility());
                layoutTranscript(rows,width);
                assertEquals(collapsedHeight,promptBox.getHeight());
                assertTrue(labels.stream().anyMatch(v->v.getText().toString().contains("1.0 s · Änderungen übernommen")));
                var cell=labels.stream().filter(v->v.getText().toString().startsWith("Wert: a|b")).findFirst().orElseThrow();
                assertNotNull(cell.getLayout());if(width==220)assertTrue(cell.getLineCount()>1);
                assertTrue(labels.stream().anyMatch(v->v.getText().toString().trim().equals("20  -old = True")));
                var added=labels.stream().filter(v->v.getText().toString().trim().equals("30  +new = False")).findFirst().orElseThrow();
                assertNotNull(added.getBackground());
                assertEquals(1,((android.text.Spanned)added.getText()).getSpans(0,added.length(),android.text.style.ForegroundColorSpan.class).length);
                var plain=labels.stream().filter(v->v.getText().toString().equals("return 123")).findFirst().orElseThrow();
                assertEquals(0,((android.text.Spanned)plain.getText()).getSpans(0,plain.length(),android.text.style.ForegroundColorSpan.class).length);
            }
        }catch(Throwable error){failure[0]=error;}});
        if(failure[0]!=null)throw new AssertionError(failure[0]);
    }
    @Test public void orchestratorJsonUsesSyntaxColorsAndPreservesOriginalText()throws Exception{
        String json="{\"intent_title\":\"A **literal** title\",\"extra\":[true,-2,null]}";
        var spec=new JSONObject().put("role","orchestrator");
        var answer=new JSONObject().put("type","assistant").put("finish","stop")
            .put("content",new org.json.JSONArray().put(new JSONObject().put("type","text").put("text",json)));
        var prose=new JSONObject().put("type","assistant").put("text","{} **Weitere Details**");
        Throwable[] failure={null};
        getInstrumentation().runOnMainSync(()->{try{
            var rows=new android.widget.LinearLayout(getInstrumentation().getTargetContext());
            var renderer=new OpenCodeTranscript(rows,spec);
            renderer.append(answer);renderer.append(prose);renderer.finish();
            var labels=new ArrayList<android.widget.TextView>();collectLabels(rows,labels);
            var code=labels.stream().filter(v->json.contentEquals(v.getText())).findFirst().orElseThrow();
            assertNotNull(((android.view.View)code.getParent()).getBackground());
            var spans=((android.text.Spanned)code.getText()).getSpans(0,code.length(),android.text.style.ForegroundColorSpan.class);
            assertTrue(java.util.Arrays.stream(spans).mapToInt(span->span.getForegroundColor()).distinct().count()>1);
            assertTrue(labels.stream().anyMatch(v->"{} Weitere Details".contentEquals(v.getText())));
        }catch(Throwable error){failure[0]=error;}});
        if(failure[0]!=null)throw new AssertionError(failure[0]);
    }
    private static void layoutTranscript(android.view.View rows,int width){
        rows.measure(android.view.View.MeasureSpec.makeMeasureSpec(width,android.view.View.MeasureSpec.EXACTLY),0);
        rows.layout(0,0,width,rows.getMeasuredHeight());
    }
    private static void collectLabels(android.view.View view,List<android.widget.TextView> labels){
        if(view instanceof android.widget.TextView text)labels.add(text);
        if(view instanceof android.view.ViewGroup group)
            for(int i=0;i<group.getChildCount();i++)collectLabels(group.getChildAt(i),labels);
    }
    @Test public void updateTransportAndChecksumRejectForeignAssets()throws Exception {
        String hash=Updates.digest(new byte[]{0,1,2});assertEquals(hash,Updates.checksum(hash+"  yoloforge.apk\n","yoloforge.apk"));
        try{Updates.checksum(hash+"  other.apk","yoloforge.apk");fail("Foreign checksum filename");}catch(Exception expected){}
        for(String url:List.of("http://github.com/file","https://user:token@github.com/file","https://evil.example/file","file:///data/private")){
            try{Updates.download(url,1024);fail("Untrusted update transport");}catch(Exception expected){}
        }
        var context=getInstrumentation().getTargetContext();
        try{Updates.verify(context,new File(context.getApplicationInfo().sourceDir));fail("Installed version accepted as upgrade");}catch(Exception expected){}
    }
    @Test public void conditionalMultiChoiceFormPreservesTypesAndDrafts()throws Exception {
        Throwable[] failure={null};getInstrumentation().runOnMainSync(()->{try{
            var context=getInstrumentation().getTargetContext();var page=new android.widget.LinearLayout(context);
            var schema=new org.json.JSONArray("[{\"key\":\"count\",\"type\":\"integer\",\"default\":3},{\"key\":\"features\",\"type\":\"multiselect\",\"minItems\":1,\"options\":[{\"value\":\"mouse\",\"label\":\"Maussteuerung\"}],\"default\":[\"mouse\"]},{\"key\":\"hidden\",\"type\":\"string\",\"required\":true,\"when\":[{\"key\":\"count\",\"op\":\"eq\",\"value\":9}]},{\"key\":\"visible\",\"type\":\"string\",\"default\":\"retained\",\"when\":[{\"key\":\"count\",\"op\":\"eq\",\"value\":3}]}]");
            FormEditor editor=new FormEditor(context,page,schema,null);JSONObject answer=editor.answer();
            assertTrue("Integer must not become a JSON double",answer.get("count") instanceof Long);assertEquals("mouse",answer.getJSONArray("features").getString(0));assertFalse(answer.has("hidden"));assertEquals("retained",answer.getString("visible"));
            JSONObject draft=editor.draft();var restored=new FormEditor(context,new android.widget.LinearLayout(context),schema,draft);assertEquals(answer.toString(),restored.answer().toString());
            draft.put("count","9");var changed=new FormEditor(context,new android.widget.LinearLayout(context),schema,draft);try{changed.answer();fail("Conditional required field ignored");}catch(Exception expected){}
        }catch(Throwable e){failure[0]=e;}});if(failure[0]!=null)throw new AssertionError(failure[0]);
    }
    @Test public void archiveBinaryIntegrityAndInlineExtraction()throws Exception {
        JSONObject inline=new JSONObject("{\"mime\":\"application/octet-stream\",\"name\":\"../../proof.bin\",\"uri\":\"data:application/octet-stream;base64,AP9QREY=\"}");
        JSONObject message=new JSONObject().put("id","msg_test").put("text","Ungekuerzter Text").put("file",inline);
        var files=ArchiveContent.files(message);assertEquals(1,files.size());
        assertArrayEquals(new byte[]{0,(byte)255,80,68,70},ArchiveContent.bytes(files.get(0)));
        assertTrue(ArchiveContent.render(message).contains("Ungekuerzter Text"));assertFalse(ArchiveContent.render(message).contains("AP9QREY="));
        assertFalse(ArchiveContent.safeName("../../proof.bin").contains("/"));
        files.get(0).put("sha256","0".repeat(64));
        try{ArchiveContent.bytes(files.get(0));fail("Corrupt attachment exported");}catch(Exception expected){}
        JSONObject nested=new JSONObject().put(ArchiveContent.KEY,new org.json.JSONArray().put(files.get(0)));
        assertEquals("Snapshot metadata must not be decoded twice",1,ArchiveContent.files(nested).size());
    }
    private Instrumentation getInstrumentation(){return InstrumentationRegistry.getInstrumentation();}
    @Test
    public void testVaultAndEndpointPolicy()throws Exception{
        var context=getInstrumentation().getTargetContext();Vault vault=new Vault(context);
        vault.put("contract-test",new JSONObject().put("secret","sensitive-test-value"));
        assertEquals("sensitive-test-value",new Vault(context).get("contract-test").getString("secret"));
        assertFalse(context.getSharedPreferences("vault",0).getString("contract-test","").contains("sensitive-test-value"));
        vault.put("contract-test",null);
        assertEquals("https://factory.example",Api.normalize("https://factory.example/"));
        for(String bad:List.of("http://factory.example","https://user:secret@factory.example","https://factory.example/?token=secret","file:///data/private")){
            try{new Api(bad,"token");fail("Accepted unsafe endpoint");}catch(Exception expected){}
        }
    }
    @Test public void testLostReplyRetainsExactRequestAndRestartReplaysIt()throws Exception{
        Vault vault=new Vault(getInstrumentation().getTargetContext());vault.put("pending",null);
        try(ServerSocket server=new ServerSocket(0)){
            List<String> bodies=Collections.synchronizedList(new ArrayList<>());
            var executor=Executors.newSingleThreadExecutor();
            Future<?> responder=executor.submit(()->{try{
                for(int i=0;i<2;i++)try(var socket=server.accept()){
                    socket.setSoTimeout(10000);BufferedReader input=new BufferedReader(new InputStreamReader(socket.getInputStream(),StandardCharsets.UTF_8));
                    String first=input.readLine();assertTrue(first.startsWith("POST /v1/tasks "));int length=0;String line;
                    while(!(line=input.readLine()).isEmpty())if(line.toLowerCase(Locale.ROOT).startsWith("content-length:"))length=Integer.parseInt(line.substring(15).trim());
                    char[] chars=new char[length];int offset=0;while(offset<length){int n=input.read(chars,offset,length-offset);if(n<0)throw new EOFException();offset+=n;}bodies.add(new String(chars));
                    if(i==1){
                        byte[] receipt="{\"status\":\"backlog\"}".getBytes(StandardCharsets.UTF_8);
                        socket.getOutputStream().write(("HTTP/1.1 200 OK\r\nContent-Length: "+receipt.length+"\r\nConnection: close\r\n\r\n").getBytes(StandardCharsets.UTF_8));
                        socket.getOutputStream().write(receipt);socket.getOutputStream().flush();
                    }
                }
            }catch(Exception error){throw new RuntimeException(error);}});
            Api api=new Api("http://127.0.0.1:"+server.getLocalPort(),"fixture-token");
            JSONObject body=new JSONObject().put("request_id",UUID.randomUUID().toString()).put("prompt","Preserve exactly");new Outbox(vault).prepare(api,"/v1/tasks",body);
            try{new Outbox(vault).send(api);}catch(Exception expected){}
            if(vault.get("pending")!=null){assertEquals(body.toString(),new Vault(getInstrumentation().getTargetContext()).get("pending").getJSONObject("body").toString());new Outbox(new Vault(getInstrumentation().getTargetContext())).send(api);}
            responder.get(20,TimeUnit.SECONDS);executor.shutdownNow();assertNull(vault.get("pending"));assertEquals(2,bodies.size());assertEquals(bodies.get(0),bodies.get(1));
        }
    }
    @Test public void testOutboxCannotRetargetAnotherFactory()throws Exception{
        Vault vault=new Vault(getInstrumentation().getTargetContext());vault.put("pending",null);
        JSONObject body=new JSONObject().put("request_id",UUID.randomUUID().toString());
        new Outbox(vault).prepare(new Api("https://first.example","token"),"/v1/tasks",body);
        try{new Outbox(vault).send(new Api("https://second.example","token"));fail("Retargeted immutable request");}catch(Exception expected){}
        assertEquals("https://first.example",vault.get("pending").getString("base"));vault.put("pending",null);
    }
    @Test public void incompatibleActionAndEditAdmissionsKeepTheExactPendingDelivery()throws Exception{
        Vault vault=new Vault(getInstrumentation().getTargetContext());
        JSONObject previous=vault.get("pending");
        try(DelayedFactory factory=new DelayedFactory()){
            Api api=new Api(factory.endpoint(),"fixture-token");
            for(String suffix:List.of("action","edit")){
                vault.put("pending",null);
                String path="/v1/tasks/intent/"+suffix;
                JSONObject body=new JSONObject().put("request_id",UUID.randomUUID().toString())
                    .put("expected_revision",7).put("action","requeue");
                JSONObject unknown=new JSONObject().put("status","future_state");
                JSONObject receipt=suffix.equals("edit")?new JSONObject().put("ticket",unknown).put("edit_token",body.getString("request_id")):unknown;
                factory.reply("POST "+path,200,receipt.toString());
                new Outbox(vault).prepare(api,path,body);
                try{new Outbox(vault).send(api);fail("Unknown admission state accepted");}
                catch(IntentFlow.IncompatibleServer expected){assertTrue(expected.getMessage().contains(IntentState.CAPABILITY));}
                assertEquals(path,vault.get("pending").getString("path"));
                assertEquals(body.toString(),vault.get("pending").getJSONObject("body").toString());
            }
        }finally{vault.put("pending",previous);}
    }
    @Test public void testReleaseReconciliationReadsTheExactRunWithoutPostingAgain()throws Exception{
        Vault vault=new Vault(getInstrumentation().getTargetContext());vault.put("pending",null);
        try(ServerSocket server=new ServerSocket(0)){
            String id=UUID.randomUUID().toString(),path="/v1/projects/project/releases";
            var executor=Executors.newSingleThreadExecutor();
            try{
                Future<?> response=executor.submit(()->{try(var socket=server.accept()){
                    socket.setSoTimeout(10000);
                    BufferedReader input=new BufferedReader(new InputStreamReader(socket.getInputStream(),StandardCharsets.UTF_8));
                    assertTrue(input.readLine().startsWith("GET "+path+"/"+id+" "));
                    while(!input.readLine().isEmpty()){}
                    String body="{\"release\":{\"id\":\""+id+"\",\"status\":\"succeeded\"}}";
                    socket.getOutputStream().write(("HTTP/1.1 200 OK\r\nContent-Length: "+body.length()+"\r\nConnection: close\r\n\r\n"+body).getBytes(StandardCharsets.UTF_8));
                }catch(Exception error){throw new RuntimeException(error);}});
                Api api=new Api("http://127.0.0.1:"+server.getLocalPort(),"fixture-token");
                Outbox outbox=new Outbox(vault);
                outbox.prepare(api,path,new JSONObject().put("request_id",id));
                assertEquals(id,outbox.send(api,true).getString("id"));
                response.get(20,TimeUnit.SECONDS);
                assertNull(vault.get("pending"));
            }finally{executor.shutdownNow();}
        }finally{vault.put("pending",null);}
    }
    @Test public void testReleaseCancellationReconciliationDoesNotCancelCompletedRunAgain()throws Exception{
        Vault vault=new Vault(getInstrumentation().getTargetContext());vault.put("pending",null);
        try(ServerSocket server=new ServerSocket(0)){
            String id=UUID.randomUUID().toString(),path="/v1/projects/project/releases/"+id;
            var executor=Executors.newSingleThreadExecutor();
            try{
                Future<?> response=executor.submit(()->{try(var socket=server.accept()){
                    socket.setSoTimeout(10000);
                    BufferedReader input=new BufferedReader(new InputStreamReader(socket.getInputStream(),StandardCharsets.UTF_8));
                    assertTrue(input.readLine().startsWith("GET "+path+" "));
                    while(!input.readLine().isEmpty()){}
                    String body="{\"release\":{\"project\":\"project\",\"id\":\""+id+"\",\"status\":\"succeeded\"}}";
                    socket.getOutputStream().write(("HTTP/1.1 200 OK\r\nContent-Length: "+body.length()+"\r\nConnection: close\r\n\r\n"+body).getBytes(StandardCharsets.UTF_8));
                    server.close(); // A second request would make reconciliation fail.
                }catch(Exception error){throw new RuntimeException(error);}});
                Api api=new Api("http://127.0.0.1:"+server.getLocalPort(),"fixture-token");
                Outbox outbox=new Outbox(vault);
                outbox.prepare(api,"DELETE",path,new JSONObject().put("request_id",UUID.randomUUID().toString()));
                assertEquals("succeeded",outbox.send(api,true).getString("status"));
                response.get(20,TimeUnit.SECONDS);
                assertNull(vault.get("pending"));
            }finally{executor.shutdownNow();}
        }finally{vault.put("pending",null);}
    }
    @Test public void testRejectedPromptRestoresEncryptedDraftAndFixedSession()throws Exception{
        Vault vault=new Vault(getInstrumentation().getTargetContext());vault.put("pending",null);
        try(ServerSocket server=new ServerSocket(0)){
            var executor=Executors.newSingleThreadExecutor();
            Future<?> responder=executor.submit(()->{try(var socket=server.accept()){
                socket.setSoTimeout(10000);BufferedReader input=new BufferedReader(new InputStreamReader(socket.getInputStream(),StandardCharsets.UTF_8));
                String line;int length=0;while(!(line=input.readLine()).isEmpty())if(line.toLowerCase(Locale.ROOT).startsWith("content-length:"))length=Integer.parseInt(line.substring(15).trim());
                for(int i=0;i<length;i++)if(input.read()<0)throw new EOFException();
                socket.getOutputStream().write("HTTP/1.1 422 Unprocessable Content\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".getBytes(StandardCharsets.UTF_8));socket.getOutputStream().flush();
            }catch(Exception error){throw new RuntimeException(error);}});
            try{
                Api api=new Api("http://127.0.0.1:"+server.getLocalPort(),"fixture-token");
                JSONObject body=new JSONObject().put("request_id",UUID.randomUUID().toString()).put("project_id","project").put("prompt","Keep this draft").put("requested_session","fixed-session");
                new Outbox(vault).prepare(api,"/v1/tasks",body);
                try{new Outbox(vault).send(api);fail("Expected rejection");}catch(Api.HttpFailure expected){assertEquals(422,expected.status);}
                responder.get(20,TimeUnit.SECONDS);assertNull(vault.get("pending"));
                String key="draft:"+api.base+":project";JSONObject draft=new Vault(getInstrumentation().getTargetContext()).get(key);
                assertEquals("Keep this draft",draft.getString("prompt"));assertEquals("fixed-session",draft.getString("requested_session"));vault.put(key,null);
            }finally{executor.shutdownNow();}
        }
    }
}
