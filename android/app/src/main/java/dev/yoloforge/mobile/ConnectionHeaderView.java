package dev.yoloforge.mobile;

import android.content.Context;
import android.view.Gravity;
import android.view.View;
import android.widget.HorizontalScrollView;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.util.List;
import java.util.function.Consumer;
import static dev.yoloforge.mobile.FactoryStyle.*;

/** The desktop connection strip, with touch scrolling instead of hiding entries. */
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

    void render(List<ConnectionHeader.Item> items,Consumer<String> open){
        openAction=open;
        if(displayed.equals(items))return;
        displayed=List.copyOf(items);
        row.removeAllViews();
        Context context=getContext();
        for(ConnectionHeader.Item item:items){
            LinearLayout card=new LinearLayout(context);card.setOrientation(LinearLayout.VERTICAL);
            card.setPadding(dp(context,8),dp(context,6),dp(context,8),dp(context,6));
            card.setMinimumHeight(dp(context,64));
            card.setBackground(interactive(context,0x00000000,4));
            card.setTag(item.key());
            card.setContentDescription(item.hint());card.setTooltipText(item.hint());
            card.setOnClickListener(v->openAction.accept(item.key()));
            LinearLayout title=new LinearLayout(context);title.setGravity(Gravity.CENTER_VERTICAL);
            ImageView icon=new ImageView(context);icon.setImageResource(item.icon());icon.setColorFilter(item.color());
            title.addView(icon,new LinearLayout.LayoutParams(dp(context,20),dp(context,20)));
            TextView name=label(context,item.name(),12,item.color());name.setSingleLine(true);
            LinearLayout.LayoutParams nameParams=new LinearLayout.LayoutParams(-2,-2);nameParams.setMarginStart(dp(context,6));
            title.addView(name,nameParams);card.addView(title);
            TextView detail=label(context,item.detail(),11,MUTED);detail.setSingleLine(true);card.addView(detail);
            if(item.sync()!=null){
                View bar=new View(context);bar.setBackgroundColor(item.sync().color());
                LinearLayout.LayoutParams barParams=new LinearLayout.LayoutParams(-1,dp(context,3));
                barParams.topMargin=dp(context,4);card.addView(bar,barParams);
            }
            LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(-2,-2);params.setMarginEnd(dp(context,8));
            row.addView(card,params);
        }
    }
}
