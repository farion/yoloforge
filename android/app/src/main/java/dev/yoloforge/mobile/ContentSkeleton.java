package dev.yoloforge.mobile;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Color;
import android.view.View;

/** Neutral content loading; no synthetic messages, roles or status values. */
@android.annotation.SuppressLint("ViewConstructor") // Programmatic content has an explicit layout kind.
final class ContentSkeleton extends View {
    enum Kind { ROWS, CARDS, OVERVIEW, FORM, HISTORY }
    private final Kind kind;
    private final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);

    ContentSkeleton(Context context,Kind kind){
        super(context);this.kind=kind;
        setContentDescription(context.getString(R.string.content_loading));
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_YES);
        setFocusable(false);setClickable(false);
    }

    @Override protected void onDraw(Canvas canvas){
        super.onDraw(canvas);
        float density=getResources().getDisplayMetrics().density;
        canvas.save();canvas.scale(density,density);
        float width=getWidth()/density,height=getHeight()/density;
        boolean motion=android.animation.ValueAnimator.areAnimatorsEnabled();
        float pulse=motion?(float)(Math.sin(android.os.SystemClock.uptimeMillis()*Math.PI*2/2400)*.5+.5):.5f;
        int tone=43+(int)(pulse*10);
        int color=Color.rgb(tone,tone+5,tone+12);
        int columns=kind==Kind.OVERVIEW&&width>=600?3:1;
        float gap=16,columnWidth=Math.max(0,(width-32-gap*(columns-1))/columns);
        float step=switch(kind){case HISTORY->24;case ROWS->64;case FORM->84;default->112;};
        for(int column=0;column<columns;column++){
            float x=16+column*(columnWidth+gap);
            for(int row=0;row<5;row++){
                float y=20+row*step;if(y>=height)break;
                if(kind==Kind.CARDS||kind==Kind.OVERVIEW){
                    paint.setColor(FactoryStyle.CELL);canvas.drawRoundRect(x,y,x+columnWidth,y+96,8,8,paint);
                    paint.setColor(color);
                    bar(canvas,x+16,y+16,Math.max(0,columnWidth-32)*.7f,12);
                    bar(canvas,x+16,y+38,Math.max(0,columnWidth-32)*.9f,10);
                    bar(canvas,x+16,y+62,Math.max(0,Math.min(90,columnWidth-32)),16);
                }else{
                    paint.setColor(color);bar(canvas,x,y+4,columnWidth*(row%2==0?.68f:.46f),10);
                    if(kind!=Kind.HISTORY)bar(canvas,x,y+26,columnWidth*.3f,kind==Kind.FORM?32:10);
                }
            }
        }
        canvas.restore();
        if(motion&&isShown())postInvalidateDelayed(40);
    }
    private void bar(Canvas canvas,float x,float y,float width,float height){
        canvas.drawRoundRect(x,y,x+width,y+height,4,4,paint);
    }
}
