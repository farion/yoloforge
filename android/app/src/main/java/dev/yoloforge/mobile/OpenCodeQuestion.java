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
        if(IntentFlow.factoryHandoff(row))return new OpenCodeQuestion(row,payload,List.of());
        if(!"form".equals(field(external,"kind"))||payload==null)return null;
        List<JSONObject> fields=records(payload.optJSONArray("fields"));
        boolean identified="question".equals(field(child(payload,"metadata"),"kind"))
            ||"websearch.provider".equals(field(child(payload,"metadata"),"kind"));
        if(fields.isEmpty()||!identified&&!"Questions".equals(field(payload,"title")))return null;
        for(int i=0;i<fields.size();i++){
            JSONObject field=fields.get(i);
            if(!("string".equals(field.optString("type"))||multiple(field))||field.optBoolean("hidden")
                    ||!records(field.optJSONArray("when")).isEmpty()||field.optString("key").isEmpty()||!identified&&!field.optString("key").equals("q"+i))return null;
        }
        return new OpenCodeQuestion(row,payload,fields);
    }
    String id(){return row.optString("id");}
    String command(){return row.optString("command_id");}
    boolean beforeSource(){return "websearch.provider".equals(field(child(payload,"metadata"),"kind"));}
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
    // Unknown shapes keep the generic, lossless tool renderer.
    static List<JSONObject> presentationPrompts(JSONObject part){
        if(!"question".equals(part.optString("name",part.optString("tool"))))return List.of();
        JSONObject input=child(child(part,"state"),"input");
        if(input==null)input=child(part,"input");
        if(input==null||input.length()!=1||input.optJSONArray("questions")==null)return List.of();
        JSONArray prompts=input.optJSONArray("questions");
        List<JSONObject> result=new ArrayList<>();
        for(int i=0;i<prompts.length();i++){
            JSONObject prompt=prompts.optJSONObject(i);
            if(prompt==null||!(prompt.opt("question") instanceof String)
                ||prompt.has("header")&&!(prompt.opt("header") instanceof String)
                ||prompt.optJSONArray("options")==null)return List.of();
            var keys=prompt.keys();
            while(keys.hasNext())if(!List.of("header","question","options","multiple","custom").contains(keys.next()))return List.of();
            for(String key:List.of("multiple","custom"))
                if(prompt.has(key)&&!(prompt.opt(key) instanceof Boolean))return List.of();
            JSONArray options=prompt.optJSONArray("options");
            for(int j=0;j<options.length();j++){
                JSONObject option=options.optJSONObject(j);
                if(option==null||!(option.opt("label") instanceof String)
                    ||option.has("description")&&!(option.opt("description") instanceof String))return List.of();
                keys=option.keys();
                while(keys.hasNext())if(!List.of("label","description").contains(keys.next()))return List.of();
            }
            result.add(prompt);
        }
        return result;
    }

    static List<List<String>> presentationAnswers(JSONObject part,int count){
        JSONObject metadata=child(child(part,"state"),"metadata");
        JSONArray answers=metadata==null?null:metadata.optJSONArray("answers");
        if(answers==null||answers.length()!=count)return null;
        List<List<String>> result=new ArrayList<>();
        for(int i=0;i<count;i++){
            JSONArray answer=answers.optJSONArray(i);
            if(answer==null)return null;
            List<String> values=new ArrayList<>();
            for(int j=0;j<answer.length();j++){
                if(!(answer.opt(j) instanceof String value))return null;
                values.add(value);
            }
            result.add(values);
        }
        return result;
    }
    boolean matchesPart(JSONObject part){
        if(!"question".equals(part.optString("name",part.optString("tool"))))return false;
        return identifiesPart(part)||matchesPrompts(part);
    }
    private boolean identifiesPart(JSONObject part){
        JSONObject source=child(payload,"source"),state=child(part,"state"),input=child(state,"input");
        if(input==null)input=child(part,"input");
        String call=field(child(child(payload,"metadata"),"tool"),"id"), formId=field(child(row,"external"),"external_id");
        String sourceCall="tool".equals(field(source,"type"))?field(source,"id"):"";
        String id=field(part,"id"),callId=field(part,"callID");
        return !call.isEmpty()&&(call.equals(id)||call.equals(callId))
            ||!sourceCall.isEmpty()&&(sourceCall.equals(id)||sourceCall.equals(callId))
            ||!formId.isEmpty()&&(formId.equals(id)||formId.equals(callId)||formId.equals(field(input,"id"))
                ||formId.equals(field(child(state,"metadata"),"formID")));
    }
    private boolean matchesPrompts(JSONObject part){
        List<JSONObject> prompts=prompts(part);
        if(prompts.isEmpty()||prompts.size()!=fields.size())return false;
        for(int i=0;i<prompts.size();i++){
            String body=field(fields.get(i),"description");
            if(body.isBlank()||!body.equals(field(prompts.get(i),"question")))return false;
        }
        return true;
    }

    record Placement(int index, boolean before) {}

    Placement placement(List<ConversationHistory.Message> rows){
        Placement nativePosition=nativePlacement(rows);
        if(!IntentFlow.factoryHandoff(row))return nativePosition;
        // Continuation archives also own old messages. The receipt belongs to
        // the original turn, not after newer prompts in that same archive.
        if(nativePosition.index()>=0){
            int last=nativePosition.index();
            String owner=rows.get(last).source();
            for(int i=last+1;i<rows.size();i++){
                var message=rows.get(i);
                if(!owner.equals(message.source())||"user".equals(field(message.value(),"type"))
                    ||"factory_publication".equals(field(message.value(),"type")))break;
                last=i;
            }
            return new Placement(last,false);
        }
        String owner=command();
        int last=-1;
        for(int i=0;i<rows.size();i++)if(owner.equals(rows.get(i).source()))last=i;
        return new Placement(last,false);
    }
    private Placement nativePlacement(List<ConversationHistory.Message> rows){
        JSONObject tool=child(child(payload,"metadata"),"tool"), source=child(payload,"source");
        String messageId=field(tool,"messageID");
        String sourceId="tool".equals(field(source,"type"))?field(source,"messageID"):"";
        int sourceMessage=-1,fallback=-1,matched=-1,header=-1,provider=-1;
        int matches=0,headers=0,providers=0;
        for(int i=0;i<rows.size();i++){
            var row=rows.get(i);JSONObject message=row.value();
            String id=message.optString("id");
            if(!id.isEmpty()&&(id.equals(messageId)||id.equals(sourceId)))sourceMessage=i;
            boolean sameCommand=command().equals(row.source());
            if(sameCommand)fallback=i;
            JSONArray parts=message.optJSONArray("content");if(parts==null)parts=message.optJSONArray("parts");
            for(JSONObject part:records(parts)){
                if(identifiesPart(part))return new Placement(i,beforeSource());
                String name=part.optString("name",part.optString("tool"));
                if(beforeSource()){
                    if(sameCommand&&"websearch".equals(name)){provider=i;providers++;}
                }else if(matchesPrompts(part)){
                    matched=i;matches++;
                }else if("question".equals(name)&&prompts(part).stream().anyMatch(prompt->{
                    String title=field(prompt,"header");
                    return !title.isBlank()&&(title.equals(field(payload,"title"))||fields.stream().anyMatch(f->title.equals(field(f,"title"))));
                })){
                    header=i;headers++;
                }
            }
        }
        if(sourceMessage>=0)return new Placement(sourceMessage,beforeSource());
        if(beforeSource()&&providers==1)return new Placement(provider,true);
        if(matches==1)return new Placement(matched,false);
        if(matches==0&&headers==1)return new Placement(header,false);
        if(!IntentFlow.factoryHandoff(row)&&!row.isNull("observed_unix_ms")){
            long observed=row.optLong("observed_unix_ms");
            for(int i=0;i<rows.size();i++){
                JSONObject time=child(rows.get(i).value(),"time");
                if(time!=null&&time.optLong("created")>observed)return new Placement(i,true);
            }
        }
        return new Placement(beforeSource()?-1:fallback,false);
    }

    static final class Reply {
        final OpenCodeQuestion question;
        final List<Choice> choices=new ArrayList<>();
        final List<JSONObject> images=new ArrayList<>();
        int index;
        Reply(OpenCodeQuestion question,JSONObject draft){
            this.question=question;
            JSONObject storedFields=child(draft,"fields");
            if(storedFields!=null&&draft.optInt("version")==1)images.addAll(records(draft.optJSONArray("images")));
            else storedFields=draft;
            JSONObject saved=question.row().optJSONObject("answer");
            for(JSONObject field:question.fields){
                String key=field.optString("key");
                Object value=saved!=null&&saved.has(key)?saved.opt(key):field.opt("default");
                choices.add(new Choice(field,value,child(storedFields,key)));
            }
        }
        boolean multi(){return choices.size()>1;}
        boolean review(){return index==choices.size();}
        Choice active(){return review()?null:choices.get(index);}
        boolean ready(){return choices.stream().allMatch(c->c.valid()||multi()&&!c.required()&&!c.started());}
        JSONObject answer()throws JSONException{
            JSONObject answer=new JSONObject();
            for(Choice choice:choices)if(choice.valid())answer.put(choice.key(),choice.value());
            return answer;
        }
        JSONObject draft()throws JSONException{
            JSONObject draft=new JSONObject();
            for(Choice c:choices)draft.put(c.key(),new JSONObject().put("selected",new JSONArray(c.selected))
                .put("own",c.own).put("text",c.text));
            // Store attachments outside the field namespace.
            return new JSONObject().put("version",1).put("fields",draft).put("images",new JSONArray(images));
        }
    }

    static final class Choice {
        final JSONObject schema;
        final List<JSONObject> options;
        final java.util.LinkedHashSet<String> selected=new java.util.LinkedHashSet<>();
        boolean own;
        String text="";
        Choice(JSONObject schema,Object value,JSONObject draft){
            this.schema=schema;options=records(schema.optJSONArray("options"));
            if(draft!=null){
                JSONArray values=draft.optJSONArray("selected");
                if(values!=null)for(int i=0;i<values.length();i++)selected.add(values.optString(i));
                own=draft.optBoolean("own");text=draft.optString("text");
            }else if(value instanceof String s){
                if(options.isEmpty()||schema.optBoolean("custom")&&!offered(s)){own=!options.isEmpty();text=s;}
                else selected.add(s);
            }else if(value instanceof JSONArray values){
                for(int i=0;i<values.length();i++){
                    String s=values.optString(i);
                    if(offered(s))selected.add(s);
                    else if(schema.optBoolean("custom")){own=true;text=s;}
                }
            }
        }
        String key(){return schema.optString("key");}
        String title(){return schema.optString("title",key());}
        boolean required(){return schema.optBoolean("required");}
        boolean editable(){return own||!multiple(schema)&&options.isEmpty();}
        boolean started(){return own||!selected.isEmpty()||!text.isBlank()&&options.isEmpty();}
        boolean offered(String s){return options.stream().anyMatch(o->s.equals(o.optString("value")));}
        void select(String s){
            if(multiple(schema)){if(!selected.remove(s))selected.add(s);}
            else{selected.clear();selected.add(s);own=false;}
        }
        Object value(){
            if(!multiple(schema))return editable()?text:selected.stream().findFirst().orElse("");
            var values=new java.util.LinkedHashSet<>(selected);
            if(own&&!text.isBlank())values.add(text);
            return new JSONArray(values);
        }
        boolean valid(){
            if(value() instanceof JSONArray values){
                return values.length()>0&&values.length()>=schema.optLong("minItems",0)
                    &&values.length()<=schema.optLong("maxItems",Long.MAX_VALUE);
            }
            String s=(String)value();int length=s.codePointCount(0,s.length());
            return !s.isBlank()&&length>=schema.optLong("minLength",0)&&length<=schema.optLong("maxLength",Long.MAX_VALUE);
        }
        String preview(){
            Object value=value();
            if(value instanceof String s)return editable()?s:optionLabel(schema,s);
            JSONArray values=(JSONArray)value;List<String> labels=new ArrayList<>();
            for(int i=0;i<values.length();i++)labels.add(optionLabel(schema,values.optString(i)));
            return String.join(", ",labels);
        }
        String editorText(){return editable()?text:preview();}
    }
}
