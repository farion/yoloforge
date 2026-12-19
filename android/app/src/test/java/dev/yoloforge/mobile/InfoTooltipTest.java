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

    @Test public void componentSectionsKeepAllDetailsAndSkipEmptyGroups(){
        var info=new InfoTooltip("Runner","v1.2.3",java.util.List.of(),
            new InfoTooltip.Component("Online",0,"Sync aktuell",
                java.util.List.of("CPU 12 %","RAM 98 MiB"),"Reviewer","Example notice"));
        assertEquals(java.util.List.of("Sync","Ressourcen","Aktivität","Hinweise"),
            info.componentSections().stream().map(InfoTooltip.Section::title).toList());
        assertEquals("Runner\nOnline\nv1.2.3\n\nSync\nSync aktuell\n\nRessourcen\nCPU 12 %\nRAM 98 MiB\n\nAktivität\nReviewer\n\nHinweise\nExample notice",
            info.plainText());
        var empty=new InfoTooltip("Factory","v1.2.3",java.util.List.of(),
            new InfoTooltip.Component("Online",0,"",java.util.List.of(),"",""));
        assertTrue(empty.componentSections().isEmpty());
        assertEquals("Factory\nOnline\nv1.2.3",empty.plainText());
    }
}
