package dev.yoloforge.mobile;

/** Two distinct presses within one second, pinned to the displayed execution. */
final class DoubleEscape {
    private String command="";
    private long first=-1;
    void reset(){command="";first=-1;}
    boolean press(String target,long now){
        boolean interrupt=target.equals(command)&&first>=0&&now>=first&&now-first<=1000;
        reset();
        if(!interrupt){command=target;first=now;}
        return interrupt;
    }
}
