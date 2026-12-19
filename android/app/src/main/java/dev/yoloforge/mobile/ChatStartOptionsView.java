package dev.yoloforge.mobile;

import android.content.Context;
import android.view.Gravity;
import android.view.View;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.Spinner;
import android.widget.TextView;
import java.util.List;

/** Native, visibly labelled controls for the first turn of a chat. */
final class ChatStartOptionsView extends LinearLayout {
    ChatStartOptionsView(Context context){
        super(context);
        setOrientation(VERTICAL);
    }

    Spinner picker(String title,List<String> items){
        Spinner picker=new Spinner(getContext(),Spinner.MODE_DROPDOWN);
        ArrayAdapter<String> adapter=new ArrayAdapter<>(getContext(),android.R.layout.simple_spinner_item,items);
        adapter.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
        picker.setAdapter(adapter);
        field(title,picker);
        return picker;
    }

    void runner(String name){
        TextView value=new TextView(getContext());
        value.setText(name);
        value.setGravity(Gravity.CENTER_VERTICAL);
        field("Runner",value);
    }

    void mcps(Runnable open){
        // A button opens a multi-select dialog, but uses the same native dropdown
        // surface as the single-select spinners instead of a raised action button.
        Button picker=new Button(getContext(),null,android.R.attr.spinnerStyle);
        picker.setText(R.string.select_mcps);
        picker.setAllCaps(false);
        picker.setGravity(Gravity.START|Gravity.CENTER_VERTICAL);
        picker.setOnClickListener(v->open.run());
        field(getContext().getString(R.string.session_mcps),picker);
    }

    private void field(String title,View control){
        LinearLayout group=new LinearLayout(getContext());
        group.setOrientation(VERTICAL);
        TextView label=new TextView(getContext());
        label.setTextAppearance(android.R.style.TextAppearance_Material_Small);
        label.setText(title);
        control.setId(View.generateViewId());
        control.setContentDescription(title);
        label.setLabelFor(control.getId());
        group.addView(label,new LayoutParams(-1,-2));
        control.setMinimumHeight(FactoryStyle.dp(getContext(),48));
        LayoutParams valueParams=new LayoutParams(-1,-2);
        valueParams.topMargin=FactoryStyle.dp(getContext(),4);
        group.addView(control,valueParams);
        LayoutParams groupParams=new LayoutParams(-1,-2);
        groupParams.bottomMargin=FactoryStyle.dp(getContext(),16);
        addView(group,groupParams);
    }
}
