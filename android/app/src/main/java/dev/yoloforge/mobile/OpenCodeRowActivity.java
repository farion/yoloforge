package dev.yoloforge.mobile;

import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.graphics.drawable.Drawable;
import android.os.SystemClock;
import android.widget.TextView;

/** A one-cell spinner prefix, separate from selectable and copied transcript text. */
final class OpenCodeRowActivity extends Drawable {
    private static final int TICK_MS=100;
    private static final int[] TRAIL={0xff7597f4,0xff5672c1,0xff3e5391,0xff2c3c6a,0xff202c4d,0xff1b243d};
    private static final int[] X={0,1,1,1,0,0},Y={0,0,1,2,2,1};
    private final TextView host;
    private final Drawable marker;
    private final Paint paint=new Paint();
    private final Rect visible=new Rect();
    private final int cell;

    private OpenCodeRowActivity(TextView host,Drawable marker){
        this.host=host;this.marker=marker;
        Paint mono=new Paint(host.getPaint());mono.setTypeface(android.graphics.Typeface.MONOSPACE);
        cell=Math.max(1,Math.round(mono.measureText(" ")));
        setBounds(0,0,cell+(marker==null?0:cell+marker.getBounds().width()),
            marker==null?host.getLineHeight():Math.max(host.getLineHeight(),marker.getBounds().height()));
    }

    static void set(TextView host,boolean active){set(host,active,null);}

    static void set(TextView host,boolean active,Drawable marker){
        host.setCompoundDrawablesRelative(active?new OpenCodeRowActivity(host,marker):marker,null,null,null);
        if(marker==null)host.setCompoundDrawablePadding(active?
            host.getCompoundDrawablesRelative()[0].getBounds().width():0);
    }

    static boolean active(TextView host){return host.getCompoundDrawablesRelative()[0] instanceof OpenCodeRowActivity;}

    @Override public void draw(Canvas canvas){
        Rect bounds=getBounds();
        float center=bounds.exactCenterY();
        // TextView centers compound drawables over the whole view; anchor the
        // prefix to the first line even if a command wraps or the log grows.
        var layout=host.getLayout();
        if(layout!=null&&layout.getLineCount()>0){
            float drawableCenter=(host.getHeight()+host.getCompoundPaddingTop()-host.getCompoundPaddingBottom())/2f;
            float lineCenter=host.getBaseline()-layout.getLineBaseline(0)+layout.getLineBottom(0)/2f;
            center+=lineCenter-drawableCenter;
        }
        long now=SystemClock.uptimeMillis();
        int head=(int)((now/TICK_MS)%TRAIL.length);
        float step=Math.min(cell/2f,host.getLineHeight()/3f), radius=step*0.36f;
        for(int i=0;i<TRAIL.length;i++){
            paint.setColor(TRAIL[(head+TRAIL.length-i)%TRAIL.length]);
            float x=bounds.left+cell/2f+(X[i]-0.5f)*step, y=center+(Y[i]-1)*step;
            canvas.drawRect(x-radius,y-radius,x+radius,y+radius,paint);
        }
        if(marker!=null){
            canvas.save();canvas.translate(bounds.left+2*cell,center-marker.getBounds().height()/2f);
            marker.draw(canvas);canvas.restore();
        }
        if(host.isShown()&&host.getWindowVisibility()==TextView.VISIBLE&&host.getLocalVisibleRect(visible))
            host.postInvalidateDelayed(TICK_MS-now%TICK_MS);
    }

    @Override public void setAlpha(int alpha){}
    @Override public void setColorFilter(ColorFilter filter){}
    // Still abstract on Drawable; required even though Android no longer uses it.
    @SuppressWarnings("deprecation")
    @Override public int getOpacity(){return PixelFormat.TRANSLUCENT;}
}
