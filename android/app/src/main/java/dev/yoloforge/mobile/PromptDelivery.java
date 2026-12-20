package dev.yoloforge.mobile;

/** Stateless keyboard policy. Only the initial key-down submits; key-up is
 * consumed by the editor without invoking a second delivery. */
final class PromptDelivery {
    private PromptDelivery() {}
    /** Consumed input belongs to native history, not the provisional inbox. */
    static boolean isTerminal(String actual){
        return "delivered".equals(actual)||"cancelled".equals(actual);
    }
    static String shortcut(boolean ctrl,boolean alt,boolean shift,boolean meta,boolean down,int repeat){
        if(!down||repeat!=0||shift||meta)return null;
        if(ctrl)return alt?"interrupt":"steer";
        return alt?null:"queue";
    }
    static java.util.List<String> actions(String actual){
        return switch(actual){
            case "queue","preparing" -> java.util.List.of("steer","interrupt","cancel");
            case "steer","interrupting" -> java.util.List.of("queue","interrupt","cancel");
            default -> java.util.List.of();
        };
    }
    static boolean canChange(String actual,boolean pending,String operation,String prompt){
        return !pending&&java.util.List.of("queue","steer").contains(actual)
            ||"preparing".equals(actual)&&operation.equals(prompt);
    }
    static String target(String path,String delivery){
        if(path==null)return null;
        if("queue".equals(delivery)||path.endsWith("/queued-prompt"))return path;
        if(path.startsWith("/v1/directs/")&&path.endsWith("/prompt"))
            return path.substring(0,path.length()-"/prompt".length())+"/idle/prompt";
        if(path.startsWith("/v1/commands/")&&path.endsWith("/manual-prompt"))
            return path.substring(0,path.length()-"/manual-prompt".length())+"/idle/manual-prompt";
        return null;
    }
}
