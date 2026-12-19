package dev.yoloforge.mobile;

import org.junit.Test;
import static org.junit.Assert.*;

public class InfoTooltipTest {
    @Test public void keepsOriginalTextAndSkipsEmptySections(){
        var info=new InfoTooltip("Title","**literal**, <data>\nsecond line")
            .section("Details","first\n\nlast").section("Empty"," ");
        assertEquals("Title\n**literal**, <data>\nsecond line\n\nDetails\nfirst\n\nlast",info.plainText());
        assertEquals(1,info.sections().size());
    }

    @Test public void sectionBuilderDoesNotMutateExistingTooltip(){
        var base=new InfoTooltip("Title","Description");
        assertEquals(0,base.sections().size());
        assertEquals(1,base.section("Status","Ready").sections().size());
        assertEquals(0,base.sections().size());
        assertEquals(base,new InfoTooltip("Title","Description"));
    }
}
