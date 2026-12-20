package dev.yoloforge.mobile;

import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class TokenTotalsTest {
    @Test public void intentTotalsIgnoreCurrentExecutionAndLifecycle() throws Exception {
        JSONObject snapshot=new JSONObject("{\"token_totals\":{\"by_intent\":{\"intent\":123456},\"by_execution\":{\"latest\":1}}}");
        for(String status:new String[]{"implementing","done","cancelled","draft"}){
            JSONObject ticket=new JSONObject().put("id","intent").put("execution_command","latest").put("status",status);
            assertEquals("123.456 Tks",TokenTotals.intent(snapshot,ticket));
            assertEquals(status+"\n"+TokenTotals.intent(snapshot,ticket),TokenTotals.intentTooltip(snapshot,ticket,status));
            ticket.remove("execution_command");
            assertEquals("123.456 Tks",TokenTotals.intent(snapshot,ticket));
        }
    }

    @Test public void chatTotalsKeepUnsignedPrecisionAndNeverInventMissingValues() throws Exception {
        JSONObject snapshot=new JSONObject("{\"token_totals\":{\"by_session\":{\"root\":18446744073709551615,\"zero\":0}}}");
        assertEquals("18.446.744.073.709.551.615 Tks",TokenTotals.label(snapshot,"by_session","root"));
        assertEquals("",TokenTotals.label(snapshot,"by_session","missing"));
        assertEquals("0 Tks",TokenTotals.label(snapshot,"by_session","zero"));
        assertEquals("",TokenTotals.intent(snapshot,new JSONObject().put("id","missing")));
    }

    @Test public void overviewPaginationMergesTotalsWithoutAddingThemAgain() throws Exception {
        JSONObject query=new JSONObject().put("view","overview");
        JSONObject response=Api.readView(query,request->{
            boolean next=request.has("before_key");
            try {
                return new JSONObject().put("rows",new org.json.JSONArray().put(new JSONObject().put("id",next?"b":"a")))
                    .put("snapshot",new JSONObject().put("boot_id","factory").put("token_totals",new JSONObject()
                        .put("by_intent",new JSONObject().put("a",1234).put("b",5678))
                        .put("by_session",new JSONObject().put("chat",90))))
                    .put("next",next?JSONObject.NULL:new JSONObject().put("sort_key",1).put("id","a"));
            } catch(Exception error){throw new java.io.IOException(error);}
        });
        JSONObject snapshot=response.getJSONObject("snapshot");
        assertEquals("1.234 Tks",TokenTotals.intent(snapshot,new JSONObject().put("id","a")));
        assertEquals("5.678 Tks",TokenTotals.intent(snapshot,new JSONObject().put("id","b")));
        assertEquals("90 Tks",TokenTotals.label(snapshot,"by_session","chat"));
    }
}
