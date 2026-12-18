package dev.yoloforge.mobile;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;
import org.json.JSONObject;

final class ProviderUsageView {
    static View row(Context context,JSONObject data,boolean online,String error){
        long now=System.currentTimeMillis();
        Double remaining=ProviderUsage.remaining(data,now,online);
        LinearLayout row=new LinearLayout(context);row.setOrientation(LinearLayout.VERTICAL);
        row.setMinimumHeight(FactoryStyle.dp(context,44));
        int inset=FactoryStyle.dp(context,4);
        row.setPadding(0,inset,0,inset);
        LinearLayout labels=new LinearLayout(context);
        TextView name=new TextView(context);
        android.text.SpannableString caption=new android.text.SpannableString(ProviderUsage.rowLabel(data));
        int providerStart=data.optString("name").length();
        if(caption.length()>providerStart){
            caption.setSpan(new android.text.style.ForegroundColorSpan(FactoryStyle.MUTED),
                providerStart,caption.length(),android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            caption.setSpan(new android.text.style.RelativeSizeSpan(11f/13f),
                providerStart,caption.length(),android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
        name.setText(caption);name.setTextColor(FactoryStyle.TEXT);
        name.setTextSize(13);name.setSingleLine(true);name.setEllipsize(android.text.TextUtils.TruncateAt.END);
        labels.addView(name,new LinearLayout.LayoutParams(0,-2,1));
        String countdown=ProviderUsage.resetCountdown(data,now,online);
        if(countdown!=null){
            TextView reset=new TextView(context);reset.setText(countdown);reset.setTextSize(12);
            reset.setTextColor(FactoryStyle.MUTED);reset.setAlpha(0.7f);reset.setSingleLine(true);
            LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(-2,-2);
            params.setMarginStart(FactoryStyle.dp(context,12));params.setMarginEnd(FactoryStyle.dp(context,10));
            labels.addView(reset,params);
        }
        TextView percent=new TextView(context);percent.setTextColor(FactoryStyle.MUTED);percent.setTextSize(12);
        percent.setText(remaining==null?"—":String.format(java.util.Locale.getDefault(),"%.0f %%",remaining));
        labels.addView(percent,new LinearLayout.LayoutParams(-2,-2));
        row.addView(labels,new LinearLayout.LayoutParams(-1,-2));
        View gap=new View(context);row.addView(gap,new LinearLayout.LayoutParams(-1,FactoryStyle.dp(context,8)));
        row.addView(new Bar(context,remaining,ProviderUsage.remainingTimeFraction(data,now,online)),
            new LinearLayout.LayoutParams(-1,FactoryStyle.dp(context,10)));
        String details=ProviderUsage.details(data,online,now)+(error==null?"":"\n"+error);
        row.setTooltipText(details);row.setContentDescription(details);
        row.setOnClickListener(view->new android.app.AlertDialog.Builder(context)
            .setTitle(data.optString("name")).setMessage(details).setPositiveButton("OK",null).show());
        return row;
    }
    private static final class Bar extends View {
        private final Double remaining;
        private final Double timeRemaining;
        private final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);
        Bar(Context context,Double remaining,Double timeRemaining){
            super(context);this.remaining=remaining;this.timeRemaining=timeRemaining;
        }
        @Override protected void onDraw(Canvas canvas){
            float radius=FactoryStyle.dp(getContext(),2);
            float top=getHeight()/2f-radius,bottom=getHeight()/2f+radius;
            paint.setColor(remaining==null?0xff656b76:0xff343b48);
            canvas.drawRoundRect(0,top,getWidth(),bottom,radius,radius,paint);
            if(remaining!=null&&remaining>0){
                paint.setColor(remaining<=5?FactoryStyle.RED:remaining<=20?FactoryStyle.AMBER:FactoryStyle.GREEN);
                canvas.drawRoundRect(0,top,getWidth()*remaining.floatValue()/100f,bottom,radius,radius,paint);
            }
            if(timeRemaining!=null){
                paint.setColor(FactoryStyle.TEXT);
                paint.setStrokeWidth(FactoryStyle.dp(getContext(),1));
                float x=getWidth()*timeRemaining.floatValue();
                canvas.drawLine(x,0,x,getHeight(),paint);
            }
        }
    }
}
