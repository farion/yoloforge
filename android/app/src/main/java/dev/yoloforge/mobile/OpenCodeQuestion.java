package dev.yoloforge.mobile;

import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import static dev.yoloforge.mobile.IntentFlow.*;

/** OpenCode's question tool uses forms, but arbitrary forms still need their own editor. */
record OpenCodeQuestion(JSONObject row, JSONObject payload, List<JSONObject> fields) {
    static OpenCodeQuestion from(JSONObject row){
        JSONObject external=child(row,"external"), payload=child(external,"payload");
        if(!"form".equals(field(external,"kind"))||payload==null)return null;
        List<JSONObject> fields=records(payload.optJSONArray("fields"));
        boolean identified="question".equals(field(child(payload,"metadata"),"kind"));
        if(fields.isEmpty()||!identified&&!"Questions".equals(field(payload,"title")))return null;
        for(int i=0;i<fields.size();i++){
            JSONObject field=fields.get(i);
            if(!("string".equals(field.optString("type"))||multiple(field))||field.optBoolean("hidden")
                    ||field.has("when")||field.optString("key").isEmpty()||!identified&&!field.optString("key").equals("q"+i))return null;
        }
        return new OpenCodeQuestion(row,payload,fields);
    }
    String id(){return row.optString("id");}
    String command(){return row.optString("command_id");}
    String version(){return id()+":"+row.optLong("revision");}
    static boolean multiple(JSONObject field){return "multiselect".equals(field.optString("type"));}
    static String questionText(JSONObject schema){
        String title=field(schema,"title"), body=field(schema,"description");
        return title.isBlank()?body:body.isBlank()||title.equals(body)?title:title+"\n"+body;
    }
    String text(){
        List<String> lines=new ArrayList<>();
        for(JSONObject schema:fields){String text=questionText(schema);if(!text.isBlank())lines.add(text);}
        return lines.isEmpty()?payload.optString("title","Rückfrage"):String.join("\n\n",lines);
    }
    static String optionText(JSONObject option){
        String label=option.optString("label",option.optString("value")), detail=field(option,"description");
        return detail.isBlank()?label:label+"\n"+detail;
    }
    String answerText(JSONObject answer){
        if(answer==null)return "";
        List<String> lines=new ArrayList<>();
        for(JSONObject schema:fields){
            String key=schema.optString("key"), title=field(schema,"title");
            List<String> values=new ArrayList<>();
            JSONArray selected=answer.optJSONArray(key);
            if(selected!=null){for(int i=0;i<selected.length();i++)values.add(optionLabel(schema,selected.optString(i)));}
            else if(!answer.isNull(key))values.add(optionLabel(schema,answer.optString(key)));
            if(!values.isEmpty())lines.add((fields.size()>1&&!title.isBlank()?title+": ":"")+String.join(", ",values));
        }
        return String.join("\n",lines);
    }
    private static String optionLabel(JSONObject schema,String value){
        for(JSONObject option:records(schema.optJSONArray("options")))
            if(value.equals(option.optString("value")))return option.optString("label",value);
        return value;
    }

    private static List<JSONObject> prompts(JSONObject part){
        if(!"question".equals(part.optString("name",part.optString("tool"))))return List.of();
        JSONObject input=child(child(part,"state"),"input");
        if(input==null)input=child(part,"input");
        return records(input==null?null:input.optJSONArray("questions"));
    }
    static String archivedText(JSONObject part){
        List<String> lines=new ArrayList<>();
        for(JSONObject prompt:prompts(part)){
            String text=field(prompt,"question");
            if(text.isBlank())text=field(prompt,"header");
            if(!text.isBlank())lines.add(text);
        }
        return String.join("\n\n",lines);
    }
    boolean matchesPart(JSONObject part){
        if(!"question".equals(part.optString("name",part.optString("tool"))))return false;
        return identifiesPart(part)||matchesPrompts(part);
    }
    private boolean identifiesPart(JSONObject part){
        String call=field(child(child(payload,"metadata"),"tool"),"id"), formId=field(child(row,"external"),"external_id");
        return !call.isEmpty()&&(call.equals(field(part,"id"))||call.equals(field(part,"callID")))
            ||!formId.isEmpty()&&(formId.equals(field(part,"id"))||formId.equals(field(child(child(part,"state"),"metadata"),"formID")));
    }
    private boolean matchesPrompts(JSONObject part){
        List<JSONObject> prompts=prompts(part);
        if(prompts.size()!=fields.size())return false;
        for(int i=0;i<prompts.size();i++){
            String body=field(fields.get(i),"description");
            if(!body.isEmpty()? !body.equals(field(prompts.get(i),"question")):
                !field(fields.get(i),"title").equals(field(prompts.get(i),"header")))return false;
        }
        return true;
    }

    int anchor(List<ConversationHistory.Message> rows){
        JSONObject tool=child(child(payload,"metadata"),"tool"), source=child(payload,"source");
        String messageId=field(tool,"messageID");
        String sourceId="tool".equals(field(source,"type"))?field(source,"messageID"):"";
        for(int i=0;i<rows.size();i++){
            String id=rows.get(i).value().optString("id");
            if(!id.isEmpty()&&(id.equals(messageId)||id.equals(sourceId)))return i;
        }
        int fallback=-1,lastQuestion=-1,matched=-1;boolean ambiguous=false;
        for(int i=0;i<rows.size();i++){
            var row=rows.get(i);JSONObject message=row.value();
            if(!command().equals(row.source()))continue;
            fallback=i;
            JSONArray parts=message.optJSONArray("content");if(parts==null)parts=message.optJSONArray("parts");
            for(JSONObject part:records(parts)){
                if(!"question".equals(part.optString("name",part.optString("tool"))))continue;
                if(identifiesPart(part))return i;
                lastQuestion=i;
                if(matchesPrompts(part)){ambiguous|=matched>=0&&matched!=i;matched=i;}
            }
        }
        return matched>=0&&!ambiguous?matched:lastQuestion>=0?lastQuestion:fallback;
    }

    static final class Reply {
        final OpenCodeQuestion question;
        final JSONObject answers=new JSONObject();
        int index;
        final java.util.LinkedHashSet<String> selected=new java.util.LinkedHashSet<>();
        Reply(OpenCodeQuestion question){this.question=question;}
        JSONObject field(){return question.fields.get(index);}
        boolean last(){return index+1==question.fields.size();}
        JSONObject answer(Object value)throws JSONException{
            return new JSONObject(answers.toString()).put(field().getString("key"),value);
        }
        void advance(Object value)throws JSONException{
            answers.put(field().getString("key"),value);index++;selected.clear();
        }
    }
}
