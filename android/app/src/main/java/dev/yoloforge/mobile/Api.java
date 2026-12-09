package dev.yoloforge.mobile;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import org.json.JSONObject;
import org.json.JSONArray;
import org.json.JSONTokener;

final class Api {
    static final int PROTOCOL_VERSION=1;
    static final String VIEW_PATH="/v1/desktop/view";
    static final String CLIENT_ID=java.util.UUID.randomUUID().toString();
    final String base;
    private final String token;
    private volatile long pingMillis = -1;
    private final java.util.function.Consumer<String> diagnostic;
    Api(String base, String token) throws Exception { this(base,token,null); }
    Api(String base,String token,java.util.function.Consumer<String> diagnostic) throws Exception {
        this.base=normalize(base);this.token=token;this.diagnostic=diagnostic;
    }
    static String normalize(String value) throws Exception {
        URI uri = new URI(value.trim()); String host = uri.getHost();
        boolean local = "127.0.0.1".equals(host) || "localhost".equals(host) || "10.0.2.2".equals(host);
        if (host == null || uri.getUserInfo() != null || uri.getQuery() != null || uri.getFragment() != null
            || !("https".equals(uri.getScheme()) || local && "http".equals(uri.getScheme())))
            throw new Exception("HTTPS-Adresse ohne Zugangsdaten eingeben (HTTP nur fuer lokalen Test)");
        return value.trim().replaceAll("/+$", "");
    }
    static boolean retrySignIn(Exception failure){
        if(failure instanceof HttpFailure http)return http.status==408||http.status==429||http.status>=500&&http.status<600;
        return failure instanceof java.io.IOException&&!(failure instanceof javax.net.ssl.SSLException);
    }
    HttpURLConnection open(String path) throws Exception {
        HttpURLConnection connection = (HttpURLConnection) new URI(base + path).toURL().openConnection();
        connection.setInstanceFollowRedirects(false); connection.setConnectTimeout(10000); connection.setReadTimeout(20000);
        connection.setRequestProperty("x-factory-protocol", Integer.toString(PROTOCOL_VERSION));
        connection.setRequestProperty("x-factory-client-id",CLIENT_ID);
        connection.setRequestProperty("x-factory-client-kind","android");
        connection.setRequestProperty("x-factory-client-version",BuildConfig.VERSION_NAME);
        if (pingMillis >= 0) connection.setRequestProperty("x-factory-ping-ms", Long.toString(pingMillis));
        if (FactoryRoute.internet(base)) connection.setRequestProperty("x-factory-client-internet", "true");
        if (token != null) connection.setRequestProperty("Authorization", "Bearer " + token);
        return connection;
    }
    JSONObject request(String method, String path, JSONObject body) throws Exception {
        return (JSONObject) requestJson(method,path,body);
    }
    JSONObject view(JSONObject query) throws Exception {
        JSONObject response=request("POST",VIEW_PATH,query);
        JSONObject snapshot=response.getJSONObject("snapshot");
        JSONArray projects=snapshot.optJSONArray("projects");
        if(projects!=null)for(int i=0;i<projects.length();i++)projects.getJSONObject(i).put("_metadata",true);
        JSONArray rows=response.optJSONArray("rows");
        if(rows!=null&&rows.length()>0){
            JSONArray tickets=new JSONArray();
            for(int i=0;i<rows.length();i++){
                JSONObject ticket=new JSONObject(rows.getJSONObject(i).toString());
                ticket.put("description",ticket.optString("preview"));
                if(ticket.optBoolean("has_prompt"))ticket.put("prompt",ticket.optString("preview"));
                ticket.put("_metadata",true);
                tickets.put(ticket);
            }
            snapshot.put("tickets",tickets);
        }
        snapshot.put("_page",response.opt("next"));
        snapshot.put("_sequence",response.opt("next_sequence"));
        snapshot.put("_counts",response.opt("counts"));
        snapshot.put("_overview_counts",response.opt("overview_counts"));
        snapshot.put("_activity_counts",response.opt("activity_counts"));
        snapshot.put("_direct_counts",response.opt("direct_counts"));
        snapshot.put("_navigation",response.opt("navigation"));
        snapshot.put("_runner_offline",response.optBoolean("runner_offline"));
        snapshot.put("_query",new JSONObject(query.toString()));
        JSONArray questions=snapshot.optJSONArray("questions");
        if(questions!=null)for(int i=0;i<questions.length();i++)questions.getJSONObject(i).put("_metadata",true);
        IntentFlow.validate(snapshot);
        return snapshot;
    }
    JSONObject optionalObject(String path) throws Exception {
        Object result=requestJson("GET",path,null);
        return result==JSONObject.NULL?null:(JSONObject)result;
    }
    boolean healthy() throws Exception {
        int status=healthStatus("/v1/health");
        if(status==404 || status==405){
            // Older servers still observe authenticated requests on the client registry route.
            return healthStatus("/v1/desktop/clients")==200;
        }
        return status==200;
    }
    private int healthStatus(String path) throws Exception {
        HttpURLConnection connection=open(path);
        try{
            connection.setConnectTimeout(3000);connection.setReadTimeout(3000);
            long started=System.nanoTime();
            int status=connection.getResponseCode();
            if(status==200) pingMillis=Math.max(1,Math.min(60000,(System.nanoTime()-started)/1000000));
            return status;
        }finally{connection.disconnect();}
    }
    JSONArray array(String path) throws Exception {
        return (JSONArray) requestJson("GET",path,null);
    }
    Object requestJson(String method,String path,Object body) throws Exception {
        try{
            Object result=exchange(method,path,body);
            validateIntentResponse(method,path,result);
            return result;
        }
        catch(Exception failure){
            if(diagnostic!=null){
                // Never include credentials, query strings, resource IDs, bodies or raw exception messages.
                String[] route=path.split("[/?]",5);
                String resource=route.length>2&&route[2].matches("[a-z-]+")?" /v1/"+route[2]:"";
                String reason=failure instanceof HttpFailure e?"HTTP "+e.status:failure.getClass().getSimpleName();
                diagnostic.accept(method+resource+" · "+reason);
            }
            throw failure;
        }
    }
    /** Validate before Outbox clears a receipt or any UI callback can inspect it. */
    static void validateIntentResponse(String method,String path,Object result){
        boolean ticketResponse=("GET".equals(method)&&path.matches("/v1/tasks/[^/?]+"))
            ||(("GET".equals(method)||"PATCH".equals(method))&&path.matches("/v1/tickets/[^/?]+"))
            ||"POST".equals(method)&&(path.equals("/v1/tasks")||path.equals("/v1/tasks/submit")
                ||path.matches("/v1/tasks/[^/?]+/(action|retry|discussion|discussion-prompt|accept-solution|skip-blocked-mcp)"));
        boolean editResponse="POST".equals(method)&&path.matches("/v1/tasks/[^/?]+/edit");
        if(ticketResponse){
            if(!(result instanceof JSONObject ticket))throw new IntentFlow.IncompatibleServer();
            IntentFlow.state(ticket);
        }
        if(result instanceof JSONObject object){
            if(editResponse||object.has("ticket")){
                JSONObject ticket=object.optJSONObject("ticket");
                if(ticket==null)throw new IntentFlow.IncompatibleServer();
                IntentFlow.state(ticket);
            }
            JSONArray tickets=object.optJSONArray("tickets");
            if(tickets!=null)for(int i=0;i<tickets.length();i++){
                JSONObject ticket=tickets.optJSONObject(i);
                if(ticket==null)throw new IntentFlow.IncompatibleServer();
                IntentFlow.state(ticket);
            }
        }else if(editResponse)throw new IntentFlow.IncompatibleServer();
    }
    private Object exchange(String method,String path,Object body) throws Exception {
        HttpURLConnection connection = open(path);
        try {
            connection.setRequestMethod(method);
            if (body != null) {
                byte[] bytes = (body instanceof String value?JSONObject.quote(value):body.toString()).getBytes(StandardCharsets.UTF_8);
                connection.setDoOutput(true); connection.setRequestProperty("Content-Type", "application/json"); connection.setFixedLengthStreamingMode(bytes.length);
                try (var stream = connection.getOutputStream()) { stream.write(bytes); }
            }
            int status = connection.getResponseCode();
            if (status < 200 || status >= 300) {
                if(status==404&&"GET".equals(method)&&path.matches("/v1/tasks/[^/?]+/settings")){
                    // This optional read must distinguish an old Factory from a deleted Intent.
                    try(InputStream error=connection.getErrorStream()){
                        if(error!=null&&missingIntentSettingsRoute(new String(read(error,4096),StandardCharsets.UTF_8)))
                            return JSONObject.NULL;
                    }catch(Exception ignored){/* Keep the original HTTP failure. */}
                }
                throw new HttpFailure(status);
            }
            int limit=path.equals(VIEW_PATH)?200_000:16 * 1024 * 1024;
            try (InputStream in = connection.getInputStream()) { return new JSONTokener(new String(read(in,limit), StandardCharsets.UTF_8)).nextValue(); }
        } finally { connection.disconnect(); }
    }
    static boolean missingIntentSettingsRoute(String body){
        try{
            JSONObject error=new JSONObject(body);
            return "not_found".equals(error.optString("code"))&&"Route not found".equals(error.optString("message"));
        }catch(org.json.JSONException malformed){return false;}
    }
    static byte[] read(InputStream input, int maximum) throws Exception {
        ByteArrayOutputStream out = new ByteArrayOutputStream(); byte[] buffer = new byte[8192]; int count;
        while ((count = input.read(buffer)) != -1) {
            if (out.size() + count > maximum) throw new Exception("Groessenlimit ueberschritten");
            out.write(buffer, 0, count);
        }
        return out.toByteArray();
    }
    static final class HttpFailure extends Exception {
        final int status;
        HttpFailure(int status) { super("Factory HTTP " + status + (status == 401 ? ": Anmeldung widerrufen/ungueltig" : "")); this.status = status; }
    }
}
