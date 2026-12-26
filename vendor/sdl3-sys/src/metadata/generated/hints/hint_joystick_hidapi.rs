pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI",
    short_name: "JOYSTICK_HIDAPI",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI,
    doc: Some(
        "A variable controlling whether the HIDAPI joystick drivers should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI drivers are not used.\n- \"1\": HIDAPI drivers are used. (default)\n\nThis variable is the default for all drivers, but can be overridden by the\nhints for specific drivers below.\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_COMBINE_JOY_CONS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_COMBINE_JOY_CONS",
    short_name: "JOYSTICK_HIDAPI_COMBINE_JOY_CONS",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_COMBINE_JOY_CONS,
    doc: Some(
        "A variable controlling whether Nintendo Switch Joy-Con controllers will be\ncombined into a single Pro-like controller when using the HIDAPI driver.\n\nThe variable can be set to the following values:\n\n- \"0\": Left and right Joy-Con controllers will not be combined and each\nwill be a mini-gamepad.\n- \"1\": Left and right Joy-Con controllers will be combined into a single\ncontroller. (default)\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_GAMECUBE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_GAMECUBE",
    short_name: "JOYSTICK_HIDAPI_GAMECUBE",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_GAMECUBE,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for Nintendo GameCube\ncontrollers should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`]\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_GAMECUBE_RUMBLE_BRAKE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_GAMECUBE_RUMBLE_BRAKE",
    short_name: "JOYSTICK_HIDAPI_GAMECUBE_RUMBLE_BRAKE",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_GAMECUBE_RUMBLE_BRAKE,
    doc: Some(
        "A variable controlling whether rumble is used to implement the GameCube\ncontroller's 3 rumble modes, Stop(0), Rumble(1), and StopHard(2).\n\nThis is useful for applications that need full compatibility for things\nlike ADSR envelopes. - Stop is implemented by setting low_frequency_rumble\nto 0 and high_frequency_rumble >0 - Rumble is both at any arbitrary value -\nStopHard is implemented by setting both low_frequency_rumble and\nhigh_frequency_rumble to 0\n\nThe variable can be set to the following values:\n\n- \"0\": Normal rumble behavior is behavior is used. (default)\n- \"1\": Proper GameCube controller rumble behavior is used.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_JOY_CONS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_JOY_CONS",
    short_name: "JOYSTICK_HIDAPI_JOY_CONS",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_JOY_CONS,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for Nintendo Switch\nJoy-Cons should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_JOYCON_HOME_LED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_JOYCON_HOME_LED",
    short_name: "JOYSTICK_HIDAPI_JOYCON_HOME_LED",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_JOYCON_HOME_LED,
    doc: Some(
        "A variable controlling whether the Home button LED should be turned on when\na Nintendo Switch Joy-Con controller is opened.\n\nThe variable can be set to the following values:\n\n- \"0\": home button LED is turned off\n- \"1\": home button LED is turned on\n\nBy default the Home button LED state is not changed. This hint can also be\nset to a floating point value between 0.0 and 1.0 which controls the\nbrightness of the Home button LED.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_LUNA: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_LUNA",
    short_name: "JOYSTICK_HIDAPI_LUNA",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_LUNA,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for Amazon Luna\ncontrollers connected via Bluetooth should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_NINTENDO_CLASSIC: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_NINTENDO_CLASSIC",
    short_name: "JOYSTICK_HIDAPI_NINTENDO_CLASSIC",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_NINTENDO_CLASSIC,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for Nintendo Online\nclassic controllers should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_PS3: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_PS3",
    short_name: "JOYSTICK_HIDAPI_PS3",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_PS3,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for PS3 controllers should\nbe used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`] on macOS, and \"0\" on\nother platforms.\n\nFor official Sony driver (sixaxis.sys) use\n[`SDL_HINT_JOYSTICK_HIDAPI_PS3_SIXAXIS_DRIVER`]. See\n<https://github.com/ViGEm/DsHidMini> for an alternative driver on Windows.\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_PS3_SIXAXIS_DRIVER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_PS3_SIXAXIS_DRIVER",
    short_name: "JOYSTICK_HIDAPI_PS3_SIXAXIS_DRIVER",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_PS3_SIXAXIS_DRIVER,
    doc: Some(
        "A variable controlling whether the Sony driver (sixaxis.sys) for PS3\ncontrollers (Sixaxis/DualShock 3) should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": Sony driver (sixaxis.sys) is not used.\n- \"1\": Sony driver (sixaxis.sys) is used.\n\nThe default value is 0.\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_PS4: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_PS4",
    short_name: "JOYSTICK_HIDAPI_PS4",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_PS4,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for PS4 controllers should\nbe used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_PS4_REPORT_INTERVAL: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_PS4_REPORT_INTERVAL",
    short_name: "JOYSTICK_HIDAPI_PS4_REPORT_INTERVAL",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_PS4_REPORT_INTERVAL,
    doc: Some(
        "A variable controlling the update rate of the PS4 controller over Bluetooth\nwhen using the HIDAPI driver.\n\nThis defaults to 4 ms, to match the behavior over USB, and to be more\nfriendly to other Bluetooth devices and older Bluetooth hardware on the\ncomputer. It can be set to \"1\" (1000Hz), \"2\" (500Hz) and \"4\" (250Hz)\n\nThis hint can be set anytime, but only takes effect when extended input\nreports are enabled.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_PS5: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_PS5",
    short_name: "JOYSTICK_HIDAPI_PS5",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_PS5,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for PS5 controllers should\nbe used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_PS5_PLAYER_LED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_PS5_PLAYER_LED",
    short_name: "JOYSTICK_HIDAPI_PS5_PLAYER_LED",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_PS5_PLAYER_LED,
    doc: Some(
        "A variable controlling whether the player LEDs should be lit to indicate\nwhich player is associated with a PS5 controller.\n\nThe variable can be set to the following values:\n\n- \"0\": player LEDs are not enabled.\n- \"1\": player LEDs are enabled. (default)\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_SHIELD: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_SHIELD",
    short_name: "JOYSTICK_HIDAPI_SHIELD",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_SHIELD,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for NVIDIA SHIELD\ncontrollers should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_STADIA: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_STADIA",
    short_name: "JOYSTICK_HIDAPI_STADIA",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_STADIA,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for Google Stadia\ncontrollers should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_STEAM: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_STEAM",
    short_name: "JOYSTICK_HIDAPI_STEAM",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_STEAM,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for Bluetooth Steam\nControllers should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used. (default)\n- \"1\": HIDAPI driver is used for Steam Controllers, which requires\nBluetooth access and may prompt the user for permission on iOS and\nAndroid.\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_STEAM_HOME_LED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_STEAM_HOME_LED",
    short_name: "JOYSTICK_HIDAPI_STEAM_HOME_LED",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_STEAM_HOME_LED,
    doc: Some(
        "A variable controlling whether the Steam button LED should be turned on\nwhen a Steam controller is opened.\n\nThe variable can be set to the following values:\n\n- \"0\": Steam button LED is turned off.\n- \"1\": Steam button LED is turned on.\n\nBy default the Steam button LED state is not changed. This hint can also be\nset to a floating point value between 0.0 and 1.0 which controls the\nbrightness of the Steam button LED.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_STEAMDECK: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_STEAMDECK",
    short_name: "JOYSTICK_HIDAPI_STEAMDECK",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_STEAMDECK,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for the Steam Deck builtin\ncontroller should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_STEAM_HORI: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_STEAM_HORI",
    short_name: "JOYSTICK_HIDAPI_STEAM_HORI",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_STEAM_HORI,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for HORI licensed Steam\ncontrollers should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_LG4FF: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_LG4FF",
    short_name: "JOYSTICK_HIDAPI_LG4FF",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_LG4FF,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for some Logitech wheels\nshould be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_8BITDO: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_8BITDO",
    short_name: "JOYSTICK_HIDAPI_8BITDO",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_8BITDO,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for 8BitDo controllers\nshould be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_SINPUT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_SINPUT",
    short_name: "JOYSTICK_HIDAPI_SINPUT",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_SINPUT,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for SInput controllers\nshould be used.\n\nMore info - <https://github.com/HandHeldLegend/SInput-HID>\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_ZUIKI: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_ZUIKI",
    short_name: "JOYSTICK_HIDAPI_ZUIKI",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_ZUIKI,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for ZUIKI controllers\nshould be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_FLYDIGI: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_FLYDIGI",
    short_name: "JOYSTICK_HIDAPI_FLYDIGI",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_FLYDIGI,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for Flydigi controllers\nshould be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_SWITCH: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_SWITCH",
    short_name: "JOYSTICK_HIDAPI_SWITCH",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_SWITCH,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for Nintendo Switch\ncontrollers should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_SWITCH_HOME_LED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_SWITCH_HOME_LED",
    short_name: "JOYSTICK_HIDAPI_SWITCH_HOME_LED",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_SWITCH_HOME_LED,
    doc: Some(
        "A variable controlling whether the Home button LED should be turned on when\na Nintendo Switch Pro controller is opened.\n\nThe variable can be set to the following values:\n\n- \"0\": Home button LED is turned off.\n- \"1\": Home button LED is turned on.\n\nBy default the Home button LED state is not changed. This hint can also be\nset to a floating point value between 0.0 and 1.0 which controls the\nbrightness of the Home button LED.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_SWITCH_PLAYER_LED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_SWITCH_PLAYER_LED",
    short_name: "JOYSTICK_HIDAPI_SWITCH_PLAYER_LED",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_SWITCH_PLAYER_LED,
    doc: Some(
        "A variable controlling whether the player LEDs should be lit to indicate\nwhich player is associated with a Nintendo Switch controller.\n\nThe variable can be set to the following values:\n\n- \"0\": Player LEDs are not enabled.\n- \"1\": Player LEDs are enabled. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_SWITCH2: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_SWITCH2",
    short_name: "JOYSTICK_HIDAPI_SWITCH2",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_SWITCH2,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for Nintendo Switch 2\ncontrollers should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_VERTICAL_JOY_CONS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_VERTICAL_JOY_CONS",
    short_name: "JOYSTICK_HIDAPI_VERTICAL_JOY_CONS",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_VERTICAL_JOY_CONS,
    doc: Some(
        "A variable controlling whether Nintendo Switch Joy-Con controllers will be\nin vertical mode when using the HIDAPI driver.\n\nThe variable can be set to the following values:\n\n- \"0\": Left and right Joy-Con controllers will not be in vertical mode.\n(default)\n- \"1\": Left and right Joy-Con controllers will be in vertical mode.\n\nThis hint should be set before opening a Joy-Con controller.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_WII: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_WII",
    short_name: "JOYSTICK_HIDAPI_WII",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_WII,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for Nintendo Wii and Wii U\ncontrollers should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThis driver doesn't work with the dolphinbar, so the default is false for\nnow.\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_WII_PLAYER_LED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_WII_PLAYER_LED",
    short_name: "JOYSTICK_HIDAPI_WII_PLAYER_LED",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_WII_PLAYER_LED,
    doc: Some(
        "A variable controlling whether the player LEDs should be lit to indicate\nwhich player is associated with a Wii controller.\n\nThe variable can be set to the following values:\n\n- \"0\": Player LEDs are not enabled.\n- \"1\": Player LEDs are enabled. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_XBOX: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_XBOX",
    short_name: "JOYSTICK_HIDAPI_XBOX",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_XBOX,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for XBox controllers\nshould be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is \"0\" on Windows, otherwise the value of\n[`SDL_HINT_JOYSTICK_HIDAPI`]\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_XBOX_360: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_XBOX_360",
    short_name: "JOYSTICK_HIDAPI_XBOX_360",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_XBOX_360,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for XBox 360 controllers\nshould be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI_XBOX`]\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_XBOX_360_PLAYER_LED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_XBOX_360_PLAYER_LED",
    short_name: "JOYSTICK_HIDAPI_XBOX_360_PLAYER_LED",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_XBOX_360_PLAYER_LED,
    doc: Some(
        "A variable controlling whether the player LEDs should be lit to indicate\nwhich player is associated with an Xbox 360 controller.\n\nThe variable can be set to the following values:\n\n- \"0\": Player LEDs are not enabled.\n- \"1\": Player LEDs are enabled. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_XBOX_360_WIRELESS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_XBOX_360_WIRELESS",
    short_name: "JOYSTICK_HIDAPI_XBOX_360_WIRELESS",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_XBOX_360_WIRELESS,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for XBox 360 wireless\ncontrollers should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI_XBOX_360`]\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_XBOX_ONE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_XBOX_ONE",
    short_name: "JOYSTICK_HIDAPI_XBOX_ONE",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_XBOX_ONE,
    doc: Some(
        "A variable controlling whether the HIDAPI driver for XBox One controllers\nshould be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI_XBOX`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_XBOX_ONE_HOME_LED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_XBOX_ONE_HOME_LED",
    short_name: "JOYSTICK_HIDAPI_XBOX_ONE_HOME_LED",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_XBOX_ONE_HOME_LED,
    doc: Some(
        "A variable controlling whether the Home button LED should be turned on when\nan Xbox One controller is opened.\n\nThe variable can be set to the following values:\n\n- \"0\": Home button LED is turned off.\n- \"1\": Home button LED is turned on.\n\nBy default the Home button LED state is not changed. This hint can also be\nset to a floating point value between 0.0 and 1.0 which controls the\nbrightness of the Home button LED. The default brightness is 0.4.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_GIP: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_GIP",
    short_name: "JOYSTICK_HIDAPI_GIP",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_GIP,
    doc: Some(
        "A variable controlling whether the new HIDAPI driver for wired Xbox One\n(GIP) controllers should be used.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI driver is not used.\n- \"1\": HIDAPI driver is used.\n\nThe default is the value of [`SDL_HINT_JOYSTICK_HIDAPI_XBOX_ONE`].\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HIDAPI_GIP_RESET_FOR_METADATA: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HIDAPI_GIP_RESET_FOR_METADATA",
    short_name: "JOYSTICK_HIDAPI_GIP_RESET_FOR_METADATA",
    value: crate::hints::SDL_HINT_JOYSTICK_HIDAPI_GIP_RESET_FOR_METADATA,
    doc: Some(
        "A variable controlling whether the new HIDAPI driver for wired Xbox One\n(GIP) controllers should reset the controller if it can't get the metadata\nfrom the controller.\n\nThe variable can be set to the following values:\n\n- \"0\": Assume this is a generic controller.\n- \"1\": Reset the controller to get metadata.\n\nBy default the controller is reset. This is so we can properly detect\nthe controller type.\n\nThis hint should be set before initializing joysticks and gamepads.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_IOKIT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_IOKIT",
    short_name: "JOYSTICK_IOKIT",
    value: crate::hints::SDL_HINT_JOYSTICK_IOKIT,
    doc: Some(
        "A variable controlling whether IOKit should be used for controller\nhandling.\n\nThe variable can be set to the following values:\n\n- \"0\": IOKit is not used.\n- \"1\": IOKit is used. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_LINUX_CLASSIC: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_LINUX_CLASSIC",
    short_name: "JOYSTICK_LINUX_CLASSIC",
    value: crate::hints::SDL_HINT_JOYSTICK_LINUX_CLASSIC,
    doc: Some(
        "A variable controlling whether to use the classic /dev/input/js* joystick\ninterface or the newer /dev/input/event* joystick interface on Linux.\n\nThe variable can be set to the following values:\n\n- \"0\": Use /dev/input/event* (default)\n- \"1\": Use /dev/input/js*\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_LINUX_DEADZONES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_LINUX_DEADZONES",
    short_name: "JOYSTICK_LINUX_DEADZONES",
    value: crate::hints::SDL_HINT_JOYSTICK_LINUX_DEADZONES,
    doc: Some(
        "A variable controlling whether joysticks on Linux adhere to their\nHID-defined deadzones or return unfiltered values.\n\nThe variable can be set to the following values:\n\n- \"0\": Return unfiltered joystick axis values. (default)\n- \"1\": Return axis values with deadzones taken into account.\n\nThis hint should be set before a controller is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_LINUX_DIGITAL_HATS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_LINUX_DIGITAL_HATS",
    short_name: "JOYSTICK_LINUX_DIGITAL_HATS",
    value: crate::hints::SDL_HINT_JOYSTICK_LINUX_DIGITAL_HATS,
    doc: Some(
        "A variable controlling whether joysticks on Linux will always treat 'hat'\naxis inputs (ABS_HAT0X - ABS_HAT3Y) as 8-way digital hats without checking\nwhether they may be analog.\n\nThe variable can be set to the following values:\n\n- \"0\": Only map hat axis inputs to digital hat outputs if the input axes\nappear to actually be digital. (default)\n- \"1\": Always handle the input axes numbered ABS_HAT0X to ABS_HAT3Y as\ndigital hats.\n\nThis hint should be set before a controller is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_LINUX_HAT_DEADZONES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_LINUX_HAT_DEADZONES",
    short_name: "JOYSTICK_LINUX_HAT_DEADZONES",
    value: crate::hints::SDL_HINT_JOYSTICK_LINUX_HAT_DEADZONES,
    doc: Some(
        "A variable controlling whether digital hats on Linux will apply deadzones\nto their underlying input axes or use unfiltered values.\n\nThe variable can be set to the following values:\n\n- \"0\": Return digital hat values based on unfiltered input axis values.\n- \"1\": Return digital hat values with deadzones on the input axes taken\ninto account. (default)\n\nThis hint should be set before a controller is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_MFI: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_MFI",
    short_name: "JOYSTICK_MFI",
    value: crate::hints::SDL_HINT_JOYSTICK_MFI,
    doc: Some(
        "A variable controlling whether GCController should be used for controller\nhandling.\n\nThe variable can be set to the following values:\n\n- \"0\": GCController is not used.\n- \"1\": GCController is used. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_RAWINPUT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_RAWINPUT",
    short_name: "JOYSTICK_RAWINPUT",
    value: crate::hints::SDL_HINT_JOYSTICK_RAWINPUT,
    doc: Some(
        "A variable controlling whether the RAWINPUT joystick drivers should be used\nfor better handling XInput-capable devices.\n\nThe variable can be set to the following values:\n\n- \"0\": RAWINPUT drivers are not used. (default)\n- \"1\": RAWINPUT drivers are used.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_RAWINPUT_CORRELATE_XINPUT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_RAWINPUT_CORRELATE_XINPUT",
    short_name: "JOYSTICK_RAWINPUT_CORRELATE_XINPUT",
    value: crate::hints::SDL_HINT_JOYSTICK_RAWINPUT_CORRELATE_XINPUT,
    doc: Some(
        "A variable controlling whether the RAWINPUT driver should pull correlated\ndata from XInput.\n\nThe variable can be set to the following values:\n\n- \"0\": RAWINPUT driver will only use data from raw input APIs.\n- \"1\": RAWINPUT driver will also pull data from XInput and\nWindows.Gaming.Input, providing better trigger axes, guide button\npresses, and rumble support for Xbox controllers. (default)\n\nThis hint should be set before a gamepad is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_ROG_CHAKRAM: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_ROG_CHAKRAM",
    short_name: "JOYSTICK_ROG_CHAKRAM",
    value: crate::hints::SDL_HINT_JOYSTICK_ROG_CHAKRAM,
    doc: Some(
        "A variable controlling whether the ROG Chakram mice should show up as\njoysticks.\n\nThe variable can be set to the following values:\n\n- \"0\": ROG Chakram mice do not show up as joysticks. (default)\n- \"1\": ROG Chakram mice show up as joysticks.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_THREAD: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_THREAD",
    short_name: "JOYSTICK_THREAD",
    value: crate::hints::SDL_HINT_JOYSTICK_THREAD,
    doc: Some(
        "A variable controlling whether a separate thread should be used for\nhandling joystick detection and raw input messages on Windows.\n\nThe variable can be set to the following values:\n\n- \"0\": A separate thread is not used.\n- \"1\": A separate thread is used for handling raw input messages. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_THROTTLE_DEVICES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_THROTTLE_DEVICES",
    short_name: "JOYSTICK_THROTTLE_DEVICES",
    value: crate::hints::SDL_HINT_JOYSTICK_THROTTLE_DEVICES,
    doc: Some(
        "A variable containing a list of throttle style controllers.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_THROTTLE_DEVICES_EXCLUDED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_THROTTLE_DEVICES_EXCLUDED",
    short_name: "JOYSTICK_THROTTLE_DEVICES_EXCLUDED",
    value: crate::hints::SDL_HINT_JOYSTICK_THROTTLE_DEVICES_EXCLUDED,
    doc: Some(
        "A variable containing a list of devices that are not throttle style\ncontrollers.\n\nThis will override [`SDL_HINT_JOYSTICK_THROTTLE_DEVICES`] and the built in\ndevice list.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_WGI: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_WGI",
    short_name: "JOYSTICK_WGI",
    value: crate::hints::SDL_HINT_JOYSTICK_WGI,
    doc: Some(
        "A variable controlling whether Windows.Gaming.Input should be used for\ncontroller handling.\n\nThe variable can be set to the following values:\n\n- \"0\": WGI is not used. (default)\n- \"1\": WGI is used.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_WHEEL_DEVICES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_WHEEL_DEVICES",
    short_name: "JOYSTICK_WHEEL_DEVICES",
    value: crate::hints::SDL_HINT_JOYSTICK_WHEEL_DEVICES,
    doc: Some(
        "A variable containing a list of wheel style controllers.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_WHEEL_DEVICES_EXCLUDED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_WHEEL_DEVICES_EXCLUDED",
    short_name: "JOYSTICK_WHEEL_DEVICES_EXCLUDED",
    value: crate::hints::SDL_HINT_JOYSTICK_WHEEL_DEVICES_EXCLUDED,
    doc: Some(
        "A variable containing a list of devices that are not wheel style\ncontrollers.\n\nThis will override [`SDL_HINT_JOYSTICK_WHEEL_DEVICES`] and the built in device\nlist.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_ZERO_CENTERED_DEVICES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_ZERO_CENTERED_DEVICES",
    short_name: "JOYSTICK_ZERO_CENTERED_DEVICES",
    value: crate::hints::SDL_HINT_JOYSTICK_ZERO_CENTERED_DEVICES,
    doc: Some(
        "A variable containing a list of devices known to have all axes centered at\nzero.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint should be set before a controller is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_HAPTIC_AXES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_HAPTIC_AXES",
    short_name: "JOYSTICK_HAPTIC_AXES",
    value: crate::hints::SDL_HINT_JOYSTICK_HAPTIC_AXES,
    doc: Some(
        "A variable containing a list of devices and their desired number of haptic\n(force feedback) enabled axis.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form plus the number of desired axes, e.g.\n\n`0xAAAA/0xBBBB/1,0xCCCC/0xDDDD/3`\n\nThis hint supports a \"wildcard\" device that will set the number of haptic\naxes on all initialized haptic devices which were not defined explicitly in\nthis hint.\n\n`0xFFFF/0xFFFF/1`\n\nThis hint should be set before a controller is opened. The number of haptic\naxes won't exceed the number of real axes found on the device.\n\n## Availability\nThis hint is available since SDL 3.2.5.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 5)),
};
pub const METADATA_SDL_HINT_KEYCODE_OPTIONS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_KEYCODE_OPTIONS",
    short_name: "KEYCODE_OPTIONS",
    value: crate::hints::SDL_HINT_KEYCODE_OPTIONS,
    doc: Some(
        "A variable that controls keycode representation in keyboard events.\n\nThis variable is a comma separated set of options for translating keycodes\nin events:\n\n- \"none\": Keycode options are cleared, this overrides other options.\n- \"hide_numpad\": The numpad keysyms will be translated into their\nnon-numpad versions based on the current NumLock state. For example,\nSDLK_KP_4 would become SDLK_4 if [`SDL_KMOD_NUM`] is set in the event\nmodifiers, and SDLK_LEFT if it is unset.\n- \"french_numbers\": The number row on French keyboards is inverted, so\npressing the 1 key would yield the keycode SDLK_1, or '1', instead of\nSDLK_AMPERSAND, or '&'\n- \"latin_letters\": For keyboards using non-Latin letters, such as Russian\nor Thai, the letter keys generate keycodes as though it had an English\nQWERTY layout. e.g. pressing the key associated with [`SDL_SCANCODE_A`] on a\nRussian keyboard would yield 'a' instead of a Cyrillic letter.\n\nThe default value for this hint is \"french_numbers,latin_letters\"\n\nSome platforms like Emscripten only provide modified keycodes and the\noptions are not used.\n\nThese options do not affect the return value of [`SDL_GetKeyFromScancode()`] or\n[`SDL_GetScancodeFromKey()`], they just apply to the keycode included in key\nevents.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_KMSDRM_DEVICE_INDEX: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_KMSDRM_DEVICE_INDEX",
    short_name: "KMSDRM_DEVICE_INDEX",
    value: crate::hints::SDL_HINT_KMSDRM_DEVICE_INDEX,
    doc: Some(
        "A variable that controls what KMSDRM device to use.\n\nSDL might open something like \"/dev/dri/cardNN\" to access KMSDRM\nfunctionality, where \"NN\" is a device index number. SDL makes a guess at\nthe best index to use (usually zero), but the app or user can set this hint\nto a number between 0 and 99 to force selection.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_KMSDRM_REQUIRE_DRM_MASTER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_KMSDRM_REQUIRE_DRM_MASTER",
    short_name: "KMSDRM_REQUIRE_DRM_MASTER",
    value: crate::hints::SDL_HINT_KMSDRM_REQUIRE_DRM_MASTER,
    doc: Some(
        "A variable that controls whether SDL requires DRM master access in order to\ninitialize the KMSDRM video backend.\n\nThe DRM subsystem has a concept of a \"DRM master\" which is a DRM client\nthat has the ability to set planes, set cursor, etc. When SDL is DRM\nmaster, it can draw to the screen using the SDL rendering APIs. Without DRM\nmaster, SDL is still able to process input and query attributes of attached\ndisplays, but it cannot change display state or draw to the screen\ndirectly.\n\nIn some cases, it can be useful to have the KMSDRM backend even if it\ncannot be used for rendering. An app may want to use SDL for input\nprocessing while using another rendering API (such as an MMAL overlay on\nRaspberry Pi) or using its own code to render to DRM overlays that SDL\ndoesn't support.\n\nThe variable can be set to the following values:\n\n- \"0\": SDL will allow usage of the KMSDRM backend without DRM master.\n- \"1\": SDL Will require DRM master to use the KMSDRM backend. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_KMSDRM_ATOMIC: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_KMSDRM_ATOMIC",
    short_name: "KMSDRM_ATOMIC",
    value: crate::hints::SDL_HINT_KMSDRM_ATOMIC,
    doc: Some(
        "A variable that controls whether KMSDRM will use \"atomic\" functionality.\n\nThe KMSDRM backend can use atomic commits, if both DRM_CLIENT_CAP_ATOMIC\nand DRM_CLIENT_CAP_UNIVERSAL_PLANES is supported by the system. As of SDL\n3.4.0, it will favor this functionality, but in case this doesn't work well\non a given system or other surprises, this hint can be used to disable it.\n\nThis hint can not enable the functionality if it isn't available.\n\nThe variable can be set to the following values:\n\n- \"0\": SDL will not use the KMSDRM \"atomic\" functionality.\n- \"1\": SDL will allow usage of the KMSDRM \"atomic\" functionality. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_LOGGING: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_LOGGING",
    short_name: "LOGGING",
    value: crate::hints::SDL_HINT_LOGGING,
    doc: Some(
        "A variable controlling the default SDL log levels.\n\nThis variable is a comma separated set of category=level tokens that define\nthe default logging levels for SDL applications.\n\nThe category can be a numeric category, one of \"app\", \"error\", \"assert\",\n\"system\", \"audio\", \"video\", \"render\", \"input\", \"test\", or `*` for any\nunspecified category.\n\nThe level can be a numeric level, one of \"verbose\", \"debug\", \"info\",\n\"warn\", \"error\", \"critical\", or \"quiet\" to disable that category.\n\nYou can omit the category if you want to set the logging level for all\ncategories.\n\nIf this hint isn't set, the default log levels are equivalent to:\n\n`app=info,assert=warn,test=verbose,*=error`\n\nIf the `DEBUG_INVOCATION` environment variable is set to \"1\", the default\nlog levels are equivalent to:\n\n`assert=warn,test=verbose,*=debug`\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MAC_BACKGROUND_APP: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MAC_BACKGROUND_APP",
    short_name: "MAC_BACKGROUND_APP",
    value: crate::hints::SDL_HINT_MAC_BACKGROUND_APP,
    doc: Some(
        "A variable controlling whether to force the application to become the\nforeground process when launched on macOS.\n\nThe variable can be set to the following values:\n\n- \"0\": The application is brought to the foreground when launched.\n(default)\n- \"1\": The application may remain in the background when launched.\n\nThis hint needs to be set before [`SDL_Init()`].\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MAC_CTRL_CLICK_EMULATE_RIGHT_CLICK: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MAC_CTRL_CLICK_EMULATE_RIGHT_CLICK",
    short_name: "MAC_CTRL_CLICK_EMULATE_RIGHT_CLICK",
    value: crate::hints::SDL_HINT_MAC_CTRL_CLICK_EMULATE_RIGHT_CLICK,
    doc: Some(
        "A variable that determines whether Ctrl+Click should generate a right-click\nevent on macOS.\n\nThe variable can be set to the following values:\n\n- \"0\": Ctrl+Click does not generate a right mouse button click event.\n(default)\n- \"1\": Ctrl+Click generated a right mouse button click event.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MAC_OPENGL_ASYNC_DISPATCH: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MAC_OPENGL_ASYNC_DISPATCH",
    short_name: "MAC_OPENGL_ASYNC_DISPATCH",
    value: crate::hints::SDL_HINT_MAC_OPENGL_ASYNC_DISPATCH,
    doc: Some(
        "A variable controlling whether dispatching OpenGL context updates should\nblock the dispatching thread until the main thread finishes processing on\nmacOS.\n\nThe variable can be set to the following values:\n\n- \"0\": Dispatching OpenGL context updates will block the dispatching thread\nuntil the main thread finishes processing. (default)\n- \"1\": Dispatching OpenGL context updates will allow the dispatching thread\nto continue execution.\n\nGenerally you want the default, but if you have OpenGL code in a background\nthread on a Mac, and the main thread hangs because it's waiting for that\nbackground thread, but that background thread is also hanging because it's\nwaiting for the main thread to do an update, this might fix your issue.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MAC_OPTION_AS_ALT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MAC_OPTION_AS_ALT",
    short_name: "MAC_OPTION_AS_ALT",
    value: crate::hints::SDL_HINT_MAC_OPTION_AS_ALT,
    doc: Some(
        "A variable controlling whether the Option key on macOS should be remapped\nto act as the Alt key.\n\nThe variable can be set to the following values:\n\n- \"none\": The Option key is not remapped to Alt. (default)\n- \"only_left\": Only the left Option key is remapped to Alt.\n- \"only_right\": Only the right Option key is remapped to Alt.\n- \"both\": Both Option keys are remapped to Alt.\n\nThis will prevent the triggering of key compositions that rely on the\nOption key, but will still send the Alt modifier for keyboard events. In\nthe case that both Alt and Option are pressed, the Option key will be\nignored. This is particularly useful for applications like terminal\nemulators and graphical user interfaces (GUIs) that rely on Alt key\nfunctionality for shortcuts or navigation. This does not apply to\n[`SDL_GetKeyFromScancode`] and only has an effect if IME is enabled.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MAC_SCROLL_MOMENTUM: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MAC_SCROLL_MOMENTUM",
    short_name: "MAC_SCROLL_MOMENTUM",
    value: crate::hints::SDL_HINT_MAC_SCROLL_MOMENTUM,
    doc: Some(
        "A variable controlling whether [`SDL_EVENT_MOUSE_WHEEL`] event values will have\nmomentum on macOS.\n\nThe variable can be set to the following values:\n\n- \"0\": The mouse wheel events will have no momentum. (default)\n- \"1\": The mouse wheel events will have momentum.\n\nThis hint needs to be set before [`SDL_Init()`].\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MAC_PRESS_AND_HOLD: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MAC_PRESS_AND_HOLD",
    short_name: "MAC_PRESS_AND_HOLD",
    value: crate::hints::SDL_HINT_MAC_PRESS_AND_HOLD,
    doc: Some(
        "A variable controlling whether holding down a key will repeat the pressed\nkey or open the accents menu on macOS.\n\nThe variable can be set to the following values:\n\n- \"0\": Holding a key will repeat the pressed key.\n- \"1\": Holding a key will open the accents menu for that key. (default)\n\nThis hint needs to be set before [`SDL_Init()`].\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_MAIN_CALLBACK_RATE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MAIN_CALLBACK_RATE",
    short_name: "MAIN_CALLBACK_RATE",
    value: crate::hints::SDL_HINT_MAIN_CALLBACK_RATE,
    doc: Some(
        "Request [`SDL_AppIterate()`] be called at a specific rate.\n\nIf this is set to a number, it represents Hz, so \"60\" means try to iterate\n60 times per second. \"0\" means to iterate as fast as possible. Negative\nvalues are illegal, but reserved, in case they are useful in a future\nrevision of SDL.\n\nThere are other strings that have special meaning. If set to \"waitevent\",\n[`SDL_AppIterate`] will not be called until new event(s) have arrived (and been\nprocessed by [`SDL_AppEvent`]). This can be useful for apps that are completely\nidle except in response to input.\n\nOn some platforms, or if you are using [`SDL_main`] instead of [`SDL_AppIterate`],\nthis hint is ignored. When the hint can be used, it is allowed to be\nchanged at any time.\n\nThis defaults to 0, and specifying NULL for the hint's value will restore\nthe default.\n\nThis doesn't have to be an integer value. For example, \"59.94\" won't be\nrounded to an integer rate; the digits after the decimal are actually\nrespected.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MOUSE_AUTO_CAPTURE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MOUSE_AUTO_CAPTURE",
    short_name: "MOUSE_AUTO_CAPTURE",
    value: crate::hints::SDL_HINT_MOUSE_AUTO_CAPTURE,
    doc: Some(
        "A variable controlling whether the mouse is captured while mouse buttons\nare pressed.\n\nThe variable can be set to the following values:\n\n- \"0\": The mouse is not captured while mouse buttons are pressed.\n- \"1\": The mouse is captured while mouse buttons are pressed.\n\nBy default the mouse is captured while mouse buttons are pressed so if the\nmouse is dragged outside the window, the application continues to receive\nmouse events until the button is released.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MOUSE_DOUBLE_CLICK_RADIUS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MOUSE_DOUBLE_CLICK_RADIUS",
    short_name: "MOUSE_DOUBLE_CLICK_RADIUS",
    value: crate::hints::SDL_HINT_MOUSE_DOUBLE_CLICK_RADIUS,
    doc: Some(
        "A variable setting the double click radius, in pixels.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MOUSE_DOUBLE_CLICK_TIME: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MOUSE_DOUBLE_CLICK_TIME",
    short_name: "MOUSE_DOUBLE_CLICK_TIME",
    value: crate::hints::SDL_HINT_MOUSE_DOUBLE_CLICK_TIME,
    doc: Some(
        "A variable setting the double click time, in milliseconds.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MOUSE_DEFAULT_SYSTEM_CURSOR: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MOUSE_DEFAULT_SYSTEM_CURSOR",
    short_name: "MOUSE_DEFAULT_SYSTEM_CURSOR",
    value: crate::hints::SDL_HINT_MOUSE_DEFAULT_SYSTEM_CURSOR,
    doc: Some(
        "A variable setting which system cursor to use as the default cursor.\n\nThis should be an integer corresponding to the [`SDL_SystemCursor`] enum. The\ndefault value is zero ([`SDL_SYSTEM_CURSOR_DEFAULT`]).\n\nThis hint needs to be set before [`SDL_Init()`].\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MOUSE_DPI_SCALE_CURSORS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MOUSE_DPI_SCALE_CURSORS",
    short_name: "MOUSE_DPI_SCALE_CURSORS",
    value: crate::hints::SDL_HINT_MOUSE_DPI_SCALE_CURSORS,
    doc: Some(
        "A variable setting whether we should scale cursors by the current display\nscale.\n\nThe variable can be set to the following values:\n\n- \"0\": Cursors will not change size based on the display content scale.\n(default)\n- \"1\": Cursors will automatically match the display content scale (e.g. a\n2x sized cursor will be used when the window is on a monitor with 200%\nscale). This is currently implemented on Windows.\n\nThis hint needs to be set before creating cursors.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_MOUSE_EMULATE_WARP_WITH_RELATIVE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MOUSE_EMULATE_WARP_WITH_RELATIVE",
    short_name: "MOUSE_EMULATE_WARP_WITH_RELATIVE",
    value: crate::hints::SDL_HINT_MOUSE_EMULATE_WARP_WITH_RELATIVE,
    doc: Some(
        "A variable controlling whether warping a hidden mouse cursor will activate\nrelative mouse mode.\n\nWhen this hint is set, the mouse cursor is hidden, and multiple warps to\nthe window center occur within a short time period, SDL will emulate mouse\nwarps using relative mouse mode. This can provide smoother and more\nreliable mouse motion for some older games, which continuously calculate\nthe distance traveled by the mouse pointer and warp it back to the center\nof the window, rather than using relative mouse motion.\n\nNote that relative mouse mode may have different mouse acceleration\nbehavior than pointer warps.\n\nIf your application needs to repeatedly warp the hidden mouse cursor at a\nhigh-frequency for other purposes, it should disable this hint.\n\nThe variable can be set to the following values:\n\n- \"0\": Attempts to warp the mouse will always be made.\n- \"1\": Some mouse warps will be emulated by forcing relative mouse mode.\n(default)\n\nIf not set, this is automatically enabled unless an application uses\nrelative mouse mode directly.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MOUSE_FOCUS_CLICKTHROUGH: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MOUSE_FOCUS_CLICKTHROUGH",
    short_name: "MOUSE_FOCUS_CLICKTHROUGH",
    value: crate::hints::SDL_HINT_MOUSE_FOCUS_CLICKTHROUGH,
    doc: Some(
        "Allow mouse click events when clicking to focus an SDL window.\n\nThe variable can be set to the following values:\n\n- \"0\": Ignore mouse clicks that activate a window. (default)\n- \"1\": Generate events for mouse clicks that activate a window.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MOUSE_NORMAL_SPEED_SCALE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MOUSE_NORMAL_SPEED_SCALE",
    short_name: "MOUSE_NORMAL_SPEED_SCALE",
    value: crate::hints::SDL_HINT_MOUSE_NORMAL_SPEED_SCALE,
    doc: Some(
        "A variable setting the speed scale for mouse motion, in floating point,\nwhen the mouse is not in relative mode.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_MOUSE_RELATIVE_MODE_CENTER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_MOUSE_RELATIVE_MODE_CENTER",
    short_name: "MOUSE_RELATIVE_MODE_CENTER",
    value: crate::hints::SDL_HINT_MOUSE_RELATIVE_MODE_CENTER,
    doc: Some(
        "A variable controlling whether relative mouse mode constrains the mouse to\nthe center of the window.\n\nConstraining to the center of the window works better for FPS games and\nwhen the application is running over RDP. Constraining to the whole window\nworks better for 2D games and increases the chance that the mouse will be\nin the correct position when using high DPI mice.\n\nThe variable can be set to the following values:\n\n- \"0\": Relative mouse mode constrains the mouse to the window.\n- \"1\": Relative mouse mode constrains the mouse to the center of the\nwindow. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
