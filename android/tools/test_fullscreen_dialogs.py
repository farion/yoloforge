"""Full-screen dialog routing, shared dismissal and footer placement contracts."""
from pathlib import Path
import unittest

SOURCES = Path(__file__).resolve().parents[1] / "app/src/main/kotlin/dev/yoloforge/mobile"


def source(name):
    return (SOURCES / (name + ".kt")).read_text(encoding="utf-8")


class FullscreenDialogsTest(unittest.TestCase):
    def test_ui_tests_pin_espresso_with_public_input_manager_access(self):
        gradle = (Path(__file__).resolve().parents[1] / "app/build.gradle").read_text(encoding="utf-8")
        self.assertIn("androidTestImplementation 'androidx.test.espresso:espresso-core:3.7.0'", gradle)

    def test_dialog_routes_share_header_and_system_back_callback(self):
        screens = source("ActivityScreens")
        self.assertIn('screen(title, true, close, project, dialog = true)', screens)
        self.assertIn('backNavigation.detail(back)', screens)
        self.assertIn('}, dialog)', screens)
        header = source("ActivityHeader")
        self.assertIn('if (dialog) button(R.drawable.ic_x, "Schließen", backAction)', header)

    def test_connection_settings_and_all_runner_entries_use_dialog_routes(self):
        settings = source("ActivitySettings")
        self.assertRegex(settings, r'dialogScreen\(\s*"Factory-Verbindung"')
        self.assertIn('dialogScreen("App-Einstellungen", close)', settings)
        infrastructure = source("ActivityInfrastructure")
        self.assertIn('dialogScreen("Runner", back ?: Runnable { showSection() })', infrastructure)
        self.assertIn('this.openInfrastructureNode(node!!)', infrastructure)
        self.assertIn('openInfrastructureNode(it, Runnable { showSection() })', source("ActivityDrawerData"))
        self.assertIn('openInfrastructureNode(Infrastructure.runner(', source("ActivitySync"))

    def test_release_close_guard_and_bottom_action(self):
        editor = source("ActivityReleases").split('internal fun MainActivity.releaseEditor(', 1)[1]
        editor = editor.split('internal fun MainActivity.releaseText(', 1)[0]
        self.assertIn('dialogScreen("Release starten", close)', editor)
        self.assertIn('changed = form::hasChanges', editor)
        self.assertIn('if (changed()) compactConfirmation(', editor)
        self.assertIn(') else leave.run()', editor)
        self.assertIn('surface.addView(actions, LinearLayout.LayoutParams(-1, -2))', editor)
        self.assertNotIn('surface.size - 2', editor)
        # ActivityContainer gives the scrolling body all remaining height;
        # appending the action therefore pins it below the scroll area.
        self.assertIn('surface.addView(pageBody, LinearLayout.LayoutParams(-1, 0, 1f))',
                      source("ActivityContainer"))

    def test_release_details_are_fullscreen_with_white_header_buttons(self):
        self.assertIn('fullScreen = true', source("ReleaseOutputDialog"))
        window = source("OutputDialogWindow")
        self.assertIn('setLayout(if (fullScreen) -1 else bounds.width, if (fullScreen) -1 else bounds.height)', window)
        self.assertIn('if (fullScreen) ActivityContainer.applyInsets(this)', window)
        self.assertIn('Icon(painterResource(R.drawable.ic_x), closeLabel, tint = Color.White)', window)
        self.assertIn('Icon(painterResource(R.drawable.ic_arrow_clockwise), label, tint = Color.White)', window)
        self.assertLess(window.index('if (fullScreen) {'), window.index('Text(heading,'))


if __name__ == "__main__":
    unittest.main()
