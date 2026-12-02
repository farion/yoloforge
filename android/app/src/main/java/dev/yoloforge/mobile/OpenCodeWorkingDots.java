package dev.yoloforge.mobile;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.os.SystemClock;
import android.view.View;

/** The eight-dot OpenCode wave, matching the timing and colors of the desktop indicator. */
final class OpenCodeWorkingDots extends View {
    private static final int COUNT=8;
    private static final int[] TRAIL={0xff7597f4,0xff5672c1,0xff3e5391,0xff2c3c6a,0xff202c4d,0xff1b243d};
    private final Paint paint=new Paint();
    private final float unit=getResources().getDisplayMetrics().density;

    OpenCodeWorkingDots(Context context){
        super(context);
        setContentDescription("OpenCode arbeitet");
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_YES);
        setBackgroundColor(android.graphics.Color.BLACK);
    }

    @Override protected void onDraw(Canvas canvas){
        super.onDraw(canvas);
        final int pass=(COUNT+TRAIL.length-1)*50, turn=pass+220;
        int phase=(int)(SystemClock.uptimeMillis()%(turn+pass+450));
        boolean right=phase<turn;
        int elapsed=right?phase:phase-turn, head=elapsed/50;
        float fade=1f-0.35f*Math.max(0,elapsed-pass)/(right?220:450);
        for(int i=0;i<COUNT;i++){
            int age=head-(right?i:COUNT-1-i);
            boolean lit=age>=0&&age<TRAIL.length;
            if(lit)paint.setColor(TRAIL[age]);else paint.setARGB(255,(int)(48*fade),(int)(64*fade),(int)(102*fade));
            float x=(14+10*i)*unit, y=getHeight()/2f, radius=(lit?4f:1.5f)*unit;
            canvas.drawRect(x-radius,y-radius,x+radius,y+radius,paint);
        }
        if(isShown()&&getWindowVisibility()==VISIBLE)postInvalidateDelayed(50);
    }
}
