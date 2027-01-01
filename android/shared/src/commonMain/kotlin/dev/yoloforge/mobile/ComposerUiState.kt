package dev.yoloforge.mobile

data class ComposerAttachment(
    val id: Int,
    val name: String,
    val data: String = "",
    val originalSelected: Boolean? = null,
)

data class ComposerUiState(
    val answering: Boolean = false,
    val editable: Boolean = true,
    val blocked: String? = null,
    val sendLabel: String = "Senden",
    val actionDescription: String = "Prompt senden",
    val attachVisible: Boolean = true,
    val attachLabel: String = "Bilder und Dateien hinzufügen",
    val attachBlocked: String? = null,
    val deliveryMenu: Boolean = false,
    val intentImplementation: Boolean = false,
    val defaultDelivery: String = "queue",
    val images: List<ComposerAttachment> = emptyList(),
    val files: List<ComposerAttachment> = emptyList(),
    val attachmentsEditable: Boolean = true,
)
