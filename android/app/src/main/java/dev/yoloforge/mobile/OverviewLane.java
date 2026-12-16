package dev.yoloforge.mobile;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.text.TextUtils;
import android.view.Gravity;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import androidx.core.view.ViewCompat;
import java.util.function.IntConsumer;

import static dev.yoloforge.mobile.FactoryStyle.*;

final class OverviewLane extends FrameLayout {
    // Keep the peek smaller than the half-gap: at rest the viewport cuts the
    // connection, not the next title or a tappable part of the next lane.
    static final int PAGE_PEEK = 12;
    private static final int VISIBLE_CARDS = 20;
    private static final int HALF_GAP = 20;
    private static final int TOP = 12;
    private static final int HEADER_HEIGHT = 54;
    private static final int CONNECTOR = 0xff687484;

    final ScrollView scroll;
    final LinearLayout cards;
    private final TextView heading;
    private final String title;
    private final boolean before, after;
    private final Paint connector = new Paint(Paint.ANTI_ALIAS_FLAG);

    public OverviewLane(Context context) {
        this(context,"",R.drawable.ic_pulse,false,false);
    }

    OverviewLane(Context context, String title, int icon, boolean before, boolean after) {
        super(context);
        this.title = title;
        this.before = before;
        this.after = after;
        setWillNotDraw(false);
        connector.setColor(CONNECTOR);
        connector.setStrokeWidth(dp(context,2));

        LinearLayout column = new LinearLayout(context);
        column.setOrientation(LinearLayout.VERTICAL);
        LayoutParams columnParams = new LayoutParams(-1,-1);
        columnParams.setMargins(dp(context,HALF_GAP),dp(context,TOP),dp(context,HALF_GAP),0);
        addView(column,columnParams);

        heading = label(context,"",15,TEXT);
        heading.setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
        heading.setSingleLine(true);
        heading.setEllipsize(TextUtils.TruncateAt.END);
        heading.setBackground(outlined(context,FLOW_HEADER,10,LINE));
        heading.setPaddingRelative(dp(context,12),0,dp(context,12),0);
        var symbol = context.getDrawable(icon).mutate();
        symbol.setTint(TEXT);
        symbol.setBounds(0,0,dp(context,20),dp(context,20));
        heading.setCompoundDrawablesRelative(symbol,null,null,null);
        heading.setCompoundDrawablePadding(dp(context,8));
        ViewCompat.setAccessibilityHeading(heading,true);
        LinearLayout.LayoutParams headerParams = new LinearLayout.LayoutParams(-1,dp(context,HEADER_HEIGHT));
        headerParams.bottomMargin = dp(context,16);
        column.addView(heading,headerParams);

        scroll = new ScrollView(context);
        scroll.setFillViewport(true);
        column.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
        cards = new LinearLayout(context);
        cards.setOrientation(LinearLayout.VERTICAL);
        cards.setPadding(0,0,0,dp(context,14));
        scroll.addView(cards);
    }

    void setCount(int count, int limit) {
        heading.setText(limit>0
            ?getContext().getString(R.string.overview_lane_count_limit,title,count,limit)
            :getContext().getString(R.string.overview_lane_count,title,count));
    }

    void setCards(int count, boolean expanded, IntConsumer addCard, Runnable toggle) {
        cards.removeAllViews();
        int shown = expanded ? count : Math.min(count,VISIBLE_CARDS);
        for (int i=0;i<shown;i++) addCard.accept(i);
        if (count>VISIBLE_CARDS) {
            Context context = getContext();
            String label = expanded ? context.getString(R.string.overview_show_less)
                : context.getResources().getQuantityString(R.plurals.overview_more_intents,count-shown,count-shown);
            var button = button(context,label,false);
            button.setOnClickListener(v->toggle.run());
            cards.addView(button,new LinearLayout.LayoutParams(-1,-2));
        }
    }

    @Override protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        float y = dp(getContext(),TOP) + dp(getContext(),HEADER_HEIGHT) * .5f;
        int gap = dp(getContext(),HALF_GAP);
        if (before) canvas.drawLine(0,y,gap,y,connector);
        if (after) canvas.drawLine(getWidth()-gap,y,getWidth(),y,connector);
    }

    @Override protected void dispatchDraw(Canvas canvas) {
        super.dispatchDraw(canvas);
        if (before) {
            float y = heading.getHeight() * .5f + dp(getContext(),TOP);
            canvas.drawCircle(dp(getContext(),HALF_GAP),y,dp(getContext(),3),connector);
        }
    }
}
