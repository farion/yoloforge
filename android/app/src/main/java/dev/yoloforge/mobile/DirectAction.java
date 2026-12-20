package dev.yoloforge.mobile;

import java.util.regex.Pattern;
import org.json.JSONObject;

/** Terminal Markdown actions offered by the manual Direct system prompt. */
record DirectAction(Kind kind, String source, String brief) {
    enum Kind { FOLLOW_UP, RELEASE }

    boolean consumeOnOpen(){return kind==Kind.RELEASE;}

    /** Called only after successful delivery, never when opening the composer. */
    static String confirmedFollowUp(JSONObject pending){
        String path=pending.optString("path");
        return path.startsWith("/v1/directs/")&&path.contains("/finish/intent/")
            ?pending.optString("direct_action"):"";
    }

    static final Pattern FENCE=Pattern.compile("^ {0,3}(`{3,}|~{3,})([^\\r\\n]*)$");

    static DirectAction fromMessage(JSONObject message){
        JSONObject time=message.optJSONObject("time");
        if(!"assistant".equals(message.optString("type",message.optString("role")))||!message.isNull("error")
            ||!("stop".equals(message.optString("finish"))||message.isNull("finish")&&time!=null&&time.opt("completed") instanceof Number))return null;
        String last=IntentFlow.field(message,"text"),content=IntentFlow.field(message,"content");
        if(message.opt("content") instanceof String&&!content.isBlank())last=content;
        var parts=OpenCodeTranscript.nativeParts(message);
        if(parts!=null)for(int i=0;i<parts.length();i++){
            JSONObject part=parts.optJSONObject(i);
            String text=IntentFlow.field(part,"text");
            if("text".equals(IntentFlow.field(part,"type"))&&!text.isBlank()&&!text.equals(IntentFlow.field(message,"text")))last=text;
        }
        return parse(last);
    }

    static DirectAction parse(String source){
        String text=source.stripTrailing();
        int end=text.lastIndexOf('\n');
        if(end<0)return null;
        String actionLine=text.substring(end+1);
        int labelEnd=actionLine.indexOf("](");
        if(!actionLine.startsWith("[")||labelEnd<1||!actionLine.endsWith(")"))return null;
        String label=actionLine.substring(1,labelEnd).strip();
        String destination=actionLine.substring(labelEnd+2,actionLine.length()-1);
        Kind kind=switch(label){
            case "Folge-Intent erstellen" -> destination.equals("yoloforge://direct/follow-up")?Kind.FOLLOW_UP:null;
            case "Release anlegen" -> destination.equals("yoloforge://direct/release")?Kind.RELEASE:null;
            default -> null;
        };
        if(kind==null)return null;
        int blank=text.lastIndexOf('\n',end-1);
        if(blank<0||!text.substring(blank+1,end).isBlank())return null;
        String brief=text.substring(0,blank).stripTrailing();
        if(brief.isBlank())return null;
        String fence=null;
        for(String line:brief.split("\\r\\n|\\n|\\r")){
            var match=FENCE.matcher(line);
            if(!match.matches())continue;
            if(fence==null)fence=match.group(1);
            else if(match.group(1).startsWith(fence)&&match.group(2).isBlank())fence=null;
        }
        return fence==null?new DirectAction(kind,source,brief):null;
    }

    static String visible(String text,DirectAction action){
        // Rendering must not turn an unavailable action back into a URL.
        DirectAction parsed=parse(text);
        return parsed==null?text:parsed.brief;
    }

    static int latestMessage(java.util.List<JSONObject> messages){
        for(int i=messages.size()-1;i>=0;i--){
            JSONObject message=messages.get(i);
            String role=message.optString("type",message.optString("role"));
            if("user".equals(role)||"assistant".equals(role))return fromMessage(message)==null?-1:i;
        }
        return -1;
    }
}
