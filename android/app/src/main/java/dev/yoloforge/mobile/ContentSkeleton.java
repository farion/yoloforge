package dev.yoloforge.mobile;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Color;
import android.view.View;

/** Neutral content loading; no synthetic messages, roles or status values. */
@android.annotation.SuppressLint("ViewConstructor") // Programmatic content has an explicit layout kind.
final class ContentSkeleton extends View {
    enum Kind { ROWS, CARDS, INTENTS, CHATS, OVERVIEW, INFRASTRUCTURE, FORM, HISTORY }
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
        if(kind==Kind.OVERVIEW||kind==Kind.INFRASTRUCTURE){
            drawStructure(canvas,width,color);
            canvas.restore();
            if(motion&&isShown())postInvalidateDelayed(40);
            return;
        }
        int columns=1;
        float gap=16,columnWidth=Math.max(0,(width-32-gap*(columns-1))/columns);
        float step=switch(kind){case HISTORY->24;case ROWS->64;case FORM->84;default->112;};
        for(int column=0;column<columns;column++){
            float x=16+column*(columnWidth+gap);
            for(int row=0;row<5;row++){
                float y=20+row*step;if(y>=height)break;
                if(kind==Kind.INTENTS||kind==Kind.CHATS){
                    drawListCard(canvas,x,y,columnWidth,color);
                }else if(kind==Kind.CARDS){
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
    private void drawListCard(Canvas canvas,float x,float y,float width,int color){
        paint.setColor(FactoryStyle.CELL);
        canvas.drawRoundRect(x,y,x+width,y+96,8,8,paint);
        float inset=Math.min(16,width*.5f),inner=Math.max(0,width-2*inset);
        float pillWidth=Math.min(90,inner*.42f);
        paint.setColor(color);
        canvas.drawRoundRect(x+inset,y+14,x+inset+pillWidth,y+32,9,9,paint);
        if(kind==Kind.CHATS)
            canvas.drawRoundRect(x+width-inset-pillWidth,y+14,x+width-inset,y+32,9,9,paint);
        bar(canvas,x+inset,y+44,inner*.9f,10);
        bar(canvas,x+inset,y+64,inner*.6f,8);
        if(kind==Kind.INTENTS){
            float radius=Math.min(8,inner/14);
            for(int index=0;index<5;index++)
                canvas.drawCircle(x+width-inset-radius-index*radius*3,y+80,radius,paint);
        }
    }

    private void drawStructure(Canvas canvas,float width,int color){
        boolean overview=kind==Kind.OVERVIEW;
        int lanes=overview?4:3;
        // Phones stack the same groups; wide layouts retain the phase/topology columns.
        int columns=width>=600?lanes:1;
        float gap=16,columnWidth=Math.max(0,(width-32-gap*(columns-1))/columns);
        for(int lane=0;lane<lanes;lane++){
            float x=16+(lane%columns)*(columnWidth+gap);
            float y=20+(lane/columns)*(overview?300:330);
            if(overview){
                paint.setColor(FactoryStyle.CELL);
                canvas.drawRoundRect(x,y,x+columnWidth,y+54,8,8,paint);
                paint.setColor(color);
                bar(canvas,x+12,y+17,20,20);
                bar(canvas,x+42,y+21,Math.max(0,columnWidth-58)*.7f,12);
            }else{
                paint.setColor(color);
                bar(canvas,x+columnWidth*.3f,y+4,columnWidth*.4f,12);
            }
            float top=y+(overview?68:42),inner=Math.max(0,columnWidth-32);
            for(int row=0;row<(overview?2:1);row++){
                float cardY=top+row*110,cardHeight=overview?96:244;
                paint.setColor(FactoryStyle.CELL);
                canvas.drawRoundRect(x,cardY,x+columnWidth,cardY+cardHeight,8,8,paint);
                paint.setColor(color);
                if(overview){
                    bar(canvas,x+16,cardY+16,Math.min(inner,90),16);
                    bar(canvas,x+16,cardY+44,inner*.9f,10);
                    bar(canvas,x+16,cardY+66,inner*.65f,10);
                }else{
                    bar(canvas,x+16,cardY+16,24,24);
                    bar(canvas,x+52,cardY+22,Math.max(0,columnWidth-68)*.8f,12);
                    bar(canvas,x+16,cardY+58,Math.min(inner,100),18);
                    float[] fractions={.85f,.6f,.75f,.5f,.65f};
                    for(int line=0;line<fractions.length;line++)
                        bar(canvas,x+16,cardY+96+line*26,inner*fractions[line],10);
                }
            }
        }
    }
    private void bar(Canvas canvas,float x,float y,float width,float height){
        canvas.drawRoundRect(x,y,x+width,y+height,4,4,paint);
    }
}
