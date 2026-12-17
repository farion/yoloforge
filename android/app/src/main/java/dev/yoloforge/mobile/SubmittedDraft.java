package dev.yoloforge.mobile;

import java.util.List;
import java.util.Objects;
import org.json.JSONArray;
import org.json.JSONObject;

/** Compare the sent content before removing a draft; preserve edits made during delivery. */
final class SubmittedDraft {
    private SubmittedDraft(){}
    static boolean matches(JSONObject draft,JSONObject content,JSONObject attachments,String... fields){
        if(draft==null)return true;
        for(String field:fields){
            if(field.equals("grill_me")){
                if(draft.optBoolean(field)!=content.optBoolean(field))return false;
            }else if(!Objects.equals(value(draft,field),value(content,field)))return false;
        }
        for(String field:List.of("images","files")){
            JSONArray saved=draft.optJSONArray(field),sent=attachments.optJSONArray(field);
            if(!Objects.equals(saved==null?"[]":saved.toString(),sent==null?"[]":sent.toString()))return false;
        }
        return true;
    }
    private static String value(JSONObject object,String field){
        // Android's optString can turn JSON null into the literal text "null".
        // Missing and explicit null both mean an automatic/unselected option.
        return object.isNull(field)?"":object.optString(field);
    }
}
