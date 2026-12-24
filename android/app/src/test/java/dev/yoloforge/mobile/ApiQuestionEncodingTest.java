package dev.yoloforge.mobile;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.nio.charset.StandardCharsets;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public final class ApiQuestionEncodingTest {
    @Test public void yolo720OptionSurvivesActualAndroidHttpAndOutboxAsUtf8() throws Exception {
        String fixtureText;
        try (InputStream input = getClass().getResourceAsStream("/question-answer-utf8.json")) {
            assertNotNull(input);
            fixtureText = new String(input.readAllBytes(), StandardCharsets.UTF_8);
        }
        for (String contentType : new String[]{"application/json", "application/json; charset=utf-8"}) {
            JSONObject fixture = new JSONObject(fixtureText);
            String original = fixture.toString();
            try (Server server = new Server(fixtureText, contentType)) {
                Api api = new Api("http://127.0.0.1:" + server.socket.getLocalPort(), null);
                JSONObject received = (JSONObject) api.request("GET",
                    "/v1/desktop/intents/710d7aed-8103-43d8-bbd9-8997771714ae/context", null);
                JSONObject question = received.getJSONObject("question");
                String selection = question.getJSONObject("external").getJSONObject("payload")
                    .getJSONArray("fields").getJSONObject(0).getJSONArray("options")
                    .getJSONObject(0).getString("value");
                assertEquals("Standardlizenz bestätigen", selection);
                assertEquals("Standardlizenz bestÃ¤tigen", question.getJSONObject("answer").getString("q0"));
                String path = "/v1/questions/" + question.getString("id") + "/answer";
                JSONObject body = new JSONObject().put("request_id",
                    "69768990-60e4-493f-9738-8ccd327b8433").put("answer",
                    new JSONObject().put("q0", selection));
                api.requestJson("POST", path,
                    Outbox.requestBody("POST", path, Outbox.wireBody(path, body)));
                byte[] sent = server.answer.get(5, TimeUnit.SECONDS);
                JSONObject wire = new JSONObject(new String(sent, StandardCharsets.UTF_8));
                assertEquals(selection, wire.getJSONObject("answer").getString("q0"));
                assertEquals(original, fixture.toString());
                assertEquals("Standardlizenz bestÃ¤tigen", question.getJSONObject("answer").getString("q0"));
            }
        }
    }

    /** Bounded HTTP fixture only; no Factory service, database or Android UI. */
    private static final class Server implements AutoCloseable {
        final ServerSocket socket;
        final ExecutorService worker = Executors.newSingleThreadExecutor();
        final Future<byte[]> answer;

        Server(String fixture, String contentType) throws Exception {
            socket = new ServerSocket(0, 1, InetAddress.getByName("127.0.0.1"));
            socket.setSoTimeout(5000);
            answer = worker.submit(() -> {
                byte[] answerBytes = null;
                for (int i = 0; i < 2; i++) try (var connection = socket.accept()) {
                    connection.setSoTimeout(5000);
                    InputStream input = connection.getInputStream();
                    String start = line(input), header;
                    int length = 0;
                    while (!(header = line(input)).isEmpty()) {
                        if (header.toLowerCase(Locale.ROOT).startsWith("content-length:"))
                            length = Integer.parseInt(header.substring("content-length:".length()).trim());
                    }
                    // Content-Length counts bytes, not decoded characters.
                    byte[] body = input.readNBytes(length);
                    assertEquals(length, body.length);
                    if (i == 1) {
                        assertEquals("POST /v1/questions/abbd26ad-601f-41ab-b953-f12eef8e097b/answer HTTP/1.1", start);
                        answerBytes = body;
                    }
                    byte[] bytes = (i == 0 ? fixture : "{\"ok\":true}").getBytes(StandardCharsets.UTF_8);
                    var output = connection.getOutputStream();
                    output.write(("HTTP/1.1 200 OK\r\nContent-Type: " + contentType
                        + "\r\nContent-Length: " + bytes.length + "\r\nConnection: close\r\n\r\n")
                        .getBytes(StandardCharsets.US_ASCII));
                    output.write(bytes);
                    output.flush();
                }
                return answerBytes;
            });
        }

        private static String line(InputStream input) throws Exception {
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            for (int c; (c = input.read()) != -1;) {
                if (c == '\n') return bytes.toString(StandardCharsets.US_ASCII).replace("\r", "");
                bytes.write(c);
                if (bytes.size() > 8192) throw new IllegalStateException("HTTP fixture header too long");
            }
            throw new IllegalStateException("Incomplete HTTP fixture header");
        }

        @Override public void close() throws java.io.IOException {
            socket.close();
            worker.shutdownNow();
        }
    }
}
