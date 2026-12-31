package dev.yoloforge.mobile

/** Packed ARGB colors shared by Compose and native views. */
object FactoryColors {
    const val PANEL: Int = 0xff16191f.toInt()
    const val SHELL: Int = 0xff13161c.toInt()
    const val INPUT: Int = 0xff12151b.toInt()
    const val CELL: Int = 0xff1b1f27.toInt()
    const val HINT: Int = 0xff747c8a.toInt()
    const val CONTROL: Int = 0xff2a303b.toInt()
    const val SELECTED: Int = 0xff1e3045.toInt()
    const val PRIMARY: Int = 0xff2d70b4.toInt()
    const val LINE: Int = 0xff2c323e.toInt()
    const val TEXT: Int = 0xffe7eaf0.toInt()
    const val MUTED: Int = 0xffadb4c0.toInt()
    const val BLUE: Int = 0xff368be7.toInt()
    const val GREEN: Int = 0xff5dcb89.toInt()
    const val AMBER: Int = -0xb41ac
    const val RED: Int = 0xfff8746b.toInt()
    const val PURPLE: Int = -0x4b7015
    const val PETROL: Int = 0xff41adb5.toInt()
    const val FLOW_HEADER: Int = -0xe2ddd5
    const val FLOW_CARD: Int = -0xdfccb5
    const val SUBAGENT_BACKGROUND: Int = -0xeedcdd
    const val SUBAGENT_ACCENT: Int = -0xb04361

    fun tileFill(opaqueColor: Int): Int = (opaqueColor and 0x00ffffff) or -0x34000000

    fun pillFill(color: Int): Int {
        // Same opaque light card-pill fill as desktop, regardless of its surface.
        return (-0x1000000 or
            (((color shr 16 and 255) * 45 + (FLOW_CARD shr 16 and 255) * 55) / 100 shl 16) or
            (((color shr 8 and 255) * 45 + (FLOW_CARD shr 8 and 255) * 55) / 100 shl 8) or
            ((color and 255) * 45 + (FLOW_CARD and 255) * 55) / 100)
    }
}
