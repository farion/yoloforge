package dev.yoloforge.mobile;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.graphics.Typeface;
import android.view.Gravity;
import android.view.animation.AlphaAnimation;
import android.view.animation.Animation;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;

import static dev.yoloforge.mobile.FactoryStyle.*;

/** A single scrollable list; lines share its coordinates and move with the cards. */
final class InfrastructureView extends LinearLayout {
    private final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);
    private final RectF arc=new RectF();
    private final List<LinearLayout> cards=new ArrayList<>();
    private List<Infrastructure.Node> nodes=List.of();
    private List<Rail> rails=List.of();
    private final float radius;

    InfrastructureView(Context context) {
        super(context);
        setOrientation(VERTICAL);
        // The wiring gutter is physically on the right, even in RTL locales.
        setLayoutDirection(LAYOUT_DIRECTION_LTR);
        setWillNotDraw(false);
        radius=dp(context,4);
    }

    void show(List<Infrastructure.Node> nodes,Consumer<Infrastructure.Node> open) {
        List<Infrastructure.Node> old=this.nodes;
        this.nodes=nodes;
        if(old.size()==nodes.size()){
            int i=0;
            while(i<nodes.size()&&old.get(i).sameDisplay(nodes.get(i)))i++;
            if(i==nodes.size())return; // Do not recreate focused cards for a heartbeat alone.
        }
        cards.clear();removeAllViews();
        Context context=getContext();
        Infrastructure.Kind previous=null;
        for(var node:nodes){
            Infrastructure.Kind group=node.kind()==Infrastructure.Kind.THIS_DEVICE?Infrastructure.Kind.CLIENT:node.kind();
            if(group!=previous){
                TextView heading=label(context,switch(group){
                    case SERVER -> "Factory";
                    case RUNNER -> "Runner";
                    default -> "Clients";
                },13,MUTED);
                if(android.os.Build.VERSION.SDK_INT>=28)heading.setAccessibilityHeading(true);
                LayoutParams params=new LayoutParams(-1,-2);params.bottomMargin=dp(context,6);
                addView(heading,params);previous=group;
            }
            LinearLayout card=new LinearLayout(context);
            card.setOrientation(VERTICAL);card.setLayoutDirection(LAYOUT_DIRECTION_LOCALE);
            card.setBackground(interactive(context,tileFill(CELL),8));
            int inset=dp(context,12);
            card.setPadding(inset,inset,inset,inset);
            int index=cards.size();
            card.setFocusable(true);card.setOnClickListener(v->open.accept(this.nodes.get(index)));
            if(android.os.Build.VERSION.SDK_INT>=28)card.setScreenReaderFocusable(true);
            LayoutParams params=new LayoutParams(-1,-2);params.gravity=Gravity.START;params.bottomMargin=dp(context,12);
            addView(card,params);cards.add(card);

            LinearLayout header=new LinearLayout(context);header.setGravity(Gravity.CENTER_VERTICAL);
            ImageView icon=new ImageView(context);icon.setImageResource(node.icon());icon.setColorFilter(node.working()?BLUE:node.color());
            icon.setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
            LayoutParams iconParams=new LayoutParams(dp(context,20),dp(context,20));iconParams.setMarginEnd(dp(context,8));
            header.addView(icon,iconParams);
            if(node.working()&&ValueAnimator.areAnimatorsEnabled()){
                AlphaAnimation pulse=new AlphaAnimation(1f,.44f);
                pulse.setDuration(700);
                pulse.setRepeatMode(Animation.REVERSE);
                pulse.setRepeatCount(Animation.INFINITE);
                icon.startAnimation(pulse);
            }
            TextView title=label(context,node.title(),16,TEXT);title.setTypeface(Typeface.DEFAULT,Typeface.BOLD);
            header.addView(title,new LayoutParams(0,-2,1));
            card.addView(header,new LayoutParams(-1,-2));
            TextView status=label(context,node.status(),14,node.color());
            LayoutParams statusParams=new LayoutParams(-1,-2);statusParams.topMargin=dp(context,4);
            card.addView(status,statusParams);
            for(String fact:node.facts())if(!fact.isBlank())card.addView(label(context,fact,13,MUTED),new LayoutParams(-1,-2));
        }
        if(previous!=Infrastructure.Kind.RUNNER){
            addView(label(context,"Runner",13,MUTED));
            addView(label(context,"Keine Runner gemeldet.",14,MUTED));
        }
        invalidate();
    }

    @Override protected void onMeasure(int widthSpec,int heightSpec){
        int width=MeasureSpec.getSize(widthSpec);
        for(LinearLayout card:cards)card.getLayoutParams().width=width*2/3;
        super.onMeasure(widthSpec,heightSpec);
    }

    private record Branch(float y,int color) {}
    private record Rail(float x,float startY,int color,float endY,List<Branch> branches) {}

    @Override protected void onLayout(boolean changed,int left,int top,int right,int bottom){
        super.onLayout(changed,left,top,right,bottom);
        if(cards.size()<2){rails=List.of();return;}
        LinearLayout server=cards.get(0);
        List<Branch> endpoints=new ArrayList<>();
        for(int i=1;i<cards.size();i++){
            LinearLayout card=cards.get(i);
            endpoints.add(new Branch((card.getTop()+card.getBottom())/2f,nodes.get(i).linkColor()));
        }
        rails=route(server.getRight(),getWidth(),server.getTop(),server.getBottom(),dp(getContext(),13),endpoints);
    }

    private static List<Rail> route(float left,float right,float top,float bottom,float pitch,List<Branch> endpoints){
        int count=Math.min(endpoints.size(),Math.max(1,(int)((right-left)/pitch)-1));
        count=Math.min(count,Math.max(1,(int)((bottom-top)/pitch)-1));
        List<Rail> result=new ArrayList<>();
        for(int i=0;i<count;i++){
            // When the gutter fills up, bundle only the excess branches on the outermost rail.
            List<Branch> branches=endpoints.subList(i,i==count-1?endpoints.size():i+1);
            float x=left+(right-left)*(i+1)/(count+1);
            float y=top+(bottom-top)*(i+1)/(count+1);
            int color=branches.size()==1?branches.get(0).color():MUTED;
            result.add(new Rail(x,y,color,branches.get(branches.size()-1).y(),branches));
        }
        return result;
    }

    @Override protected void dispatchDraw(Canvas canvas){
        super.dispatchDraw(canvas);
        if(rails.isEmpty())return;
        float left=cards.get(0).getRight();
        float stroke=dp(getContext(),2);
        paint.setStyle(Paint.Style.STROKE);paint.setStrokeWidth(stroke);
        for(Rail rail:rails){
            paint.setColor(rail.color());canvas.drawLine(rail.x(),rail.startY(),rail.x(),rail.endY(),paint);
        }
        for(Rail rail:rails){
            connector(canvas,left,rail.x(),rail.startY(),rail.color(),stroke);
            for(Branch branch:rail.branches())connector(canvas,left,rail.x(),branch.y(),branch.color(),stroke);
        }
        paint.setStyle(Paint.Style.FILL);
        for(Rail rail:rails){
            paint.setColor(rail.color());canvas.drawCircle(left,rail.startY(),radius*0.7f,paint);
            for(Branch branch:rail.branches()){
                paint.setColor(branch.color());canvas.drawCircle(left,branch.y(),radius*0.7f,paint);
                if(branch.y()<rail.endY())canvas.drawCircle(rail.x(),branch.y(),radius*0.65f,paint);
            }
        }
    }

    private void connector(Canvas canvas,float left,float right,float y,int color,float stroke){
        float start=left;
        for(Rail other:rails){
            float cross=other.x();
            if(cross>=right)break;
            if(y<=other.startY()||y>=other.endY())continue; // Endpoints are corners, not crossings.
            paint.setColor(color);canvas.drawLine(start,y,cross-radius,y,paint);
            arc.set(cross-radius,y-radius,cross+radius,y+radius);
            // A narrow outline in the gutter color makes the bridge distinct from the line below it.
            paint.setColor(PANEL);paint.setStrokeWidth(stroke+dp(getContext(),3));
            canvas.drawArc(arc,180,180,false,paint);
            paint.setColor(color);paint.setStrokeWidth(stroke);
            canvas.drawArc(arc,180,180,false,paint);
            start=cross+radius;
        }
        paint.setColor(color);canvas.drawLine(start,y,right,y,paint);
    }
}
