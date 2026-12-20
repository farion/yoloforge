package dev.yoloforge.mobile;

import android.app.AlertDialog;
import android.content.Context;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.Typeface;
import android.text.Html;
import android.text.SpannableString;
import android.text.TextUtils;
import android.text.method.LinkMovementMethod;
import android.text.style.ClickableSpan;
import android.text.style.ForegroundColorSpan;
import android.text.style.URLSpan;
import android.util.JsonReader;
import android.util.JsonToken;
import android.view.View;
import android.view.ViewParent;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import androidx.core.view.OneShotPreDrawListener;
import java.io.IOException;
import java.io.StringReader;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.regex.Pattern;
import org.json.JSONArray;
import org.json.JSONObject;
import static dev.yoloforge.mobile.FactoryStyle.*;

/** Native, read-only rendering. Archive content never loads URLs automatically. */
final class OpenCodeTranscript {
    private static final int CLI_FONT_SIZE=14;
    private static final int LOG_INSET_DP=14;
    private static final Pattern CODE_TOKEN=Pattern.compile(
        "\"(?:\\\\.|[^\"\\\\])*\"|'(?:\\\\.|[^'\\\\])*'|//[^\\n]*|\\b(?:fn|let|mut|pub|struct|impl|class|new|return|const|function|if|else|import|def|true|false|null|self|this)\\b|\\b\\d+(?:\\.\\d+)?\\b");
    private static final Pattern SCRIPT_TOKEN=Pattern.compile(
        "\"(?:\\\\.|[^\"\\\\])*\"|'(?:\\\\.|[^'\\\\])*'|#[^\\n]*|\\b(?:and|as|assert|case|class|def|do|done|elif|else|except|export|fi|for|from|if|import|in|lambda|local|not|None|False|True|return|then|try|while|with|yield)\\b|\\b\\d+(?:\\.\\d+)?\\b");
    private static final Pattern JSON_TOKEN=Pattern.compile(
        "\"(?:\\\\.|[^\"\\\\])*\"|true|false|null|-?\\d+(?:\\.\\d+)?(?:[eE][+-]?\\d+)?");
    private static final Pattern FENCE=DirectAction.FENCE;
    private static final Pattern HEADING=Pattern.compile("^ {0,3}#{1,6}[ \t]+(.+?)(?:[ \t]+#+)?[ \t]*$");
    private static final Pattern BULLET=Pattern.compile("^( {0,3})[-*+][ \t]+(?=\\S)");
    private static final Pattern ORDERED=Pattern.compile("^ {0,3}[0-9]{1,9}[.)][ \t]+\\S");
    private static final Pattern INLINE=Pattern.compile("(\\\\[`*_\\[])|`([^`]+)`|(!?)\\[([^\\[\\]]+)\\]\\((?:<([^<>]+)>|([^\\s<>()]+))\\)|\\*\\*([^*]+)\\*\\*|(?<!\\w)__([^_]+)__(?!\\w)|(?<!\\*)\\*([^*\\s](?:[^*]*?[^*\\s])?)\\*(?!\\*)|(?<!\\w)_([^_\\s](?:[^_]*?[^_\\s])?)_(?!\\w)");
    private static final Pattern HUNK=Pattern.compile("^@@ -(\\d+)(?:,\\d+)? \\+(\\d+)(?:,\\d+)? @@.*$");
    private static final Pattern FILE_READ=Pattern.compile("Read file .+, (?:0 lines|lines [0-9]+-[0-9]+)");
    private static final int FAILURE_BACKGROUND=0xff1d181d;
    private final LinearLayout rows;
    private final Context context;
    private final JSONObject spec;
    private final java.util.Set<String> expanded;
    private final java.util.function.Consumer<JSONObject> preview;
    private final boolean projectedScripts;
    private final java.util.function.BiConsumer<ToolKey,Activity> toolDialog;
    private final java.util.function.Consumer<String> fileDialog;
    private String messageKey="";
    private int blockOrdinal;
    private TextView answerFooter;
    private TextView turnFooter;
    private boolean thinking;
    private boolean executionEnded;
    private ActivityTurn activityTurn=new ActivityTurn();
    static final class ActivityTurn {
        private boolean ended;
        private final List<Runnable> listeners=new ArrayList<>();
        boolean running(boolean toolRunning){return !ended&&toolRunning;}
        void onComplete(Runnable listener){
            if(ended)listener.run();else listeners.add(listener);
        }
        void complete(){
            ended=true;
            for(Runnable listener:listeners)listener.run();
            listeners.clear();
        }
    }

    static boolean executionFinished(JSONObject command){
        if(command==null)return false;
        if(List.of("succeeded","failed").contains(command.optString("state")))return true;
        JSONObject progress=command.optJSONObject("agent_progress");
        return progress!=null&&List.of("succeeded","failed","interrupted").contains(progress.optString("phase"));
    }

    OpenCodeTranscript execution(JSONObject command){
        executionEnded=executionFinished(command);
        if(executionEnded)activityTurn.complete();
        return this;
    }

    private ActivityTurn nextActivityTurn(){
        ActivityTurn turn=new ActivityTurn();
        if(executionEnded)turn.complete();
        return turn;
    }
    record Activity(String kind,JSONObject value,String command,String output,String key,ToolKey toolKey,ActivityTurn turn){
        Activity(String kind,JSONObject value,String command,String output,String key,ToolKey toolKey){
            this(kind,value,command,output,key,toolKey,null);
        }
        boolean running(){
            boolean active=(output==null||"shell".equals(value.optString("type",value.optString("role"))))
                &&ProjectAutomation.toolRunning(value);
            return turn==null?active:turn.running(active);
        }
    }
    private void addActivity(Activity activity){
        activities.add(new Activity(activity.kind(),activity.value(),activity.command(),activity.output(),
            activity.key(),activity.toolKey(),activityTurn));
    }
    record ToolKey(String message,int index,String id){
        Activity resolve(JSONObject value){
            if(index<0)return commandActivity(value,message);
            JSONArray parts=nativeParts(value);
            if(parts==null)return null;
            JSONObject part=parts.optJSONObject(index);
            if(isTool(part)&&(id.isEmpty()||id.equals(callId(part))))return toolActivity(part,message,index);
            if(!id.isEmpty())for(int i=0;i<parts.length();i++){
                part=parts.optJSONObject(i);
                if(isTool(part)&&id.equals(callId(part)))return toolActivity(part,message,i);
            }
            return null;
        }
    }
    private final List<Activity> activities=new ArrayList<>();
    private Runnable bluePromptRendered;

    void onBluePromptRendered(Runnable callback){bluePromptRendered=callback;}
    private static final Pattern SHELL_RESULT=Pattern.compile("(?s)^<background-result\\s+([^>]*?\\bkind=(?:\"shell\"|'shell'))\\s+[^>]*?\\bcommand=([\"'])(.*?)\\2>\\s*(.*?)\\s*</background-result>$");

    OpenCodeTranscript(LinearLayout rows){this(rows,null);}
    OpenCodeTranscript(LinearLayout rows,JSONObject spec){this(rows,spec,new java.util.HashSet<>());}
    OpenCodeTranscript(LinearLayout rows,JSONObject spec,java.util.Set<String> expanded){
        this(rows,spec,expanded,null);
    }
    OpenCodeTranscript(LinearLayout rows,JSONObject spec,java.util.Set<String> expanded,java.util.function.Consumer<JSONObject> preview){
        this(rows,spec,expanded,preview,false);
    }
    OpenCodeTranscript(LinearLayout rows,JSONObject spec,java.util.Set<String> expanded,java.util.function.Consumer<JSONObject> preview,boolean projectedScripts){
        this(rows,spec,expanded,preview,projectedScripts,null);
    }
    OpenCodeTranscript(LinearLayout rows,JSONObject spec,java.util.Set<String> expanded,java.util.function.Consumer<JSONObject> preview,boolean projectedScripts,
                       java.util.function.BiConsumer<ToolKey,Activity> toolDialog){
        this(rows,spec,expanded,preview,projectedScripts,toolDialog,null);
    }
    OpenCodeTranscript(LinearLayout rows,JSONObject spec,java.util.Set<String> expanded,java.util.function.Consumer<JSONObject> preview,boolean projectedScripts,
                       java.util.function.BiConsumer<ToolKey,Activity> toolDialog,java.util.function.Consumer<String> fileDialog){
        this.rows=rows;context=rows.getContext();this.spec=spec;this.expanded=expanded;this.preview=preview;this.projectedScripts=projectedScripts;
        this.toolDialog=toolDialog;
        this.fileDialog=fileDialog;
    }

    private static Activity commandActivity(JSONObject message,String key){
        String role=message.optString("type",message.optString("role"));
        ToolKey selection=new ToolKey(key,-1,"");
        if("shell".equals(role)){
            Object output=message.opt("output");
            return new Activity("command",message,string(message,"command"),output instanceof JSONObject object?string(object,"output"):string(message,"output"),key,selection);
        }
        if("synthetic".equals(role)){
            var match=SHELL_RESULT.matcher(string(message,"text").trim());
            if(match.matches())return new Activity("command",message,match.group(3),match.group(4),key,selection);
        }
        return null;
    }

    private static boolean isTool(JSONObject part){
        return part!=null&&switch(part.optString("type")){
            case "tool","tool-call","tool_call","tool-result","tool_result" -> true;
            default -> false;
        };
    }

    private static String callId(JSONObject part){
        for(String key:new String[]{"callId","callID","id"}){
            String id=string(part,key);if(!id.isEmpty())return id;
        }
        return "";
    }

    private static Activity toolActivity(JSONObject part,String key,int index){
        return new Activity(shellTool(toolName(part))?"command":"tool",part,"",null,key+"/"+index,new ToolKey(key,index,callId(part)));
    }
    static JSONArray nativeParts(JSONObject message){
        JSONArray content=message.optJSONArray("content");
        return content==null?message.optJSONArray("parts"):content;
    }

    void append(JSONObject message){
        append(message,message.optString("id"));
    }

    void append(JSONObject message,String key){
        append(message,key,List.of());
    }

    void append(JSONObject message,String key,List<OpenCodeQuestion> forms){
        append(message,key,forms,null);
    }

    void append(JSONObject message,String key,List<OpenCodeQuestion> forms,TranscriptPrompt.Metadata prompt){
        append(message,key,forms,prompt,null,null);
    }

    void append(JSONObject message,String key,List<OpenCodeQuestion> forms,TranscriptPrompt.Metadata prompt,
                DirectAction action,Runnable openAction){
        String role=message.optString("type",message.optString("role"));
        if("user".equals(role)){
            flushTools();
            turnFooter=null;
            activityTurn.complete();
            activityTurn=nextActivityTurn();
        }
        boolean completed=activityTurnComplete(message);
        if(completed)activityTurn.complete();
        appendMessage(message,key,forms,prompt,action);
        if(completed){
            flushTools();
            activityTurn=nextActivityTurn();
        }
        bluePromptRendered=null;
        if(action!=null){
            flushTools();
            String title=action.kind()==DirectAction.Kind.FOLLOW_UP?"Folge-Intent erstellen …":"Release anlegen";
            if(openAction==null)addLogBlock(mono(context.getString(R.string.direct_action_executed,title),MUTED));
            else {
                TextView link=actionLink(title,()->{});
                link.setOnClickListener(v->{
                    if(action.consumeOnOpen()){
                        link.setOnClickListener(null);
                        link.setClickable(false);
                        link.setFocusable(false);
                        link.setText(context.getString(R.string.direct_action_executed,title));
                        link.setTextColor(MUTED);
                        link.setPaintFlags(link.getPaintFlags()&~Paint.UNDERLINE_TEXT_FLAG);
                    }
                    openAction.run();
                });
                addLogBlock(link);
            }
        }
        if(preview==null)return;
        try{
            for(JSONObject file:ArchiveContent.files(message)){
                if(!"captured".equals(file.optString("status"))||!MainActivity.previewableImage(file))continue;
                flushTools();
                var image=ImageAttachments.thumbnail(context,file,()->ArchiveContent.bytes(file),()->preview.accept(file));
                int size=dp(80);
                LinearLayout strip=new LinearLayout(context);
                strip.addView(image,new LinearLayout.LayoutParams(size,size));
                addBlock(strip,LOG_INSET_DP);
            }
        }catch(Exception ignored){
            // A malformed attachment does not hide the rest of the message.
        }
    }

    private void appendMessage(JSONObject message,String key,List<OpenCodeQuestion> forms,TranscriptPrompt.Metadata prompt,DirectAction action){
        thinking=false;
        messageKey=key;blockOrdinal=0;
        String role=message.optString("type",message.optString("role",message.optString("kind")));
        String text=string(message,"text");
        if("idle".equals(role)){
            flushTools();
            if(turnOutcome(message)!=null){
                TextView target=turnFooter;
                if(target==null){target=mono("",MUTED);addLogBlock(target);}
                turnIcon(target,message);
                if(!message.isNull("error"))failure(message.opt("error"),R.string.open_code_turn_failed);
            }else addLogBlock(mono(message.toString(),MUTED));
            turnFooter=null;
            return;
        }
        // The bounded excerpt has only kind/text, not the native status fields.
        if("compaction".equals(role)&&(!message.isNull("type")||!message.isNull("role"))){
            compaction(message);
            return;
        }
        if("factory_publication".equals(role)){
            String outcome=string(message.optJSONObject("publication"),"outcome");
            String status=switch(outcome){
                case "local", "managed" -> "Änderungen übernommen";
                case "blocked" -> "Übernahme blockiert";
                case "not_published" -> "Änderungen nicht übernommen";
                default -> "";
            };
            if(!status.isEmpty()){
                flushTools();
                if(answerFooter!=null&&!"blocked".equals(outcome))answerFooter.append(" · "+status);
                else addLogBlock(mono(status,"blocked".equals(outcome)?AMBER:MUTED));
            }
            return;
        }
        JSONArray parts=nativeParts(message);
        Activity command=commandActivity(message,key);
        if(command!=null){addActivity(command);return;}
        JSONObject metadata=message.optJSONObject("metadata");
        if("system".equals(role)||"skill".equals(role)||"synthetic".equals(role)&&
            (text.startsWith("Instructions from: ")||metadata!=null&&metadata.optJSONObject("instruction")!=null)){
            addActivity(new Activity("instruction",message,"",text,key,null));return;
        }
        if("user".equals(role)){
            flushTools();
            StringBuilder body=new StringBuilder(),instructions=new StringBuilder();
            appendPromptText(body,instructions,text,prompt);
            if(parts!=null)for(int i=0;i<parts.length();i++){
                JSONObject part=parts.optJSONObject(i);
                if(part!=null&&"text".equals(part.optString("type"))){
                    if(!text.equals(string(part,"text")))appendPromptText(body,instructions,string(part,"text"),prompt);
                }else if(parts.opt(i)!=null)appendLine(body,String.valueOf(parts.opt(i)));
            }
            String content=string(message,"content");
            if(!content.equals(text))appendPromptText(body,instructions,content,prompt);
            StringBuilder last=instructions.length()>0?instructions:body;
            if(message.optBoolean("truncated")&&!last.toString().endsWith("…"))last.append('…');
            if(prompt==null&&body.length()>0)userPrompt(body.toString());
            else user(body.toString(),instructions.toString(),prompt!=null&&prompt.factoryOrder());
            return;
        }
        String emptyModel=emptyAssistantModel(message);
        if(emptyModel!=null){
            flushTools();
            addLogBlock(mono(context.getString(R.string.open_code_empty_assistant,emptyModel),MUTED));
            return;
        }
        if(message.optBoolean("truncated")&&!text.endsWith("…"))text+="…";
        String finish=string(message,"finish");
        boolean decisionReply="assistant".equals(role)&&message.isNull("error")
            &&(finish.isEmpty()||"stop".equals(finish))&&spec!=null;
        boolean orchestratorReply=decisionReply&&!spec.optBoolean("manual_turn")
            &&IntentFlow.orchestratorRole(string(spec,"role"));
        String content=string(message,"content");
        var review=decisionReply&&"reviewer".equals(string(spec,"role"))&&!message.optBoolean("truncated")
            ? reviewerDecision(text,content,parts) : null;
        boolean answered=!text.trim().isEmpty();
        if(answered)renderReply(DirectAction.visible(text,action),orchestratorReply,review,false);
        if(!content.trim().isEmpty()&&!content.equals(text)){
            renderReply(DirectAction.visible(content,action),orchestratorReply,review,answered);answered=true;
        }
        boolean onlyEmptyText=true;
        if(parts!=null)for(int i=0;i<parts.length();i++){
            JSONObject part=parts.optJSONObject(i);
            if(emptyTextPart(part))continue;
            onlyEmptyText=false;
            if(part==null){flushTools();addLogBlock(mono(String.valueOf(parts.opt(i)),MUTED));continue;}
            switch(part.optString("type")){
                case "tool","tool-call","tool_call","tool-result","tool_result" -> {
                    thinking=false;
                    if(projectedScripts&&!ProjectAutomation.scriptCommand(part).isEmpty()){flushTools();continue;}
                    addActivity(toolActivity(part,key,i));
                    String question=OpenCodeQuestion.archivedText(part);
                    if(!question.isEmpty()&&OpenCodeQuestion.presentationPrompts(part).isEmpty()
                        &&forms.stream().noneMatch(form->form.matchesPart(part))){flushTools();markdown(question);}
                }
                case "text" -> {
                    String body=string(part,"text");
                    if(!body.trim().isEmpty()&&!body.equals(text)){
                        renderReply(DirectAction.visible(body,action),orchestratorReply,review,answered);answered=true;
                    }
                    else if(body.isEmpty()){flushTools();addLogBlock(mono(part.toString(),MUTED));}
                }
                case "reasoning" -> {
                    if("".equals(part.opt("text"))&&!string(part.optJSONObject("native"),"reasoningEncryptedContent").isEmpty()){
                        // Only the final pending indicator is rendered; it never splits tool groups.
                        JSONObject time=message.optJSONObject("time");
                        thinking="assistant".equals(role)&&message.isNull("finish")
                            &&(time==null||time.isNull("completed"))&&message.isNull("error");
                    }else{flushTools();addLogBlock(mono(part.toString(),MUTED));}
                }
                default -> {flushTools();addLogBlock(mono(part.toString(),MUTED));}
            }
        }
        JSONObject marker=message.optJSONObject("_factory_turn_marker");
        Object turnError=marker==null||marker.isNull("error")?null:marker.opt("error");
        Object error=message.isNull("error")?null:message.opt("error");
        if("idle".equals(role)&&error!=null){turnError=error;error=null;}
        boolean literalFallback=!answered&&onlyEmptyText&&error==null&&turnError==null;
        boolean retryShown="assistant".equals(role)&&showRetry(message);
        if(literalFallback&&!retryShown){
            flushTools();addLogBlock(mono(message.toString(),MUTED));
        }else if(!retryShown&&"assistant".equals(role)&&!message.isNull("retry")){
            flushTools();addLogBlock(mono(String.valueOf(message.opt("retry")),MUTED));
        }
        if(answered&&"assistant".equals(role)&&message.isNull("error")){
            String footer=footer(message);
            if(!footer.isEmpty()){
                thinking=false;flushTools();answerFooter=line(rows,footer,MUTED);
                insetLog(answerFooter);answerFooter.setTag(blockKey());
                turnFooter=answerFooter;
                if(turnOutcome(marker)!=null){turnIcon(answerFooter,marker);turnFooter=null;}
            }
        }
        if(turnError!=null&&(error==null||!turnError.toString().equals(error.toString())))
            failure(turnError,R.string.open_code_turn_failed);
        if(error!=null)failure(error,R.string.open_code_model_request_failed);
    }

    static boolean activityTurnComplete(JSONObject message){
        if(message==null)return false;
        String role=message.optString("type",message.optString("role"));
        if("idle".equals(role))return switch(message.optString("outcome")){
            case "succeeded","failed","interrupted" -> true;
            default -> false;
        };
        if(!"assistant".equals(role))return false;
        if(activityTurnComplete(message.optJSONObject("_factory_turn_marker")))return true;
        // Older captures omit finish on final replies; use the existing footer
        // contract, but never confuse a completed tool-call step with a turn.
        boolean text=!string(message,"text").isBlank()||!string(message,"content").isBlank();
        JSONArray parts=nativeParts(message);
        if(parts!=null)for(int i=0;i<parts.length();i++){
            JSONObject part=parts.optJSONObject(i);
            if(part!=null&&"text".equals(part.optString("type"))&&!string(part,"text").isBlank())text=true;
        }
        if(text&&message.isNull("error")&&!"error".equals(message.optString("finish"))&&!footer(message).isEmpty())return true;
        JSONObject time=message.optJSONObject("time");
        return time!=null&&time.opt("completed") instanceof Number&&switch(message.optString("finish")){
            case "stop","length","content-filter","error" -> true;
            default -> false;
        };
    }

    private static boolean emptyTextPart(JSONObject part){
        return part!=null&&part.length()==2&&"text".equals(part.opt("type"))&&"".equals(part.opt("text"));
    }

    // Keep this lossless recognition contract in sync with desktop native_blocks::turn_outcome.
    // Unknown extensions must use the JSON fallback, not disappear behind an icon.
    static String turnOutcome(JSONObject value){
        if(value==null||!"idle".equals(value.opt("type"))||!(value.opt("id") instanceof String)
            ||!knownFields(value,Object.class,"id","type","time","outcome","error","metadata")
            ||!knownFields(value.optJSONObject("time"),Number.class,"created")
            ||!(value.optJSONObject("time").opt("created") instanceof Number)
            ||!value.isNull("metadata")&&(value.optJSONObject("metadata")==null
                ||value.optJSONObject("metadata").length()!=0))return null;
        return switch(value.optString("outcome")){
            case "succeeded","failed","interrupted" -> value.optString("outcome");
            default -> null;
        };
    }

    private void turnIcon(TextView target,JSONObject marker){
        String outcome=turnOutcome(marker);
        if(outcome==null)return;
        int icon=switch(outcome){
            case "succeeded" -> R.drawable.ic_check_circle;
            case "failed" -> R.drawable.ic_warning_circle;
            default -> R.drawable.ic_pause_circle;
        };
        int label=switch(outcome){
            case "succeeded" -> R.string.open_code_turn_completed;
            case "failed" -> R.string.open_code_turn_failed;
            default -> R.string.open_code_turn_interrupted;
        };
        var drawable=context.getDrawable(icon).mutate();
        drawable.setTint("failed".equals(outcome)?RED:"interrupted".equals(outcome)?AMBER:MUTED);
        drawable.setBounds(0,0,dp(16),dp(16));
        String text=target.getText().toString();
        var status=new SpannableString(text.isEmpty()?"\uFFFC":"  \uFFFC");
        status.setSpan(new android.text.style.ImageSpan(drawable,android.text.style.ImageSpan.ALIGN_BASELINE),
            status.length()-1,status.length(),android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        target.append(status);
        target.setTooltipText(context.getString(label));
        target.setContentDescription((text.isEmpty()?"":text+" · ")+context.getString(label));
    }

    private static boolean knownFields(JSONObject object,Class<?> valueType,String... keys){
        if(object==null)return false;
        var known=List.of(keys);
        for(var it=object.keys();it.hasNext();){
            String key=it.next();
            if(!known.contains(key)||!valueType.isInstance(object.opt(key)))return false;
        }
        return true;
    }

    static String emptyAssistantModel(JSONObject message){
        // Match only the native metadata-only shape, never an excerpt or a
        // step with unknown fields, tool calls, errors, or actual output.
        JSONObject model=message.optJSONObject("model"),time=message.optJSONObject("time");
        JSONArray content=message.optJSONArray("content");
        if(!"assistant".equals(message.opt("type"))
            ||!knownFields(message,Object.class,"id","type","agent","model","content","time","snapshot")
            ||!(message.opt("id") instanceof String)||!(message.opt("agent") instanceof String)
            ||!knownFields(model,String.class,"id","providerID","variant")||!(model.opt("providerID") instanceof String)
            ||!knownFields(time,Number.class,"created","firstToken","streamed","completed")||!(time.opt("created") instanceof Number)
            ||message.has("snapshot")&&!knownFields(message.optJSONObject("snapshot"),String.class,"start","end")
            ||content==null)return null;
        for(int i=0;i<content.length();i++)if(!emptyTextPart(content.optJSONObject(i)))return null;
        String id=string(model,"id");
        return id.isEmpty()?null:id;
    }

    private boolean showRetry(JSONObject message){
        JSONObject retry=message.optJSONObject("retry");
        if(retry==null||!(retry.opt("attempt") instanceof Number attempt)
            ||!(retry.opt("at") instanceof Number at)||!Double.isFinite(at.doubleValue()))return false;
        long count=attempt.longValue();
        String detail=string(retry.optJSONObject("error"),"message");
        if(count<1||count>9_007_199_254_740_991L||attempt.doubleValue()!=count||detail.isBlank())return false;

        flushTools();
        LinearLayout block=new LinearLayout(context);block.setOrientation(LinearLayout.VERTICAL);
        block.setBackgroundColor(CELL);insetLog(block);
        line(block," ",TEXT);
        String heading=context.getString(R.string.open_code_retry_scheduled,count);
        line(block,heading,AMBER);
        line(block,detail,TEXT);
        diagnostics(block,"retry",heading,retry.optJSONObject("error"),at.longValue(),message);
        line(block," ",TEXT);
        addBlock(block);
        return true;
    }

    private void failure(Object error,int title){
        flushTools();
        JSONObject fields=error instanceof JSONObject object?object:null;
        // Same exact interruption contract as OpenCode's native UI and desktop.
        boolean interrupted="Step interrupted".equals(string(fields,"message"));
        String detail=string(fields,"message");
        if(detail.isBlank())detail=string(IntentFlow.child(fields,"data"),"message");
        if(error instanceof String text)detail=text;
        if(detail.isBlank())detail=context.getString(R.string.open_code_execution_failed);
        LinearLayout block=new LinearLayout(context);block.setOrientation(LinearLayout.VERTICAL);
        block.setBackgroundColor(interrupted?CELL:FAILURE_BACKGROUND);
        String heading=context.getString(interrupted?R.string.open_code_turn_interrupted:title);
        line(block,heading,interrupted?MUTED:RED);
        line(block,detail,TEXT);
        diagnostics(block,"error",heading,fields,null,error);
        addLogBlock(block);
    }

    private void diagnostics(LinearLayout block,String kind,String heading,JSONObject error,Long retryAt,Object payload){
        block.addView(collapsible(context.getString(R.string.open_code_details),true,blockKey()+"/"+kind,null,details->{
            if(retryAt!=null){
                var date=new java.text.SimpleDateFormat("dd.MM.yyyy HH:mm:ss",Locale.ROOT).format(new java.util.Date(retryAt));
                line(details,context.getString(R.string.open_code_retry_at,date),MUTED);
            }
            String type=string(error,"type");
            if(type.isEmpty())type=string(error,"name");
            if(!type.isEmpty())line(details,context.getString(R.string.open_code_error_type,type),MUTED);
            Object status=error==null?null:error.opt("status");
            JSONObject data=IntentFlow.child(error,"data");
            if(!(status instanceof Number)&&data!=null)status=data.opt("statusCode");
            if(status instanceof Number)line(details,context.getString(R.string.open_code_http_status,status.toString()),MUTED);
            details.addView(actionLink(context.getString(R.string.open_code_open_technical_details),
                ()->showDiagnostics(heading,payload)),new LinearLayout.LayoutParams(-2,-2));
        }));
    }

    private void showDiagnostics(String heading,Object payload){
        ScrollView scroll=new ScrollView(context);
        scroll.setBackgroundColor(Color.BLACK);
        LinearLayout content=new LinearLayout(context);content.setOrientation(LinearLayout.VERTICAL);
        content.setPadding(dp(24),dp(12),dp(24),dp(12));
        line(content,heading,TEXT);
        line(content,diagnosticFields(payload),TEXT);
        scroll.addView(content);
        new AlertDialog.Builder(context).setTitle(R.string.open_code_technical_details).setView(scroll)
            .setPositiveButton(R.string.open_code_close_technical_details,null).show();
    }

    private void compaction(JSONObject message){
        flushTools();
        Object summary=message.opt("summary");
        String status=string(message,"status");
        int label=switch(status){
            case "running" -> summary instanceof String?R.string.open_code_compacting:0;
            case "completed" -> summary instanceof String?R.string.open_code_compacted:0;
            case "failed" -> !message.isNull("error")?R.string.open_code_compaction_failed:0;
            default -> 0;
        };
        int reason=switch(string(message,"reason")){
            case "auto" -> R.string.open_code_compaction_auto;
            case "manual" -> R.string.open_code_compaction_manual;
            default -> 0;
        };
        if(label==0||reason==0){addBlock(mono(message.toString(),MUTED));return;}
        LinearLayout block=new LinearLayout(context);block.setOrientation(LinearLayout.VERTICAL);
        line(block,context.getString(label)+" · "+context.getString(reason),"failed".equals(status)?RED:MUTED);
        if(summary instanceof String body&&!body.trim().isEmpty())markdown(block,body);
        if(!message.isNull("error")){
            Object error=message.opt("error");
            String detail=error instanceof JSONObject object?string(object,"message"):string(message,"error");
            line(block,detail.trim().isEmpty()?String.valueOf(error):detail,TEXT);
        }
        addBlock(block);
    }

    void finish(){finish(true);}

    void finish(boolean showThinking){
        boolean showStatus=showThinking&&thinking;
        flushTools();
        if(showStatus){
            TextView status=mono(context.getString(R.string.open_code_thinking),MUTED);
            status.setTextIsSelectable(false);
            addLogBlock(status);
        }
        thinking=false;
    }

    static String plainAssistantText(JSONObject message){
        StringBuilder text=new StringBuilder(string(message,"text"));
        JSONArray parts=message.optJSONArray("content");
        if(parts==null)parts=message.optJSONArray("parts");
        for(JSONObject part:IntentFlow.records(parts)){
            if(!"text".equals(part.optString("type")))return "";
            if(text.length()>0)text.append('\n');
            text.append(string(part,"text"));
        }
        return text.toString().trim();
    }

    void factoryControl(String id,JSONObject row){
        factoryControl(id,row,null);
    }
    void factoryControl(String id,JSONObject row,JSONObject command){
        factoryControl(id,row,command,false);
    }
    void factoryControl(String id,JSONObject row,JSONObject command,boolean transferred){
        flushTools();
        messageKey="factory-control/"+id;blockOrdinal=0;
        LinearLayout block=new LinearLayout(context);
        block.setOrientation(LinearLayout.VERTICAL);
        markFactoryHandoff(block);
        TextView status=line(block,IntentFlow.factoryHandoffReceipt(context,row,command,transferred),PETROL);
        status.setTypeface(Typeface.MONOSPACE,Typeface.BOLD);
        int lineHeight=status.getLineHeight();
        block.setPaddingRelative(0,lineHeight,0,lineHeight);
        String note=string(row,"orchestration_note");
        boolean completed=transferred&&"succeeded".equals(string(command,"state"));
        if(!completed&&!note.isEmpty())line(block,note,MUTED);
        addLogBlock(block);
    }

    static String diagnosticFields(Object payload){
        var text=new StringBuilder();
        payloadFields(text,"OpenCode",payload,0,true);
        return text.toString();
    }

    private static void payloadFields(StringBuilder text,String label,Object value,int depth,boolean decodeBody){
        if(decodeBody&&("body".equals(label)||"responseBody".equals(label))&&value instanceof String body&&isJsonDocument(body)){
            try{value=new org.json.JSONTokener(body).nextValue();}catch(org.json.JSONException ignored){}
        }
        if(text.length()>0)text.append('\n');
        for(int i=0;i<depth;i++)text.append("  ");
        text.append(label).append(':');
        if(value instanceof JSONObject fields && fields.length()>0){
            var keys=new ArrayList<String>();
            fields.keys().forEachRemaining(keys::add);
            keys.sort(String::compareTo);
            for(String key:keys)payloadFields(text,key,fields.opt(key),depth+1,decodeBody);
        }else if(value instanceof JSONArray values && values.length()>0){
            for(int i=0;i<values.length();i++)payloadFields(text,Integer.toString(i+1),values.opt(i),depth+1,decodeBody);
        }else{
            text.append(' ').append(value instanceof JSONObject || value instanceof JSONArray ? "—" : String.valueOf(value));
        }
    }

    void question(String id,String text,String answer,String status){
        flushTools();
        // A question can move from the fallback position to its archived tool
        // call when an older page arrives. Its scroll anchor must move with it.
        messageKey="question/"+id;blockOrdinal=0;
        LinearLayout block=new LinearLayout(context);block.setOrientation(LinearLayout.VERTICAL);
        if("Beantwortet".equals(status)){
            TextView badge=pill(context,status,MUTED);
            LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(-2,-2);
            params.gravity=android.view.Gravity.END;params.bottomMargin=dp(4);block.addView(badge,params);
        }
        markdown(block,text);addBlock(block);
        if(!answer.isEmpty())user(answer);
        if(!status.isEmpty()&&!"Beantwortet".equals(status))line(rows,status,MUTED).setTag(blockKey());
    }

    private void userPrompt(String text){
        if(spec==null||!text.equals(string(spec,"prompt"))){user(text);return;}
        var parts=TranscriptPrompt.Metadata.from(spec).split(text);
        user(parts.user(),parts.factory());
    }
    private static void appendPromptText(StringBuilder body,StringBuilder instructions,String text,TranscriptPrompt.Metadata prompt){
        if(prompt==null||text.isEmpty()){appendLine(body,text);return;}
        var parts=prompt.split(text);
        appendLine(body,parts.user());appendLine(instructions,parts.factory());
    }
    private void user(String text){user(text,"");}
    private void user(String text,String instructions){
        user(text,instructions,false);
    }
    private void user(String text,String instructions,boolean factoryOrder){
        user(text,instructions,factoryOrder,factoryOrder?PETROL:BLUE);
    }
    void submittedPrompt(String text,int marker){user(text,"",false,marker);}
    void submittedPrompt(String text,int marker,java.util.function.Consumer<LinearLayout> attachments){
        user(text,"",false,marker,attachments);
    }
    private void user(String text,String instructions,boolean factoryOrder,int color){
        user(text,instructions,factoryOrder,color,null);
    }
    private void user(String text,String instructions,boolean factoryOrder,int color,java.util.function.Consumer<LinearLayout> attachments){
        Runnable rendered=bluePromptRendered;
        bluePromptRendered=null;
        if(text.isEmpty()&&instructions.isEmpty()&&attachments==null)return;
        LinearLayout block=new LinearLayout(context);block.setBackgroundColor(factoryOrder?FACTORY_BACKGROUND:CELL);
        block.setBaselineAligned(false);
        String key=blockKey();block.setTag(key);
        View marker=new View(context);marker.setBackgroundColor(color);
        block.addView(marker,new LinearLayout.LayoutParams(dp(6),-1));
        LinearLayout content=new LinearLayout(context);content.setOrientation(LinearLayout.VERTICAL);
        content.setPadding(dp(12),0,dp(12),0);
        block.addView(content,new LinearLayout.LayoutParams(0,-2,1));
        if(factoryOrder)line(content,context.getString(R.string.factory_order_prompt),PETROL);
        if(!instructions.isEmpty())content.addView(collapsible("Factory Prompt",true,key,null,
            details->code(details,instructions,MUTED,false)));
        if(!text.isEmpty()){
            if(isPromptMarkdown(text)){
                if(instructions.isEmpty())line(content," ",TEXT);
                markdown(content,text);
                if(attachments==null)line(content," ",TEXT);
            }else line(content,(instructions.isEmpty()?"\n":"")+text+(attachments==null?"\n":""),TEXT);
        }else if(attachments!=null)line(content," ",TEXT);
        if(attachments!=null){attachments.accept(content);line(content," ",TEXT);}
        addBlock(block);
        if(color==BLUE&&rendered!=null)rendered.run();
    }

    static boolean isPromptMarkdown(String text){
        if(text.length()>64*1024||text.getBytes(java.nio.charset.StandardCharsets.UTF_8).length>64*1024)return false;
        String[] lines=text.split("\\r\\n|\\n|\\r",-1);
        for(int i=0;i<lines.length;i++){
            String line=lines[i];
            if(FENCE.matcher(line).matches()||HEADING.matcher(line).matches()||BULLET.matcher(line).find()
                ||ORDERED.matcher(line).find()||i+1<lines.length&&tableHeader(line,lines[i+1]))return true;
            var inline=INLINE.matcher(line);
            while(inline.find())if(inline.group(1)==null)return true;
        }
        return false;
    }

    private record ReviewerDecision(int status,int color,String reason,String problem,String evidence,String followup){}

    private static ReviewerDecision reviewerDecision(String text,String content,JSONArray parts){
        List<String> texts=new ArrayList<>();
        if(!text.trim().isEmpty())texts.add(text);
        if(!content.trim().isEmpty()&&!content.equals(text))texts.add(content);
        if(parts!=null)for(int i=0;i<parts.length();i++){
            JSONObject part=parts.optJSONObject(i);
            if(!"text".equals(string(part,"type")))continue;
            String body=string(part,"text");
            if(!body.trim().isEmpty()&&!body.equals(text))texts.add(body);
        }
        if(texts.isEmpty())return null;
        // Match the shared Rust decision schema; unknown data stays in the transcript.
        try(JsonReader reader=new JsonReader(new StringReader(String.join("\n",texts)))){
            var fields=new java.util.HashMap<String,String>();
            reader.beginObject();
            while(reader.hasNext()){
                String key=reader.nextName();
                if(fields.containsKey(key))return null;
                switch(reader.peek()){
                    case STRING -> fields.put(key,reader.nextString());
                    case NULL -> {reader.nextNull();fields.put(key,null);}
                    default -> {return null;}
                }
            }
            reader.endObject();
            if(reader.peek()!=JsonToken.END_DOCUMENT||fields.get("action")==null)return null;
            String reason=fields.get("no_change_reason"),followup=fields.get("followup");
            return switch(fields.get("action")){
                case "approve" -> java.util.Set.of("action","no_change_reason").containsAll(fields.keySet())
                    ? new ReviewerDecision(R.string.phase_approved,GREEN,reason,null,null,null) : null;
                case "approve_decision" -> reason!=null&&fields.size()==2
                    ? new ReviewerDecision(R.string.open_code_review_decision_approved,GREEN,reason,null,null,null) : null;
                case "rework" -> followup!=null&&java.util.Set.of("action","problem","evidence","followup").containsAll(fields.keySet())
                    ? new ReviewerDecision(R.string.open_code_review_rework,AMBER,null,fields.get("problem"),fields.get("evidence"),followup) : null;
                default -> null;
            };
        }catch(IOException|IllegalStateException invalid){return null;}
    }

    private void renderReply(String body,boolean orchestratorReply,ReviewerDecision review,boolean answered){
        if(review!=null){
            if(answered)return;
            flushTools();
            LinearLayout block=new LinearLayout(context);block.setOrientation(LinearLayout.VERTICAL);
            line(block,context.getString(review.status()),review.color());
            if(review.reason()!=null&&!review.reason().isBlank())line(block,review.reason(),TEXT);
            if(review.problem()!=null&&!review.problem().isBlank())line(block,review.problem(),TEXT);
            if(review.evidence()!=null&&!review.evidence().isBlank())
                line(block,context.getString(R.string.open_code_review_evidence,review.evidence()),TEXT);
            if(review.followup()!=null&&!review.followup().isBlank())
                line(block,context.getString(R.string.open_code_review_followup,review.followup()),TEXT);
            addLogBlock(block);
            return;
        }
        flushTools();
        if(!orchestratorReply||!isJsonDocument(body)){markdown(body);return;}
        LinearLayout block=new LinearLayout(context);block.setOrientation(LinearLayout.VERTICAL);
        fencedCode(block,body,"json");addLogBlock(block);
    }

    private static boolean isJsonDocument(String body){
        try(JsonReader reader=new JsonReader(new StringReader(body))){
            JsonToken first=reader.peek();
            if(first!=JsonToken.BEGIN_OBJECT&&first!=JsonToken.BEGIN_ARRAY)return false;
            reader.skipValue();
            return reader.peek()==JsonToken.END_DOCUMENT;
        }catch(IOException|IllegalStateException invalid){return false;}
    }

    private void markdown(String body){
        LinearLayout block=new LinearLayout(context);block.setOrientation(LinearLayout.VERTICAL);
        markdown(block,body);addLogBlock(block);
    }
    void markdown(LinearLayout block,String body){
        String fence=null,language="";StringBuilder chunk=new StringBuilder();
        for(String value:body.split("\\r\\n|\\n|\\r",-1)){
            var match=FENCE.matcher(value);
            if(match.matches()&&fence==null){
                prose(block,payload(chunk));chunk.setLength(0);
                fence=match.group(1);language=match.group(2).trim().split("\\s+",2)[0];continue;
            }
            if(fence!=null&&match.matches()&&match.group(1).startsWith(fence)&&match.group(2).trim().isEmpty()){
                fencedCode(block,payload(chunk),language);chunk.setLength(0);fence=null;continue;
            }
            chunk.append(value).append('\n');
        }
        if(fence==null)prose(block,payload(chunk));else fencedCode(block,payload(chunk),language);
    }
    private static String payload(StringBuilder lines){return lines.length()==0?"":lines.substring(0,lines.length()-1);}
    private void fencedCode(LinearLayout parent,String body,String language){
        LinearLayout block=new LinearLayout(context);block.setOrientation(LinearLayout.VERTICAL);block.setBackgroundColor(CELL);
        code(block,body,TEXT,true,language);parent.addView(block);
    }
    private void prose(LinearLayout parent,String body){
        String[] lines=body.split("\n",-1);StringBuilder paragraph=new StringBuilder();
        for(int i=0;i<lines.length;i++){
            if(i+1<lines.length&&tableHeader(lines[i],lines[i+1])){
                List<String> headings=cells(lines[i]);
                proseText(parent,payload(paragraph));paragraph.setLength(0);i++;
                boolean any=false;
                while(i+1<lines.length){
                    List<String> values=cells(lines[i+1]);if(values.isEmpty())break;i++;any=true;
                    LinearLayout row=new LinearLayout(context);row.setOrientation(LinearLayout.VERTICAL);row.setBackgroundColor(CELL);
                    row.setPadding(dp(8),dp(4),dp(8),dp(4));
                    for(int col=0;col<Math.max(values.size(),headings.size());col++){
                        String heading=col<headings.size()?headings.get(col):"", value=col<values.size()?values.get(col):"";
                        setProseHtml(line(row,"",TEXT),"<b>"+markdownHtml(heading)+"</b>: "+markdownHtml(value));
                    }
                    parent.addView(row);line(parent," ",MUTED);
                }
                if(!any)proseText(parent,String.join(" | ",headings));
            }else paragraph.append(lines[i]).append('\n');
        }
        proseText(parent,payload(paragraph));
    }
    private void proseText(LinearLayout target,String text){
        if(!text.trim().isEmpty())setProseHtml(line(target,"",TEXT),markdownHtml(text));
    }

    private void setProseHtml(TextView view,String html){
        SpannableString styled=new SpannableString(Html.fromHtml(html,Html.FROM_HTML_MODE_LEGACY));
        for(var link:styled.getSpans(0,styled.length(),URLSpan.class)){
            String target=link.getURL();
            if(webTarget(target))continue;
            int start=styled.getSpanStart(link),end=styled.getSpanEnd(link),flags=styled.getSpanFlags(link);
            styled.removeSpan(link);
            if(fileDialog==null||!localFileTarget(target))continue;
            styled.setSpan(new ClickableSpan(){
                @Override public void onClick(View widget){fileDialog.accept(target);}
            },start,end,flags);
        }
        view.setText(styled);
        if(styled.getSpans(0,styled.length(),ClickableSpan.class).length>0){
            view.setLinkTextColor(BLUE);
            view.setMovementMethod(LinkMovementMethod.getInstance());
        }
    }

    private static boolean webTarget(String target){
        return target.startsWith("https://")||target.startsWith("http://");
    }

    static boolean localFileTarget(String target){
        if(target.isEmpty()||target.length()>4096||target.codePoints().anyMatch(Character::isISOControl)
            ||target.startsWith("#")||target.startsWith("?")||target.startsWith("//")||target.startsWith("\\\\"))return false;
        if(target.regionMatches(true,0,"file:",0,5))return true;
        String first=target.split("[/\\\\#?]",-1)[0];
        return !first.contains(":")||target.matches("[A-Za-z]:[/\\\\].*");
    }
    private static boolean tableHeader(String heading,String separator){
        List<String> headings=cells(heading),delimiters=cells(separator);
        return headings.size()>=2&&headings.size()==delimiters.size()&&delimiters.stream().allMatch(cell->cell.matches(":?-{3,}:?"));
    }
    private static List<String> cells(String line){
        List<String> result=new ArrayList<>();String text=line.trim();StringBuilder cell=new StringBuilder();
        boolean escaped=false,code=false,delimiter=false;
        for(int i=0;i<text.length();i++){
            char ch=text.charAt(i);
            if(ch=='\\'&&!escaped&&i+1<text.length()&&text.charAt(i+1)=='|'){escaped=true;continue;}
            if(ch=='`'&&!escaped)code=!code;
            if(ch=='|'&&!code&&!escaped){if(i>0)result.add(cell.toString().trim());cell.setLength(0);delimiter=true;}
            else cell.append(ch);
            escaped=false;
        }
        if(!delimiter)return java.util.Collections.emptyList();
        if(cell.length()>0||!text.endsWith("|"))result.add(cell.toString().trim());
        return result;
    }

    static String markdownHtml(String prose){
        StringBuilder html=new StringBuilder();
        String[] lines=prose.split("\n",-1);
        for(int i=0;i<lines.length;i++){
            if(i>0)html.append("<br>");
            String line=lines[i];
            var heading=HEADING.matcher(line);
            if(heading.matches()){
                html.append("<b>");appendInlineMarkdown(html,heading.group(1));html.append("</b>");
            }else{
                var bullet=BULLET.matcher(line);
                if(bullet.find()){
                    html.append(escape(bullet.group(1))).append("• ");line=line.substring(bullet.end());
                }
                appendInlineMarkdown(html,line);
            }
        }
        return html.toString();
    }

    private static void appendInlineMarkdown(StringBuilder html,String line){
        var inline=INLINE.matcher(line);
        int start=0;
        while(inline.find()){
            html.append(escape(line.substring(start,inline.start())));
            if(inline.group(1)!=null)html.append(escape(inline.group(1).substring(1)));
            else if(inline.group(2)!=null)html.append("<tt>").append(escape(inline.group(2))).append("</tt>");
            else if(inline.group(3)!=null){
                String target=inline.group(5)!=null?inline.group(5):inline.group(6);
                if(inline.group(3).isEmpty()&&(webTarget(target)||localFileTarget(target))){
                    html.append("<a href=\"").append(escape(target)).append("\">");
                    appendInlineMarkdown(html,inline.group(4));
                    html.append("</a>");
                }else html.append(escape(inline.group()));
            }else if(inline.group(7)!=null||inline.group(8)!=null)
                html.append("<b>").append(escape(inline.group(7)!=null?inline.group(7):inline.group(8))).append("</b>");
            else html.append("<i>").append(escape(inline.group(9)!=null?inline.group(9):inline.group(10))).append("</i>");
            start=inline.end();
        }
        html.append(escape(line.substring(start)));
    }

    private void code(LinearLayout target,String body,int base,boolean highlight){
        code(target,body,base,highlight,"");
    }
    private void code(LinearLayout target,String body,int base,boolean highlight,String language){
        boolean patch=java.util.Arrays.asList("diff","patch").contains(language)||body.startsWith("diff --git")||body.startsWith("@@")||body.startsWith("*** Begin Patch")
            ||body.startsWith("Index: ")||body.startsWith("--- ");
        if(!patch){
            TextView row=line(target,body,base);
            if(highlight)row.setText(syntax(body,0,language));
            return;
        }
        String[] lines=body.split("\n",-1);
        String fileLanguage="";long removed=0,added=0;
        for(int i=0;i<lines.length;i++){
            String value=lines[i];
            var hunk=HUNK.matcher(value);
            if(hunk.matches()){removed=sourceNumber(hunk.group(1));added=sourceNumber(hunk.group(2));}
            boolean header=value.startsWith("+++ ")||value.startsWith("--- ")||value.startsWith("*** Add File: ")||value.startsWith("*** Update File: ");
            if(header){fileLanguage=value.split("\t",2)[0].trim().replaceFirst("^.*\\.","");removed=added=0;}
            int color=!header&&value.startsWith("+")?GREEN:!header&&value.startsWith("-")?RED:base;
            long number=i+1L;
            if(color==RED&&removed>0)number=removed++;
            else if(color==GREEN&&added>0)number=added++;
            else if(value.startsWith(" ")&&added>0){number=added++;if(removed>0)removed++;}
            String numbered=String.format(Locale.ROOT,"%3d  %s",number,value);
            TextView row=line(target,numbered,color);
            row.setText(syntax(numbered,numbered.length()-value.length(),fileLanguage));
            if(color!=base)row.setBackgroundColor(color==GREEN?0xff173329:0xff3b2429);
        }
    }
    private static long sourceNumber(String value){
        try{return Integer.parseInt(value);}catch(NumberFormatException ignored){return 0;}
    }
    private static CharSequence syntax(String code,int offset,String language){
        SpannableString styled=new SpannableString(code);
        String lang=language.toLowerCase(Locale.ROOT);
        boolean script=java.util.Arrays.asList("py","python","sh","bash","shell","zsh").contains(lang)
            ||lang.isEmpty()&&code.matches("(?s).*\\b(?:def |elif |import |from )[^\\n]+.*");
        if(java.util.Arrays.asList("text","txt","plain","plaintext").contains(lang))return styled;
        boolean json="json".equals(lang);
        var matches=(json?JSON_TOKEN:script?SCRIPT_TOKEN:CODE_TOKEN).matcher(code).region(offset,code.length());
        while(matches.find()){
            char first=code.charAt(matches.start());
            int color=first=='/'||first=='#'?MUTED:first=='"'||first=='\''?GREEN:Character.isDigit(first)||first=='-'?AMBER:BLUE;
            if(json&&first=='"'){
                int next=matches.end();
                while(next<code.length()&&Character.isWhitespace(code.charAt(next)))next++;
                if(next<code.length()&&code.charAt(next)==':')color=BLUE;
            }
            styled.setSpan(new ForegroundColorSpan(color),matches.start(),matches.end(),0);
        }
        return styled;
    }

    private void flushTools(){
        if(activities.isEmpty())return;
        List<Activity> group=new ArrayList<>(activities);activities.clear();
        long commands=group.stream().filter(item->item.kind().equals("command")).count();
        long instructions=group.stream().filter(item->item.kind().equals("instruction")).count();
        long tools=group.size()-commands-instructions;
        List<String> counts=new ArrayList<>();
        if(commands>0)counts.add(activityCount(R.plurals.open_code_commands,commands));
        if(tools>0)counts.add(activityCount(R.plurals.open_code_tools,tools));
        if(instructions>0)counts.add(activityCount(R.plurals.open_code_instructions,instructions));
        String key="activity/"+group.get(group.size()-1).key();
        LinearLayout block=collapsible(String.join(", ",counts),false,key,group,details->{
            for(Activity activity:group)renderActivity(details,activity,CELL);
        });
        block.setTag(key);addBlock(block);
    }
    private String activityCount(int resource,long count){
        return context.getResources().getQuantityString(resource,(int)count,count);
    }
    LinearLayout taskGroup(CharSequence caption,String key,java.util.function.Consumer<LinearLayout> fill){
        LinearLayout block=collapsible(caption,true,key,null,fill);
        ((TextView)block.getChildAt(0)).setEllipsize(android.text.TextUtils.TruncateAt.MIDDLE);
        return block;
    }
    static final int TASK_WAITING=2;
    LinearLayout taskGroup(CharSequence caption,String key,int state,java.util.function.Consumer<LinearLayout> fill){
        return collapsible(caption,true,key,null,fill,state);
    }
    private LinearLayout collapsible(CharSequence caption,boolean factory,String key,List<Activity> group,java.util.function.Consumer<LinearLayout> fill){
        return collapsible(caption,factory,key,group,fill,null);
    }
    private LinearLayout collapsible(CharSequence caption,boolean factory,String key,List<Activity> group,java.util.function.Consumer<LinearLayout> fill,Integer result){
        LinearLayout block=new LinearLayout(context);block.setOrientation(LinearLayout.VERTICAL);
        boolean initiallyOpen=group==null?expanded.contains(key):group.stream().anyMatch(a->expanded.contains("activity/"+a.key()));
        Button toggle=button(context,"",false);
        // A transcript disclosure is a CLI line, never a normal GUI button.
        toggle.setBackground(null);
        toggle.setStateListAnimator(null);
        toggle.setMinimumWidth(0);toggle.setMinWidth(0);
        toggle.setMinimumHeight(0);toggle.setMinHeight(0);
        toggle.setPaddingRelative(0,0,0,0);
        toggle.setTextSize(CLI_FONT_SIZE);toggle.setTypeface(Typeface.MONOSPACE);
        toggle.setIncludeFontPadding(false);
        toggle.setTextColor(new android.content.res.ColorStateList(new int[][]{
            {android.R.attr.state_pressed},{android.R.attr.state_focused},
            {android.R.attr.state_hovered},{}
        },new int[]{TEXT,TEXT,TEXT,"Factory Prompt".contentEquals(caption)?PETROL:MUTED}));
        if(factory){
            toggle.setSingleLine(true);
            toggle.setEllipsize(android.text.TextUtils.TruncateAt.END);
            toggle.setTooltipText(caption);
        }
        if(group!=null)insetLog(toggle);
        if(group!=null)toggle.setTooltipText(group.stream().limit(8).map(activity->{
            if(!activity.command().isBlank()){
                String command=activity.command();int end=command.indexOf('\n');
                return end<0?command:command.substring(0,end);
            }
            return activity.value().optString("tool",activity.value().optString("name","Anweisung"));
        }).map(value->value.substring(0,Math.min(100,value.length()))).collect(java.util.stream.Collectors.joining(" · ")));
        boolean active=group!=null&&group.stream().anyMatch(Activity::running);
        activityButton(toggle,caption,initiallyOpen,factory||group!=null,active,result);
        toggle.setGravity(android.view.Gravity.CENTER_VERTICAL|android.view.Gravity.START);
        block.addView(toggle,new LinearLayout.LayoutParams(-1,-2));
        LinearLayout details=new LinearLayout(context);details.setOrientation(LinearLayout.VERTICAL);
        if(factory){
            // activityButton uses a 16 dp drawable followed by an 8 dp gap.
            details.setPaddingRelative(dp(24),0,0,0);
        }
        if(initiallyOpen)fill.accept(details);
        details.setVisibility(initiallyOpen?View.VISIBLE:View.GONE);block.addView(details);
        if(group!=null)group.stream().map(Activity::turn).filter(java.util.Objects::nonNull).distinct().forEach(turn->
            turn.onComplete(()->activityButton(toggle,caption,details.getVisibility()==View.VISIBLE,
                true,group.stream().anyMatch(Activity::running),result)));
        toggle.setOnClickListener(v->{
            boolean open=details.getVisibility()==View.VISIBLE;
            if(!open&&details.getChildCount()==0)fill.accept(details);
            details.setVisibility(open?View.GONE:View.VISIBLE);
            activityButton(toggle,caption,!open,factory||group!=null,
                group!=null&&group.stream().anyMatch(Activity::running),result);
            List<String> keys=group==null?List.of(key):group.stream().map(a->"activity/"+a.key()).collect(java.util.stream.Collectors.toList());
            if(open)expanded.removeAll(keys);else expanded.addAll(keys);
            if(!open&&group!=null)revealActivityEnd(details);
        });
        return block;
    }
    private static void revealActivityEnd(View details){
        ViewParent parent=details.getParent();
        while(parent!=null&&!(parent instanceof ScrollView))parent=parent.getParent();
        if(!(parent instanceof ScrollView scroll))return;
        if(scroll instanceof ConversationViewport.TranscriptScroll transcript)transcript.pauseFollowing();
        OneShotPreDrawListener.add(details,()->{
            if(details.getVisibility()!=View.VISIBLE)return;
            Rect end=new Rect(0,details.getHeight(),0,details.getHeight());
            scroll.offsetDescendantRectToMyCoords(details,end);
            int overflow=end.bottom-(scroll.getScrollY()+scroll.getHeight()-scroll.getPaddingBottom());
            if(overflow>0)scroll.scrollBy(0,overflow);
        });
    }
    private void activityButton(Button toggle,CharSequence caption,boolean open,boolean plusMinus,boolean active){
        activityButton(toggle,caption,open,plusMinus,active,null);
    }
    private void activityButton(Button toggle,CharSequence caption,boolean open,boolean plusMinus,boolean active,Integer result){
        toggle.setText(caption);toggle.setContentDescription(caption+(open?" · einklappen":" · ausklappen"));
        var caret=context.getDrawable(plusMinus?(open?R.drawable.ic_minus:R.drawable.ic_plus):R.drawable.ic_caret_down);
        if(caret!=null){caret=caret.mutate();caret.setTint("Factory Prompt".contentEquals(caption)?PETROL:MUTED);caret.setBounds(0,0,dp(16),dp(16));}
        if(result!=null&&result!=0){
            caret=context.getDrawable(result==TASK_WAITING?R.drawable.ic_clock:result>0?R.drawable.ic_check_circle:R.drawable.ic_x).mutate();
            caret.setTint(result==TASK_WAITING?AMBER:result>0?GREEN:RED);caret.setBounds(0,0,dp(16),dp(16));
        }
        toggle.setCompoundDrawablePadding(dp(8));OpenCodeRowActivity.set(toggle,result!=null?result==0:active,caret);
    }
    void renderActivity(LinearLayout target,Activity activity,int background){
        if(activity.output()==null){tool(target,activity,background);return;}
        ToolPreview budget=budget(activity);
        LinearLayout block=new LinearLayout(context);block.setOrientation(LinearLayout.VERTICAL);block.setBackgroundColor(background);
        insetLog(block);line(block," ",MUTED);
        String title=activity.kind().equals("command")?"$ "+activity.command():activity.value().optString("name",activity.value().optString("description","Anweisung"));
        OpenCodeRowActivity.set(line(block,budget.take(title),MUTED),activity.running());
        JSONObject output=activity.value().optJSONObject("output");
        if(output!=null&&output.optBoolean("truncated"))line(block,"Die erfasste Toolausgabe ist gekürzt.",AMBER);
        toolText(block,budget,activity.output(),MUTED);
        line(block," ",MUTED);
        target.addView(block);
        detailsLink(target,budget,activity);
    }

    private ToolPreview budget(Activity activity){return new ToolPreview(toolDialog!=null&&activity.toolKey()!=null);}

    private void detailsLink(LinearLayout target,ToolPreview budget,Activity activity){
        if(!budget.cut)return;
        TextView link=actionLink(context.getString(R.string.open_code_full_tool),
            ()->toolDialog.accept(activity.toolKey(),activity));
        insetLog(link);
        target.addView(link,new LinearLayout.LayoutParams(-1,-2));
    }

    private void toolText(LinearLayout block,ToolPreview budget,String text,int color){
        String visible=budget.take(text);
        if(!visible.isEmpty())line(block,visible,color);
    }

    private static Object field(JSONObject state,JSONObject part,String key){
        return state==null||state.isNull(key)?part.opt(key):state.opt(key);
    }

    private static String toolValue(Object value){
        try{
            if(value instanceof JSONObject object)return object.toString(2);
            if(value instanceof JSONArray array)return array.toString(2);
        }catch(org.json.JSONException ignored){}
        return value==null||value==JSONObject.NULL?"":value.toString();
    }

    private static String toolOutput(Object value){
        if(value instanceof JSONArray items){
            StringBuilder output=new StringBuilder();
            for(int i=0;i<items.length();i++){
                if(i>0)output.append('\n');
                Object item=items.opt(i);
                output.append(item instanceof JSONObject object&&object.opt("text") instanceof String text?text:toolValue(item));
            }
            return output.toString();
        }
        return toolValue(value);
    }

    record ToolHeading(String name,String text,String argumentKey,boolean showRawInput){}

    private static String toolName(JSONObject part){
        String name=string(part,"name");
        if(name.trim().isEmpty())name=string(part,"tool");
        return name.trim().isEmpty()?"":name;
    }

    private static boolean shellTool(String name){return name.equals("shell")||name.equals("bash");}

    static ToolHeading toolHeading(JSONObject part,Object rawInput,java.util.function.IntFunction<String> label){
        String name=toolName(part);
        boolean shell=shellTool(name);
        JSONObject input=rawInput instanceof JSONObject object?object:null;
        String argument="", argumentKey="";
        if(input!=null&&!name.isEmpty())for(String key:shell?new String[]{"command"}:
                new String[]{"command","filePath","path","pattern","description","query"}){
            String value=string(input,key);
            if(!value.trim().isEmpty()){argument=value;argumentKey=key;break;}
        }
        // A raw streaming fragment is not a shell command; keep it in the body.
        boolean showRawInput=shell||name.isEmpty();
        if(!showRawInput&&rawInput instanceof String text&&!text.trim().isEmpty())argument=text;
        String status=ProjectAutomation.toolStatus(part);
        String state=switch(status){
            case "pending" -> label.apply(R.string.open_code_tool_pending);
            case "streaming" -> label.apply(shell?R.string.open_code_tool_writing_command:R.string.open_code_tool_writing_input);
            case "running" -> label.apply(shell&&argument.isEmpty()?R.string.open_code_tool_missing_command:R.string.open_code_tool_running);
            case "error","failed" -> label.apply(R.string.open_code_tool_error);
            case "completed","success" -> name.isEmpty()||(shell&&argument.isEmpty())?label.apply(R.string.open_code_tool_completed):"";
            case "" -> label.apply(R.string.open_code_tool_missing_status);
            default -> status;
        };
        String title="$ "+(shell?"Shell":name.isEmpty()?label.apply(R.string.open_code_tool_unnamed):name);
        if(!argument.isEmpty())title+=(shell?" · ":" ")+argument;
        if(!state.isEmpty())title+=" · "+state;
        return new ToolHeading(name,title,argumentKey,showRawInput);
    }

    private void tool(LinearLayout target,Activity activity,int background){
        JSONObject part=activity.value();
        if(questionTool(target,activity,background))return;
        JSONObject state=part.optJSONObject("state");
        Object rawInput=field(state,part,"input");
        JSONObject input=rawInput instanceof JSONObject object?object:null;
        ToolHeading heading=toolHeading(part,rawInput,context::getString);
        ToolPreview budget=budget(activity);
        LinearLayout block=new LinearLayout(context);block.setOrientation(LinearLayout.VERTICAL);block.setBackgroundColor(background);
        insetLog(block);
        line(block," ",MUTED);
        OpenCodeRowActivity.set(line(block,budget.take(heading.text()),MUTED),activity.running());
        if(input!=null){
            var keys=input.keys();
            while(keys.hasNext()&&!budget.cut){
                String key=keys.next();
                if(key.equals(heading.argumentKey()))continue;
                if("patchText".equals(key)&&input.opt(key) instanceof String patch){
                    String visible=budget.take(patch);
                    if(!visible.isEmpty())code(block,visible,MUTED,true,"patch");
                }else toolText(block,budget,key+": "+toolValue(input.opt(key)),MUTED);
            }
        }else if(heading.showRawInput()||!(rawInput instanceof String))toolText(block,budget,toolValue(rawInput),MUTED);
        JSONObject metadata=state==null?null:state.optJSONObject("metadata");
        if(metadata!=null){
            JSONArray files=metadata.optJSONArray("files");
            boolean patchShown=input!=null&&!string(input,"patchText").isEmpty();
            if(!patchShown&&files!=null)for(int i=0;i<files.length()&&!budget.cut;i++){
                JSONObject file=files.optJSONObject(i);
                toolText(block,budget,string(file,"file"),MUTED);
                String patch=budget.take(string(file,"patch"));
                if(!patch.isEmpty()){code(block,patch,MUTED,true,"patch");patchShown=true;}
            }
            if(!patchShown){
                String patch=budget.take(string(metadata,"diff"));
                if(!patch.isEmpty())code(block,patch,MUTED,true,"patch");
            }
            if(metadata.optBoolean("truncated"))line(block,context.getString(R.string.open_code_tool_truncated),AMBER);
        }
        Object output=state==null?null:state.opt("content");
        if(output==null||output==JSONObject.NULL)output=field(state,part,"output");
        String error=toolValue(field(state,part,"error"));
        if(!budget.cut){
            String text=budget.take(toolOutput(output));
            if(fileRead(heading.name(),text))fileReadBlock(block,text);
            else if(!text.isEmpty())code(block,text,MUTED,false);
            if(!error.isEmpty())toolText(block,budget,error,RED);
            if((rawInput==null||rawInput==JSONObject.NULL)&&(output==null||output==JSONObject.NULL)&&error.isEmpty())
                toolText(block,budget,toolValue(part),MUTED);
        }
        line(block," ",MUTED);
        target.addView(block);
        detailsLink(target,budget,activity);
    }

    private TextView questionLine(LinearLayout target,String text,int color,boolean bold){
        TextView view=line(target,text,color);
        if(bold)view.setTypeface(Typeface.MONOSPACE,Typeface.BOLD);
        return view;
    }

    private LinearLayout questionIndent(LinearLayout target){
        LinearLayout content=new LinearLayout(context);content.setOrientation(LinearLayout.VERTICAL);
        content.setPaddingRelative(dp(18),0,0,0);
        target.addView(content,new LinearLayout.LayoutParams(-1,-2));
        return content;
    }

    private boolean questionTool(LinearLayout target,Activity activity,int background){
        JSONObject part=activity.value();
        List<JSONObject> prompts=OpenCodeQuestion.presentationPrompts(part);
        if(prompts.isEmpty())return false;
        List<List<String>> answers=OpenCodeQuestion.presentationAnswers(part,prompts.size());
        LinearLayout block=new LinearLayout(context);block.setOrientation(LinearLayout.VERTICAL);
        block.setBackgroundColor(background);insetLog(block);line(block," ",MUTED);
        List<String> pairs=new ArrayList<>();
        for(int i=0;i<prompts.size();i++){
            if(i>0)line(block," ",MUTED);
            JSONObject prompt=prompts.get(i);
            String header=string(prompt,"header"),question=string(prompt,"question");
            TextView title=questionLine(block,header.isEmpty()?question:header,AMBER,true);
            OpenCodeRowActivity.set(title,i==0&&activity.running());
            if(!header.isEmpty())questionLine(block,question,TEXT,false);
            line(block," ",MUTED);
            questionLine(block,context.getString(R.string.question_options),MUTED,true);
            LinearLayout options=questionIndent(block);
            JSONArray choices=prompt.optJSONArray("options");
            for(int j=0;j<choices.length();j++){
                JSONObject option=choices.optJSONObject(j);
                String label=string(option,"label");
                boolean selected=answers!=null&&answers.get(i).contains(label);
                LinearLayout row=new LinearLayout(context);row.setOrientation(LinearLayout.HORIZONTAL);
                options.addView(row,new LinearLayout.LayoutParams(-1,-2));
                TextView marker=questionLine(row,selected?"":"•",selected?GREEN:MUTED,false);
                if(selected){
                    var icon=context.getDrawable(R.drawable.ic_check_circle).mutate();
                    icon.setTint(GREEN);icon.setBounds(0,0,dp(14),dp(14));
                    marker.setText(" ");marker.setCompoundDrawablesRelative(icon,null,null,null);
                }
                LinearLayout detail=questionIndent(row);
                detail.setLayoutParams(new LinearLayout.LayoutParams(0,-2,1));
                questionLine(detail,label,selected?GREEN:TEXT,true);
                if(option.has("description"))questionLine(detail,string(option,"description"),MUTED,false);
                detail.setPaddingRelative(dp(8),0,0,dp(6));
            }
            for(String key:List.of("multiple","custom"))
                if(prompt.has(key))questionLine(options,key+": "+prompt.opt(key),MUTED,false);
            if(answers!=null){
                List<String> answer=answers.get(i);
                line(block," ",MUTED);
                questionLine(block,context.getString(R.string.question_answer),answer.isEmpty()?MUTED:GREEN,true);
                LinearLayout reply=questionIndent(block);
                if(answer.isEmpty())questionLine(reply,context.getString(R.string.question_no_answer),MUTED,false);
                for(String value:answer)questionLine(reply,value,TEXT,true);
                pairs.add("\""+question+"\"=\""+(answer.isEmpty()?"Unanswered":String.join(", ",answer))+"\"");
            }
        }
        JSONObject state=part.optJSONObject("state");
        Object raw=state==null?null:state.opt("content");
        if(raw==null||raw==JSONObject.NULL)raw=field(state,part,"output");
        String output=toolOutput(raw);
        String expected="User has answered your questions: "+String.join(", ",pairs)+". You can now continue with the user's answers in mind.";
        if(!output.isEmpty()&&(answers==null||!output.equals(expected)))questionLine(block,output,TEXT,false);
        JSONObject metadata=state==null?null:state.optJSONObject("metadata");
        if(metadata!=null&&metadata.optBoolean("truncated"))line(block,context.getString(R.string.open_code_tool_truncated),AMBER);
        String error=toolValue(field(state,part,"error"));
        if(!error.isEmpty())questionLine(block,error,RED,false);
        line(block," ",MUTED);target.addView(block);
        return true;
    }

    void scriptOutput(JSONObject part){
        tool(rows,toolActivity(part,"",0),CELL);
    }

    private static boolean fileRead(String name,String output){
        if(!name.equals("read")&&!name.equals("read_file"))return false;
        int end=output.indexOf('\n');
        if(end<0)end=output.length();
        else if(end>0&&output.charAt(end-1)=='\r')end--;
        return FILE_READ.matcher(output).region(0,end).matches();
    }

    private void fileReadBlock(LinearLayout target,String text){
        LinearLayout row=new LinearLayout(context);row.setBaselineAligned(false);
        View marker=new View(context);marker.setBackgroundColor(BLUE);
        row.addView(marker,new LinearLayout.LayoutParams(dp(3),-1));
        LinearLayout content=new LinearLayout(context);content.setOrientation(LinearLayout.VERTICAL);
        content.setPaddingRelative(dp(7),0,dp(10),0);
        row.addView(content,new LinearLayout.LayoutParams(0,-2,1));
        line(content,context.getString(R.string.open_code_file_read),BLUE);
        code(content,text,MUTED,false);
        target.addView(row,new LinearLayout.LayoutParams(-1,-2));
    }

    record PreviewLine(CharSequence text,int color,boolean active){}

    static List<PreviewLine> previewLines(LinearLayout transcript){
        java.util.ArrayDeque<PreviewLine> lines=new java.util.ArrayDeque<>();
        collectPreviewLines(transcript,lines);
        return List.copyOf(lines);
    }

    private static void collectPreviewLines(View view,java.util.ArrayDeque<PreviewLine> lines){
        if(view.getVisibility()!=View.VISIBLE)return;
        if(view instanceof android.view.ViewGroup group){
            for(int i=group.getChildCount()-1;i>=0&&lines.size()<3;i--)
                collectPreviewLines(group.getChildAt(i),lines);
        }else if(view instanceof TextView row){
            CharSequence text=row.getText();
            for(int end=text.length();end>0&&lines.size()<3;){
                int start=end;
                while(start>0&&text.charAt(start-1)!='\n'&&text.charAt(start-1)!='\r')start--;
                CharSequence line=text.subSequence(start,end);
                if(!line.toString().isBlank())lines.addFirst(new PreviewLine(line,row.getCurrentTextColor(),start==0&&OpenCodeRowActivity.active(row)));
                end=start-1;
            }
        }
    }

    private static String footer(JSONObject message){
        JSONObject time=message.optJSONObject("time");
        if(time==null||!time.has("completed")||"tool-calls".equals(message.optString("finish")))return "";
        double created=time.optDouble("created"),completed=time.optDouble("completed");
        if(!Double.isFinite(created)||!Double.isFinite(completed)||completed<created)return "";
        JSONObject model=message.optJSONObject("model"),tokens=message.optJSONObject("tokens");
        String name=string(model,"name");if(name.isEmpty())name=string(model,"id");
        String result=(name.isEmpty()?"":name+" · ")+String.format(Locale.ROOT,"%.1f s",(completed-created)/1000);
        double elapsed=time.optDouble("streamed",completed)-time.optDouble("firstToken",created);
        double output=tokens==null?0:tokens.optDouble("output",0);
        return elapsed>0&&output>0?result+String.format(Locale.ROOT," · %.1f tok/s",output*1000/elapsed):result;
    }

    static void insetLog(View view){
        int inset=FactoryStyle.dp(view.getContext(),LOG_INSET_DP);
        view.setPaddingRelative(inset,view.getPaddingTop(),inset,view.getPaddingBottom());
    }
    private void addLogBlock(View view){insetLog(view);addBlock(view);}
    private void addBlock(View view){addBlock(view,0);}
    private void addBlock(View view,int insetDp){
        thinking=false;
        if(view.getTag()==null)view.setTag(blockKey());
        if(rows.getChildCount()>0)line(rows," ",TEXT);
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(-1,-2);
        if(insetDp!=0){params.setMarginStart(dp(insetDp));params.setMarginEnd(dp(insetDp));}
        rows.addView(view,params);
    }
    private String blockKey(){return "message/"+messageKey+"/"+blockOrdinal++;}
    private TextView line(LinearLayout parent,String value,int color){
        TextView view=mono(value,color);parent.addView(view,new LinearLayout.LayoutParams(-1,-2));return view;
    }
    private TextView mono(String value,int color){
        return mono(context,value,color);
    }
    private TextView actionLink(String title,Runnable action){
        TextView link=mono(title,BLUE);
        link.setTextIsSelectable(false);
        link.setPaintFlags(link.getPaintFlags()|Paint.UNDERLINE_TEXT_FLAG);
        link.setFocusable(true);
        link.setOnClickListener(v->action.run());
        return link;
    }
    static TextView mono(Context context,String value,int color){
        TextView view=label(context,value,CLI_FONT_SIZE,color);view.setTypeface(Typeface.MONOSPACE);view.setIncludeFontPadding(false);
        view.setTextIsSelectable(true);return view;
    }
    private int dp(int value){return FactoryStyle.dp(context,value);}
    private static String escape(String value){return TextUtils.htmlEncode(value).replace("&#39;","'");}
    private static String string(JSONObject object,String key){
        Object value=object==null?null:object.opt(key);return value instanceof String?(String)value:"";
    }
    private static void appendLine(StringBuilder out,String value){if(!value.isEmpty()){if(out.length()>0)out.append('\n');out.append(value);}}
}
