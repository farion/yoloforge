pub const METADATA_SDL_HINT_VITA_PVR_OPENGL: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VITA_PVR_OPENGL",
    short_name: "VITA_PVR_OPENGL",
    value: crate::hints::SDL_HINT_VITA_PVR_OPENGL,
    doc: Some(
        "A variable controlling whether OpenGL should be used instead of OpenGL ES\non the PlayStation Vita.\n\nThe variable can be set to the following values:\n\n- \"0\": Use OpenGL ES. (default)\n- \"1\": Use OpenGL.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VITA_TOUCH_MOUSE_DEVICE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VITA_TOUCH_MOUSE_DEVICE",
    short_name: "VITA_TOUCH_MOUSE_DEVICE",
    value: crate::hints::SDL_HINT_VITA_TOUCH_MOUSE_DEVICE,
    doc: Some(
        "A variable controlling which touchpad should generate synthetic mouse\nevents.\n\nThe variable can be set to the following values:\n\n- \"0\": Only front touchpad should generate mouse events. (default)\n- \"1\": Only back touchpad should generate mouse events.\n- \"2\": Both touchpads should generate mouse events.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VULKAN_DISPLAY: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VULKAN_DISPLAY",
    short_name: "VULKAN_DISPLAY",
    value: crate::hints::SDL_HINT_VULKAN_DISPLAY,
    doc: Some(
        "A variable overriding the display index used in [`SDL_Vulkan_CreateSurface()`]\n\nThe display index starts at 0, which is the default.\n\nThis hint should be set before calling [`SDL_Vulkan_CreateSurface()`]\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_VULKAN_LIBRARY: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_VULKAN_LIBRARY",
    short_name: "VULKAN_LIBRARY",
    value: crate::hints::SDL_HINT_VULKAN_LIBRARY,
    doc: Some(
        "Specify the Vulkan library to load.\n\nThis hint should be set before creating a Vulkan window or calling\n[`SDL_Vulkan_LoadLibrary()`].\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WAVE_FACT_CHUNK: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WAVE_FACT_CHUNK",
    short_name: "WAVE_FACT_CHUNK",
    value: crate::hints::SDL_HINT_WAVE_FACT_CHUNK,
    doc: Some(
        "A variable controlling how the fact chunk affects the loading of a WAVE\nfile.\n\nThe fact chunk stores information about the number of samples of a WAVE\nfile. The Standards Update from Microsoft notes that this value can be used\nto 'determine the length of the data in seconds'. This is especially useful\nfor compressed formats (for which this is a mandatory chunk) if they\nproduce multiple sample frames per block and truncating the block is not\nallowed. The fact chunk can exactly specify how many sample frames there\nshould be in this case.\n\nUnfortunately, most application seem to ignore the fact chunk and so SDL\nignores it by default as well.\n\nThe variable can be set to the following values:\n\n- \"truncate\" - Use the number of samples to truncate the wave data if the\nfact chunk is present and valid.\n- \"strict\" - Like \"truncate\", but raise an error if the fact chunk is\ninvalid, not present for non-PCM formats, or if the data chunk doesn't\nhave that many samples.\n- \"ignorezero\" - Like \"truncate\", but ignore fact chunk if the number of\nsamples is zero.\n- \"ignore\" - Ignore fact chunk entirely. (default)\n\nThis hint should be set before calling [`SDL_LoadWAV()`] or [`SDL_LoadWAV_IO()`]\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WAVE_CHUNK_LIMIT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WAVE_CHUNK_LIMIT",
    short_name: "WAVE_CHUNK_LIMIT",
    value: crate::hints::SDL_HINT_WAVE_CHUNK_LIMIT,
    doc: Some(
        "A variable controlling the maximum number of chunks in a WAVE file.\n\nThis sets an upper bound on the number of chunks in a WAVE file to avoid\nwasting time on malformed or corrupt WAVE files. This defaults to \"10000\".\n\nThis hint should be set before calling [`SDL_LoadWAV()`] or [`SDL_LoadWAV_IO()`]\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WAVE_RIFF_CHUNK_SIZE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WAVE_RIFF_CHUNK_SIZE",
    short_name: "WAVE_RIFF_CHUNK_SIZE",
    value: crate::hints::SDL_HINT_WAVE_RIFF_CHUNK_SIZE,
    doc: Some(
        "A variable controlling how the size of the RIFF chunk affects the loading\nof a WAVE file.\n\nThe size of the RIFF chunk (which includes all the sub-chunks of the WAVE\nfile) is not always reliable. In case the size is wrong, it's possible to\njust ignore it and step through the chunks until a fixed limit is reached.\n\nNote that files that have trailing data unrelated to the WAVE file or\ncorrupt files may slow down the loading process without a reliable\nboundary. By default, SDL stops after 10000 chunks to prevent wasting time.\nUse [`SDL_HINT_WAVE_CHUNK_LIMIT`] to adjust this value.\n\nThe variable can be set to the following values:\n\n- \"force\" - Always use the RIFF chunk size as a boundary for the chunk\nsearch.\n- \"ignorezero\" - Like \"force\", but a zero size searches up to 4 GiB.\n(default)\n- \"ignore\" - Ignore the RIFF chunk size and always search up to 4 GiB.\n- \"maximum\" - Search for chunks until the end of file. (not recommended)\n\nThis hint should be set before calling [`SDL_LoadWAV()`] or [`SDL_LoadWAV_IO()`]\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WAVE_TRUNCATION: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WAVE_TRUNCATION",
    short_name: "WAVE_TRUNCATION",
    value: crate::hints::SDL_HINT_WAVE_TRUNCATION,
    doc: Some(
        "A variable controlling how a truncated WAVE file is handled.\n\nA WAVE file is considered truncated if any of the chunks are incomplete or\nthe data chunk size is not a multiple of the block size. By default, SDL\ndecodes until the first incomplete block, as most applications seem to do.\n\nThe variable can be set to the following values:\n\n- \"verystrict\" - Raise an error if the file is truncated.\n- \"strict\" - Like \"verystrict\", but the size of the RIFF chunk is ignored.\n- \"dropframe\" - Decode until the first incomplete sample frame.\n- \"dropblock\" - Decode until the first incomplete block. (default)\n\nThis hint should be set before calling [`SDL_LoadWAV()`] or [`SDL_LoadWAV_IO()`]\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WINDOW_ACTIVATE_WHEN_RAISED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOW_ACTIVATE_WHEN_RAISED",
    short_name: "WINDOW_ACTIVATE_WHEN_RAISED",
    value: crate::hints::SDL_HINT_WINDOW_ACTIVATE_WHEN_RAISED,
    doc: Some(
        "A variable controlling whether the window is activated when the\n[`SDL_RaiseWindow`] function is called.\n\nThe variable can be set to the following values:\n\n- \"0\": The window is not activated when the [`SDL_RaiseWindow`] function is\ncalled.\n- \"1\": The window is activated when the [`SDL_RaiseWindow`] function is called.\n(default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WINDOW_ACTIVATE_WHEN_SHOWN: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOW_ACTIVATE_WHEN_SHOWN",
    short_name: "WINDOW_ACTIVATE_WHEN_SHOWN",
    value: crate::hints::SDL_HINT_WINDOW_ACTIVATE_WHEN_SHOWN,
    doc: Some(
        "A variable controlling whether the window is activated when the\n[`SDL_ShowWindow`] function is called.\n\nThe variable can be set to the following values:\n\n- \"0\": The window is not activated when the [`SDL_ShowWindow`] function is\ncalled.\n- \"1\": The window is activated when the [`SDL_ShowWindow`] function is called.\n(default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WINDOW_ALLOW_TOPMOST: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOW_ALLOW_TOPMOST",
    short_name: "WINDOW_ALLOW_TOPMOST",
    value: crate::hints::SDL_HINT_WINDOW_ALLOW_TOPMOST,
    doc: Some(
        "If set to \"0\" then never set the top-most flag on an SDL Window even if the\napplication requests it.\n\nThis is a debugging aid for developers and not expected to be used by end\nusers.\n\nThe variable can be set to the following values:\n\n- \"0\": don't allow topmost\n- \"1\": allow topmost (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WINDOW_FRAME_USABLE_WHILE_CURSOR_HIDDEN: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOW_FRAME_USABLE_WHILE_CURSOR_HIDDEN",
    short_name: "WINDOW_FRAME_USABLE_WHILE_CURSOR_HIDDEN",
    value: crate::hints::SDL_HINT_WINDOW_FRAME_USABLE_WHILE_CURSOR_HIDDEN,
    doc: Some(
        "A variable controlling whether the window frame and title bar are\ninteractive when the cursor is hidden.\n\nThe variable can be set to the following values:\n\n- \"0\": The window frame is not interactive when the cursor is hidden (no\nmove, resize, etc).\n- \"1\": The window frame is interactive when the cursor is hidden. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WINDOWS_CLOSE_ON_ALT_F4: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOWS_CLOSE_ON_ALT_F4",
    short_name: "WINDOWS_CLOSE_ON_ALT_F4",
    value: crate::hints::SDL_HINT_WINDOWS_CLOSE_ON_ALT_F4,
    doc: Some(
        "A variable controlling whether SDL generates window-close events for Alt+F4\non Windows.\n\nThe variable can be set to the following values:\n\n- \"0\": SDL will only do normal key handling for Alt+F4.\n- \"1\": SDL will generate a window-close event when it sees Alt+F4.\n(default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WINDOWS_ENABLE_MENU_MNEMONICS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOWS_ENABLE_MENU_MNEMONICS",
    short_name: "WINDOWS_ENABLE_MENU_MNEMONICS",
    value: crate::hints::SDL_HINT_WINDOWS_ENABLE_MENU_MNEMONICS,
    doc: Some(
        "A variable controlling whether menus can be opened with their keyboard\nshortcut (Alt+mnemonic).\n\nIf the mnemonics are enabled, then menus can be opened by pressing the Alt\nkey and the corresponding mnemonic (for example, Alt+F opens the File\nmenu). However, in case an invalid mnemonic is pressed, Windows makes an\naudible beep to convey that nothing happened. This is true even if the\nwindow has no menu at all!\n\nBecause most SDL applications don't have menus, and some want to use the\nAlt key for other purposes, SDL disables mnemonics (and the beeping) by\ndefault.\n\nNote: This also affects keyboard events: with mnemonics enabled, when a\nmenu is opened from the keyboard, you will not receive a KEYUP event for\nthe mnemonic key, and *might* not receive one for Alt.\n\nThe variable can be set to the following values:\n\n- \"0\": Alt+mnemonic does nothing, no beeping. (default)\n- \"1\": Alt+mnemonic opens menus, invalid mnemonics produce a beep.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WINDOWS_ENABLE_MESSAGELOOP: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOWS_ENABLE_MESSAGELOOP",
    short_name: "WINDOWS_ENABLE_MESSAGELOOP",
    value: crate::hints::SDL_HINT_WINDOWS_ENABLE_MESSAGELOOP,
    doc: Some(
        "A variable controlling whether the windows message loop is processed by\nSDL.\n\nThe variable can be set to the following values:\n\n- \"0\": The window message loop is not run.\n- \"1\": The window message loop is processed in [`SDL_PumpEvents()`]. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WINDOWS_GAMEINPUT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOWS_GAMEINPUT",
    short_name: "WINDOWS_GAMEINPUT",
    value: crate::hints::SDL_HINT_WINDOWS_GAMEINPUT,
    doc: Some(
        "A variable controlling whether GameInput is used for raw keyboard and mouse\non Windows.\n\nThe variable can be set to the following values:\n\n- \"0\": GameInput is not used for raw keyboard and mouse events. (default)\n- \"1\": GameInput is used for raw keyboard and mouse events, if available.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WINDOWS_RAW_KEYBOARD: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOWS_RAW_KEYBOARD",
    short_name: "WINDOWS_RAW_KEYBOARD",
    value: crate::hints::SDL_HINT_WINDOWS_RAW_KEYBOARD,
    doc: Some(
        "A variable controlling whether raw keyboard events are used on Windows.\n\nThe variable can be set to the following values:\n\n- \"0\": The Windows message loop is used for keyboard events. (default)\n- \"1\": Low latency raw keyboard events are used.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WINDOWS_RAW_KEYBOARD_EXCLUDE_HOTKEYS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOWS_RAW_KEYBOARD_EXCLUDE_HOTKEYS",
    short_name: "WINDOWS_RAW_KEYBOARD_EXCLUDE_HOTKEYS",
    value: crate::hints::SDL_HINT_WINDOWS_RAW_KEYBOARD_EXCLUDE_HOTKEYS,
    doc: Some(
        "A variable controlling whether or not the RIDEV_NOHOTKEYS flag is set when\nenabling Windows raw keyboard events.\n\nThis blocks any hotkeys that have been registered by applications from\nhaving any effect beyond generating raw WM_INPUT events.\n\nThis flag does not affect system-hotkeys like ALT-TAB or CTRL-ALT-DEL, but\ndoes affect the Windows Logo key since it is a userland hotkey registered\nby explorer.exe.\n\nThe variable can be set to the following values:\n\n- \"0\": Hotkeys are not excluded. (default)\n- \"1\": Hotkeys are excluded.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_WINDOWS_RAW_KEYBOARD_INPUTSINK: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOWS_RAW_KEYBOARD_INPUTSINK",
    short_name: "WINDOWS_RAW_KEYBOARD_INPUTSINK",
    value: crate::hints::SDL_HINT_WINDOWS_RAW_KEYBOARD_INPUTSINK,
    doc: Some(
        "A variable controlling whether the RIDEV_INPUTSINK flag is set when\nenabling Windows raw keyboard events.\n\nThis enables the window to still receive input even if not in foreground.\n\nFocused windows that receive text input will still prevent input events from triggering.\n\n- \"0\": Input is not received when not in focus or foreground. (default)\n- \"1\": Input will be received even when not in focus or foreground.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.4.4.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 4)),
};
pub const METADATA_SDL_HINT_WINDOWS_FORCE_SEMAPHORE_KERNEL: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOWS_FORCE_SEMAPHORE_KERNEL",
    short_name: "WINDOWS_FORCE_SEMAPHORE_KERNEL",
    value: crate::hints::SDL_HINT_WINDOWS_FORCE_SEMAPHORE_KERNEL,
    doc: Some(
        "A variable controlling whether SDL uses Kernel Semaphores on Windows.\n\nKernel Semaphores are inter-process and require a context switch on every\ninteraction. On Windows 8 and newer, the WaitOnAddress API is available.\nUsing that and atomics to implement semaphores increases performance. SDL\nwill fall back to Kernel Objects on older OS versions or if forced to by\nthis hint.\n\nThe variable can be set to the following values:\n\n- \"0\": Use Atomics and WaitOnAddress API when available, otherwise fall\nback to Kernel Objects. (default)\n- \"1\": Force the use of Kernel Objects in all cases.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WINDOWS_INTRESOURCE_ICON: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOWS_INTRESOURCE_ICON",
    short_name: "WINDOWS_INTRESOURCE_ICON",
    value: crate::hints::SDL_HINT_WINDOWS_INTRESOURCE_ICON,
    doc: Some(
        "A variable to specify custom icon resource id from RC file on Windows\nplatform.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WINDOWS_INTRESOURCE_ICON_SMALL: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOWS_INTRESOURCE_ICON_SMALL",
    short_name: "WINDOWS_INTRESOURCE_ICON_SMALL",
    value: crate::hints::SDL_HINT_WINDOWS_INTRESOURCE_ICON_SMALL,
    doc: Some(
        "A variable to specify custom icon resource id from RC file on Windows\nplatform.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WINDOWS_USE_D3D9EX: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOWS_USE_D3D9EX",
    short_name: "WINDOWS_USE_D3D9EX",
    value: crate::hints::SDL_HINT_WINDOWS_USE_D3D9EX,
    doc: Some(
        "A variable controlling whether SDL uses the D3D9Ex API introduced in\nWindows Vista, instead of normal D3D9.\n\nDirect3D 9Ex contains changes to state management that can eliminate device\nloss errors during scenarios like Alt+Tab or UAC prompts. D3D9Ex may\nrequire some changes to your application to cope with the new behavior, so\nthis is disabled by default.\n\nFor more information on Direct3D 9Ex, see:\n\n- <https://docs.microsoft.com/en-us/windows/win32/direct3darticles/graphics-apis-in-windows-vista#direct3d-9ex>\n- <https://docs.microsoft.com/en-us/windows/win32/direct3darticles/direct3d-9ex-improvements>\n\nThe variable can be set to the following values:\n\n- \"0\": Use the original Direct3D 9 API. (default)\n- \"1\": Use the Direct3D 9Ex API on Vista and later (and fall back if D3D9Ex\nis unavailable)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_WINDOWS_ERASE_BACKGROUND_MODE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_WINDOWS_ERASE_BACKGROUND_MODE",
    short_name: "WINDOWS_ERASE_BACKGROUND_MODE",
    value: crate::hints::SDL_HINT_WINDOWS_ERASE_BACKGROUND_MODE,
    doc: Some(
        "A variable controlling whether SDL will clear the window contents when the\nWM_ERASEBKGND message is received.\n\nThe variable can be set to the following values:\n\n- \"0\"/\"never\": Never clear the window.\n- \"1\"/\"initial\": Clear the window when the first WM_ERASEBKGND event fires.\n(default)\n- \"2\"/\"always\": Clear the window on every WM_ERASEBKGND event.\n\nThis hint should be set before creating a window.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_X11_FORCE_OVERRIDE_REDIRECT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_X11_FORCE_OVERRIDE_REDIRECT",
    short_name: "X11_FORCE_OVERRIDE_REDIRECT",
    value: crate::hints::SDL_HINT_X11_FORCE_OVERRIDE_REDIRECT,
    doc: Some(
        "A variable controlling whether X11 windows are marked as override-redirect.\n\nIf set, this _might_ increase framerate at the expense of the desktop not\nworking as expected. Override-redirect windows aren't noticed by the window\nmanager at all.\n\nYou should probably only use this for fullscreen windows, and you probably\nshouldn't even use it for that. But it's here if you want to try!\n\nThe variable can be set to the following values:\n\n- \"0\": Do not mark the window as override-redirect. (default)\n- \"1\": Mark the window as override-redirect.\n\nThis hint should be set before creating a window.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_X11_WINDOW_TYPE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_X11_WINDOW_TYPE",
    short_name: "X11_WINDOW_TYPE",
    value: crate::hints::SDL_HINT_X11_WINDOW_TYPE,
    doc: Some(
        "A variable specifying the type of an X11 window.\n\nDuring [`SDL_CreateWindow`], SDL uses the _NET_WM_WINDOW_TYPE X11 property to\nreport to the window manager the type of window it wants to create. This\nmight be set to various things if [`SDL_WINDOW_TOOLTIP`] or\n[`SDL_WINDOW_POPUP_MENU`], etc, were specified. For \"normal\" windows that\nhaven't set a specific type, this hint can be used to specify a custom\ntype. For example, a dock window might set this to\n\"_NET_WM_WINDOW_TYPE_DOCK\".\n\nThis hint should be set before creating a window.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_X11_XCB_LIBRARY: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_X11_XCB_LIBRARY",
    short_name: "X11_XCB_LIBRARY",
    value: crate::hints::SDL_HINT_X11_XCB_LIBRARY,
    doc: Some(
        "Specify the XCB library to load for the X11 driver.\n\nThe default is platform-specific, often \"libX11-xcb.so.1\".\n\nThis hint should be set before initializing the video subsystem.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_XINPUT_ENABLED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_XINPUT_ENABLED",
    short_name: "XINPUT_ENABLED",
    value: crate::hints::SDL_HINT_XINPUT_ENABLED,
    doc: Some(
        "A variable controlling whether XInput should be used for controller\nhandling.\n\nThe variable can be set to the following values:\n\n- \"0\": XInput is not enabled.\n- \"1\": XInput is enabled. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_ASSERT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_ASSERT",
    short_name: "ASSERT",
    value: crate::hints::SDL_HINT_ASSERT,
    doc: Some(
        "A variable controlling response to [`SDL_assert`] failures.\n\nThe variable can be set to the following case-sensitive values:\n\n- \"abort\": Program terminates immediately.\n- \"break\": Program triggers a debugger breakpoint.\n- \"retry\": Program reruns the SDL_assert's test again.\n- \"ignore\": Program continues on, ignoring this assertion failure this\ntime.\n- \"always_ignore\": Program continues on, ignoring this assertion failure\nfor the rest of the run.\n\nNote that [`SDL_SetAssertionHandler`] offers a programmatic means to deal with\nassertion failures through a callback, and this hint is largely intended to\nbe used via environment variables by end users and automated tools.\n\nThis hint should be set before an assertion failure is triggered and can be\nchanged at any time.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_PEN_MOUSE_EVENTS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_PEN_MOUSE_EVENTS",
    short_name: "PEN_MOUSE_EVENTS",
    value: crate::hints::SDL_HINT_PEN_MOUSE_EVENTS,
    doc: Some(
        "A variable controlling whether pen events should generate synthetic mouse\nevents.\n\nThe variable can be set to the following values:\n\n- \"0\": Pen events will not generate mouse events.\n- \"1\": Pen events will generate mouse events. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_PEN_TOUCH_EVENTS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_PEN_TOUCH_EVENTS",
    short_name: "PEN_TOUCH_EVENTS",
    value: crate::hints::SDL_HINT_PEN_TOUCH_EVENTS,
    doc: Some(
        "A variable controlling whether pen events should generate synthetic touch\nevents.\n\nThe variable can be set to the following values:\n\n- \"0\": Pen events will not generate touch events.\n- \"1\": Pen events will generate touch events. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HintPriority: Group = Group {
    module: "hints",
    kind: GroupKind::Enum,
    name: "SDL_HintPriority",
    short_name: "HintPriority",
    doc: Some(
        "An enumeration of hint priorities.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_HINT_DEFAULT",
            short_name: "DEFAULT",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_HINT_NORMAL",
            short_name: "NORMAL",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_HINT_OVERRIDE",
            short_name: "OVERRIDE",
            doc: None,
            available_since: None,
        },
    ],
};
