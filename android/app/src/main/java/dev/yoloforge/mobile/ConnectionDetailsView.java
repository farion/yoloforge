package dev.yoloforge.mobile;

import android.content.Context;
import android.view.Gravity;
import android.view.View;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;
import org.json.JSONObject;

import static dev.yoloforge.mobile.FactoryStyle.*;

final class ConnectionDetailsView {
    private final Context context;
    private final String endpoint;
    private final ImageView server, route;
    private final View link;
    private final TextView status, version, pending, access;

    ConnectionDetailsView(LinearLayout page,String endpoint){
        context=page.getContext();this.endpoint=endpoint;
        LinearLayout graph=new LinearLayout(context);graph.setPadding(0,dp(10),0,dp(16));
        page.addView(graph,new LinearLayout.LayoutParams(-1,-2));
        LinearLayout device=node(graph);
        device.addView(icon(R.drawable.ic_device_mobile,BLUE),new LinearLayout.LayoutParams(dp(42),dp(42)));
        nodeLabel(device,"Dieses Gerät",TEXT);
        nodeLabel(device,"Bereit",BLUE);

        FrameLayout connector=new FrameLayout(context);
        graph.addView(connector,new LinearLayout.LayoutParams(dp(48),dp(42)));
        link=new View(context);
        connector.addView(link,new FrameLayout.LayoutParams(-1,dp(2),Gravity.CENTER));
        route=icon(R.drawable.ic_globe,BLUE);
        route.setContentDescription("Verbindung übers Internet");route.setBackgroundColor(PANEL);
        connector.addView(route,new FrameLayout.LayoutParams(dp(24),dp(24),Gravity.CENTER));

        LinearLayout factory=node(graph);
        server=icon(R.drawable.ic_hard_drives,MUTED);
        factory.addView(server,new LinearLayout.LayoutParams(dp(42),dp(42)));
        nodeLabel(factory,"Factory-Server",TEXT);
        status=nodeLabel(factory,"",MUTED);

        View divider=new View(context);divider.setBackgroundColor(LINE);
        page.addView(divider,new LinearLayout.LayoutParams(-1,dp(1)));
        field(page,"Server",endpoint);
        version=field(page,"Serverversion","");
        pending=field(page,"Offene Zustellungen","");
        access=field(page,"Zugriff","");
        ((View)access.getParent()).setVisibility(View.GONE);
    }

    void render(String caption,int color,boolean active,boolean internet,JSONObject snapshot,Vault vault){
        status.setText(caption);status.setTextColor(color);server.setColorFilter(color);
        link.setBackgroundColor(active?color:LINE);route.setVisibility(internet?View.VISIBLE:View.GONE);
        String serverVersion=IntentFlow.field(snapshot,"server_version");
        version.setText(serverVersion.isEmpty()?"Unbekannt":serverVersion);
        try{
            JSONObject record=vault.get("pending");
            pending.setText(context.getString(R.string.count_value,record!=null&&endpoint.equals(record.optString("base"))?1:0));
        }catch(Exception failure){pending.setText(R.string.value_unknown);}
    }

    void showRole(String role){
        access.setText(role);
        ((View)access.getParent()).setVisibility(View.VISIBLE);
    }

    private LinearLayout node(LinearLayout graph){
        LinearLayout node=new LinearLayout(context);node.setOrientation(LinearLayout.VERTICAL);node.setGravity(Gravity.CENTER_HORIZONTAL);
        graph.addView(node,new LinearLayout.LayoutParams(0,-2,1));
        return node;
    }

    private TextView nodeLabel(LinearLayout node,String caption,int color){
        TextView view=label(context,caption,14,color);view.setGravity(Gravity.CENTER);
        view.setPadding(0,dp(4),0,0);node.addView(view,new LinearLayout.LayoutParams(-1,-2));
        return view;
    }

    private TextView field(LinearLayout page,String caption,String value){
        LinearLayout field=new LinearLayout(context);field.setOrientation(LinearLayout.VERTICAL);
        field.setPadding(0,dp(8),0,dp(8));page.addView(field,new LinearLayout.LayoutParams(-1,-2));
        field.addView(label(context,caption,12,MUTED));
        TextView detail=label(context,value,15,TEXT);detail.setTextIsSelectable(true);field.addView(detail);
        return detail;
    }

    private ImageView icon(int resource,int color){
        ImageView view=new ImageView(context);view.setImageResource(resource);view.setColorFilter(color);return view;
    }

    private int dp(int value){return FactoryStyle.dp(context,value);}
}
