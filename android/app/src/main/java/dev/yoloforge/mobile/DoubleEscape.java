package dev.yoloforge.mobile;

/** Two distinct presses within two seconds, pinned to the displayed execution. */
final class DoubleEscape {
    private String command="";
    private long first=-1;
    void reset(){command="";first=-1;}
    boolean armed(String target,long now){
        if(!target.equals(command)||first<0||now<first||now-first>=2000){reset();return false;}
        return true;
    }
    boolean press(String target,long now){
        boolean interrupt=armed(target,now);
        reset();
        if(!interrupt){command=target;first=now;}
        return interrupt;
    }
}
