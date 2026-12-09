package dev.yoloforge.mobile;

/** Limits document layout before the transcript creates any text widgets. */
final class ToolPreview {
    private int lines=20, units=4096;
    private final boolean limited;
    boolean cut;

    ToolPreview(boolean limited){this.limited=limited;}

    String take(String text){
        if(text.isEmpty()||cut)return "";
        if(!limited)return text;
        int max=Math.min(units,text.length()),end=0;
        if(max>0&&max<text.length()&&Character.isHighSurrogate(text.charAt(max-1))
            &&Character.isLowSurrogate(text.charAt(max)))max--;
        while(end<max&&lines>0){
            while(end<max&&text.charAt(end++)!='\n'){}
            lines--;
        }
        units-=end;
        cut=end<text.length();
        if(!cut&&lines>0)return text;
        if(end>0&&text.charAt(end-1)=='\n'){
            end--;
            if(end>0&&text.charAt(end-1)=='\r')end--;
        }
        return text.substring(0,end);
    }
}
