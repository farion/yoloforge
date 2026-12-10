package dev.yoloforge.mobile;

import java.util.Set;
import org.json.JSONObject;

/** Display-only separation using the metadata of the command that sent the message. */
final class TranscriptPrompt {
    private static final Set<String> FACTORY_ROLES=Set.of("orchestrator","orchestrator-question","orchestrator-memory",
        "reviewer","merger","supervisor","memorizer","approved-publication");

    record Parts(String user,String factory) {}
    record Metadata(String prompt,String original,boolean factoryRole,boolean factoryOrder) {
        static Metadata from(JSONObject spec){
            if(spec==null)return null;
            String role=IntentFlow.field(spec,"role"), prompt=IntentFlow.field(spec,"prompt");
            String original=IntentFlow.field(spec,"user_prompt");
            boolean automatic=!spec.optBoolean("manual_turn");
            boolean factoryRole=automatic&&FACTORY_ROLES.contains(role);
            // A user prompt stays blue even when the execution adds Factory instructions.
            boolean hasAttachments=hasAttachments(spec,"images")||hasAttachments(spec,"files");
            boolean factoryOrder=automatic&&original.isEmpty()&&!hasAttachments&&switch(role){
                case "", "implementer" -> !spec.isNull("user_prompt");
                case "orchestrator", "orchestrator-question", "orchestrator-memory",
                     "reviewer", "supervisor", "memorizer", "merger" -> true;
                default -> false;
            };
            return new Metadata(prompt,original,factoryRole,factoryOrder);
        }

        private static boolean hasAttachments(JSONObject spec,String key){
            var attachments=spec.optJSONArray(key);
            return attachments!=null&&attachments.length()>0;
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
