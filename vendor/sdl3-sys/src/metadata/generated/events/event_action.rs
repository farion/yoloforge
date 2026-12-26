pub const METADATA_SDL_EventAction: Group = Group {
    module: "events",
    kind: GroupKind::Enum,
    name: "SDL_EventAction",
    short_name: "EventAction",
    doc: Some(
        "The type of action to request from [`SDL_PeepEvents()`].\n\n## Availability\nThis enum is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_ADDEVENT",
            short_name: "ADDEVENT",
            doc: Some("Add events to the back of the queue.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_PEEKEVENT",
            short_name: "PEEKEVENT",
            doc: Some("Check but don't remove events from the queue front.\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_GETEVENT",
            short_name: "GETEVENT",
            doc: Some("Retrieve/remove events from the front of the queue.\n"),
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_CommonEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_CommonEvent",
    doc: Some(
        "Fields shared by every event\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some(
                "Event type, shared with all events, Uint32 to cover user events which are not in the [`SDL_EventType`] enumeration\n",
            ),
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "reserved",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "timestamp",
            doc: Some("In nanoseconds, populated using [`SDL_GetTicksNS()`]\n"),
            available_since: None,
            ty: "Uint64",
        },
    ],
};
pub const METADATA_SDL_DisplayEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_DisplayEvent",
    doc: Some(
        "Display state change event data (event.display.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("SDL_EVENT_DISPLAY_*\n"),
            available_since: None,
            ty: "SDL_EventType",
        },
        Field {
            name: "reserved",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "timestamp",
            doc: Some("In nanoseconds, populated using [`SDL_GetTicksNS()`]\n"),
            available_since: None,
            ty: "Uint64",
        },
        Field {
            name: "displayID",
            doc: Some("The associated display\n"),
            available_since: None,
            ty: "SDL_DisplayID",
        },
        Field {
            name: "data1",
            doc: Some("event dependent data\n"),
            available_since: None,
            ty: "Sint32",
        },
        Field {
            name: "data2",
            doc: Some("event dependent data\n"),
            available_since: None,
            ty: "Sint32",
        },
    ],
};
pub const METADATA_SDL_WindowEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_WindowEvent",
    doc: Some(
        "Window state change event data (event.window.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("SDL_EVENT_WINDOW_*\n"),
            available_since: None,
            ty: "SDL_EventType",
        },
        Field {
            name: "reserved",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "timestamp",
            doc: Some("In nanoseconds, populated using [`SDL_GetTicksNS()`]\n"),
            available_since: None,
            ty: "Uint64",
        },
        Field {
            name: "windowID",
            doc: Some("The associated window\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
        Field {
            name: "data1",
            doc: Some("event dependent data\n"),
            available_since: None,
            ty: "Sint32",
        },
        Field {
            name: "data2",
            doc: Some("event dependent data\n"),
            available_since: None,
            ty: "Sint32",
        },
    ],
};
pub const METADATA_SDL_KeyboardDeviceEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_KeyboardDeviceEvent",
    doc: Some(
        "Keyboard device event structure (event.kdevice.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_KEYBOARD_ADDED`] or [`SDL_EVENT_KEYBOARD_REMOVED`]\n"),
            available_since: None,
            ty: "SDL_EventType",
        },
        Field {
            name: "reserved",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "timestamp",
            doc: Some("In nanoseconds, populated using [`SDL_GetTicksNS()`]\n"),
            available_since: None,
            ty: "Uint64",
        },
        Field {
            name: "which",
            doc: Some("The keyboard instance id\n"),
            available_since: None,
            ty: "SDL_KeyboardID",
        },
    ],
};
pub const METADATA_SDL_KeyboardEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_KeyboardEvent",
    doc: Some(
        "Keyboard button event structure (event.key.*)\n\nThe `key` is the base [`SDL_Keycode`] generated by pressing the `scancode`\nusing the current keyboard layout, applying any options specified in\n[`SDL_HINT_KEYCODE_OPTIONS`]. You can get the [`SDL_Keycode`] corresponding to the\nevent scancode and modifiers directly from the keyboard layout, bypassing\n[`SDL_HINT_KEYCODE_OPTIONS`], by calling [`SDL_GetKeyFromScancode()`].\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_GetKeyFromScancode`]\n- [`SDL_HINT_KEYCODE_OPTIONS`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_KEY_DOWN`] or [`SDL_EVENT_KEY_UP`]\n"),
            available_since: None,
            ty: "SDL_EventType",
        },
        Field {
            name: "reserved",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "timestamp",
            doc: Some("In nanoseconds, populated using [`SDL_GetTicksNS()`]\n"),
            available_since: None,
            ty: "Uint64",
        },
        Field {
            name: "windowID",
            doc: Some("The window with keyboard focus, if any\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
        Field {
            name: "which",
            doc: Some("The keyboard instance id, or 0 if unknown or virtual\n"),
            available_since: None,
            ty: "SDL_KeyboardID",
        },
        Field {
            name: "scancode",
            doc: Some("SDL physical key code\n"),
            available_since: None,
            ty: "SDL_Scancode",
        },
        Field {
            name: "key",
            doc: Some("SDL virtual key code\n"),
            available_since: None,
            ty: "SDL_Keycode",
        },
        Field {
            name: "r#mod",
            doc: Some("current key modifiers\n"),
            available_since: None,
            ty: "SDL_Keymod",
        },
        Field {
            name: "raw",
            doc: Some("The platform dependent scancode for this event\n"),
            available_since: None,
            ty: "Uint16",
        },
        Field {
            name: "down",
            doc: Some("true if the key is pressed\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
        Field {
            name: "repeat",
            doc: Some("true if this is a key repeat\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
    ],
};
pub const METADATA_SDL_TextEditingEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_TextEditingEvent",
    doc: Some(
        "Keyboard text editing event structure (event.edit.*)\n\nThe start cursor is the position, in UTF-8 characters, where new typing\nwill be inserted into the editing text. The length is the number of UTF-8\ncharacters that will be replaced by new typing.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_TEXT_EDITING`]\n"),
            available_since: None,
            ty: "SDL_EventType",
        },
        Field {
            name: "reserved",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "timestamp",
            doc: Some("In nanoseconds, populated using [`SDL_GetTicksNS()`]\n"),
            available_since: None,
            ty: "Uint64",
        },
        Field {
            name: "windowID",
            doc: Some("The window with keyboard focus, if any\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
        Field {
            name: "text",
            doc: Some("The editing text\n"),
            available_since: None,
            ty: "*const ::core::ffi::c_char",
        },
        Field {
            name: "start",
            doc: Some("The start cursor of selected editing text, or -1 if not set\n"),
            available_since: None,
            ty: "Sint32",
        },
        Field {
            name: "length",
            doc: Some("The length of selected editing text, or -1 if not set\n"),
            available_since: None,
            ty: "Sint32",
        },
    ],
};
pub const METADATA_SDL_TextEditingCandidatesEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_TextEditingCandidatesEvent",
    doc: Some(
        "Keyboard IME candidates event structure (event.edit_candidates.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_TEXT_EDITING_CANDIDATES`]\n"),
            available_since: None,
            ty: "SDL_EventType",
        },
        Field {
            name: "reserved",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "timestamp",
            doc: Some("In nanoseconds, populated using [`SDL_GetTicksNS()`]\n"),
            available_since: None,
            ty: "Uint64",
        },
        Field {
            name: "windowID",
            doc: Some("The window with keyboard focus, if any\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
        Field {
            name: "candidates",
            doc: Some("The list of candidates, or NULL if there are no candidates available\n"),
            available_since: None,
            ty: "*const *const ::core::ffi::c_char",
        },
        Field {
            name: "num_candidates",
            doc: Some("The number of strings in `candidates`\n"),
            available_since: None,
            ty: "Sint32",
        },
        Field {
            name: "selected_candidate",
            doc: Some("The index of the selected candidate, or -1 if no candidate is selected\n"),
            available_since: None,
            ty: "Sint32",
        },
        Field {
            name: "horizontal",
            doc: Some("true if the list is horizontal, false if it's vertical\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
        Field {
            name: "padding1",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "padding2",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "padding3",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
    ],
};
pub const METADATA_SDL_TextInputEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_TextInputEvent",
    doc: Some(
        "Keyboard text input event structure (event.text.*)\n\nThis event will never be delivered unless text input is enabled by calling\n[`SDL_StartTextInput()`]. Text input is disabled by default!\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_StartTextInput`]\n- [`SDL_StopTextInput`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_TEXT_INPUT`]\n"),
            available_since: None,
            ty: "SDL_EventType",
        },
        Field {
            name: "reserved",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "timestamp",
            doc: Some("In nanoseconds, populated using [`SDL_GetTicksNS()`]\n"),
            available_since: None,
            ty: "Uint64",
        },
        Field {
            name: "windowID",
            doc: Some("The window with keyboard focus, if any\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
        Field {
            name: "text",
            doc: Some("The input text, UTF-8 encoded\n"),
            available_since: None,
            ty: "*const ::core::ffi::c_char",
        },
    ],
};
pub const METADATA_SDL_MouseDeviceEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_MouseDeviceEvent",
    doc: Some(
        "Mouse device event structure (event.mdevice.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_MOUSE_ADDED`] or [`SDL_EVENT_MOUSE_REMOVED`]\n"),
            available_since: None,
            ty: "SDL_EventType",
        },
        Field {
            name: "reserved",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "timestamp",
            doc: Some("In nanoseconds, populated using [`SDL_GetTicksNS()`]\n"),
            available_since: None,
            ty: "Uint64",
        },
        Field {
            name: "which",
            doc: Some("The mouse instance id\n"),
            available_since: None,
            ty: "SDL_MouseID",
        },
    ],
};
pub const METADATA_SDL_MouseMotionEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_MouseMotionEvent",
    doc: Some(
        "Mouse motion event structure (event.motion.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_MOUSE_MOTION`]\n"),
            available_since: None,
            ty: "SDL_EventType",
        },
        Field {
            name: "reserved",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "timestamp",
            doc: Some("In nanoseconds, populated using [`SDL_GetTicksNS()`]\n"),
            available_since: None,
            ty: "Uint64",
        },
        Field {
            name: "windowID",
            doc: Some("The window with mouse focus, if any\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
        Field {
            name: "which",
            doc: Some(
                "The mouse instance id in relative mode, [`SDL_TOUCH_MOUSEID`] for touch events, [`SDL_PEN_MOUSEID`] for pen events, or 0\n",
            ),
            available_since: None,
            ty: "SDL_MouseID",
        },
        Field {
            name: "state",
            doc: Some("The current button state\n"),
            available_since: None,
            ty: "SDL_MouseButtonFlags",
        },
        Field {
            name: "x",
            doc: Some("X coordinate, relative to window\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "y",
            doc: Some("Y coordinate, relative to window\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "xrel",
            doc: Some("The relative motion in the X direction\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "yrel",
            doc: Some("The relative motion in the Y direction\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
    ],
};
pub const METADATA_SDL_MouseButtonEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_MouseButtonEvent",
    doc: Some(
        "Mouse button event structure (event.button.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_MOUSE_BUTTON_DOWN`] or [`SDL_EVENT_MOUSE_BUTTON_UP`]\n"),
            available_since: None,
            ty: "SDL_EventType",
        },
        Field {
            name: "reserved",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "timestamp",
            doc: Some("In nanoseconds, populated using [`SDL_GetTicksNS()`]\n"),
            available_since: None,
            ty: "Uint64",
        },
        Field {
            name: "windowID",
            doc: Some("The window with mouse focus, if any\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
        Field {
            name: "which",
            doc: Some(
                "The mouse instance id in relative mode, [`SDL_TOUCH_MOUSEID`] for touch events, or 0\n",
            ),
            available_since: None,
            ty: "SDL_MouseID",
        },
        Field {
            name: "button",
            doc: Some("The mouse button index\n"),
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "down",
            doc: Some("true if the button is pressed\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
        Field {
            name: "clicks",
            doc: Some("1 for single-click, 2 for double-click, etc.\n"),
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "padding",
            doc: None,
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "x",
            doc: Some("X coordinate, relative to window\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "y",
            doc: Some("Y coordinate, relative to window\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
    ],
};
pub const METADATA_SDL_MouseWheelEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_MouseWheelEvent",
    doc: Some(
        "Mouse wheel event structure (event.wheel.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_MOUSE_WHEEL`]\n"),
            available_since: None,
            ty: "SDL_EventType",
        },
        Field {
            name: "reserved",
            doc: None,
            available_since: None,
            ty: "Uint32",
        },
        Field {
            name: "timestamp",
            doc: Some("In nanoseconds, populated using [`SDL_GetTicksNS()`]\n"),
            available_since: None,
            ty: "Uint64",
        },
        Field {
            name: "windowID",
            doc: Some("The window with mouse focus, if any\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
        Field {
            name: "which",
            doc: Some("The mouse instance id in relative mode or 0\n"),
            available_since: None,
            ty: "SDL_MouseID",
        },
        Field {
            name: "x",
            doc: Some(
                "The amount scrolled horizontally, positive to the right and negative to the left\n",
            ),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "y",
            doc: Some(
                "The amount scrolled vertically, positive away from the user and negative toward the user\n",
            ),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "direction",
            doc: Some(
                "Set to one of the SDL_MOUSEWHEEL_* defines. When FLIPPED the values in X and Y will be opposite. Multiply by -1 to change them back\n",
            ),
            available_since: None,
            ty: "SDL_MouseWheelDirection",
        },
        Field {
            name: "mouse_x",
            doc: Some("X coordinate, relative to window\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "mouse_y",
            doc: Some("Y coordinate, relative to window\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "integer_x",
            doc: Some(
                "The amount scrolled horizontally, accumulated to whole scroll \"ticks\" (added in 3.2.12)\n",
            ),
            available_since: None,
            ty: "Sint32",
        },
        Field {
            name: "integer_y",
            doc: Some(
                "The amount scrolled vertically, accumulated to whole scroll \"ticks\" (added in 3.2.12)\n",
            ),
            available_since: None,
            ty: "Sint32",
        },
    ],
};
