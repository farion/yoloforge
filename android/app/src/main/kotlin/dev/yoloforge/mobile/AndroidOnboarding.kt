package dev.yoloforge.mobile

import android.graphics.BitmapFactory
import android.util.Log
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
internal fun LoginScreen(form: LoginFormState, submit: () -> Unit, cancel: () -> Unit) {
    val assets = LocalContext.current.assets
    val artwork by
        produceState<ImageBitmap?>(null, assets) {
            value =
                withContext(Dispatchers.IO) {
                    try {
                        assets.open("onboarding/connect-factory.png").use {
                            BitmapFactory.decodeStream(it)?.asImageBitmap()
                        }
                    } catch (failure: IOException) {
                        Log.w("YoloForge", "Factory artwork could not be loaded", failure)
                        null
                    }
                }
        }
    OnboardingScreen(
        form,
        submit,
        cancel,
        artwork,
        noticeColor = { kind ->
            when (kind) {
                LoginNoticeKind.WORKING -> FactoryStyle.BLUE
                LoginNoticeKind.WAITING -> FactoryStyle.AMBER
                LoginNoticeKind.ERROR -> FactoryStyle.RED
                LoginNoticeKind.NONE -> FactoryStyle.MUTED
            }
        },
        statusIcon = { painterResource(FactoryStyle.statusIcon(it)) },
    )
}
