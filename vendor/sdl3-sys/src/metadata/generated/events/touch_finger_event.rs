pub const METADATA_SDL_TouchFingerEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_TouchFingerEvent",
    doc: Some(
        "Touch finger event structure (event.tfinger.*)\n\nCoordinates in this event are normalized. `x` and `y` are normalized to a\nrange between 0.0f and 1.0f, relative to the window, so (0,0) is the top\nleft and (1,1) is the bottom right. Delta coordinates `dx` and `dy` are\nnormalized in the ranges of -1.0f (traversed all the way from the bottom or\nright to all the way up or left) to 1.0f (traversed all the way from the\ntop or left to all the way down or right).\n\nNote that while the coordinates are _normalized_, they are not _clamped_,\nwhich means in some circumstances you can get a value outside of this\nrange. For example, a renderer using logical presentation might give a\nnegative value when the touch is in the letterboxing. Some platforms might\nreport a touch outside of the window, which will also be outside of the\nrange.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some(
                "[`SDL_EVENT_FINGER_DOWN`], [`SDL_EVENT_FINGER_UP`], [`SDL_EVENT_FINGER_MOTION`], or [`SDL_EVENT_FINGER_CANCELED`]\n",
            ),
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
            name: "touchID",
            doc: Some("The touch device id\n"),
            available_since: None,
            ty: "SDL_TouchID",
        },
        Field {
            name: "fingerID",
            doc: None,
            available_since: None,
            ty: "SDL_FingerID",
        },
        Field {
            name: "x",
            doc: Some("Normalized in the range 0...1\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "y",
            doc: Some("Normalized in the range 0...1\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "dx",
            doc: Some("Normalized in the range -1...1\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "dy",
            doc: Some("Normalized in the range -1...1\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "pressure",
            doc: Some("Normalized in the range 0...1\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "windowID",
            doc: Some("The window underneath the finger, if any\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
    ],
};
pub const METADATA_SDL_PinchFingerEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_PinchFingerEvent",
    doc: Some("* Pinch event structure (event.pinch.*)\n"),
    available_since: None,
    fields: &[
        Field {
            name: "r#type",
            doc: Some(
                "::SDL_EVENT_PINCH_BEGIN or ::SDL_EVENT_PINCH_UPDATE or ::SDL_EVENT_PINCH_END\n",
            ),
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
            name: "scale",
            doc: Some(
                "The scale change since the last [`SDL_EVENT_PINCH_UPDATE`]. Scale < 1 is \"zoom out\". Scale > 1 is \"zoom in\".\n",
            ),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "windowID",
            doc: Some("The window underneath the finger, if any\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
    ],
};
pub const METADATA_SDL_PenProximityEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_PenProximityEvent",
    doc: Some(
        "Pressure-sensitive pen proximity event structure (event.pproximity.*)\n\nWhen a pen becomes visible to the system (it is close enough to a tablet,\netc), SDL will send an [`SDL_EVENT_PEN_PROXIMITY_IN`] event with the new pen's\nID. This ID is valid until the pen leaves proximity again (has been removed\nfrom the tablet's area, the tablet has been unplugged, etc). If the same\npen reenters proximity again, it will be given a new ID.\n\nNote that \"proximity\" means \"close enough for the tablet to know the tool\nis there.\" The pen touching and lifting off from the tablet while not\nleaving the area are handled by [`SDL_EVENT_PEN_DOWN`] and [`SDL_EVENT_PEN_UP`].\n\nNot all platforms have a window associated with the pen during proximity\nevents. Some wait until motion/button/etc events to offer this info.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_PEN_PROXIMITY_IN`] or [`SDL_EVENT_PEN_PROXIMITY_OUT`]\n"),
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
            doc: Some("The window with pen focus, if any\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
        Field {
            name: "which",
            doc: Some("The pen instance id\n"),
            available_since: None,
            ty: "SDL_PenID",
        },
    ],
};
pub const METADATA_SDL_PenMotionEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_PenMotionEvent",
    doc: Some(
        "Pressure-sensitive pen motion event structure (event.pmotion.*)\n\nDepending on the hardware, you may get motion events when the pen is not\ntouching a tablet, for tracking a pen even when it isn't drawing. You\nshould listen for [`SDL_EVENT_PEN_DOWN`] and [`SDL_EVENT_PEN_UP`] events, or check\n`pen_state & SDL_PEN_INPUT_DOWN` to decide if a pen is \"drawing\" when\ndealing with pen motion.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_PEN_MOTION`]\n"),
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
            doc: Some("The window with pen focus, if any\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
        Field {
            name: "which",
            doc: Some("The pen instance id\n"),
            available_since: None,
            ty: "SDL_PenID",
        },
        Field {
            name: "pen_state",
            doc: Some("Complete pen input state at time of event\n"),
            available_since: None,
            ty: "SDL_PenInputFlags",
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
pub const METADATA_SDL_PenTouchEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_PenTouchEvent",
    doc: Some(
        "Pressure-sensitive pen touched event structure (event.ptouch.*)\n\nThese events come when a pen touches a surface (a tablet, etc), or lifts\noff from one.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_PEN_DOWN`] or [`SDL_EVENT_PEN_UP`]\n"),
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
            doc: Some("The window with pen focus, if any\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
        Field {
            name: "which",
            doc: Some("The pen instance id\n"),
            available_since: None,
            ty: "SDL_PenID",
        },
        Field {
            name: "pen_state",
            doc: Some("Complete pen input state at time of event\n"),
            available_since: None,
            ty: "SDL_PenInputFlags",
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
            name: "eraser",
            doc: Some("true if eraser end is used (not all pens support this).\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
        Field {
            name: "down",
            doc: Some("true if the pen is touching or false if the pen is lifted off\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
    ],
};
pub const METADATA_SDL_PenButtonEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_PenButtonEvent",
    doc: Some(
        "Pressure-sensitive pen button event structure (event.pbutton.*)\n\nThis is for buttons on the pen itself that the user might click. The pen\nitself pressing down to draw triggers a [`SDL_EVENT_PEN_DOWN`] event instead.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_PEN_BUTTON_DOWN`] or [`SDL_EVENT_PEN_BUTTON_UP`]\n"),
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
            doc: Some("The pen instance id\n"),
            available_since: None,
            ty: "SDL_PenID",
        },
        Field {
            name: "pen_state",
            doc: Some("Complete pen input state at time of event\n"),
            available_since: None,
            ty: "SDL_PenInputFlags",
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
            name: "button",
            doc: Some("The pen button index (first button is 1).\n"),
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "down",
            doc: Some("true if the button is pressed\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
    ],
};
pub const METADATA_SDL_PenAxisEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_PenAxisEvent",
    doc: Some(
        "Pressure-sensitive pen pressure / angle event structure (event.paxis.*)\n\nYou might get some of these events even if the pen isn't touching the\ntablet.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_PEN_AXIS`]\n"),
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
            doc: Some("The window with pen focus, if any\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
        Field {
            name: "which",
            doc: Some("The pen instance id\n"),
            available_since: None,
            ty: "SDL_PenID",
        },
        Field {
            name: "pen_state",
            doc: Some("Complete pen input state at time of event\n"),
            available_since: None,
            ty: "SDL_PenInputFlags",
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
            name: "axis",
            doc: Some("Axis that has changed\n"),
            available_since: None,
            ty: "SDL_PenAxis",
        },
        Field {
            name: "value",
            doc: Some("New value of axis\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
    ],
};
pub const METADATA_SDL_DropEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_DropEvent",
    doc: Some(
        "An event used to drop text or request a file open by the system\n(event.drop.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some(
                "[`SDL_EVENT_DROP_BEGIN`] or [`SDL_EVENT_DROP_FILE`] or [`SDL_EVENT_DROP_TEXT`] or [`SDL_EVENT_DROP_COMPLETE`] or [`SDL_EVENT_DROP_POSITION`]\n",
            ),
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
            doc: Some("The window that was dropped on, if any\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
        Field {
            name: "x",
            doc: Some("X coordinate, relative to window (not on begin)\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "y",
            doc: Some("Y coordinate, relative to window (not on begin)\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "source",
            doc: Some(
                "The source app that sent this drop event, or NULL if that isn't available\n",
            ),
            available_since: None,
            ty: "*const ::core::ffi::c_char",
        },
        Field {
            name: "data",
            doc: Some(
                "The text for [`SDL_EVENT_DROP_TEXT`] and the file name for [`SDL_EVENT_DROP_FILE`], NULL for other events\n",
            ),
            available_since: None,
            ty: "*const ::core::ffi::c_char",
        },
    ],
};
pub const METADATA_SDL_ClipboardEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_ClipboardEvent",
    doc: Some(
        "An event triggered when the clipboard contents have changed\n(event.clipboard.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_CLIPBOARD_UPDATE`]\n"),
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
            name: "owner",
            doc: Some("are we owning the clipboard (internal update)\n"),
            available_since: None,
            ty: "::core::primitive::bool",
        },
        Field {
            name: "num_mime_types",
            doc: Some("number of mime types\n"),
            available_since: None,
            ty: "Sint32",
        },
        Field {
            name: "mime_types",
            doc: Some("current mime types\n"),
            available_since: None,
            ty: "*mut *const ::core::ffi::c_char",
        },
    ],
};
pub const METADATA_SDL_SensorEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_SensorEvent",
    doc: Some(
        "Sensor event structure (event.sensor.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_SENSOR_UPDATE`]\n"),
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
            doc: Some("The instance ID of the sensor\n"),
            available_since: None,
            ty: "SDL_SensorID",
        },
        Field {
            name: "data",
            doc: Some(
                "Up to 6 values from the sensor - additional values can be queried using [`SDL_GetSensorData()`]\n",
            ),
            available_since: None,
            ty: "[::core::ffi::c_float; 6]",
        },
        Field {
            name: "sensor_timestamp",
            doc: Some(
                "The timestamp of the sensor reading in nanoseconds, not necessarily synchronized with the system clock\n",
            ),
            available_since: None,
            ty: "Uint64",
        },
    ],
};
pub const METADATA_SDL_QuitEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_QuitEvent",
    doc: Some(
        "The \"quit requested\" event\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_QUIT`]\n"),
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
    ],
};
pub const METADATA_SDL_UserEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_UserEvent",
    doc: Some(
        "A user-defined event type (event.user.*)\n\nThis event is unique; it is never created by SDL, but only by the\napplication. The event can be pushed onto the event queue using\n[`SDL_PushEvent()`]. The contents of the structure members are completely up to\nthe programmer; the only requirement is that '''type''' is a value obtained\nfrom [`SDL_RegisterEvents()`].\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some(
                "[`SDL_EVENT_USER`] through [`SDL_EVENT_LAST`], Uint32 because these are not in the [`SDL_EventType`] enumeration\n",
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
        Field {
            name: "windowID",
            doc: Some("The associated window if any\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
        Field {
            name: "code",
            doc: Some("User defined event code\n"),
            available_since: None,
            ty: "Sint32",
        },
        Field {
            name: "data1",
            doc: Some("User defined data pointer\n"),
            available_since: None,
            ty: "*mut ::core::ffi::c_void",
        },
        Field {
            name: "data2",
            doc: Some("User defined data pointer\n"),
            available_since: None,
            ty: "*mut ::core::ffi::c_void",
        },
    ],
};
