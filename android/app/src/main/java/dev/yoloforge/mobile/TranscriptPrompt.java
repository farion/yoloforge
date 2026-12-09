package dev.yoloforge.mobile;

import java.util.Set;
import org.json.JSONObject;

/** Display-only separation using the metadata of the command that sent the message. */
final class TranscriptPrompt {
    private static final Set<String> FACTORY_ROLES=Set.of("orchestrator","orchestrator-question","orchestrator-memory",
        "reviewer","merger","supervisor","memorizer","approved-publication");

    record Parts(String user,String factory) {}
    record Metadata(String prompt,String original,boolean factoryRole) {
        static Metadata from(JSONObject spec){
            if(spec==null)return null;
            return new Metadata(IntentFlow.field(spec,"prompt"),IntentFlow.field(spec,"user_prompt"),
                !spec.optBoolean("manual_turn")&&FACTORY_ROLES.contains(IntentFlow.field(spec,"role")));
        }

        Parts split(String text){
            if(!original.isEmpty()){
                // Match within the saved prompt first: the Runner may repeat
                // the same words in appended workflow instructions.
                boolean matchesSaved=!prompt.isEmpty()&&text.startsWith(prompt);
                String known=matchesSaved?prompt:text;
                int offset=known.indexOf(original);
                if(offset>=0&&((matchesSaved&&offset==0)||known.indexOf(original,offset+1)<0))
                    return new Parts(original,text.substring(0,offset)+text.substring(offset+original.length()));
            }else if(factoryRole){
                return new Parts("",text);
            }
            return new Parts(text,"");
        }
    }

    static String messageId(String command){return "msg_factory_"+command.replace("-","");}
}
