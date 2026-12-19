package dev.yoloforge.mobile;

import android.content.Context;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.widget.HorizontalScrollView;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.util.List;
import java.util.function.Consumer;
import static dev.yoloforge.mobile.FactoryStyle.*;

/** Four compact connection columns; additional runners remain reachable by touch scrolling. */
final class ConnectionHeaderView extends HorizontalScrollView {
    private final LinearLayout row;
    private List<ConnectionHeader.Item> displayed=List.of();
    private Consumer<String> openAction;

    ConnectionHeaderView(Context context){
        super(context);
        setContentDescription("Verbindungsübersicht");
        setHorizontalScrollBarEnabled(true);
        row=new LinearLayout(context);row.setGravity(Gravity.CENTER_VERTICAL);
        addView(row,new LayoutParams(-2,-2));
    }

    @Override protected void onMeasure(int widthMeasureSpec,int heightMeasureSpec){
        int width=MeasureSpec.getSize(widthMeasureSpec)-getPaddingLeft()-getPaddingRight();
        int column=Math.max(1,width/4);
        for(int i=0;i<row.getChildCount();i++){
            LinearLayout.LayoutParams params=(LinearLayout.LayoutParams)row.getChildAt(i).getLayoutParams();
            if(params.width!=column){params.width=column;row.getChildAt(i).setLayoutParams(params);}
        }
        super.onMeasure(widthMeasureSpec,heightMeasureSpec);
    }

    void render(List<ConnectionHeader.Item> items,Consumer<String> open){
        openAction=open;
        if(displayed.equals(items))return;
        displayed=List.copyOf(items);
        row.removeAllViews();
        Context context=getContext();
        for(ConnectionHeader.Item item:items){
            LinearLayout card=new LinearLayout(context);card.setOrientation(LinearLayout.VERTICAL);
            card.setGravity(Gravity.CENTER_HORIZONTAL);
            card.setPadding(dp(context,3),dp(context,4),dp(context,3),dp(context,4));
            card.setMinimumHeight(dp(context,64));
            card.setBackground(interactive(context,0x00000000,4));
            card.setTag(item.key());
            card.setContentDescription(item.hint());card.setTooltipText(item.hint());
            card.setOnClickListener(v->openAction.accept(item.key()));
            ImageView icon=new ImageView(context);icon.setImageResource(item.icon());icon.setColorFilter(item.color());
            card.addView(icon,new LinearLayout.LayoutParams(dp(context,16),dp(context,16)));
            View syncBar=new View(context);
            if(item.sync()!=null)syncBar.setBackground(fill(context,item.sync().color(),2));
            syncBar.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
            LinearLayout.LayoutParams syncParams=new LinearLayout.LayoutParams(dp(context,16),dp(context,4));
            syncParams.topMargin=dp(context,2);syncParams.bottomMargin=dp(context,2);
            card.addView(syncBar,syncParams);
            String[] lines={item.name(),item.detail()};
            int[] colors={item.color(),MUTED};
            for(int i=0;i<lines.length;i++){
                TextView text=label(context,lines[i],i==0?10:9,colors[i]);
                text.setSingleLine(true);text.setEllipsize(TextUtils.TruncateAt.END);
                text.setGravity(Gravity.CENTER);
                card.addView(text,new LinearLayout.LayoutParams(-1,-2));
            }
            row.addView(card,new LinearLayout.LayoutParams(0,-2));
        }
    }
}
