package dev.yoloforge.mobile;

import org.json.JSONObject;
import java.math.BigInteger;
import java.util.Locale;

/** Both list pills and Overview tooltips read the server's deduplicated totals. */
final class TokenTotals {
    static String label(JSONObject snapshot,String group,String id){
        JSONObject totals=IntentFlow.child(IntentFlow.child(snapshot,"token_totals"),group);
        if(totals==null||id==null||!totals.has(id)||totals.isNull(id))return "";
        try {
            BigInteger tokens=new BigInteger(totals.get(id).toString());
            return tokens.signum()>=0?String.format(Locale.GERMANY,"%,d Tks",tokens):"";
        } catch(Exception error){return "";}
    }
    static String intent(JSONObject snapshot,JSONObject ticket){
        return label(snapshot,"by_intent",IntentFlow.field(ticket,"id"));
    }
    static String intentTooltip(JSONObject snapshot,JSONObject ticket,String status){
        String tokens=intent(snapshot,ticket);
        return status+(tokens.isEmpty()?"":"\n"+tokens);
    }
}
