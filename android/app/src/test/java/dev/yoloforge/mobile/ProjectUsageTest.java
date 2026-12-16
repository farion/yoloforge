package dev.yoloforge.mobile;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import java.math.BigInteger;
import java.time.Instant;
import java.time.LocalDate;
import java.time.ZoneId;
import static org.junit.Assert.*;

public class ProjectUsageTest {
    @Test public void actualHttpFailureKeepsTheDatabaseCauseInTheUsageView() throws Exception {
        try(java.net.ServerSocket server=new java.net.ServerSocket(0,1,java.net.InetAddress.getByName("127.0.0.1"))){
            server.setSoTimeout(3000);
            java.util.concurrent.FutureTask<Void> response=new java.util.concurrent.FutureTask<>(()->{
                try(java.net.Socket socket=server.accept()){
                    socket.setSoTimeout(3000);
                    java.io.BufferedReader request=new java.io.BufferedReader(new java.io.InputStreamReader(
                        socket.getInputStream(),java.nio.charset.StandardCharsets.UTF_8));
                    assertEquals("GET /v1/projects/p/usage HTTP/1.1",request.readLine());
                    while(!request.readLine().isEmpty()){}
                    byte[] body=new JSONObject().put("code","internal")
                        .put("message","Project usage database evaluation failed: invalid column type for tokens_input")
                        .toString().getBytes(java.nio.charset.StandardCharsets.UTF_8);
                    socket.getOutputStream().write(("HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\n"
                        +"Content-Length: "+body.length+"\r\nConnection: close\r\n\r\n").getBytes(java.nio.charset.StandardCharsets.UTF_8));
                    socket.getOutputStream().write(body);
                }
                return null;
            });
            Thread responder=new Thread(response);responder.start();
            Api api=new Api("http://127.0.0.1:"+server.getLocalPort(),null);
            ProjectUsage.Read result=ProjectUsage.read(path->api.request("GET",path,null),"p",0,LocalDate.now());
            response.get(4,java.util.concurrent.TimeUnit.SECONDS);
            assertNull(result.summary());
            assertTrue(result.error(),result.error().contains("invalid column type for tokens_input"));
            assertTrue(result.error(),result.error().contains("HTTP 500"));
        }
    }

    private JSONObject report() throws Exception {
        return new JSONObject().put("project_id","p").put("first_observed_unix_ms",1750000000000L)
            .put("groups",new JSONArray().put(new JSONObject().put("assistant_messages",2)
                .put("messages_missing_tokens",1).put("tokens",new JSONObject()
                    .put("input",2400).put("output",600).put("reasoning",700)
                    .put("cache",new JSONObject().put("read",1100).put("write",500)))));
    }
    @Test public void totalsAndInclusiveAverageMatchDesktop() throws Exception {
        LocalDate start=Instant.ofEpochMilli(1750000000000L).atZone(ZoneId.systemDefault()).toLocalDate();
        ProjectUsage.Read result=ProjectUsage.read(path->{
            assertEquals("/v1/projects/p/usage",path);return report();
        },"p",0,start.plusDays(2));
        assertNull(result.error());
        assertTrue(result.summary().recorded());
        assertEquals(new BigInteger("3000"),result.summary().total());
        assertEquals(new BigInteger("1000"),result.summary().average());
        assertEquals(start,result.summary().since());
        assertTrue(result.summary().text().contains("3.000"));
    }
    @Test public void emptyMissingAndRecordedZeroAreDistinctFromFailures() throws Exception {
        JSONObject report=report().put("groups",new JSONArray());
        assertFalse(ProjectUsage.summarize(report,0,LocalDate.now()).recorded());
        report=report();
        JSONObject group=report.getJSONArray("groups").getJSONObject(0);
        group.put("messages_missing_tokens",2);
        assertFalse(ProjectUsage.summarize(report,0,LocalDate.now()).recorded());
        group.put("messages_missing_tokens",0);
        group.getJSONObject("tokens").put("input",0).put("output",0);
        assertTrue(ProjectUsage.summarize(report,0,LocalDate.now()).recorded());
        ProjectUsage.Read failure=ProjectUsage.read(path->{throw new java.io.IOException("Connection refused");},
            "p",0,LocalDate.now());
        assertNull(failure.summary());
        assertTrue(failure.error().contains("Connection refused"));
        ProjectUsage.Read invalid=ProjectUsage.read(path->new JSONObject().put("project_id","p"),
            "p",0,LocalDate.now());
        assertNull(invalid.summary());
        assertTrue(invalid.error().contains("groups"));
    }
    @Test public void unsignedTotalsAndCreationFallbackAreExact() throws Exception {
        JSONObject report=report().put("first_observed_unix_ms",JSONObject.NULL);
        report.getJSONArray("groups").getJSONObject(0).getJSONObject("tokens")
            .put("input",new BigInteger("18446744073709551615")).put("output",1);
        ProjectUsage.Summary summary=ProjectUsage.summarize(report,1750000000000L,LocalDate.now());
        assertEquals(new BigInteger("18446744073709551616"),summary.total());
        assertTrue(summary.projectCreation());
        assertNotNull(summary.since());
    }
}
