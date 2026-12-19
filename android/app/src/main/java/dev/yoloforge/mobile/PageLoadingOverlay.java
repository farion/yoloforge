package dev.yoloforge.mobile;

import android.graphics.Rect;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.widget.ProgressBar;
import java.util.IdentityHashMap;
import java.util.Map;

/** Blocks everything below the header while keeping only its Back action available. */
@android.annotation.SuppressLint("ViewConstructor") // Programmatic overlay requires its owning views.
final class PageLoadingOverlay extends FrameLayout {
    private final FrameLayout frame;
    private final View surface,header,back;
    private final Map<View,Boolean> enabled=new IdentityHashMap<>();
    private final View.OnLayoutChangeListener bounds=(v,l,t,r,b,ol,ot,or,ob)->position();
    private final android.view.ViewTreeObserver.OnPreDrawListener availability=this::enforceHeader;

    PageLoadingOverlay(FrameLayout frame,View surface,View header,View back){
        this(frame,surface,header,back,null);
    }

    PageLoadingOverlay(FrameLayout frame,View surface,View header,View back,ContentSkeleton.Kind kind){
        super(frame.getContext());
        this.frame=frame;this.surface=surface;this.header=header;this.back=back;
        disable(header,back);
        setBackgroundColor(kind==null?0x99000000:FactoryStyle.PANEL);setClickable(true);
        if(kind==null){
            ProgressBar spinner=new ProgressBar(getContext());spinner.setContentDescription(getContext().getString(R.string.content_loading));
            addView(spinner,new LayoutParams(FactoryStyle.dp(getContext(),40),FactoryStyle.dp(getContext(),40),Gravity.CENTER));
        }else{
            addView(new ContentSkeleton(getContext(),kind),new LayoutParams(LayoutParams.MATCH_PARENT,LayoutParams.MATCH_PARENT));
        }
        frame.addView(this,new LayoutParams(0,0));
        surface.addOnLayoutChangeListener(bounds);
        header.getViewTreeObserver().addOnPreDrawListener(availability);
        position();
    }

    private boolean enforceHeader(){disable(header,back);return true;}

    private void disable(View view,View back){
        if(view==back)return;
        if(view.isClickable()||view.isFocusable()){enabled.putIfAbsent(view,view.isEnabled());view.setEnabled(false);}
        if(view instanceof ViewGroup group)
            for(int i=0;i<group.getChildCount();i++)disable(group.getChildAt(i),back);
    }

    private void position(){
        Rect rect=new Rect();surface.getDrawingRect(rect);frame.offsetDescendantRectToMyCoords(surface,rect);
        int top=header.getBottom()+FactoryStyle.dp(getContext(),1);
        LayoutParams params=(LayoutParams)getLayoutParams();
        params.width=surface.getWidth();params.height=Math.max(0,surface.getHeight()-top);
        params.leftMargin=rect.left-frame.getPaddingLeft();params.topMargin=rect.top+top-frame.getPaddingTop();
        setLayoutParams(params);
    }

    void dismiss(){
        surface.removeOnLayoutChangeListener(bounds);
        if(header.getViewTreeObserver().isAlive())header.getViewTreeObserver().removeOnPreDrawListener(availability);
        frame.removeView(this);
        enabled.forEach(View::setEnabled);enabled.clear();
    }

    // Keep consuming touches when actionAvailability disables this view for its tooltip.
    @Override public boolean onTouchEvent(MotionEvent event){
        if(event.getAction()==MotionEvent.ACTION_UP)performClick();
        return true;
    }
    @Override public boolean performClick(){super.performClick();return true;}
}
