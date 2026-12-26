pub const METADATA_SDL_HINT_ALLOW_ALT_TAB_WHILE_GRABBED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_ALLOW_ALT_TAB_WHILE_GRABBED",
    short_name: "ALLOW_ALT_TAB_WHILE_GRABBED",
    value: crate::hints::SDL_HINT_ALLOW_ALT_TAB_WHILE_GRABBED,
    doc: Some(
        "Specify the behavior of Alt+Tab while the keyboard is grabbed.\n\nBy default, SDL emulates Alt+Tab functionality while the keyboard is\ngrabbed and your window is full-screen. This prevents the user from getting\nstuck in your application if you've enabled keyboard grab.\n\nThe variable can be set to the following values:\n\n- \"0\": SDL will not handle Alt+Tab. Your application is responsible for\nhandling Alt+Tab while the keyboard is grabbed.\n- \"1\": SDL will minimize your window when Alt+Tab is pressed (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_ANDROID_ALLOW_RECREATE_ACTIVITY: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_ANDROID_ALLOW_RECREATE_ACTIVITY",
    short_name: "ANDROID_ALLOW_RECREATE_ACTIVITY",
    value: crate::hints::SDL_HINT_ANDROID_ALLOW_RECREATE_ACTIVITY,
    doc: Some(
        "A variable to control whether the SDL activity is allowed to be re-created.\n\nIf this hint is true, the activity can be recreated on demand by the OS,\nand Java static data and C++ static data remain with their current values.\nIf this hint is false, then SDL will call exit() when you return from your\nmain function and the application will be terminated and then started fresh\neach time.\n\nThe variable can be set to the following values:\n\n- \"0\": The application starts fresh at each launch. (default)\n- \"1\": The application activity can be recreated by the OS.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_ANDROID_BLOCK_ON_PAUSE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_ANDROID_BLOCK_ON_PAUSE",
    short_name: "ANDROID_BLOCK_ON_PAUSE",
    value: crate::hints::SDL_HINT_ANDROID_BLOCK_ON_PAUSE,
    doc: Some(
        "A variable to control whether the event loop will block itself when the app\nis paused.\n\nThe variable can be set to the following values:\n\n- \"0\": Non blocking.\n- \"1\": Blocking. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_ANDROID_LOW_LATENCY_AUDIO: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_ANDROID_LOW_LATENCY_AUDIO",
    short_name: "ANDROID_LOW_LATENCY_AUDIO",
    value: crate::hints::SDL_HINT_ANDROID_LOW_LATENCY_AUDIO,
    doc: Some(
        "A variable to control whether low latency audio should be enabled.\n\nSome devices have poor quality output when this is enabled, but this is\nusually an improvement in audio latency.\n\nThe variable can be set to the following values:\n\n- \"0\": Low latency audio is not enabled.\n- \"1\": Low latency audio is enabled. (default)\n\nThis hint should be set before SDL audio is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_ANDROID_TRAP_BACK_BUTTON: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_ANDROID_TRAP_BACK_BUTTON",
    short_name: "ANDROID_TRAP_BACK_BUTTON",
    value: crate::hints::SDL_HINT_ANDROID_TRAP_BACK_BUTTON,
    doc: Some(
        "A variable to control whether we trap the Android back button to handle it\nmanually.\n\nThis is necessary for the right mouse button to work on some Android\ndevices, or to be able to trap the back button for use in your code\nreliably. If this hint is true, the back button will show up as an\n[`SDL_EVENT_KEY_DOWN`] / [`SDL_EVENT_KEY_UP`] pair with a keycode of\n[`SDL_SCANCODE_AC_BACK`].\n\nThe variable can be set to the following values:\n\n- \"0\": Back button will be handled as usual for system. (default)\n- \"1\": Back button will be trapped, allowing you to handle the key press\nmanually. (This will also let right mouse click work on systems where the\nright mouse button functions as back.)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_APP_ID: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_APP_ID",
    short_name: "APP_ID",
    value: crate::hints::SDL_HINT_APP_ID,
    doc: Some(
        "A variable setting the app ID string.\n\nThis string is used by desktop compositors to identify and group windows\ntogether, as well as match applications with associated desktop settings\nand icons.\n\nThis will override [`SDL_PROP_APP_METADATA_IDENTIFIER_STRING`], if set by the\napplication.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_APP_NAME: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_APP_NAME",
    short_name: "APP_NAME",
    value: crate::hints::SDL_HINT_APP_NAME,
    doc: Some(
        "A variable setting the application name.\n\nThis hint lets you specify the application name sent to the OS when\nrequired. For example, this will often appear in volume control applets for\naudio streams, and in lists of applications which are inhibiting the\nscreensaver. You should use a string that describes your program (\"My Game\n2: The Revenge\")\n\nThis will override [`SDL_PROP_APP_METADATA_NAME_STRING`], if set by the\napplication.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_APPLE_TV_CONTROLLER_UI_EVENTS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_APPLE_TV_CONTROLLER_UI_EVENTS",
    short_name: "APPLE_TV_CONTROLLER_UI_EVENTS",
    value: crate::hints::SDL_HINT_APPLE_TV_CONTROLLER_UI_EVENTS,
    doc: Some(
        "A variable controlling whether controllers used with the Apple TV generate\nUI events.\n\nWhen UI events are generated by controller input, the app will be\nbackgrounded when the Apple TV remote's menu button is pressed, and when\nthe pause or B buttons on gamepads are pressed.\n\nMore information about properly making use of controllers for the Apple TV\ncan be found here:\n<https://developer.apple.com/tvos/human-interface-guidelines/remote-and-controllers/>\n\nThe variable can be set to the following values:\n\n- \"0\": Controller input does not generate UI events. (default)\n- \"1\": Controller input generates UI events.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_APPLE_TV_REMOTE_ALLOW_ROTATION: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_APPLE_TV_REMOTE_ALLOW_ROTATION",
    short_name: "APPLE_TV_REMOTE_ALLOW_ROTATION",
    value: crate::hints::SDL_HINT_APPLE_TV_REMOTE_ALLOW_ROTATION,
    doc: Some(
        "A variable controlling whether the Apple TV remote's joystick axes will\nautomatically match the rotation of the remote.\n\nThe variable can be set to the following values:\n\n- \"0\": Remote orientation does not affect joystick axes. (default)\n- \"1\": Joystick axes are based on the orientation of the remote.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_ALSA_DEFAULT_DEVICE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_ALSA_DEFAULT_DEVICE",
    short_name: "AUDIO_ALSA_DEFAULT_DEVICE",
    value: crate::hints::SDL_HINT_AUDIO_ALSA_DEFAULT_DEVICE,
    doc: Some(
        "Specify the default ALSA audio device name.\n\nThis variable is a specific audio device to open when the \"default\" audio\ndevice is used.\n\nThis hint will be ignored when opening the default playback device if\n[`SDL_HINT_AUDIO_ALSA_DEFAULT_PLAYBACK_DEVICE`] is set, or when opening the\ndefault recording device if [`SDL_HINT_AUDIO_ALSA_DEFAULT_RECORDING_DEVICE`] is\nset.\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n\n## See also\n- [`SDL_HINT_AUDIO_ALSA_DEFAULT_PLAYBACK_DEVICE`]\n- [`SDL_HINT_AUDIO_ALSA_DEFAULT_RECORDING_DEVICE`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_ALSA_DEFAULT_PLAYBACK_DEVICE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_ALSA_DEFAULT_PLAYBACK_DEVICE",
    short_name: "AUDIO_ALSA_DEFAULT_PLAYBACK_DEVICE",
    value: crate::hints::SDL_HINT_AUDIO_ALSA_DEFAULT_PLAYBACK_DEVICE,
    doc: Some(
        "Specify the default ALSA audio playback device name.\n\nThis variable is a specific audio device to open for playback, when the\n\"default\" audio device is used.\n\nIf this hint isn't set, SDL will check [`SDL_HINT_AUDIO_ALSA_DEFAULT_DEVICE`]\nbefore choosing a reasonable default.\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n\n## See also\n- [`SDL_HINT_AUDIO_ALSA_DEFAULT_RECORDING_DEVICE`]\n- [`SDL_HINT_AUDIO_ALSA_DEFAULT_DEVICE`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_ALSA_DEFAULT_RECORDING_DEVICE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_ALSA_DEFAULT_RECORDING_DEVICE",
    short_name: "AUDIO_ALSA_DEFAULT_RECORDING_DEVICE",
    value: crate::hints::SDL_HINT_AUDIO_ALSA_DEFAULT_RECORDING_DEVICE,
    doc: Some(
        "Specify the default ALSA audio recording device name.\n\nThis variable is a specific audio device to open for recording, when the\n\"default\" audio device is used.\n\nIf this hint isn't set, SDL will check [`SDL_HINT_AUDIO_ALSA_DEFAULT_DEVICE`]\nbefore choosing a reasonable default.\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n\n## See also\n- [`SDL_HINT_AUDIO_ALSA_DEFAULT_PLAYBACK_DEVICE`]\n- [`SDL_HINT_AUDIO_ALSA_DEFAULT_DEVICE`]\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_CATEGORY: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_CATEGORY",
    short_name: "AUDIO_CATEGORY",
    value: crate::hints::SDL_HINT_AUDIO_CATEGORY,
    doc: Some(
        "A variable controlling the audio category on iOS and macOS.\n\nThe variable can be set to the following values:\n\n- \"ambient\": Use the AVAudioSessionCategoryAmbient audio category, will be\nmuted by the phone mute switch (default)\n- \"playback\": Use the AVAudioSessionCategoryPlayback category.\n\nFor more information, see Apple's documentation:\n<https://developer.apple.com/library/content/documentation/Audio/Conceptual/AudioSessionProgrammingGuide/AudioSessionCategoriesandModes/AudioSessionCategoriesandModes.html>\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_CHANNELS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_CHANNELS",
    short_name: "AUDIO_CHANNELS",
    value: crate::hints::SDL_HINT_AUDIO_CHANNELS,
    doc: Some(
        "A variable controlling the default audio channel count.\n\nIf the application doesn't specify the audio channel count when opening the\ndevice, this hint can be used to specify a default channel count that will\nbe used. This defaults to \"1\" for recording and \"2\" for playback devices.\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_DEVICE_APP_ICON_NAME: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_DEVICE_APP_ICON_NAME",
    short_name: "AUDIO_DEVICE_APP_ICON_NAME",
    value: crate::hints::SDL_HINT_AUDIO_DEVICE_APP_ICON_NAME,
    doc: Some(
        "Specify an application icon name for an audio device.\n\nSome audio backends (such as Pulseaudio and Pipewire) allow you to set an\nXDG icon name for your application. Among other things, this icon might\nshow up in a system control panel that lets the user adjust the volume on\nspecific audio streams instead of using one giant master volume slider.\nNote that this is unrelated to the icon used by the windowing system, which\nmay be set with [`SDL_SetWindowIcon`] (or via desktop file on Wayland).\n\nSetting this to \"\" or leaving it unset will have SDL use a reasonable\ndefault, \"applications-games\", which is likely to be installed. See\n<https://specifications.freedesktop.org/icon-theme-spec/icon-theme-spec-latest.html>\nand\n<https://specifications.freedesktop.org/icon-naming-spec/icon-naming-spec-latest.html>\nfor the relevant XDG icon specs.\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_DEVICE_SAMPLE_FRAMES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_DEVICE_SAMPLE_FRAMES",
    short_name: "AUDIO_DEVICE_SAMPLE_FRAMES",
    value: crate::hints::SDL_HINT_AUDIO_DEVICE_SAMPLE_FRAMES,
    doc: Some(
        "A variable controlling device buffer size.\n\nThis hint is an integer > 0, that represents the size of the device's\nbuffer in sample frames (stereo audio data in 16-bit format is 4 bytes per\nsample frame, for example).\n\nSDL3 generally decides this value on behalf of the app, but if for some\nreason the app needs to dictate this (because they want either lower\nlatency or higher throughput AND ARE WILLING TO DEAL WITH what that might\nrequire of the app), they can specify it.\n\nSDL will try to accommodate this value, but there is no promise you'll get\nthe buffer size requested. Many platforms won't honor this request at all,\nor might adjust it.\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_DEVICE_STREAM_NAME: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_DEVICE_STREAM_NAME",
    short_name: "AUDIO_DEVICE_STREAM_NAME",
    value: crate::hints::SDL_HINT_AUDIO_DEVICE_STREAM_NAME,
    doc: Some(
        "Specify an audio stream name for an audio device.\n\nSome audio backends (such as PulseAudio) allow you to describe your audio\nstream. Among other things, this description might show up in a system\ncontrol panel that lets the user adjust the volume on specific audio\nstreams instead of using one giant master volume slider.\n\nThis hints lets you transmit that information to the OS. The contents of\nthis hint are used while opening an audio device. You should use a string\nthat describes your what your program is playing (\"audio stream\" is\nprobably sufficient in many cases, but this could be useful for something\nlike \"team chat\" if you have a headset playing VoIP audio separately).\n\nSetting this to \"\" or leaving it unset will have SDL use a reasonable\ndefault: \"audio stream\" or something similar.\n\nNote that while this talks about audio streams, this is an OS-level\nconcept, so it applies to a physical audio device in this case, and not an\n[`SDL_AudioStream`], nor an SDL logical audio device.\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_DEVICE_STREAM_ROLE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_DEVICE_STREAM_ROLE",
    short_name: "AUDIO_DEVICE_STREAM_ROLE",
    value: crate::hints::SDL_HINT_AUDIO_DEVICE_STREAM_ROLE,
    doc: Some(
        "Specify an application role for an audio device.\n\nSome audio backends (such as Pipewire) allow you to describe the role of\nyour audio stream. Among other things, this description might show up in a\nsystem control panel or software for displaying and manipulating media\nplayback/recording graphs.\n\nThis hints lets you transmit that information to the OS. The contents of\nthis hint are used while opening an audio device. You should use a string\nthat describes your what your program is playing (Game, Music, Movie,\netc...).\n\nSetting this to \"\" or leaving it unset will have SDL use a reasonable\ndefault: \"Game\" or something similar.\n\nNote that while this talks about audio streams, this is an OS-level\nconcept, so it applies to a physical audio device in this case, and not an\n[`SDL_AudioStream`], nor an SDL logical audio device.\n\nFor Windows WASAPI audio, the following roles are supported, and map to\n`AUDIO_STREAM_CATEGORY`:\n\n- \"Other\" (default)\n- \"Communications\" - Real-time communications, such as VOIP or chat\n- \"Game\" - Game audio\n- \"GameChat\" - Game chat audio, similar to \"Communications\" except that\nthis will not attenuate other audio streams\n- \"Movie\" - Music or sound with dialog\n- \"Media\" - Music or sound without dialog\n\nAndroid's AAudio target supports this hint as of SDL 3.4.4. Android does\nnot support the exact same options as WASAPI, but for portability, will\nattempt to map these same strings to the `aaudio_usage_t` constants. For\nexample, \"Movie\" and \"Media\" will both map to `AAUDIO_USAGE_MEDIA`, etc.\n\nIf your application applies its own echo cancellation, gain control, and\nnoise reduction it should also set [`SDL_HINT_AUDIO_DEVICE_RAW_STREAM`].\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_DEVICE_RAW_STREAM: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_DEVICE_RAW_STREAM",
    short_name: "AUDIO_DEVICE_RAW_STREAM",
    value: crate::hints::SDL_HINT_AUDIO_DEVICE_RAW_STREAM,
    doc: Some(
        "Specify whether this audio device should do audio processing.\n\nSome operating systems perform echo cancellation, gain control, and noise\nreduction as needed. If your application already handles these, you can set\nthis hint to prevent the OS from doing additional audio processing.\n\nThis corresponds to the WASAPI audio option `AUDCLNT_STREAMOPTIONS_RAW`.\n\nThe variable can be set to the following values:\n\n- \"0\": audio processing can be done by the OS. (default)\n- \"1\": audio processing is done by the application.\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_DISK_INPUT_FILE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_DISK_INPUT_FILE",
    short_name: "AUDIO_DISK_INPUT_FILE",
    value: crate::hints::SDL_HINT_AUDIO_DISK_INPUT_FILE,
    doc: Some(
        "Specify the input file when recording audio using the disk audio driver.\n\nThis defaults to \"sdlaudio-in.raw\"\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_DISK_OUTPUT_FILE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_DISK_OUTPUT_FILE",
    short_name: "AUDIO_DISK_OUTPUT_FILE",
    value: crate::hints::SDL_HINT_AUDIO_DISK_OUTPUT_FILE,
    doc: Some(
        "Specify the output file when playing audio using the disk audio driver.\n\nThis defaults to \"sdlaudio.raw\"\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_DISK_TIMESCALE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_DISK_TIMESCALE",
    short_name: "AUDIO_DISK_TIMESCALE",
    value: crate::hints::SDL_HINT_AUDIO_DISK_TIMESCALE,
    doc: Some(
        "A variable controlling the audio rate when using the disk audio driver.\n\nThe disk audio driver normally simulates real-time for the audio rate that\nwas specified, but you can use this variable to adjust this rate higher or\nlower down to 0. The default value is \"1.0\".\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_DRIVER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_DRIVER",
    short_name: "AUDIO_DRIVER",
    value: crate::hints::SDL_HINT_AUDIO_DRIVER,
    doc: Some(
        "A variable that specifies an audio backend to use.\n\nBy default, SDL will try all available audio backends in a reasonable order\nuntil it finds one that can work, but this hint allows the app or user to\nforce a specific driver, such as \"pipewire\" if, say, you are on PulseAudio\nbut want to try talking to the lower level instead.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_DUMMY_TIMESCALE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_DUMMY_TIMESCALE",
    short_name: "AUDIO_DUMMY_TIMESCALE",
    value: crate::hints::SDL_HINT_AUDIO_DUMMY_TIMESCALE,
    doc: Some(
        "A variable controlling the audio rate when using the dummy audio driver.\n\nThe dummy audio driver normally simulates real-time for the audio rate that\nwas specified, but you can use this variable to adjust this rate higher or\nlower down to 0. The default value is \"1.0\".\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_FORMAT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_FORMAT",
    short_name: "AUDIO_FORMAT",
    value: crate::hints::SDL_HINT_AUDIO_FORMAT,
    doc: Some(
        "A variable controlling the default audio format.\n\nIf the application doesn't specify the audio format when opening the\ndevice, this hint can be used to specify a default format that will be\nused.\n\nThe variable can be set to the following values:\n\n- \"U8\": Unsigned 8-bit audio\n- \"S8\": Signed 8-bit audio\n- \"S16LE\": Signed 16-bit little-endian audio\n- \"S16BE\": Signed 16-bit big-endian audio\n- \"S16\": Signed 16-bit native-endian audio (default)\n- \"S32LE\": Signed 32-bit little-endian audio\n- \"S32BE\": Signed 32-bit big-endian audio\n- \"S32\": Signed 32-bit native-endian audio\n- \"F32LE\": Floating point little-endian audio\n- \"F32BE\": Floating point big-endian audio\n- \"F32\": Floating point native-endian audio\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_FREQUENCY: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_FREQUENCY",
    short_name: "AUDIO_FREQUENCY",
    value: crate::hints::SDL_HINT_AUDIO_FREQUENCY,
    doc: Some(
        "A variable controlling the default audio frequency.\n\nIf the application doesn't specify the audio frequency when opening the\ndevice, this hint can be used to specify a default frequency that will be\nused. This defaults to \"44100\".\n\nThis hint should be set before an audio device is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUDIO_INCLUDE_MONITORS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUDIO_INCLUDE_MONITORS",
    short_name: "AUDIO_INCLUDE_MONITORS",
    value: crate::hints::SDL_HINT_AUDIO_INCLUDE_MONITORS,
    doc: Some(
        "A variable that causes SDL to not ignore audio \"monitors\".\n\nThis is currently only used by the PulseAudio driver.\n\nBy default, SDL ignores audio devices that aren't associated with physical\nhardware. Changing this hint to \"1\" will expose anything SDL sees that\nappears to be an audio source or sink. This will add \"devices\" to the list\nthat the user probably doesn't want or need, but it can be useful in\nscenarios where you want to hook up SDL to some sort of virtual device,\netc.\n\nThe variable can be set to the following values:\n\n- \"0\": Audio monitor devices will be ignored. (default)\n- \"1\": Audio monitor devices will show up in the device list.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUTO_UPDATE_JOYSTICKS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUTO_UPDATE_JOYSTICKS",
    short_name: "AUTO_UPDATE_JOYSTICKS",
    value: crate::hints::SDL_HINT_AUTO_UPDATE_JOYSTICKS,
    doc: Some(
        "A variable controlling whether SDL updates joystick state when getting\ninput events.\n\nThe variable can be set to the following values:\n\n- \"0\": You'll call [`SDL_UpdateJoysticks()`] manually.\n- \"1\": SDL will automatically call [`SDL_UpdateJoysticks()`]. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_AUTO_UPDATE_SENSORS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_AUTO_UPDATE_SENSORS",
    short_name: "AUTO_UPDATE_SENSORS",
    value: crate::hints::SDL_HINT_AUTO_UPDATE_SENSORS,
    doc: Some(
        "A variable controlling whether SDL updates sensor state when getting input\nevents.\n\nThe variable can be set to the following values:\n\n- \"0\": You'll call [`SDL_UpdateSensors()`] manually.\n- \"1\": SDL will automatically call [`SDL_UpdateSensors()`]. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_BMP_SAVE_LEGACY_FORMAT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_BMP_SAVE_LEGACY_FORMAT",
    short_name: "BMP_SAVE_LEGACY_FORMAT",
    value: crate::hints::SDL_HINT_BMP_SAVE_LEGACY_FORMAT,
    doc: Some(
        "Prevent SDL from using version 4 of the bitmap header when saving BMPs.\n\nThe bitmap header version 4 is required for proper alpha channel support\nand SDL will use it when required. Should this not be desired, this hint\ncan force the use of the 40 byte header version which is supported\neverywhere.\n\nThe variable can be set to the following values:\n\n- \"0\": Surfaces with a colorkey or an alpha channel are saved to a 32-bit\nBMP file with an alpha mask. SDL will use the bitmap header version 4 and\nset the alpha mask accordingly. (default)\n- \"1\": Surfaces with a colorkey or an alpha channel are saved to a 32-bit\nBMP file without an alpha mask. The alpha channel data will be in the\nfile, but applications are going to ignore it.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_CAMERA_DRIVER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_CAMERA_DRIVER",
    short_name: "CAMERA_DRIVER",
    value: crate::hints::SDL_HINT_CAMERA_DRIVER,
    doc: Some(
        "A variable that decides what camera backend to use.\n\nBy default, SDL will try all available camera backends in a reasonable\norder until it finds one that can work, but this hint allows the app or\nuser to force a specific target, such as \"directshow\" if, say, you are on\nWindows Media Foundations but want to try DirectShow instead.\n\nThe default value is unset, in which case SDL will try to figure out the\nbest camera backend on your behalf. This hint needs to be set before\n[`SDL_Init()`] is called to be useful.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_CPU_FEATURE_MASK: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_CPU_FEATURE_MASK",
    short_name: "CPU_FEATURE_MASK",
    value: crate::hints::SDL_HINT_CPU_FEATURE_MASK,
    doc: Some(
        "A variable that limits what CPU features are available.\n\nBy default, SDL marks all features the current CPU supports as available.\nThis hint allows the enabled features to be limited to a subset.\n\nWhen the hint is unset, or empty, SDL will enable all detected CPU\nfeatures.\n\nThe variable can be set to a comma separated list containing the following\nitems:\n\n- \"all\"\n- \"altivec\"\n- \"sse\"\n- \"sse2\"\n- \"sse3\"\n- \"sse41\"\n- \"sse42\"\n- \"avx\"\n- \"avx2\"\n- \"avx512f\"\n- \"arm-simd\"\n- \"neon\"\n- \"lsx\"\n- \"lasx\"\n\nThe items can be prefixed by '+'/'-' to add/remove features.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_DIRECTINPUT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_DIRECTINPUT",
    short_name: "JOYSTICK_DIRECTINPUT",
    value: crate::hints::SDL_HINT_JOYSTICK_DIRECTINPUT,
    doc: Some(
        "A variable controlling whether DirectInput should be used for controllers.\n\nThe variable can be set to the following values:\n\n- \"0\": Disable DirectInput detection.\n- \"1\": Enable DirectInput detection. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_FILE_DIALOG_DRIVER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_FILE_DIALOG_DRIVER",
    short_name: "FILE_DIALOG_DRIVER",
    value: crate::hints::SDL_HINT_FILE_DIALOG_DRIVER,
    doc: Some(
        "A variable that specifies a dialog backend to use.\n\nBy default, SDL will try all available dialog backends in a reasonable\norder until it finds one that can work, but this hint allows the app or\nuser to force a specific target.\n\nIf the specified target does not exist or is not available, the\ndialog-related function calls will fail.\n\nThis hint currently only applies to platforms using the generic \"Unix\"\ndialog implementation, but may be extended to more platforms in the future.\nNote that some Unix and Unix-like platforms have their own implementation,\nsuch as macOS and Haiku.\n\nThe variable can be set to the following values:\n\n- NULL: Select automatically (default, all platforms)\n- \"portal\": Use XDG Portals through DBus (Unix only)\n- \"zenity\": Use the Zenity program (Unix only)\n\nMore options may be added in the future.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_DISPLAY_USABLE_BOUNDS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_DISPLAY_USABLE_BOUNDS",
    short_name: "DISPLAY_USABLE_BOUNDS",
    value: crate::hints::SDL_HINT_DISPLAY_USABLE_BOUNDS,
    doc: Some(
        "Override for [`SDL_GetDisplayUsableBounds()`].\n\nIf set, this hint will override the expected results for\n[`SDL_GetDisplayUsableBounds()`] for display index 0. Generally you don't want\nto do this, but this allows an embedded system to request that some of the\nscreen be reserved for other uses when paired with a well-behaved\napplication.\n\nThe contents of this hint must be 4 comma-separated integers, the first is\nthe bounds x, then y, width and height, in that order.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_INVALID_PARAM_CHECKS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_INVALID_PARAM_CHECKS",
    short_name: "INVALID_PARAM_CHECKS",
    value: crate::hints::SDL_HINT_INVALID_PARAM_CHECKS,
    doc: Some(
        "Set the level of checking for invalid parameters passed to SDL functions.\n\nThe variable can be set to the following values:\n\n- \"1\": Enable fast parameter error checking, e.g. quick NULL checks, etc.\n- \"2\": Enable full parameter error checking, e.g. validating objects are\nthe correct type, etc. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_EMSCRIPTEN_ASYNCIFY: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_EMSCRIPTEN_ASYNCIFY",
    short_name: "EMSCRIPTEN_ASYNCIFY",
    value: crate::hints::SDL_HINT_EMSCRIPTEN_ASYNCIFY,
    doc: Some(
        "Disable giving back control to the browser automatically when running with\nasyncify.\n\nWith -s ASYNCIFY, SDL calls emscripten_sleep during operations such as\nrefreshing the screen or polling events.\n\nThis hint only applies to the emscripten platform.\n\nThe variable can be set to the following values:\n\n- \"0\": Disable emscripten_sleep calls (if you give back browser control\nmanually or use asyncify for other purposes).\n- \"1\": Enable emscripten_sleep calls. (default)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_EMSCRIPTEN_CANVAS_SELECTOR: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_EMSCRIPTEN_CANVAS_SELECTOR",
    short_name: "EMSCRIPTEN_CANVAS_SELECTOR",
    value: crate::hints::SDL_HINT_EMSCRIPTEN_CANVAS_SELECTOR,
    doc: Some(
        "Specify the CSS selector used for the \"default\" window/canvas.\n\nThis hint only applies to the emscripten platform.\n\nThis hint should be set before creating a window.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_EMSCRIPTEN_KEYBOARD_ELEMENT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_EMSCRIPTEN_KEYBOARD_ELEMENT",
    short_name: "EMSCRIPTEN_KEYBOARD_ELEMENT",
    value: crate::hints::SDL_HINT_EMSCRIPTEN_KEYBOARD_ELEMENT,
    doc: Some(
        "Override the binding element for keyboard inputs for Emscripten builds.\n\nThis hint only applies to the emscripten platform.\n\nThe variable can be one of:\n\n- \"#window\": the javascript window object\n- \"#document\": the javascript document object\n- \"#screen\": the javascript window.screen object\n- \"#canvas\": the WebGL canvas element\n- \"#none\": Don't bind anything at all\n- any other string without a leading # sign applies to the element on the\npage with that ID.\n\nThis hint should be set before creating a window.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_ENABLE_SCREEN_KEYBOARD: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_ENABLE_SCREEN_KEYBOARD",
    short_name: "ENABLE_SCREEN_KEYBOARD",
    value: crate::hints::SDL_HINT_ENABLE_SCREEN_KEYBOARD,
    doc: Some(
        "A variable that controls whether the on-screen keyboard should be shown\nwhen text input is active.\n\nThe variable can be set to the following values:\n\n- \"auto\": The on-screen keyboard will be shown if there is no physical\nkeyboard attached. (default)\n- \"0\": Do not show the on-screen keyboard.\n- \"1\": Show the on-screen keyboard, if available.\n\nThis hint must be set before [`SDL_StartTextInput()`] is called\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_ENABLE_STEAM_SCREEN_KEYBOARD: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_ENABLE_STEAM_SCREEN_KEYBOARD",
    short_name: "ENABLE_STEAM_SCREEN_KEYBOARD",
    value: crate::hints::SDL_HINT_ENABLE_STEAM_SCREEN_KEYBOARD,
    doc: Some(
        "A variable that controls whether the Steam on-screen keyboard should be\nshown when text input is active.\n\nSteam will set this hint via environment variable for games launched in Big\nPicture mode. To override this you should call [`SDL_SetHintWithPriority()`]\nwith priority [`SDL_HINT_OVERRIDE`].\n\nThe variable can be set to the following values:\n\n- \"0\": Do not show the Steam on-screen keyboard.\n- \"1\": Show the Steam on-screen keyboard.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.4.12.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 12)),
};
pub const METADATA_SDL_HINT_EVDEV_DEVICES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_EVDEV_DEVICES",
    short_name: "EVDEV_DEVICES",
    value: crate::hints::SDL_HINT_EVDEV_DEVICES,
    doc: Some(
        "A variable containing a list of evdev devices to use if udev is not\navailable.\n\nThe list of devices is in the form:\n\ndeviceclass:path\\[,deviceclass:path\\[,...\\]\\]\n\nwhere device class is an integer representing the SDL_UDEV_deviceclass and\npath is the full path to the event device.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_EVENT_LOGGING: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_EVENT_LOGGING",
    short_name: "EVENT_LOGGING",
    value: crate::hints::SDL_HINT_EVENT_LOGGING,
    doc: Some(
        "A variable controlling verbosity of the logging of SDL events pushed onto\nthe internal queue.\n\nThe variable can be set to the following values, from least to most\nverbose:\n\n- \"0\": Don't log any events. (default)\n- \"1\": Log most events (other than the really spammy ones).\n- \"2\": Include mouse and finger motion events.\n\nThis is generally meant to be used to debug SDL itself, but can be useful\nfor application developers that need better visibility into what is going\non in the event queue. Logged events are sent through [`SDL_Log()`], which\nmeans by default they appear on stdout on most platforms or maybe\nOutputDebugString() on Windows, and can be funneled by the app with\n[`SDL_SetLogOutputFunction()`], etc.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_FORCE_RAISEWINDOW: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_FORCE_RAISEWINDOW",
    short_name: "FORCE_RAISEWINDOW",
    value: crate::hints::SDL_HINT_FORCE_RAISEWINDOW,
    doc: Some(
        "A variable controlling whether raising the window should be done more\nforcefully.\n\nThe variable can be set to the following values:\n\n- \"0\": Honor the OS policy for raising windows. (default)\n- \"1\": Force the window to be raised, overriding any OS policy.\n\nAt present, this is only an issue under MS Windows, which makes it nearly\nimpossible to programmatically move a window to the foreground, for\n\"security\" reasons. See <http://stackoverflow.com/a/34414846> for a\ndiscussion.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_FRAMEBUFFER_ACCELERATION: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_FRAMEBUFFER_ACCELERATION",
    short_name: "FRAMEBUFFER_ACCELERATION",
    value: crate::hints::SDL_HINT_FRAMEBUFFER_ACCELERATION,
    doc: Some(
        "A variable controlling how 3D acceleration is used to accelerate the SDL\nscreen surface.\n\nSDL can try to accelerate the SDL screen surface by using streaming\ntextures with a 3D rendering engine. This variable controls whether and how\nthis is done.\n\nThe variable can be set to the following values:\n\n- \"0\": Disable 3D acceleration\n- \"1\": Enable 3D acceleration, using the default renderer. (default)\n- \"X\": Enable 3D acceleration, using X where X is one of the valid\nrendering drivers. (e.g. \"direct3d\", \"opengl\", etc.)\n\nThis hint should be set before calling [`SDL_GetWindowSurface()`]\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_GAMECONTROLLERCONFIG: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_GAMECONTROLLERCONFIG",
    short_name: "GAMECONTROLLERCONFIG",
    value: crate::hints::SDL_HINT_GAMECONTROLLERCONFIG,
    doc: Some(
        "A variable that lets you manually hint extra gamecontroller db entries.\n\nThe variable should be newline delimited rows of gamecontroller config\ndata, see SDL_gamepad.h\n\nYou can update mappings after SDL is initialized with\n[`SDL_GetGamepadMappingForGUID()`] and [`SDL_AddGamepadMapping()`]\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_GAMECONTROLLERCONFIG_FILE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_GAMECONTROLLERCONFIG_FILE",
    short_name: "GAMECONTROLLERCONFIG_FILE",
    value: crate::hints::SDL_HINT_GAMECONTROLLERCONFIG_FILE,
    doc: Some(
        "A variable that lets you provide a file with extra gamecontroller db\nentries.\n\nThe file should contain lines of gamecontroller config data, see\nSDL_gamepad.h\n\nYou can update mappings after SDL is initialized with\n[`SDL_GetGamepadMappingForGUID()`] and [`SDL_AddGamepadMapping()`]\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_GAMECONTROLLERTYPE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_GAMECONTROLLERTYPE",
    short_name: "GAMECONTROLLERTYPE",
    value: crate::hints::SDL_HINT_GAMECONTROLLERTYPE,
    doc: Some(
        "A variable that overrides the automatic controller type detection.\n\nThe variable should be comma separated entries, in the form: VID/PID=type\n\nThe VID and PID should be hexadecimal with exactly 4 digits, e.g. 0x00fd\n\nThis hint affects what low level protocol is used with the HIDAPI driver.\n\nThe variable can be set to the following values:\n\n- \"Xbox360\"\n- \"XboxOne\"\n- \"PS3\"\n- \"PS4\"\n- \"PS5\"\n- \"SwitchPro\"\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_GAMECONTROLLER_IGNORE_DEVICES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_GAMECONTROLLER_IGNORE_DEVICES",
    short_name: "GAMECONTROLLER_IGNORE_DEVICES",
    value: crate::hints::SDL_HINT_GAMECONTROLLER_IGNORE_DEVICES,
    doc: Some(
        "A variable containing a list of devices to skip when scanning for game\ncontrollers.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n0xAAAA/0xBBBB,0xCCCC/0xDDDD\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT",
    short_name: "GAMECONTROLLER_IGNORE_DEVICES_EXCEPT",
    value: crate::hints::SDL_HINT_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT,
    doc: Some(
        "If set, all devices will be skipped when scanning for game controllers\nexcept for the ones listed in this variable.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n0xAAAA/0xBBBB,0xCCCC/0xDDDD\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_GAMECONTROLLER_SENSOR_FUSION: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_GAMECONTROLLER_SENSOR_FUSION",
    short_name: "GAMECONTROLLER_SENSOR_FUSION",
    value: crate::hints::SDL_HINT_GAMECONTROLLER_SENSOR_FUSION,
    doc: Some(
        "A variable that controls whether the device's built-in accelerometer and\ngyro should be used as sensors for gamepads.\n\nThe variable can be set to the following values:\n\n- \"0\": Sensor fusion is disabled\n- \"1\": Sensor fusion is enabled for all controllers that lack sensors\n\nOr the variable can be a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n0xAAAA/0xBBBB,0xCCCC/0xDDDD\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint should be set before a gamepad is opened.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_GDK_TEXTINPUT_DEFAULT_TEXT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_GDK_TEXTINPUT_DEFAULT_TEXT",
    short_name: "GDK_TEXTINPUT_DEFAULT_TEXT",
    value: crate::hints::SDL_HINT_GDK_TEXTINPUT_DEFAULT_TEXT,
    doc: Some(
        "This variable sets the default text of the TextInput window on GDK\nplatforms.\n\nThis hint is available only if SDL_GDK_TEXTINPUT defined.\n\nThis hint should be set before calling [`SDL_StartTextInput()`]\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_GDK_TEXTINPUT_DESCRIPTION: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_GDK_TEXTINPUT_DESCRIPTION",
    short_name: "GDK_TEXTINPUT_DESCRIPTION",
    value: crate::hints::SDL_HINT_GDK_TEXTINPUT_DESCRIPTION,
    doc: Some(
        "This variable sets the description of the TextInput window on GDK\nplatforms.\n\nThis hint is available only if SDL_GDK_TEXTINPUT defined.\n\nThis hint should be set before calling [`SDL_StartTextInput()`]\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_GDK_TEXTINPUT_MAX_LENGTH: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_GDK_TEXTINPUT_MAX_LENGTH",
    short_name: "GDK_TEXTINPUT_MAX_LENGTH",
    value: crate::hints::SDL_HINT_GDK_TEXTINPUT_MAX_LENGTH,
    doc: Some(
        "This variable sets the maximum input length of the TextInput window on GDK\nplatforms.\n\nThe value must be a stringified integer, for example \"10\" to allow for up\nto 10 characters of text input.\n\nThis hint is available only if SDL_GDK_TEXTINPUT defined.\n\nThis hint should be set before calling [`SDL_StartTextInput()`]\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_GDK_TEXTINPUT_SCOPE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_GDK_TEXTINPUT_SCOPE",
    short_name: "GDK_TEXTINPUT_SCOPE",
    value: crate::hints::SDL_HINT_GDK_TEXTINPUT_SCOPE,
    doc: Some(
        "This variable sets the input scope of the TextInput window on GDK\nplatforms.\n\nSet this hint to change the XGameUiTextEntryInputScope value that will be\npassed to the window creation function. The value must be a stringified\ninteger, for example \"0\" for XGameUiTextEntryInputScope::Default.\n\nThis hint is available only if SDL_GDK_TEXTINPUT defined.\n\nThis hint should be set before calling [`SDL_StartTextInput()`]\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_GDK_TEXTINPUT_TITLE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_GDK_TEXTINPUT_TITLE",
    short_name: "GDK_TEXTINPUT_TITLE",
    value: crate::hints::SDL_HINT_GDK_TEXTINPUT_TITLE,
    doc: Some(
        "This variable sets the title of the TextInput window on GDK platforms.\n\nThis hint is available only if SDL_GDK_TEXTINPUT defined.\n\nThis hint should be set before calling [`SDL_StartTextInput()`]\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_HIDAPI_LIBUSB: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_HIDAPI_LIBUSB",
    short_name: "HIDAPI_LIBUSB",
    value: crate::hints::SDL_HINT_HIDAPI_LIBUSB,
    doc: Some(
        "A variable to control whether HIDAPI uses libusb for device access.\n\nBy default libusb will only be used for a few devices that require direct\nUSB access, and this can be controlled with\n[`SDL_HINT_HIDAPI_LIBUSB_WHITELIST`].\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI will not use libusb for device access.\n- \"1\": HIDAPI will use libusb for device access if available. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_HIDAPI_LIBUSB_GAMECUBE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_HIDAPI_LIBUSB_GAMECUBE",
    short_name: "HIDAPI_LIBUSB_GAMECUBE",
    value: crate::hints::SDL_HINT_HIDAPI_LIBUSB_GAMECUBE,
    doc: Some(
        "A variable to control whether HIDAPI uses libusb for GameCube adapters.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI will not use libusb for GameCube adapters.\n- \"1\": HIDAPI will use libusb for GameCube adapters if available. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.4.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 0)),
};
pub const METADATA_SDL_HINT_HIDAPI_LIBUSB_WHITELIST: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_HIDAPI_LIBUSB_WHITELIST",
    short_name: "HIDAPI_LIBUSB_WHITELIST",
    value: crate::hints::SDL_HINT_HIDAPI_LIBUSB_WHITELIST,
    doc: Some(
        "A variable to control whether HIDAPI uses libusb only for whitelisted\ndevices.\n\nBy default libusb will only be used for a few devices that require direct\nUSB access.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI will use libusb for all device access.\n- \"1\": HIDAPI will use libusb only for whitelisted devices. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_HIDAPI_UDEV: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_HIDAPI_UDEV",
    short_name: "HIDAPI_UDEV",
    value: crate::hints::SDL_HINT_HIDAPI_UDEV,
    doc: Some(
        "A variable to control whether HIDAPI uses udev for device detection.\n\nThe variable can be set to the following values:\n\n- \"0\": HIDAPI will poll for device changes.\n- \"1\": HIDAPI will use udev for device detection. (default)\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_GPU_DRIVER: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_GPU_DRIVER",
    short_name: "GPU_DRIVER",
    value: crate::hints::SDL_HINT_GPU_DRIVER,
    doc: Some(
        "A variable that specifies a GPU backend to use.\n\nBy default, SDL will try all available GPU backends in a reasonable order\nuntil it finds one that can work, but this hint allows the app or user to\nforce a specific target, such as \"direct3d12\" if, say, your hardware\nsupports Vulkan but you want to try using D3D12 instead.\n\nThis hint should be set before any GPU functions are called.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_HIDAPI_ENUMERATE_ONLY_CONTROLLERS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_HIDAPI_ENUMERATE_ONLY_CONTROLLERS",
    short_name: "HIDAPI_ENUMERATE_ONLY_CONTROLLERS",
    value: crate::hints::SDL_HINT_HIDAPI_ENUMERATE_ONLY_CONTROLLERS,
    doc: Some(
        "A variable to control whether [`SDL_hid_enumerate()`] enumerates all HID\ndevices or only controllers.\n\nThe variable can be set to the following values:\n\n- \"0\": [`SDL_hid_enumerate()`] will enumerate all HID devices.\n- \"1\": [`SDL_hid_enumerate()`] will only enumerate controllers. (default)\n\nBy default SDL will only enumerate controllers, to reduce risk of hanging\nor crashing on devices with bad drivers and avoiding macOS keyboard capture\npermission prompts.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_HIDAPI_IGNORE_DEVICES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_HIDAPI_IGNORE_DEVICES",
    short_name: "HIDAPI_IGNORE_DEVICES",
    value: crate::hints::SDL_HINT_HIDAPI_IGNORE_DEVICES,
    doc: Some(
        "A variable containing a list of devices to ignore in [`SDL_hid_enumerate()`].\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nFor example, to ignore the Shanwan DS3 controller and any Valve controller,\nyou might use the string \"0x2563/0x0523,0x28de/0x0000\"\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_IME_IMPLEMENTED_UI: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_IME_IMPLEMENTED_UI",
    short_name: "IME_IMPLEMENTED_UI",
    value: crate::hints::SDL_HINT_IME_IMPLEMENTED_UI,
    doc: Some(
        "A variable describing what IME UI elements the application can display.\n\nBy default IME UI is handled using native components by the OS where\npossible, however this can interfere with or not be visible when exclusive\nfullscreen mode is used.\n\nThe variable can be set to a comma separated list containing the following\nitems:\n\n- \"none\" or \"0\": The application can't render any IME elements, and native\nUI should be used. (default)\n- \"composition\": The application handles [`SDL_EVENT_TEXT_EDITING`] events and\ncan render the composition text.\n- \"candidates\": The application handles [`SDL_EVENT_TEXT_EDITING_CANDIDATES`]\nand can render the candidate list.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_IOS_HIDE_HOME_INDICATOR: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_IOS_HIDE_HOME_INDICATOR",
    short_name: "IOS_HIDE_HOME_INDICATOR",
    value: crate::hints::SDL_HINT_IOS_HIDE_HOME_INDICATOR,
    doc: Some(
        "A variable controlling whether the home indicator bar on iPhone X and later\nshould be hidden.\n\nThe variable can be set to the following values:\n\n- \"0\": The indicator bar is not hidden. (default for windowed applications)\n- \"1\": The indicator bar is hidden and is shown when the screen is touched\n(useful for movie playback applications).\n- \"2\": The indicator bar is dim and the first swipe makes it visible and\nthe second swipe performs the \"home\" action. (default for fullscreen\napplications)\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS",
    short_name: "JOYSTICK_ALLOW_BACKGROUND_EVENTS",
    value: crate::hints::SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS,
    doc: Some(
        "A variable that lets you enable joystick (and gamecontroller) events even\nwhen your app is in the background.\n\nThe variable can be set to the following values:\n\n- \"0\": Disable joystick & gamecontroller input events when the application\nis in the background. (default)\n- \"1\": Enable joystick & gamecontroller input events when the application\nis in the background.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_ARCADESTICK_DEVICES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_ARCADESTICK_DEVICES",
    short_name: "JOYSTICK_ARCADESTICK_DEVICES",
    value: crate::hints::SDL_HINT_JOYSTICK_ARCADESTICK_DEVICES,
    doc: Some(
        "A variable containing a list of arcade stick style controllers.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_ARCADESTICK_DEVICES_EXCLUDED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_ARCADESTICK_DEVICES_EXCLUDED",
    short_name: "JOYSTICK_ARCADESTICK_DEVICES_EXCLUDED",
    value: crate::hints::SDL_HINT_JOYSTICK_ARCADESTICK_DEVICES_EXCLUDED,
    doc: Some(
        "A variable containing a list of devices that are not arcade stick style\ncontrollers.\n\nThis will override [`SDL_HINT_JOYSTICK_ARCADESTICK_DEVICES`] and the built in\ndevice list.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_BLACKLIST_DEVICES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_BLACKLIST_DEVICES",
    short_name: "JOYSTICK_BLACKLIST_DEVICES",
    value: crate::hints::SDL_HINT_JOYSTICK_BLACKLIST_DEVICES,
    doc: Some(
        "A variable containing a list of devices that should not be considered\njoysticks.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_BLACKLIST_DEVICES_EXCLUDED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_BLACKLIST_DEVICES_EXCLUDED",
    short_name: "JOYSTICK_BLACKLIST_DEVICES_EXCLUDED",
    value: crate::hints::SDL_HINT_JOYSTICK_BLACKLIST_DEVICES_EXCLUDED,
    doc: Some(
        "A variable containing a list of devices that should be considered\njoysticks.\n\nThis will override [`SDL_HINT_JOYSTICK_BLACKLIST_DEVICES`] and the built in\ndevice list.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_DEVICE: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_DEVICE",
    short_name: "JOYSTICK_DEVICE",
    value: crate::hints::SDL_HINT_JOYSTICK_DEVICE,
    doc: Some(
        "A variable containing a comma separated list of devices to open as\njoysticks.\n\nThis variable is currently only used by the Linux joystick driver.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_ENHANCED_REPORTS: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_ENHANCED_REPORTS",
    short_name: "JOYSTICK_ENHANCED_REPORTS",
    value: crate::hints::SDL_HINT_JOYSTICK_ENHANCED_REPORTS,
    doc: Some(
        "A variable controlling whether enhanced reports should be used for\ncontrollers when using the HIDAPI driver.\n\nEnhanced reports allow rumble and effects on Bluetooth PlayStation\ncontrollers and gyro on Nintendo Switch controllers, but break Windows\nDirectInput for other applications that don't use SDL.\n\nOnce enhanced reports are enabled, they can't be disabled on PlayStation\ncontrollers without power cycling the controller.\n\nThe variable can be set to the following values:\n\n- \"0\": enhanced reports are not enabled.\n- \"1\": enhanced reports are enabled. (default)\n- \"auto\": enhanced features are advertised to the application, but SDL\ndoesn't change the controller report mode unless the application uses\nthem.\n\nThis hint can be enabled anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_FLIGHTSTICK_DEVICES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_FLIGHTSTICK_DEVICES",
    short_name: "JOYSTICK_FLIGHTSTICK_DEVICES",
    value: crate::hints::SDL_HINT_JOYSTICK_FLIGHTSTICK_DEVICES,
    doc: Some(
        "A variable containing a list of flightstick style controllers.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nThe variable can also take the form of @file, in which case the named file\nwill be loaded and interpreted as the value of the variable.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_FLIGHTSTICK_DEVICES_EXCLUDED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_FLIGHTSTICK_DEVICES_EXCLUDED",
    short_name: "JOYSTICK_FLIGHTSTICK_DEVICES_EXCLUDED",
    value: crate::hints::SDL_HINT_JOYSTICK_FLIGHTSTICK_DEVICES_EXCLUDED,
    doc: Some(
        "A variable containing a list of devices that are not flightstick style\ncontrollers.\n\nThis will override [`SDL_HINT_JOYSTICK_FLIGHTSTICK_DEVICES`] and the built in\ndevice list.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_GAMEINPUT: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_GAMEINPUT",
    short_name: "JOYSTICK_GAMEINPUT",
    value: crate::hints::SDL_HINT_JOYSTICK_GAMEINPUT,
    doc: Some(
        "A variable controlling whether GameInput should be used for controller\nhandling on Windows.\n\nThe variable can be set to the following values:\n\n- \"0\": GameInput is not used.\n- \"1\": GameInput is used.\n\nThe default is \"1\" on GDK platforms, and \"0\" otherwise.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_GAMEINPUT_RAW: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_GAMEINPUT_RAW",
    short_name: "JOYSTICK_GAMEINPUT_RAW",
    value: crate::hints::SDL_HINT_JOYSTICK_GAMEINPUT_RAW,
    doc: Some(
        "A variable controlling whether GameInput should be used for handling\nGIP devices that require raw report processing, but aren't supported\nby HIDRAW, such as Xbox One Guitars.\n\nNote that this is only supported with GameInput 3 or newer.\n\nThe variable can be set to the following values:\n\n- \"0\": GameInput is not used to handle raw GIP devices.\n- \"1\": GameInput is used.\n\nThe default is \"1\" when using GameInput 3 or newer, and is \"0\" otherwise.\n\nThis hint should be set before SDL is initialized.\n\n## Availability\nThis hint is available since SDL 3.4.4.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 4, 4)),
};
pub const METADATA_SDL_HINT_JOYSTICK_GAMECUBE_DEVICES: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_GAMECUBE_DEVICES",
    short_name: "JOYSTICK_GAMECUBE_DEVICES",
    value: crate::hints::SDL_HINT_JOYSTICK_GAMECUBE_DEVICES,
    doc: Some(
        "A variable containing a list of devices known to have a GameCube form\nfactor.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_HINT_JOYSTICK_GAMECUBE_DEVICES_EXCLUDED: Hint = Hint {
    module: "hints",
    name: "SDL_HINT_JOYSTICK_GAMECUBE_DEVICES_EXCLUDED",
    short_name: "JOYSTICK_GAMECUBE_DEVICES_EXCLUDED",
    value: crate::hints::SDL_HINT_JOYSTICK_GAMECUBE_DEVICES_EXCLUDED,
    doc: Some(
        "A variable containing a list of devices known not to have a GameCube form\nfactor.\n\nThis will override [`SDL_HINT_JOYSTICK_GAMECUBE_DEVICES`] and the built in\ndevice list.\n\nThe format of the string is a comma separated list of USB VID/PID pairs in\nhexadecimal form, e.g.\n\n`0xAAAA/0xBBBB,0xCCCC/0xDDDD`\n\nThe variable can also take the form of \"@file\", in which case the named\nfile will be loaded and interpreted as the value of the variable.\n\nThis hint can be set anytime.\n\n## Availability\nThis hint is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
