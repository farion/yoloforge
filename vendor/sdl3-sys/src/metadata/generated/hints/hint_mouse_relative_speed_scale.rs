pub const METADATA_SDL_HINT_MOUSE_RELATIVE_SPEED_SCALE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MOUSE_RELATIVE_SPEED_SCALE",
    short_name: "MOUSE_RELATIVE_SPEED_SCALE",
    value: crate::hints::SDL_HINT_MOUSE_RELATIVE_SPEED_SCALE,
    doc: Some(
        "A variable setting the scale for mouse motion, in floating point, when the\nmouse is in relative mode.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MOUSE_RELATIVE_SYSTEM_SCALE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MOUSE_RELATIVE_SYSTEM_SCALE",
    short_name: "MOUSE_RELATIVE_SYSTEM_SCALE",
    value: crate::hints::SDL_HINT_MOUSE_RELATIVE_SYSTEM_SCALE,
    doc: Some(
        "A variable controlling whether the system mouse acceleration curve is used\nfor relative mouse motion.\n\nThe variable can be set to the following values:\n\n- \"0\": Relative mouse motion will be unscaled. (default)\n- \"1\": Relative mouse motion will be scaled using the system mouse\nacceleration curve.\n\nIf [`SDL_HINT_MOUSE_RELATIVE_SPEED_SCALE`] is set, that will be applied after\nsystem speed scale.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MOUSE_RELATIVE_WARP_MOTION: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MOUSE_RELATIVE_WARP_MOTION",
    short_name: "MOUSE_RELATIVE_WARP_MOTION",
    value: crate::hints::SDL_HINT_MOUSE_RELATIVE_WARP_MOTION,
    doc: Some(
        "A variable controlling whether a motion event should be generated for mouse\nwarping in relative mode.\n\nThe variable can be set to the following values:\n\n- \"0\": Warping the mouse will not generate a motion event in relative mode\n- \"1\": Warping the mouse will generate a motion event in relative mode\n\nBy default warping the mouse will not generate motion events in relative\nmode. This avoids the application having to filter out large relative\nmotion due to warping.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MOUSE_RELATIVE_CURSOR_VISIBLE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MOUSE_RELATIVE_CURSOR_VISIBLE",
    short_name: "MOUSE_RELATIVE_CURSOR_VISIBLE",
    value: crate::hints::SDL_HINT_MOUSE_RELATIVE_CURSOR_VISIBLE,
    doc: Some(
        "A variable controlling whether the hardware cursor stays visible when\nrelative mode is active.\n\nThis variable can be set to the following values:\n\n- \"0\": The cursor will be hidden while relative mode is active (default)\n- \"1\": The cursor will remain visible while relative mode is active\n\nNote that for systems without raw hardware inputs, relative mode is\nimplemented using warping, so the hardware cursor will visibly warp between\nframes if this is enabled on those systems.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MOUSE_TOUCH_EVENTS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MOUSE_TOUCH_EVENTS",
    short_name: "MOUSE_TOUCH_EVENTS",
    value: crate::hints::SDL_HINT_MOUSE_TOUCH_EVENTS,
    doc: Some(
        "A variable controlling whether mouse events should generate synthetic touch\nevents.\n\nThe variable can be set to the following values:\n\n- \"0\": Mouse events will not generate touch events. (default for desktop\nplatforms)\n- \"1\": Mouse events will generate touch events. (default for mobile\nplatforms, such as Android and iOS)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MUTE_CONSOLE_KEYBOARD: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MUTE_CONSOLE_KEYBOARD",
    short_name: "MUTE_CONSOLE_KEYBOARD",
    value: crate::hints::SDL_HINT_MUTE_CONSOLE_KEYBOARD,
    doc: Some(
        "A variable controlling whether the keyboard should be muted on the console.\n\nNormally the keyboard is muted while SDL applications are running so that\nkeyboard input doesn't show up as key strokes on the console. This hint\nallows you to turn that off for debugging purposes.\n\nThe variable can be set to the following values:\n\n- \"0\": Allow keystrokes to go through to the console.\n- \"1\": Mute keyboard input so it doesn't show up on the console. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_NO_SIGNAL_HANDLERS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_NO_SIGNAL_HANDLERS",
    short_name: "NO_SIGNAL_HANDLERS",
    value: crate::hints::SDL_HINT_NO_SIGNAL_HANDLERS,
    doc: Some(
        "Tell SDL not to catch the SIGINT or SIGTERM signals on POSIX platforms.\n\nThe variable can be set to the following values:\n\n- \"0\": SDL will install a SIGINT and SIGTERM handler, and when it catches a\nsignal, convert it into an [`SDL_EVENT_QUIT`] event. (default)\n- \"1\": SDL will not install a signal handler at all.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_OPENGL_LIBRARY: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_OPENGL_LIBRARY",
    short_name: "OPENGL_LIBRARY",
    value: crate::hints::SDL_HINT_OPENGL_LIBRARY,
    doc: Some(
        "Specify the OpenGL library to load.\n\nThis hint should be set before creating an OpenGL window or creating an\nOpenGL context. If this hint isn't set, SDL will choose a reasonable\ndefault.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_EGL_LIBRARY: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_EGL_LIBRARY",
    short_name: "EGL_LIBRARY",
    value: crate::hints::SDL_HINT_EGL_LIBRARY,
    doc: Some(
        "Specify the EGL library to load.\n\nThis hint should be set before creating an OpenGL window or creating an\nOpenGL context. This hint is only considered if SDL is using EGL to manage\nOpenGL contexts. If this hint isn't set, SDL will choose a reasonable\ndefault.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_OPENGL_ES_DRIVER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_OPENGL_ES_DRIVER",
    short_name: "OPENGL_ES_DRIVER",
    value: crate::hints::SDL_HINT_OPENGL_ES_DRIVER,
    doc: Some(
        "A variable controlling what driver to use for OpenGL ES contexts.\n\nOn some platforms, currently Windows and X11, OpenGL drivers may support\ncreating contexts with an OpenGL ES profile. By default SDL uses these\nprofiles, when available, otherwise it attempts to load an OpenGL ES\nlibrary, e.g. that provided by the ANGLE project. This variable controls\nwhether SDL follows this default behaviour or will always load an OpenGL ES\nlibrary.\n\nCircumstances where this is useful include - Testing an app with a\nparticular OpenGL ES implementation, e.g ANGLE, or emulator, e.g. those\nfrom ARM, Imagination or Qualcomm. - Resolving OpenGL ES function addresses\nat link time by linking with the OpenGL ES library instead of querying them\nat run time with [`SDL_GL_GetProcAddress()`].\n\nCaution: for an application to work with the default behaviour across\ndifferent OpenGL drivers it must query the OpenGL ES function addresses at\nrun time using [`SDL_GL_GetProcAddress()`].\n\nThis variable is ignored on most platforms because OpenGL ES is native or\nnot supported.\n\nThe variable can be set to the following values:\n\n- \"0\": Use ES profile of OpenGL, if available. (default)\n- \"1\": Load OpenGL ES library using the default library names.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_OPENGL_FORCE_SRGB_FRAMEBUFFER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_OPENGL_FORCE_SRGB_FRAMEBUFFER",
    short_name: "OPENGL_FORCE_SRGB_FRAMEBUFFER",
    value: crate::hints::SDL_HINT_OPENGL_FORCE_SRGB_FRAMEBUFFER,
    doc: Some(
        "A variable controlling whether to force an sRGB-capable OpenGL context.\n\nAt OpenGL context creation time, some platforms can request an sRGB-capable\ncontext. However, sometimes any form of the request can cause surprising\nresults on some drivers, platforms, and hardware. Usually the surprise is\nin the form of rendering that is either a little darker or a little\nbrighter than intended.\n\nThis hint allows the user to override the app's sRGB requests and either\nforce a specific value, or avoid requesting anything at all, depending on\nwhat makes things work correctly for their system.\n\nThis is meant as a fail-safe; apps should probably not explicitly set this,\nand most users should not, either.\n\nNote that some platforms cannot make this request at all, and on all\nplatforms this request can be denied by the operating system.\n\nIn addition to attempting to obtain the type of sRGB-capable OpenGL context\nrequested by this hint, SDL will try to force the state of\nGL_FRAMEBUFFER_SRGB on the new context, if appropriate.\n\nThe variable can be set to the following values:\n\n- \"0\": Force a request for an OpenGL context that is _not_ sRGB-capable.\n- \"1\": Force a request for an OpenGL context that _is_ sRGB-capable.\n- \"skip\": Don't make any request for an sRGB-capable context (don't specify\nthe attribute at all during context creation time).\n- any other string is undefined behavior.\n\nIf unset, or set to an empty string, SDL will make a request using the\nvalue the app specified with the [`SDL_GL_FRAMEBUFFER_SRGB_CAPABLE`] attribute.\n\nThis hint should be set before an OpenGL context is created.\n\n## Availability\nThis hint is available since SDL 3.4.2.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 2)),
};
pub const METADATA_SDL_HINT_OPENVR_LIBRARY: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_OPENVR_LIBRARY",
    short_name: "OPENVR_LIBRARY",
    value: crate::hints::SDL_HINT_OPENVR_LIBRARY,
    doc: Some(
        "Mechanism to specify openvr_api library location\n\nBy default, when using the OpenVR driver, it will search for the API\nlibrary in the current folder. But, if you wish to use a system API you can\nspecify that by using this hint. This should be the full or relative path\nto a .dll on Windows or .so on Linux.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_ORIENTATIONS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_ORIENTATIONS",
    short_name: "ORIENTATIONS",
    value: crate::hints::SDL_HINT_ORIENTATIONS,
    doc: Some(
        "A variable controlling which orientations are allowed on iOS/Android.\n\nIn some circumstances it is necessary to be able to explicitly control\nwhich UI orientations are allowed.\n\nThis variable is a space delimited list of the following values:\n\n- \"LandscapeLeft\"\n- \"LandscapeRight\"\n- \"Portrait\"\n- \"PortraitUpsideDown\"\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_POLL_SENTINEL: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_POLL_SENTINEL",
    short_name: "POLL_SENTINEL",
    value: crate::hints::SDL_HINT_POLL_SENTINEL,
    doc: Some(
        "A variable controlling the use of a sentinel event when polling the event\nqueue.\n\nWhen polling for events, [`SDL_PumpEvents`] is used to gather new events from\ndevices. If a device keeps producing new events between calls to\n[`SDL_PumpEvents`], a poll loop will become stuck until the new events stop.\nThis is most noticeable when moving a high frequency mouse.\n\nThe variable can be set to the following values:\n\n- \"0\": Disable poll sentinels.\n- \"1\": Enable poll sentinels. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_PREFERRED_LOCALES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_PREFERRED_LOCALES",
    short_name: "PREFERRED_LOCALES",
    value: crate::hints::SDL_HINT_PREFERRED_LOCALES,
    doc: Some(
        "Override for [`SDL_GetPreferredLocales()`].\n\nIf set, this will be favored over anything the OS might report for the\nuser's preferred locales. Changing this hint at runtime will not generate a\n[`SDL_EVENT_LOCALE_CHANGED`] event (but if you can change the hint, you can\npush your own event, if you want).\n\nThe format of this hint is a comma-separated list of language and locale,\ncombined with an underscore, as is a common format: \"en_GB\". Locale is\noptional: \"en\". So you might have a list like this: \"en_GB,jp,es_PT\"\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_QUIT_ON_LAST_WINDOW_CLOSE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_QUIT_ON_LAST_WINDOW_CLOSE",
    short_name: "QUIT_ON_LAST_WINDOW_CLOSE",
    value: crate::hints::SDL_HINT_QUIT_ON_LAST_WINDOW_CLOSE,
    doc: Some(
        "A variable that decides whether to send [`SDL_EVENT_QUIT`] when closing the\nlast window.\n\nThe variable can be set to the following values:\n\n- \"0\": SDL will not send an [`SDL_EVENT_QUIT`] event when the last window is\nrequesting to close. Note that in this case, there are still other\nlegitimate reasons one might get an [`SDL_EVENT_QUIT`] event: choosing \"Quit\"\nfrom the macOS menu bar, sending a SIGINT (ctrl-c) on Unix, etc.\n- \"1\": SDL will send a quit event when the last window is requesting to\nclose. (default)\n\nIf there is at least one active system tray icon, [`SDL_EVENT_QUIT`] will\ninstead be sent when both the last window will be closed and the last tray\nicon will be destroyed.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_RENDER_DIRECT3D_THREADSAFE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_RENDER_DIRECT3D_THREADSAFE",
    short_name: "RENDER_DIRECT3D_THREADSAFE",
    value: crate::hints::SDL_HINT_RENDER_DIRECT3D_THREADSAFE,
    doc: Some(
        "A variable controlling whether the Direct3D device is initialized for\nthread-safe operations.\n\nThe variable can be set to the following values:\n\n- \"0\": Thread-safety is not enabled. (default)\n- \"1\": Thread-safety is enabled.\n\nThis hint should be set before creating a renderer.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_RENDER_DIRECT3D11_DEBUG: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_RENDER_DIRECT3D11_DEBUG",
    short_name: "RENDER_DIRECT3D11_DEBUG",
    value: crate::hints::SDL_HINT_RENDER_DIRECT3D11_DEBUG,
    doc: Some(
        "A variable controlling whether to enable Direct3D 11+'s Debug Layer.\n\nThis variable does not have any effect on the Direct3D 9 based renderer.\n\nThe variable can be set to the following values:\n\n- \"0\": Disable Debug Layer use. (default)\n- \"1\": Enable Debug Layer use.\n\nThis hint should be set before creating a renderer.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_RENDER_DIRECT3D11_WARP: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_RENDER_DIRECT3D11_WARP",
    short_name: "RENDER_DIRECT3D11_WARP",
    value: crate::hints::SDL_HINT_RENDER_DIRECT3D11_WARP,
    doc: Some(
        "A variable controlling whether to use the Direct3D 11 WARP software\nrasterizer.\n\nFor more information, see:\n<https://learn.microsoft.com/en-us/windows/win32/direct3darticles/directx-warp>\n\nThe variable can be set to the following values:\n\n- \"0\": Disable WARP rasterizer. (default)\n- \"1\": Enable WARP rasterizer.\n\nThis hint should be set before creating a renderer.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_RENDER_VULKAN_DEBUG: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_RENDER_VULKAN_DEBUG",
    short_name: "RENDER_VULKAN_DEBUG",
    value: crate::hints::SDL_HINT_RENDER_VULKAN_DEBUG,
    doc: Some(
        "A variable controlling whether to enable Vulkan Validation Layers.\n\nThis variable can be set to the following values:\n\n- \"0\": Disable Validation Layer use\n- \"1\": Enable Validation Layer use\n\nBy default, SDL does not use Vulkan Validation Layers.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_RENDER_GPU_DEBUG: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_RENDER_GPU_DEBUG",
    short_name: "RENDER_GPU_DEBUG",
    value: crate::hints::SDL_HINT_RENDER_GPU_DEBUG,
    doc: Some(
        "A variable controlling whether to create the GPU device in debug mode.\n\nThis variable can be set to the following values:\n\n- \"0\": Disable debug mode use (default)\n- \"1\": Enable debug mode use\n\nThis hint should be set before creating a renderer.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_RENDER_GPU_LOW_POWER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_RENDER_GPU_LOW_POWER",
    short_name: "RENDER_GPU_LOW_POWER",
    value: crate::hints::SDL_HINT_RENDER_GPU_LOW_POWER,
    doc: Some(
        "A variable controlling whether to prefer a low-power GPU on multi-GPU\nsystems.\n\nThis variable can be set to the following values:\n\n- \"0\": Prefer high-performance GPU (default)\n- \"1\": Prefer low-power GPU\n\nThis hint should be set before creating a renderer.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_RENDER_DRIVER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_RENDER_DRIVER",
    short_name: "RENDER_DRIVER",
    value: crate::hints::SDL_HINT_RENDER_DRIVER,
    doc: Some(
        "A variable specifying which render driver to use.\n\nIf the application doesn't pick a specific renderer to use, this variable\nspecifies the name of the preferred renderer. If the preferred renderer\ncan't be initialized, creating a renderer will fail.\n\nThis variable is case insensitive and can be set to the following values:\n\n- \"direct3d\"\n- \"direct3d11\"\n- \"direct3d12\"\n- \"opengl\"\n- \"opengles2\"\n- \"opengles\"\n- \"metal\"\n- \"vulkan\"\n- \"gpu\"\n- \"software\"\n\nThis hint accepts a comma-separated list of driver names, and each will be\ntried in the order listed when creating a renderer until one succeeds or\nall of them fail.\n\nThe default varies by platform, but it's the first one in the list that is\navailable on the current platform.\n\nThis hint should be set before creating a renderer.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_RENDER_LINE_METHOD: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_RENDER_LINE_METHOD",
    short_name: "RENDER_LINE_METHOD",
    value: crate::hints::SDL_HINT_RENDER_LINE_METHOD,
    doc: Some(
        "A variable controlling how the 2D render API renders lines.\n\nThe variable can be set to the following values:\n\n- \"0\": Use the default line drawing method (Bresenham's line algorithm)\n- \"1\": Use the driver point API using Bresenham's line algorithm (correct,\ndraws many points)\n- \"2\": Use the driver line API (occasionally misses line endpoints based on\nhardware driver quirks\n- \"3\": Use the driver geometry API (correct, draws thicker diagonal lines)\n\nThis hint should be set before creating a renderer.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_RENDER_METAL_PREFER_LOW_POWER_DEVICE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_RENDER_METAL_PREFER_LOW_POWER_DEVICE",
    short_name: "RENDER_METAL_PREFER_LOW_POWER_DEVICE",
    value: crate::hints::SDL_HINT_RENDER_METAL_PREFER_LOW_POWER_DEVICE,
    doc: Some(
        "A variable controlling whether the Metal render driver select low power\ndevice over default one.\n\nThe variable can be set to the following values:\n\n- \"0\": Use the preferred OS device. (default)\n- \"1\": Select a low power device.\n\nThis hint should be set before creating a renderer.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_RENDER_VSYNC: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_RENDER_VSYNC",
    short_name: "RENDER_VSYNC",
    value: crate::hints::SDL_HINT_RENDER_VSYNC,
    doc: Some(
        "A variable controlling whether updates to the SDL screen surface should be\nsynchronized with the vertical refresh, to avoid tearing.\n\nThis hint overrides the application preference when creating a renderer.\n\nThe variable can be set to the following values:\n\n- \"0\": Disable vsync. (default)\n- \"1\": Enable vsync.\n\nThis hint should be set before creating a renderer.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_RETURN_KEY_HIDES_IME: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_RETURN_KEY_HIDES_IME",
    short_name: "RETURN_KEY_HIDES_IME",
    value: crate::hints::SDL_HINT_RETURN_KEY_HIDES_IME,
    doc: Some(
        "A variable to control whether the return key on the soft keyboard should\nhide the soft keyboard on Android and iOS.\n\nThis hint sets the default value of [`SDL_PROP_TEXTINPUT_MULTILINE_BOOLEAN`].\n\nThe variable can be set to the following values:\n\n- \"0\": The return key will be handled as a key event. (default)\n- \"1\": The return key will hide the keyboard.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_ROG_GAMEPAD_MICE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_ROG_GAMEPAD_MICE",
    short_name: "ROG_GAMEPAD_MICE",
    value: crate::hints::SDL_HINT_ROG_GAMEPAD_MICE,
    doc: Some(
        "A variable containing a list of ROG gamepad capable mice.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n\n## See also\n- [`SDL_HINT_ROG_GAMEPAD_MICE_EXCLUDED`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_ROG_GAMEPAD_MICE_EXCLUDED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_ROG_GAMEPAD_MICE_EXCLUDED",
    short_name: "ROG_GAMEPAD_MICE_EXCLUDED",
    value: crate::hints::SDL_HINT_ROG_GAMEPAD_MICE_EXCLUDED,
    doc: Some(
        "A variable containing a list of devices that are not ROG gamepad capable\nmice.\n\nThis will override [`SDL_HINT_ROG_GAMEPAD_MICE`] and the built in device list.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_PS2_GS_WIDTH: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_PS2_GS_WIDTH",
    short_name: "PS2_GS_WIDTH",
    value: crate::hints::SDL_HINT_PS2_GS_WIDTH,
    doc: Some(
        "A variable controlling the width of the PS2's framebuffer in pixels.\n\nBy default, the variable is \"640\".\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_PS2_GS_HEIGHT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_PS2_GS_HEIGHT",
    short_name: "PS2_GS_HEIGHT",
    value: crate::hints::SDL_HINT_PS2_GS_HEIGHT,
    doc: Some(
        "A variable controlling the height of the PS2's framebuffer in pixels.\n\nBy default, the variable is \"448\".\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_PS2_GS_PROGRESSIVE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_PS2_GS_PROGRESSIVE",
    short_name: "PS2_GS_PROGRESSIVE",
    value: crate::hints::SDL_HINT_PS2_GS_PROGRESSIVE,
    doc: Some(
        "A variable controlling whether the signal is interlaced or progressive.\n\nThe variable can be set to the following values:\n\n- \"0\": Image is interlaced. (default)\n- \"1\": Image is progressive.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_PS2_GS_MODE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_PS2_GS_MODE",
    short_name: "PS2_GS_MODE",
    value: crate::hints::SDL_HINT_PS2_GS_MODE,
    doc: Some(
        "A variable controlling the video mode of the console.\n\nThe variable can be set to the following values:\n\n- \"\": Console-native. (default)\n- \"NTSC\": 60hz region.\n- \"PAL\": 50hz region.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_RPI_VIDEO_LAYER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_RPI_VIDEO_LAYER",
    short_name: "RPI_VIDEO_LAYER",
    value: crate::hints::SDL_HINT_RPI_VIDEO_LAYER,
    doc: Some(
        "A variable controlling which Dispmanx layer to use on a Raspberry PI.\n\nAlso known as Z-order. The variable can take a negative or positive value.\nThe default is 10000.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_SCREENSAVER_INHIBIT_ACTIVITY_NAME: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_SCREENSAVER_INHIBIT_ACTIVITY_NAME",
    short_name: "SCREENSAVER_INHIBIT_ACTIVITY_NAME",
    value: crate::hints::SDL_HINT_SCREENSAVER_INHIBIT_ACTIVITY_NAME,
    doc: Some(
        "Specify an \"activity name\" for screensaver inhibition.\n\nSome platforms, notably Linux desktops, list the applications which are\ninhibiting the screensaver or other power-saving features.\n\nThis hint lets you specify the \"activity name\" sent to the OS when\n[`SDL_DisableScreenSaver()`] is used (or the screensaver is automatically\ndisabled). The contents of this hint are used when the screensaver is\ndisabled. You should use a string that describes what your program is doing\n(and, therefore, why the screensaver is disabled). For example, \"Playing a\ngame\" or \"Watching a video\".\n\nSetting this to \"\" or leaving it unset will have SDL use a reasonable\ndefault: \"Playing a game\" or something similar.\n\nThis hint should be set before calling [`SDL_DisableScreenSaver()`]\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_SHUTDOWN_DBUS_ON_QUIT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_SHUTDOWN_DBUS_ON_QUIT",
    short_name: "SHUTDOWN_DBUS_ON_QUIT",
    value: crate::hints::SDL_HINT_SHUTDOWN_DBUS_ON_QUIT,
    doc: Some(
        "A variable controlling whether SDL calls dbus_shutdown() on quit.\n\nThis is useful as a debug tool to validate memory leaks, but shouldn't ever\nbe set in production applications, as other libraries used by the\napplication might use dbus under the hood and this can cause crashes if\nthey continue after [`SDL_Quit()`].\n\nThe variable can be set to the following values:\n\n- \"0\": SDL will not call dbus_shutdown() on quit. (default)\n- \"1\": SDL will call dbus_shutdown() on quit.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_STORAGE_TITLE_DRIVER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_STORAGE_TITLE_DRIVER",
    short_name: "STORAGE_TITLE_DRIVER",
    value: crate::hints::SDL_HINT_STORAGE_TITLE_DRIVER,
    doc: Some(
        "A variable that specifies a backend to use for title storage.\n\nBy default, SDL will try all available storage backends in a reasonable\norder until it finds one that can work, but this hint allows the app or\nuser to force a specific target, such as \"pc\" if, say, you are on Steam but\nwant to avoid SteamRemoteStorage for title data.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_STORAGE_USER_DRIVER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_STORAGE_USER_DRIVER",
    short_name: "STORAGE_USER_DRIVER",
    value: crate::hints::SDL_HINT_STORAGE_USER_DRIVER,
    doc: Some(
        "A variable that specifies a backend to use for user storage.\n\nBy default, SDL will try all available storage backends in a reasonable\norder until it finds one that can work, but this hint allows the app or\nuser to force a specific target, such as \"pc\" if, say, you are on Steam but\nwant to avoid SteamRemoteStorage for user data.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_THREAD_FORCE_REALTIME_TIME_CRITICAL: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_THREAD_FORCE_REALTIME_TIME_CRITICAL",
    short_name: "THREAD_FORCE_REALTIME_TIME_CRITICAL",
    value: crate::hints::SDL_HINT_THREAD_FORCE_REALTIME_TIME_CRITICAL,
    doc: Some(
        "Specifies whether [`SDL_THREAD_PRIORITY_TIME_CRITICAL`] should be treated as\nrealtime.\n\nOn some platforms, like Linux, a realtime priority thread may be subject to\nrestrictions that require special handling by the application. This hint\nexists to let SDL know that the app is prepared to handle said\nrestrictions.\n\nOn Linux, SDL will apply the following configuration to any thread that\nbecomes realtime:\n\n- The SCHED_RESET_ON_FORK bit will be set on the scheduling policy,\n- An RLIMIT_RTTIME budget will be configured to the rtkit specified limit.\n- Exceeding this limit will result in the kernel sending SIGKILL to the\napp, refer to the man pages for more information.\n\nThe variable can be set to the following values:\n\n- \"0\": default platform specific behaviour\n- \"1\": Force [`SDL_THREAD_PRIORITY_TIME_CRITICAL`] to a realtime scheduling\npolicy\n\nThis hint should be set before calling [`SDL_SetCurrentThreadPriority()`]\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_THREAD_PRIORITY_POLICY: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_THREAD_PRIORITY_POLICY",
    short_name: "THREAD_PRIORITY_POLICY",
    value: crate::hints::SDL_HINT_THREAD_PRIORITY_POLICY,
    doc: Some(
        "A string specifying additional information to use with\n[`SDL_SetCurrentThreadPriority`].\n\nBy default [`SDL_SetCurrentThreadPriority`] will make appropriate system\nchanges in order to apply a thread priority. For example on systems using\npthreads the scheduler policy is changed automatically to a policy that\nworks well with a given priority. Code which has specific requirements can\noverride SDL's default behavior with this hint.\n\npthread hint values are \"current\", \"other\", \"fifo\" and \"rr\". Currently no\nother platform hint values are defined but may be in the future.\n\nOn Linux, the kernel may send SIGKILL to realtime tasks which exceed the\ndistro configured execution budget for rtkit. This budget can be queried\nthrough RLIMIT_RTTIME after calling [`SDL_SetCurrentThreadPriority()`].\n\nThis hint should be set before calling [`SDL_SetCurrentThreadPriority()`]\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_TIMER_RESOLUTION: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_TIMER_RESOLUTION",
    short_name: "TIMER_RESOLUTION",
    value: crate::hints::SDL_HINT_TIMER_RESOLUTION,
    doc: Some(
        "A variable that controls the timer resolution, in milliseconds.\n\nThe higher resolution the timer, the more frequently the CPU services timer\ninterrupts, and the more precise delays are, but this takes up power and\nCPU time. This hint is only used on Windows.\n\nSee this blog post for more information:\n<http://randomascii.wordpress.com/2013/07/08/windows-timer-resolution-megawatts-wasted/>\n\nThe default value is \"1\".\n\nIf this variable is set to \"0\", the system timer resolution is not set.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_TOUCH_MOUSE_EVENTS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_TOUCH_MOUSE_EVENTS",
    short_name: "TOUCH_MOUSE_EVENTS",
    value: crate::hints::SDL_HINT_TOUCH_MOUSE_EVENTS,
    doc: Some(
        "A variable controlling whether touch events should generate synthetic mouse\nevents.\n\nThe variable can be set to the following values:\n\n- \"0\": Touch events will not generate mouse events.\n- \"1\": Touch events will generate mouse events. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_TRACKPAD_IS_TOUCH_ONLY: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_TRACKPAD_IS_TOUCH_ONLY",
    short_name: "TRACKPAD_IS_TOUCH_ONLY",
    value: crate::hints::SDL_HINT_TRACKPAD_IS_TOUCH_ONLY,
    doc: Some(
        "A variable controlling whether trackpads should be treated as touch\ndevices.\n\nOn macOS (and possibly other platforms in the future), SDL will report\ntouches on a trackpad as mouse input, which is generally what users expect\nfrom this device; however, these are often actually full multitouch-capable\ntouch devices, so it might be preferable to some apps to treat them as\nsuch.\n\nThe variable can be set to the following values:\n\n- \"0\": Trackpad will send mouse events. (default)\n- \"1\": Trackpad will send touch events.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_TV_REMOTE_AS_JOYSTICK: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_TV_REMOTE_AS_JOYSTICK",
    short_name: "TV_REMOTE_AS_JOYSTICK",
    value: crate::hints::SDL_HINT_TV_REMOTE_AS_JOYSTICK,
    doc: Some(
        "A variable controlling whether the Android / tvOS remotes should be listed\nas joystick devices, instead of sending keyboard events.\n\nThe variable can be set to the following values:\n\n- \"0\": Remotes send enter/escape/arrow key events.\n- \"1\": Remotes are available as 2 axis, 2 button joysticks. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_ALLOW_SCREENSAVER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_ALLOW_SCREENSAVER",
    short_name: "VIDEO_ALLOW_SCREENSAVER",
    value: crate::hints::SDL_HINT_VIDEO_ALLOW_SCREENSAVER,
    doc: Some(
        "A variable controlling whether the screensaver is enabled.\n\nThe variable can be set to the following values:\n\n- \"0\": Disable screensaver. (default)\n- \"1\": Enable screensaver.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_DISPLAY_PRIORITY: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_DISPLAY_PRIORITY",
    short_name: "VIDEO_DISPLAY_PRIORITY",
    value: crate::hints::SDL_HINT_VIDEO_DISPLAY_PRIORITY,
    doc: Some(
        "A comma separated list containing the names of the displays that SDL should\nsort to the front of the display list.\n\nWhen this hint is set, displays with matching name strings will be\nprioritized in the list of displays, as exposed by calling\n[`SDL_GetDisplays()`], with the first listed becoming the primary display. The\nnaming convention can vary depending on the environment, but it is usually\na connector name (e.g. 'DP-1', 'DP-2', 'HDMI-A-1', etc...).\n\nOn Wayland desktops, the connector names associated with displays can be\nfound in the `name` property of the info output from `wayland-info -i\nwl_output`. On X11 desktops, the `xrandr` utility can be used to retrieve\nthe connector names associated with displays.\n\nThis hint is currently supported on the following drivers:\n\n- KMSDRM (kmsdrm)\n- Wayland (wayland)\n- X11 (x11)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_DOUBLE_BUFFER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_DOUBLE_BUFFER",
    short_name: "VIDEO_DOUBLE_BUFFER",
    value: crate::hints::SDL_HINT_VIDEO_DOUBLE_BUFFER,
    doc: Some(
        "Tell the video driver that we only want a double buffer.\n\nBy default, most lowlevel 2D APIs will use a triple buffer scheme that\nwastes no CPU time on waiting for vsync after issuing a flip, but\nintroduces a frame of latency. On the other hand, using a double buffer\nscheme instead is recommended for cases where low latency is an important\nfactor because we save a whole frame of latency.\n\nWe do so by waiting for vsync immediately after issuing a flip, usually\njust after eglSwapBuffers call in the backend's *_SwapWindow function.\n\nThis hint is currently supported on the following drivers:\n\n- Raspberry Pi (raspberrypi)\n- Wayland (wayland)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_DRIVER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_DRIVER",
    short_name: "VIDEO_DRIVER",
    value: crate::hints::SDL_HINT_VIDEO_DRIVER,
    doc: Some(
        "A variable that specifies a video backend to use.\n\nBy default, SDL will try all available video backends in a reasonable order\nuntil it finds one that can work, but this hint allows the app or user to\nforce a specific target, such as \"x11\" if, say, you are on Wayland but want\nto try talking to the X server instead.\n\nThis hint accepts a comma-separated list of driver names, and each will be\ntried in the order listed during init, until one succeeds or all of them\nfail.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_DUMMY_SAVE_FRAMES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_DUMMY_SAVE_FRAMES",
    short_name: "VIDEO_DUMMY_SAVE_FRAMES",
    value: crate::hints::SDL_HINT_VIDEO_DUMMY_SAVE_FRAMES,
    doc: Some(
        "A variable controlling whether the dummy video driver saves output frames.\n\n- \"0\": Video frames are not saved to disk. (default)\n- \"1\": Video frames are saved to files in the format \"SDL_windowX-Y.bmp\",\nwhere X is the window ID, and Y is the frame number.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_EGL_ALLOW_GETDISPLAY_FALLBACK: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_EGL_ALLOW_GETDISPLAY_FALLBACK",
    short_name: "VIDEO_EGL_ALLOW_GETDISPLAY_FALLBACK",
    value: crate::hints::SDL_HINT_VIDEO_EGL_ALLOW_GETDISPLAY_FALLBACK,
    doc: Some(
        "If eglGetPlatformDisplay fails, fall back to calling eglGetDisplay.\n\nThe variable can be set to one of the following values:\n\n- \"0\": Do not fall back to eglGetDisplay.\n- \"1\": Fall back to eglGetDisplay if eglGetPlatformDisplay fails. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_FORCE_EGL: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_FORCE_EGL",
    short_name: "VIDEO_FORCE_EGL",
    value: crate::hints::SDL_HINT_VIDEO_FORCE_EGL,
    doc: Some(
        "A variable controlling whether the OpenGL context should be created with\nEGL.\n\nThe variable can be set to the following values:\n\n- \"0\": Use platform-specific GL context creation API (GLX, WGL, CGL, etc).\n(default)\n- \"1\": Use EGL\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_MAC_FULLSCREEN_SPACES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_MAC_FULLSCREEN_SPACES",
    short_name: "VIDEO_MAC_FULLSCREEN_SPACES",
    value: crate::hints::SDL_HINT_VIDEO_MAC_FULLSCREEN_SPACES,
    doc: Some(
        "A variable that specifies the policy for fullscreen Spaces on macOS.\n\nThe variable can be set to the following values:\n\n- \"0\": Disable Spaces support (FULLSCREEN_DESKTOP won't use them and\n[`SDL_WINDOW_RESIZABLE`] windows won't offer the \"fullscreen\" button on their\ntitlebars).\n- \"1\": Enable Spaces support (FULLSCREEN_DESKTOP will use them and\n[`SDL_WINDOW_RESIZABLE`] windows will offer the \"fullscreen\" button on their\ntitlebars). (default)\n\nThis hint should be set before creating a window.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_MAC_FULLSCREEN_MENU_VISIBILITY: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_MAC_FULLSCREEN_MENU_VISIBILITY",
    short_name: "VIDEO_MAC_FULLSCREEN_MENU_VISIBILITY",
    value: crate::hints::SDL_HINT_VIDEO_MAC_FULLSCREEN_MENU_VISIBILITY,
    doc: Some(
        "A variable that specifies the menu visibility when a window is fullscreen\nin Spaces on macOS.\n\nThe variable can be set to the following values:\n\n- \"0\": The menu will be hidden when the window is in a fullscreen space,\nand not accessible by moving the mouse to the top of the screen.\n- \"1\": The menu will be accessible when the window is in a fullscreen\nspace.\n- \"auto\": The menu will be hidden if fullscreen mode was toggled on\nprogrammatically via `SDL_SetWindowFullscreen()`, and accessible if\nfullscreen was entered via the \"fullscreen\" button on the window title\nbar. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_METAL_AUTO_RESIZE_DRAWABLE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_METAL_AUTO_RESIZE_DRAWABLE",
    short_name: "VIDEO_METAL_AUTO_RESIZE_DRAWABLE",
    value: crate::hints::SDL_HINT_VIDEO_METAL_AUTO_RESIZE_DRAWABLE,
    doc: Some(
        "A variable indicating whether the metal layer drawable size should be\nupdated for the [`SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED`] event on macOS.\n\nThe variable can be set to the following values:\n\n- \"0\": the metal layer drawable size will not be updated on the\n[`SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED`] event.\n- \"1\": the metal layer drawable size will be updated on the\n[`SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED`] event. (default)\n\nThis hint should be set before [`SDL_Metal_CreateView`] called.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_MATCH_EXCLUSIVE_MODE_ON_MOVE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_MATCH_EXCLUSIVE_MODE_ON_MOVE",
    short_name: "VIDEO_MATCH_EXCLUSIVE_MODE_ON_MOVE",
    value: crate::hints::SDL_HINT_VIDEO_MATCH_EXCLUSIVE_MODE_ON_MOVE,
    doc: Some(
        "A variable controlling whether SDL will attempt to automatically set the\ndestination display to a mode most closely matching that of the previous\ndisplay if an exclusive fullscreen window is moved onto it.\n\nThe variable can be set to the following values:\n\n- \"0\": SDL will not attempt to automatically set a matching mode on the\ndestination display. If an exclusive fullscreen window is moved to a new\ndisplay, the window will become fullscreen desktop.\n- \"1\": SDL will attempt to automatically set a mode on the destination\ndisplay that most closely matches the mode of the display that the\nexclusive fullscreen window was previously on. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_MINIMIZE_ON_FOCUS_LOSS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_MINIMIZE_ON_FOCUS_LOSS",
    short_name: "VIDEO_MINIMIZE_ON_FOCUS_LOSS",
    value: crate::hints::SDL_HINT_VIDEO_MINIMIZE_ON_FOCUS_LOSS,
    doc: Some(
        "A variable controlling whether fullscreen windows are minimized when they\nlose focus.\n\nThe variable can be set to the following values:\n\n- \"0\": Fullscreen windows will not be minimized when they lose focus.\n- \"1\": Fullscreen windows are minimized when they lose focus.\n- \"auto\": Fullscreen windows are minimized when they lose focus if they use\nexclusive fullscreen modes, so the desktop video mode is restored.\n(default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_OFFSCREEN_SAVE_FRAMES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_OFFSCREEN_SAVE_FRAMES",
    short_name: "VIDEO_OFFSCREEN_SAVE_FRAMES",
    value: crate::hints::SDL_HINT_VIDEO_OFFSCREEN_SAVE_FRAMES,
    doc: Some(
        "A variable controlling whether the offscreen video driver saves output\nframes.\n\nThis only saves frames that are generated using software rendering, not\naccelerated OpenGL rendering.\n\n- \"0\": Video frames are not saved to disk. (default)\n- \"1\": Video frames are saved to files in the format \"SDL_windowX-Y.bmp\",\nwhere X is the window ID, and Y is the frame number.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_SYNC_WINDOW_OPERATIONS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_SYNC_WINDOW_OPERATIONS",
    short_name: "VIDEO_SYNC_WINDOW_OPERATIONS",
    value: crate::hints::SDL_HINT_VIDEO_SYNC_WINDOW_OPERATIONS,
    doc: Some(
        "A variable controlling whether all window operations will block until\ncomplete.\n\nWindow systems that run asynchronously may not have the results of window\noperations that resize or move the window applied immediately upon the\nreturn of the requesting function. Setting this hint will cause such\noperations to block after every call until the pending operation has\ncompleted. Setting this to '1' is the equivalent of calling\n[`SDL_SyncWindow()`] after every function call.\n\nBe aware that amount of time spent blocking while waiting for window\noperations to complete can be quite lengthy, as animations may have to\ncomplete, which can take upwards of multiple seconds in some cases.\n\nThe variable can be set to the following values:\n\n- \"0\": Window operations are non-blocking. (default)\n- \"1\": Window operations will block until completed.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_WAYLAND_ALLOW_LIBDECOR: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_WAYLAND_ALLOW_LIBDECOR",
    short_name: "VIDEO_WAYLAND_ALLOW_LIBDECOR",
    value: crate::hints::SDL_HINT_VIDEO_WAYLAND_ALLOW_LIBDECOR,
    doc: Some(
        "A variable controlling whether the libdecor Wayland backend is allowed to\nbe used.\n\nlibdecor is used over xdg-shell when xdg-decoration protocol is\nunavailable.\n\nThe variable can be set to the following values:\n\n- \"0\": libdecor use is disabled.\n- \"1\": libdecor use is enabled. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_WAYLAND_MODE_EMULATION: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_WAYLAND_MODE_EMULATION",
    short_name: "VIDEO_WAYLAND_MODE_EMULATION",
    value: crate::hints::SDL_HINT_VIDEO_WAYLAND_MODE_EMULATION,
    doc: Some(
        "A variable controlling whether video mode emulation is enabled under\nWayland.\n\nWhen this hint is set, a standard set of emulated CVT video modes will be\nexposed for use by the application. If it is disabled, the only modes\nexposed will be the logical desktop size and, in the case of a scaled\ndesktop, the native display resolution.\n\nThe variable can be set to the following values:\n\n- \"0\": Video mode emulation is disabled.\n- \"1\": Video mode emulation is enabled. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_WAYLAND_MODE_SCALING: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_WAYLAND_MODE_SCALING",
    short_name: "VIDEO_WAYLAND_MODE_SCALING",
    value: crate::hints::SDL_HINT_VIDEO_WAYLAND_MODE_SCALING,
    doc: Some(
        "A variable controlling how modes with a non-native aspect ratio are\ndisplayed under Wayland.\n\nWhen this hint is set, the requested scaling will be used when displaying\nfullscreen video modes that don't match the display's native aspect ratio.\nThis is contingent on compositor viewport support.\n\nThe variable can be set to the following values:\n\n- \"aspect\" - Video modes will be displayed scaled, in their proper aspect\nratio, with black bars.\n- \"stretch\" - Video modes will be scaled to fill the entire display.\n(default)\n- \"none\" - Video modes will be displayed as 1:1 with no scaling.\n\nThis hint should be set before creating a window.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_WAYLAND_PREFER_LIBDECOR: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_WAYLAND_PREFER_LIBDECOR",
    short_name: "VIDEO_WAYLAND_PREFER_LIBDECOR",
    value: crate::hints::SDL_HINT_VIDEO_WAYLAND_PREFER_LIBDECOR,
    doc: Some(
        "A variable controlling whether the libdecor Wayland backend is preferred\nover native decorations.\n\nWhen this hint is set, libdecor will be used to provide window decorations,\neven if xdg-decoration is available. (Note that, by default, libdecor will\nuse xdg-decoration itself if available).\n\nThe variable can be set to the following values:\n\n- \"0\": libdecor is enabled only if server-side decorations are unavailable.\n(default)\n- \"1\": libdecor is always enabled if available.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_WAYLAND_SCALE_TO_DISPLAY: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_WAYLAND_SCALE_TO_DISPLAY",
    short_name: "VIDEO_WAYLAND_SCALE_TO_DISPLAY",
    value: crate::hints::SDL_HINT_VIDEO_WAYLAND_SCALE_TO_DISPLAY,
    doc: Some(
        "A variable forcing non-DPI-aware Wayland windows to output at 1:1 scaling.\n\nThis must be set before initializing the video subsystem.\n\nWhen this hint is set, Wayland windows that are not flagged as being\nDPI-aware will be output with scaling designed to force 1:1 pixel mapping.\n\nThis is intended to allow legacy applications to be displayed without\ndesktop scaling being applied, and has issues with certain display\nconfigurations, as this forces the window to behave in a way that Wayland\ndesktops were not designed to accommodate:\n\n- Rounding errors can result with odd window sizes and/or desktop scales,\nwhich can cause the window contents to appear slightly blurry.\n- Positioning the window may be imprecise due to unit conversions and\nrounding.\n- The window may be unusably small on scaled desktops.\n- The window may jump in size when moving between displays of different\nscale factors.\n- Displays may appear to overlap when using a multi-monitor setup with\nscaling enabled.\n- Possible loss of cursor precision due to the logical size of the window\nbeing reduced.\n\nNew applications should be designed with proper DPI awareness handling\ninstead of enabling this.\n\nThe variable can be set to the following values:\n\n- \"0\": Windows will be scaled normally.\n- \"1\": Windows will be forced to scale to achieve 1:1 output.\n\nThis hint should be set before creating a window.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_WIN_D3DCOMPILER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_WIN_D3DCOMPILER",
    short_name: "VIDEO_WIN_D3DCOMPILER",
    value: crate::hints::SDL_HINT_VIDEO_WIN_D3DCOMPILER,
    doc: Some(
        "A variable specifying which shader compiler to preload when using the\nChrome ANGLE binaries.\n\nSDL has EGL and OpenGL ES2 support on Windows via the ANGLE project. It can\nuse two different sets of binaries, those compiled by the user from source\nor those provided by the Chrome browser. In the later case, these binaries\nrequire that SDL loads a DLL providing the shader compiler.\n\nThe variable can be set to the following values:\n\n- \"d3dcompiler_46.dll\" - best for Vista or later. (default)\n- \"d3dcompiler_43.dll\" - for XP support.\n- \"none\" - do not load any library, useful if you compiled ANGLE from\nsource and included the compiler in your binaries.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_X11_ENABLE_XSYNC_EXT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_X11_ENABLE_XSYNC_EXT",
    short_name: "VIDEO_X11_ENABLE_XSYNC_EXT",
    value: crate::hints::SDL_HINT_VIDEO_X11_ENABLE_XSYNC_EXT,
    doc: Some(
        "A variable controlling whether the X Synchronization Extension is enabled.\n\nIf set, this can result in smoother window resizing when rendering using\nOpenGL, however, there are some conditions:\n\n- It is only activated on windows created with the [`SDL_WINDOW_OPENGL`] flag\n(windows using an SDL OpenGL renderer have this automatically set).\n- When activated, presentation must be done with `SDL_GL_SwapWindow()`\n(`SDL_RenderPresent()` calls this internally for OpenGL renderers as well).\n\nEnabling this and presenting via an external mechanism will result in sync\nrequests not being acked, and hangs and other odd window behavior may result.\n\nThe variable can be set to the following values:\n\n- \"0\": The X Synchronization Extension is disabled. (default)\n- \"1\": The X Synchronization Extension is enabled.\n\nThis hint should be set before creating a window.\n\n## Availability\nThis hint is available since SDL 3.4.10.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 10)),
};
pub const METADATA_SDL_HINT_VIDEO_X11_EXTERNAL_WINDOW_INPUT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_X11_EXTERNAL_WINDOW_INPUT",
    short_name: "VIDEO_X11_EXTERNAL_WINDOW_INPUT",
    value: crate::hints::SDL_HINT_VIDEO_X11_EXTERNAL_WINDOW_INPUT,
    doc: Some(
        "A variable controlling whether SDL should call XSelectInput() to enable\ninput events on X11 windows wrapped by SDL windows.\n\nThe variable can be set to the following values:\n\n- \"0\": Don't call XSelectInput(), assuming the native window code has done\nit already.\n- \"1\": Call XSelectInput() to enable input events. (default)\n\nThis hint should be set before creating a window.\n\n## Availability\nThis hint is available since SDL 3.2.10.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 10)),
};
pub const METADATA_SDL_HINT_VIDEO_X11_NET_WM_BYPASS_COMPOSITOR: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_X11_NET_WM_BYPASS_COMPOSITOR",
    short_name: "VIDEO_X11_NET_WM_BYPASS_COMPOSITOR",
    value: crate::hints::SDL_HINT_VIDEO_X11_NET_WM_BYPASS_COMPOSITOR,
    doc: Some(
        "A variable controlling whether the X11 _NET_WM_BYPASS_COMPOSITOR hint\nshould be used.\n\nThe variable can be set to the following values:\n\n- \"0\": Disable _NET_WM_BYPASS_COMPOSITOR.\n- \"1\": Enable _NET_WM_BYPASS_COMPOSITOR. (default)\n\nThis hint should be set before creating a window.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_X11_NET_WM_PING: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_X11_NET_WM_PING",
    short_name: "VIDEO_X11_NET_WM_PING",
    value: crate::hints::SDL_HINT_VIDEO_X11_NET_WM_PING,
    doc: Some(
        "A variable controlling whether the X11 _NET_WM_PING protocol should be\nsupported.\n\nBy default SDL will use _NET_WM_PING, but for applications that know they\nwill not always be able to respond to ping requests in a timely manner they\ncan turn it off to avoid the window manager thinking the app is hung.\n\nThe variable can be set to the following values:\n\n- \"0\": Disable _NET_WM_PING.\n- \"1\": Enable _NET_WM_PING. (default)\n\nThis hint should be set before creating a window.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_X11_NODIRECTCOLOR: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_X11_NODIRECTCOLOR",
    short_name: "VIDEO_X11_NODIRECTCOLOR",
    value: crate::hints::SDL_HINT_VIDEO_X11_NODIRECTCOLOR,
    doc: Some(
        "A variable controlling whether SDL uses DirectColor visuals.\n\nThe variable can be set to the following values:\n\n- \"0\": Disable DirectColor visuals.\n- \"1\": Enable DirectColor visuals. (default)\n\nThis hint should be set before initializing the video subsystem.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_X11_SCALING_FACTOR: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_X11_SCALING_FACTOR",
    short_name: "VIDEO_X11_SCALING_FACTOR",
    value: crate::hints::SDL_HINT_VIDEO_X11_SCALING_FACTOR,
    doc: Some(
        "A variable forcing the content scaling factor for X11 displays.\n\nThe variable can be set to a floating point value in the range 1.0-10.0f\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_X11_VISUALID: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_X11_VISUALID",
    short_name: "VIDEO_X11_VISUALID",
    value: crate::hints::SDL_HINT_VIDEO_X11_VISUALID,
    doc: Some(
        "A variable forcing the visual ID used for X11 display modes.\n\nThis hint should be set before initializing the video subsystem.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_X11_WINDOW_VISUALID: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_X11_WINDOW_VISUALID",
    short_name: "VIDEO_X11_WINDOW_VISUALID",
    value: crate::hints::SDL_HINT_VIDEO_X11_WINDOW_VISUALID,
    doc: Some(
        "A variable forcing the visual ID chosen for new X11 windows.\n\nThis hint should be set before creating a window.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VIDEO_X11_XRANDR: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VIDEO_X11_XRANDR",
    short_name: "VIDEO_X11_XRANDR",
    value: crate::hints::SDL_HINT_VIDEO_X11_XRANDR,
    doc: Some(
        "A variable controlling whether the X11 XRandR extension should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": Disable XRandR.\n- \"1\": Enable XRandR. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VITA_ENABLE_BACK_TOUCH: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VITA_ENABLE_BACK_TOUCH",
    short_name: "VITA_ENABLE_BACK_TOUCH",
    value: crate::hints::SDL_HINT_VITA_ENABLE_BACK_TOUCH,
    doc: Some(
        "A variable controlling whether touch should be enabled on the back panel of\nthe PlayStation Vita.\n\nThe variable can be set to the following values:\n\n- \"0\": Disable touch on the back panel.\n- \"1\": Enable touch on the back panel. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VITA_ENABLE_FRONT_TOUCH: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VITA_ENABLE_FRONT_TOUCH",
    short_name: "VITA_ENABLE_FRONT_TOUCH",
    value: crate::hints::SDL_HINT_VITA_ENABLE_FRONT_TOUCH,
    doc: Some(
        "A variable controlling whether touch should be enabled on the front panel\nof the PlayStation Vita.\n\nThe variable can be set to the following values:\n\n- \"0\": Disable touch on the front panel.\n- \"1\": Enable touch on the front panel. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VITA_MODULE_PATH: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VITA_MODULE_PATH",
    short_name: "VITA_MODULE_PATH",
    value: crate::hints::SDL_HINT_VITA_MODULE_PATH,
    doc: Some(
        "A variable controlling the module path on the PlayStation Vita.\n\nThis hint defaults to \"app0:module\"\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VITA_PVR_INIT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VITA_PVR_INIT",
    short_name: "VITA_PVR_INIT",
    value: crate::hints::SDL_HINT_VITA_PVR_INIT,
    doc: Some(
        "A variable controlling whether to perform PVR initialization on the\nPlayStation Vita.\n\n- \"0\": Skip PVR initialization.\n- \"1\": Perform the normal PVR initialization. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VITA_RESOLUTION: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VITA_RESOLUTION",
    short_name: "VITA_RESOLUTION",
    value: crate::hints::SDL_HINT_VITA_RESOLUTION,
    doc: Some(
        "A variable overriding the resolution reported on the PlayStation Vita.\n\nThe variable can be set to the following values:\n\n- \"544\": 544p (default)\n- \"720\": 725p for PSTV\n- \"1080\": 1088i for PSTV\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
