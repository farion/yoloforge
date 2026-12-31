package dev.yoloforge.mobile

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope

/** Volatile read state only: no saved state, writes, credentials or automatic retries. */
internal class ProjectValuesViewModel : ViewModel() {
    val loader = ProjectValuesLoader(viewModelScope)
}
