pub const METADATA_SDL_JoyAxisEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_JoyAxisEvent",
    doc: Some(
        "Joystick axis motion event structure (event.jaxis.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_JOYSTICK_AXIS_MOTION`]\n"),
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
            doc: Some("The joystick instance id\n"),
            available_since: None,
            ty: "SDL_JoystickID",
        },
        Field {
            name: "axis",
            doc: Some("The joystick axis index\n"),
            available_since: None,
            ty: "Uint8",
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
        Field {
            name: "value",
            doc: Some("The axis value (range: -32768 to 32767)\n"),
            available_since: None,
            ty: "Sint16",
        },
        Field {
            name: "padding4",
            doc: None,
            available_since: None,
            ty: "Uint16",
        },
    ],
};
pub const METADATA_SDL_JoyBallEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_JoyBallEvent",
    doc: Some(
        "Joystick trackball motion event structure (event.jball.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_JOYSTICK_BALL_MOTION`]\n"),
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
            doc: Some("The joystick instance id\n"),
            available_since: None,
            ty: "SDL_JoystickID",
        },
        Field {
            name: "ball",
            doc: Some("The joystick trackball index\n"),
            available_since: None,
            ty: "Uint8",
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
        Field {
            name: "xrel",
            doc: Some("The relative motion in the X direction\n"),
            available_since: None,
            ty: "Sint16",
        },
        Field {
            name: "yrel",
            doc: Some("The relative motion in the Y direction\n"),
            available_since: None,
            ty: "Sint16",
        },
    ],
};
pub const METADATA_SDL_JoyHatEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_JoyHatEvent",
    doc: Some(
        "Joystick hat position change event structure (event.jhat.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_JOYSTICK_HAT_MOTION`]\n"),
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
            doc: Some("The joystick instance id\n"),
            available_since: None,
            ty: "SDL_JoystickID",
        },
        Field {
            name: "hat",
            doc: Some("The joystick hat index\n"),
            available_since: None,
            ty: "Uint8",
        },
        Field {
            name: "value",
            doc: Some(
                "The hat position value.\n## See also\n- [`SDL_HAT_LEFTUP`] [`SDL_HAT_UP`] [`SDL_HAT_RIGHTUP`]\n- [`SDL_HAT_LEFT`] [`SDL_HAT_CENTERED`] [`SDL_HAT_RIGHT`]\n- [`SDL_HAT_LEFTDOWN`] [`SDL_HAT_DOWN`] [`SDL_HAT_RIGHTDOWN`]\n\nNote that zero means the POV is centered.\n",
            ),
            available_since: None,
            ty: "Uint8",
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
    ],
};
pub const METADATA_SDL_JoyButtonEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_JoyButtonEvent",
    doc: Some(
        "Joystick button event structure (event.jbutton.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_JOYSTICK_BUTTON_DOWN`] or [`SDL_EVENT_JOYSTICK_BUTTON_UP`]\n"),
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
            doc: Some("The joystick instance id\n"),
            available_since: None,
            ty: "SDL_JoystickID",
        },
        Field {
            name: "button",
            doc: Some("The joystick button index\n"),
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
    ],
};
pub const METADATA_SDL_JoyDeviceEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_JoyDeviceEvent",
    doc: Some(
        "Joystick device event structure (event.jdevice.*)\n\nSDL will send JOYSTICK_ADDED events for devices that are already plugged in\nduring [`SDL_Init`].\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_GamepadDeviceEvent`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some(
                "[`SDL_EVENT_JOYSTICK_ADDED`] or [`SDL_EVENT_JOYSTICK_REMOVED`] or [`SDL_EVENT_JOYSTICK_UPDATE_COMPLETE`]\n",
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
            name: "which",
            doc: Some("The joystick instance id\n"),
            available_since: None,
            ty: "SDL_JoystickID",
        },
    ],
};
pub const METADATA_SDL_JoyBatteryEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_JoyBatteryEvent",
    doc: Some(
        "Joystick battery level change event structure (event.jbattery.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_JOYSTICK_BATTERY_UPDATED`]\n"),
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
            doc: Some("The joystick instance id\n"),
            available_since: None,
            ty: "SDL_JoystickID",
        },
        Field {
            name: "state",
            doc: Some("The joystick battery state\n"),
            available_since: None,
            ty: "SDL_PowerState",
        },
        Field {
            name: "percent",
            doc: Some("The joystick battery percent charge remaining\n"),
            available_since: None,
            ty: "::core::ffi::c_int",
        },
    ],
};
pub const METADATA_SDL_GamepadAxisEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_GamepadAxisEvent",
    doc: Some(
        "Gamepad axis motion event structure (event.gaxis.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_GAMEPAD_AXIS_MOTION`]\n"),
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
            doc: Some("The joystick instance id\n"),
            available_since: None,
            ty: "SDL_JoystickID",
        },
        Field {
            name: "axis",
            doc: Some("The gamepad axis ([`SDL_GamepadAxis`])\n"),
            available_since: None,
            ty: "Uint8",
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
        Field {
            name: "value",
            doc: Some("The axis value (range: -32768 to 32767)\n"),
            available_since: None,
            ty: "Sint16",
        },
        Field {
            name: "padding4",
            doc: None,
            available_since: None,
            ty: "Uint16",
        },
    ],
};
pub const METADATA_SDL_GamepadButtonEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_GamepadButtonEvent",
    doc: Some(
        "Gamepad button event structure (event.gbutton.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_GAMEPAD_BUTTON_DOWN`] or [`SDL_EVENT_GAMEPAD_BUTTON_UP`]\n"),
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
            doc: Some("The joystick instance id\n"),
            available_since: None,
            ty: "SDL_JoystickID",
        },
        Field {
            name: "button",
            doc: Some("The gamepad button ([`SDL_GamepadButton`])\n"),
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
    ],
};
pub const METADATA_SDL_GamepadDeviceEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_GamepadDeviceEvent",
    doc: Some(
        "Gamepad device event structure (event.gdevice.*)\n\nJoysticks that are supported gamepads receive both an [`SDL_JoyDeviceEvent`]\nand an [`SDL_GamepadDeviceEvent`].\n\nSDL will send GAMEPAD_ADDED events for joysticks that are already plugged\nin during [`SDL_Init()`] and are recognized as gamepads. It will also send\nevents for joysticks that get gamepad mappings at runtime.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## See also\n- [`SDL_JoyDeviceEvent`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some(
                "[`SDL_EVENT_GAMEPAD_ADDED`], [`SDL_EVENT_GAMEPAD_REMOVED`], or [`SDL_EVENT_GAMEPAD_REMAPPED`], [`SDL_EVENT_GAMEPAD_UPDATE_COMPLETE`] or [`SDL_EVENT_GAMEPAD_STEAM_HANDLE_UPDATED`]\n",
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
            name: "which",
            doc: Some("The joystick instance id\n"),
            available_since: None,
            ty: "SDL_JoystickID",
        },
    ],
};
pub const METADATA_SDL_GamepadTouchpadEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_GamepadTouchpadEvent",
    doc: Some(
        "Gamepad touchpad event structure (event.gtouchpad.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some(
                "[`SDL_EVENT_GAMEPAD_TOUCHPAD_DOWN`] or [`SDL_EVENT_GAMEPAD_TOUCHPAD_MOTION`] or [`SDL_EVENT_GAMEPAD_TOUCHPAD_UP`]\n",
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
            name: "which",
            doc: Some("The joystick instance id\n"),
            available_since: None,
            ty: "SDL_JoystickID",
        },
        Field {
            name: "touchpad",
            doc: Some("The index of the touchpad\n"),
            available_since: None,
            ty: "Sint32",
        },
        Field {
            name: "finger",
            doc: Some("The index of the finger on the touchpad\n"),
            available_since: None,
            ty: "Sint32",
        },
        Field {
            name: "x",
            doc: Some("Normalized in the range 0...1 with 0 being on the left\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "y",
            doc: Some("Normalized in the range 0...1 with 0 being at the top\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
        Field {
            name: "pressure",
            doc: Some("Normalized in the range 0...1\n"),
            available_since: None,
            ty: "::core::ffi::c_float",
        },
    ],
};
pub const METADATA_SDL_GamepadSensorEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_GamepadSensorEvent",
    doc: Some(
        "Gamepad sensor event structure (event.gsensor.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some("[`SDL_EVENT_GAMEPAD_SENSOR_UPDATE`]\n"),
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
            doc: Some("The joystick instance id\n"),
            available_since: None,
            ty: "SDL_JoystickID",
        },
        Field {
            name: "sensor",
            doc: Some("The type of the sensor, one of the values of [`SDL_SensorType`]\n"),
            available_since: None,
            ty: "Sint32",
        },
        Field {
            name: "data",
            doc: Some("Up to 3 values from the sensor, as defined in SDL_sensor.h\n"),
            available_since: None,
            ty: "[::core::ffi::c_float; 3]",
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
pub const METADATA_SDL_AudioDeviceEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_AudioDeviceEvent",
    doc: Some(
        "Audio device event structure (event.adevice.*)\n\nNote that SDL will send a [`SDL_EVENT_AUDIO_DEVICE_ADDED`] event for every\ndevice it discovers during initialization. After that, this event will only\narrive when a device is hotplugged during the program's run.\n\n## Availability\nThis struct is available since SDL 3.2.0.\n\n## Notes for `sdl3-sys`\nThis struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some(
                "[`SDL_EVENT_AUDIO_DEVICE_ADDED`], or [`SDL_EVENT_AUDIO_DEVICE_REMOVED`], or [`SDL_EVENT_AUDIO_DEVICE_FORMAT_CHANGED`]\n",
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
            name: "which",
            doc: Some("[`SDL_AudioDeviceID`] for the device being added or removed or changing\n"),
            available_since: None,
            ty: "SDL_AudioDeviceID",
        },
        Field {
            name: "recording",
            doc: Some("false if a playback device, true if a recording device.\n"),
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
pub const METADATA_SDL_CameraDeviceEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_CameraDeviceEvent",
    doc: Some(
        "Camera device event structure (event.cdevice.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some(
                "[`SDL_EVENT_CAMERA_DEVICE_ADDED`], [`SDL_EVENT_CAMERA_DEVICE_REMOVED`], [`SDL_EVENT_CAMERA_DEVICE_APPROVED`], [`SDL_EVENT_CAMERA_DEVICE_DENIED`]\n",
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
            name: "which",
            doc: Some("[`SDL_CameraID`] for the device being added or removed or changing\n"),
            available_since: None,
            ty: "SDL_CameraID",
        },
    ],
};
pub const METADATA_SDL_RenderEvent: Struct = Struct {
    module: "events",
    kind: StructKind::Struct,
    name: "SDL_RenderEvent",
    doc: Some(
        "Renderer event structure (event.render.*)\n\n## Availability\nThis struct is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    fields: &[
        Field {
            name: "r#type",
            doc: Some(
                "[`SDL_EVENT_RENDER_TARGETS_RESET`], [`SDL_EVENT_RENDER_DEVICE_RESET`], [`SDL_EVENT_RENDER_DEVICE_LOST`]\n",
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
            doc: Some("The window containing the renderer in question.\n"),
            available_since: None,
            ty: "SDL_WindowID",
        },
    ],
};
