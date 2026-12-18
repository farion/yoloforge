package dev.yoloforge.mobile;

/** Tracks only deliberate, single-finger swipes starting at the left edge. */
final class EdgeNavigation {
    private float startX,startY;
    private boolean tracking;

    void start(float x,float y,float edge){startX=x;startY=y;tracking=x>=0&&x<=edge;}
    void cancel(){tracking=false;}
    boolean move(float x,float y,float distance){
        if(!tracking)return false;
        float dx=x-startX,dy=Math.abs(y-startY);
        if((dy>distance&&dy>=dx)||dx< -distance){cancel();return false;}
        if(dx>=distance&&dx>dy*2){cancel();return true;}
        return false;
    }
}
