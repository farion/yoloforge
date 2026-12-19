package dev.yoloforge.mobile;

import android.content.Context;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

/** A scrollable transcript with a jump action that does not take up transcript space. */
final class ConversationViewport extends FrameLayout {
    final TranscriptScroll scroll;
    private final Button latest;
    private final TextView promptHint;
    private final ContentSkeleton loading;
    final LinearLayout startPanel;

    ConversationViewport(Context context){
        super(context);
        scroll=new TranscriptScroll(context);
        addView(scroll,new LayoutParams(-1,-1));
        loading=new ContentSkeleton(context,ContentSkeleton.Kind.HISTORY);
        loading.setVisibility(View.VISIBLE);
        addView(loading,new LayoutParams(-1,FactoryStyle.dp(context,144),Gravity.TOP));
        promptHint=FactoryStyle.label(context,"Starte mit prompten ...",14,FactoryStyle.MUTED);
        promptHint.setGravity(Gravity.CENTER);
        startPanel=new LinearLayout(context);
        startPanel.setOrientation(LinearLayout.VERTICAL);
        startPanel.setGravity(Gravity.CENTER_HORIZONTAL);
        startPanel.setVisibility(View.GONE);
        startPanel.addView(promptHint,new LinearLayout.LayoutParams(-1,-2));
        addView(startPanel,new LayoutParams(-1,-2,Gravity.CENTER));
        latest=FactoryStyle.button(context,"Zum aktuellsten Eintrag",false);
        latest.setVisibility(View.INVISIBLE);
        latest.setElevation(FactoryStyle.dp(context,4));
        LayoutParams overlay=new LayoutParams(-2,-2,Gravity.BOTTOM|Gravity.CENTER_HORIZONTAL);
        overlay.bottomMargin=FactoryStyle.dp(context,8);
        addView(latest,overlay);
        latest.setOnClickListener(v->scroll.smoothScrollTo(0,scroll.endOffset()));
        showLoading(true);
    }

    void showPromptHint(boolean show){
        startPanel.setVisibility(show&&loading.getVisibility()!=View.VISIBLE?View.VISIBLE:View.GONE);
    }

    void showLoading(boolean show){
        loading.setVisibility(show?View.VISIBLE:View.GONE);
        // Keep the transcript's layout/scroll position, but never draw it beneath the skeleton.
        scroll.setVisibility(show?View.INVISIBLE:View.VISIBLE);
        scroll.updatePosition();
        if(show)showPromptHint(false);
    }

    final class TranscriptScroll extends ScrollView {
        private boolean following=true,layingOut;

        TranscriptScroll(Context context){super(context);setFillViewport(true);}

        void jumpToEnd(){
            scrollTo(0,endOffset());
            following=true;
        }

        void pauseFollowing(){following=false;}

        private int endOffset(){
            View content=getChildAt(0);
            return content==null?0:Math.max(0,content.getHeight()-getHeight()+getPaddingTop()+getPaddingBottom());
        }

        @Override protected void onLayout(boolean changed,int left,int top,int right,int bottom){
            // Use the scroll state from before the layout, not the new (possibly larger) range.
            layingOut=true;
            super.onLayout(changed,left,top,right,bottom);
            if(following)scrollTo(0,endOffset());
            layingOut=false;
            updatePosition();
        }

        @Override protected void onScrollChanged(int x,int y,int oldX,int oldY){
            super.onScrollChanged(x,y,oldX,oldY);
            if(!layingOut)updatePosition();
        }

        private void updatePosition(){
            following=getScrollY()>=endOffset();
            if(latest!=null)latest.setVisibility(following||loading.getVisibility()==View.VISIBLE?View.INVISIBLE:View.VISIBLE);
        }
    }
}
