/// Camera device event structure (event.cdevice.*)
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_CameraDeviceEvent {
    /// [`SDL_EVENT_CAMERA_DEVICE_ADDED`], [`SDL_EVENT_CAMERA_DEVICE_REMOVED`], [`SDL_EVENT_CAMERA_DEVICE_APPROVED`], [`SDL_EVENT_CAMERA_DEVICE_DENIED`]
    pub r#type: SDL_EventType,
    pub reserved: Uint32,
    /// In nanoseconds, populated using [`SDL_GetTicksNS()`]
    pub timestamp: Uint64,
    /// [`SDL_CameraID`] for the device being added or removed or changing
    pub which: SDL_CameraID,
}

/// Renderer event structure (event.render.*)
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_RenderEvent {
    /// [`SDL_EVENT_RENDER_TARGETS_RESET`], [`SDL_EVENT_RENDER_DEVICE_RESET`], [`SDL_EVENT_RENDER_DEVICE_LOST`]
    pub r#type: SDL_EventType,
    pub reserved: Uint32,
    /// In nanoseconds, populated using [`SDL_GetTicksNS()`]
    pub timestamp: Uint64,
    /// The window containing the renderer in question.
    pub windowID: SDL_WindowID,
}

/// Touch finger event structure (event.tfinger.*)
///
/// Coordinates in this event are normalized. `x` and `y` are normalized to a
/// range between 0.0f and 1.0f, relative to the window, so (0,0) is the top
/// left and (1,1) is the bottom right. Delta coordinates `dx` and `dy` are
/// normalized in the ranges of -1.0f (traversed all the way from the bottom or
/// right to all the way up or left) to 1.0f (traversed all the way from the
/// top or left to all the way down or right).
///
/// Note that while the coordinates are _normalized_, they are not _clamped_,
/// which means in some circumstances you can get a value outside of this
/// range. For example, a renderer using logical presentation might give a
/// negative value when the touch is in the letterboxing. Some platforms might
/// report a touch outside of the window, which will also be outside of the
/// range.
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_TouchFingerEvent {
    /// [`SDL_EVENT_FINGER_DOWN`], [`SDL_EVENT_FINGER_UP`], [`SDL_EVENT_FINGER_MOTION`], or [`SDL_EVENT_FINGER_CANCELED`]
    pub r#type: SDL_EventType,
    pub reserved: Uint32,
    /// In nanoseconds, populated using [`SDL_GetTicksNS()`]
    pub timestamp: Uint64,
    /// The touch device id
    pub touchID: SDL_TouchID,
    pub fingerID: SDL_FingerID,
    /// Normalized in the range 0...1
    pub x: ::core::ffi::c_float,
    /// Normalized in the range 0...1
    pub y: ::core::ffi::c_float,
    /// Normalized in the range -1...1
    pub dx: ::core::ffi::c_float,
    /// Normalized in the range -1...1
    pub dy: ::core::ffi::c_float,
    /// Normalized in the range 0...1
    pub pressure: ::core::ffi::c_float,
    /// The window underneath the finger, if any
    pub windowID: SDL_WindowID,
}

/// * Pinch event structure (event.pinch.*)
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_PinchFingerEvent {
    /// ::SDL_EVENT_PINCH_BEGIN or ::SDL_EVENT_PINCH_UPDATE or ::SDL_EVENT_PINCH_END
    pub r#type: SDL_EventType,
    pub reserved: Uint32,
    /// In nanoseconds, populated using [`SDL_GetTicksNS()`]
    pub timestamp: Uint64,
    /// The scale change since the last [`SDL_EVENT_PINCH_UPDATE`]. Scale < 1 is "zoom out". Scale > 1 is "zoom in".
    pub scale: ::core::ffi::c_float,
    /// The window underneath the finger, if any
    pub windowID: SDL_WindowID,
}

/// Pressure-sensitive pen proximity event structure (event.pproximity.*)
///
/// When a pen becomes visible to the system (it is close enough to a tablet,
/// etc), SDL will send an [`SDL_EVENT_PEN_PROXIMITY_IN`] event with the new pen's
/// ID. This ID is valid until the pen leaves proximity again (has been removed
/// from the tablet's area, the tablet has been unplugged, etc). If the same
/// pen reenters proximity again, it will be given a new ID.
///
/// Note that "proximity" means "close enough for the tablet to know the tool
/// is there." The pen touching and lifting off from the tablet while not
/// leaving the area are handled by [`SDL_EVENT_PEN_DOWN`] and [`SDL_EVENT_PEN_UP`].
///
/// Not all platforms have a window associated with the pen during proximity
/// events. Some wait until motion/button/etc events to offer this info.
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_PenProximityEvent {
    /// [`SDL_EVENT_PEN_PROXIMITY_IN`] or [`SDL_EVENT_PEN_PROXIMITY_OUT`]
    pub r#type: SDL_EventType,
    pub reserved: Uint32,
    /// In nanoseconds, populated using [`SDL_GetTicksNS()`]
    pub timestamp: Uint64,
    /// The window with pen focus, if any
    pub windowID: SDL_WindowID,
    /// The pen instance id
    pub which: SDL_PenID,
}

/// Pressure-sensitive pen motion event structure (event.pmotion.*)
///
/// Depending on the hardware, you may get motion events when the pen is not
/// touching a tablet, for tracking a pen even when it isn't drawing. You
/// should listen for [`SDL_EVENT_PEN_DOWN`] and [`SDL_EVENT_PEN_UP`] events, or check
/// `pen_state & SDL_PEN_INPUT_DOWN` to decide if a pen is "drawing" when
/// dealing with pen motion.
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_PenMotionEvent {
    /// [`SDL_EVENT_PEN_MOTION`]
    pub r#type: SDL_EventType,
    pub reserved: Uint32,
    /// In nanoseconds, populated using [`SDL_GetTicksNS()`]
    pub timestamp: Uint64,
    /// The window with pen focus, if any
    pub windowID: SDL_WindowID,
    /// The pen instance id
    pub which: SDL_PenID,
    /// Complete pen input state at time of event
    pub pen_state: SDL_PenInputFlags,
    /// X coordinate, relative to window
    pub x: ::core::ffi::c_float,
    /// Y coordinate, relative to window
    pub y: ::core::ffi::c_float,
}

/// Pressure-sensitive pen touched event structure (event.ptouch.*)
///
/// These events come when a pen touches a surface (a tablet, etc), or lifts
/// off from one.
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_PenTouchEvent {
    /// [`SDL_EVENT_PEN_DOWN`] or [`SDL_EVENT_PEN_UP`]
    pub r#type: SDL_EventType,
    pub reserved: Uint32,
    /// In nanoseconds, populated using [`SDL_GetTicksNS()`]
    pub timestamp: Uint64,
    /// The window with pen focus, if any
    pub windowID: SDL_WindowID,
    /// The pen instance id
    pub which: SDL_PenID,
    /// Complete pen input state at time of event
    pub pen_state: SDL_PenInputFlags,
    /// X coordinate, relative to window
    pub x: ::core::ffi::c_float,
    /// Y coordinate, relative to window
    pub y: ::core::ffi::c_float,
    /// true if eraser end is used (not all pens support this).
    pub eraser: ::core::primitive::bool,
    /// true if the pen is touching or false if the pen is lifted off
    pub down: ::core::primitive::bool,
}

/// Pressure-sensitive pen button event structure (event.pbutton.*)
///
/// This is for buttons on the pen itself that the user might click. The pen
/// itself pressing down to draw triggers a [`SDL_EVENT_PEN_DOWN`] event instead.
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_PenButtonEvent {
    /// [`SDL_EVENT_PEN_BUTTON_DOWN`] or [`SDL_EVENT_PEN_BUTTON_UP`]
    pub r#type: SDL_EventType,
    pub reserved: Uint32,
    /// In nanoseconds, populated using [`SDL_GetTicksNS()`]
    pub timestamp: Uint64,
    /// The window with mouse focus, if any
    pub windowID: SDL_WindowID,
    /// The pen instance id
    pub which: SDL_PenID,
    /// Complete pen input state at time of event
    pub pen_state: SDL_PenInputFlags,
    /// X coordinate, relative to window
    pub x: ::core::ffi::c_float,
    /// Y coordinate, relative to window
    pub y: ::core::ffi::c_float,
    /// The pen button index (first button is 1).
    pub button: Uint8,
    /// true if the button is pressed
    pub down: ::core::primitive::bool,
}

/// Pressure-sensitive pen pressure / angle event structure (event.paxis.*)
///
/// You might get some of these events even if the pen isn't touching the
/// tablet.
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_PenAxisEvent {
    /// [`SDL_EVENT_PEN_AXIS`]
    pub r#type: SDL_EventType,
    pub reserved: Uint32,
    /// In nanoseconds, populated using [`SDL_GetTicksNS()`]
    pub timestamp: Uint64,
    /// The window with pen focus, if any
    pub windowID: SDL_WindowID,
    /// The pen instance id
    pub which: SDL_PenID,
    /// Complete pen input state at time of event
    pub pen_state: SDL_PenInputFlags,
    /// X coordinate, relative to window
    pub x: ::core::ffi::c_float,
    /// Y coordinate, relative to window
    pub y: ::core::ffi::c_float,
    /// Axis that has changed
    pub axis: SDL_PenAxis,
    /// New value of axis
    pub value: ::core::ffi::c_float,
}

/// An event used to drop text or request a file open by the system
/// (event.drop.*)
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
#[derive(Clone, Copy)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_DropEvent {
    /// [`SDL_EVENT_DROP_BEGIN`] or [`SDL_EVENT_DROP_FILE`] or [`SDL_EVENT_DROP_TEXT`] or [`SDL_EVENT_DROP_COMPLETE`] or [`SDL_EVENT_DROP_POSITION`]
    pub r#type: SDL_EventType,
    pub reserved: Uint32,
    /// In nanoseconds, populated using [`SDL_GetTicksNS()`]
    pub timestamp: Uint64,
    /// The window that was dropped on, if any
    pub windowID: SDL_WindowID,
    /// X coordinate, relative to window (not on begin)
    pub x: ::core::ffi::c_float,
    /// Y coordinate, relative to window (not on begin)
    pub y: ::core::ffi::c_float,
    /// The source app that sent this drop event, or NULL if that isn't available
    pub source: *const ::core::ffi::c_char,
    /// The text for [`SDL_EVENT_DROP_TEXT`] and the file name for [`SDL_EVENT_DROP_FILE`], NULL for other events
    pub data: *const ::core::ffi::c_char,
}

impl ::core::default::Default for SDL_DropEvent {
    /// Initialize all fields to zero
    #[inline(always)]
    fn default() -> Self {
        unsafe { ::core::mem::MaybeUninit::<Self>::zeroed().assume_init() }
    }
}

/// An event triggered when the clipboard contents have changed
/// (event.clipboard.*)
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
#[derive(Clone, Copy)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_ClipboardEvent {
    /// [`SDL_EVENT_CLIPBOARD_UPDATE`]
    pub r#type: SDL_EventType,
    pub reserved: Uint32,
    /// In nanoseconds, populated using [`SDL_GetTicksNS()`]
    pub timestamp: Uint64,
    /// are we owning the clipboard (internal update)
    pub owner: ::core::primitive::bool,
    /// number of mime types
    pub num_mime_types: Sint32,
    /// current mime types
    pub mime_types: *mut *const ::core::ffi::c_char,
}

impl ::core::default::Default for SDL_ClipboardEvent {
    /// Initialize all fields to zero
    #[inline(always)]
    fn default() -> Self {
        unsafe { ::core::mem::MaybeUninit::<Self>::zeroed().assume_init() }
    }
}

/// Sensor event structure (event.sensor.*)
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_SensorEvent {
    /// [`SDL_EVENT_SENSOR_UPDATE`]
    pub r#type: SDL_EventType,
    pub reserved: Uint32,
    /// In nanoseconds, populated using [`SDL_GetTicksNS()`]
    pub timestamp: Uint64,
    /// The instance ID of the sensor
    pub which: SDL_SensorID,
    /// Up to 6 values from the sensor - additional values can be queried using [`SDL_GetSensorData()`]
    pub data: [::core::ffi::c_float; 6],
    /// The timestamp of the sensor reading in nanoseconds, not necessarily synchronized with the system clock
    pub sensor_timestamp: Uint64,
}

/// The "quit requested" event
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_QuitEvent {
    /// [`SDL_EVENT_QUIT`]
    pub r#type: SDL_EventType,
    pub reserved: Uint32,
    /// In nanoseconds, populated using [`SDL_GetTicksNS()`]
    pub timestamp: Uint64,
}

/// A user-defined event type (event.user.*)
///
/// This event is unique; it is never created by SDL, but only by the
/// application. The event can be pushed onto the event queue using
/// [`SDL_PushEvent()`]. The contents of the structure members are completely up to
/// the programmer; the only requirement is that '''type''' is a value obtained
/// from [`SDL_RegisterEvents()`].
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
#[derive(Clone, Copy)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_UserEvent {
    /// [`SDL_EVENT_USER`] through [`SDL_EVENT_LAST`], Uint32 because these are not in the [`SDL_EventType`] enumeration
    pub r#type: Uint32,
    pub reserved: Uint32,
    /// In nanoseconds, populated using [`SDL_GetTicksNS()`]
    pub timestamp: Uint64,
    /// The associated window if any
    pub windowID: SDL_WindowID,
    /// User defined event code
    pub code: Sint32,
    /// User defined data pointer
    pub data1: *mut ::core::ffi::c_void,
    /// User defined data pointer
    pub data2: *mut ::core::ffi::c_void,
}

impl ::core::default::Default for SDL_UserEvent {
    /// Initialize all fields to zero
    #[inline(always)]
    fn default() -> Self {
        unsafe { ::core::mem::MaybeUninit::<Self>::zeroed().assume_init() }
    }
}

impl SDL_Event {
    /// Get the type of this event
    #[inline(always)]
    pub const fn event_type(&self) -> SDL_EventType {
        SDL_EventType(unsafe { self.r#type })
    }
}

/// The structure for all events in SDL.
///
/// The [`SDL_Event`] structure is the core of all event handling in SDL. [`SDL_Event`]
/// is a union of all event structures used in SDL.
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
///
/// ## Notes for `sdl3-sys`
/// This struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.
#[repr(C)]
#[derive(Clone, Copy)]
pub union SDL_Event {
    /// Event type, shared with all events, Uint32 to cover user events which are not in the [`SDL_EventType`] enumeration
    pub r#type: Uint32,
    /// Common event data
    pub common: SDL_CommonEvent,
    /// Display event data
    pub display: SDL_DisplayEvent,
    /// Window event data
    pub window: SDL_WindowEvent,
    /// Keyboard device change event data
    pub kdevice: SDL_KeyboardDeviceEvent,
    /// Keyboard event data
    pub key: SDL_KeyboardEvent,
    /// Text editing event data
    pub edit: SDL_TextEditingEvent,
    /// Text editing candidates event data
    pub edit_candidates: SDL_TextEditingCandidatesEvent,
    /// Text input event data
    pub text: SDL_TextInputEvent,
    /// Mouse device change event data
    pub mdevice: SDL_MouseDeviceEvent,
    /// Mouse motion event data
    pub motion: SDL_MouseMotionEvent,
    /// Mouse button event data
    pub button: SDL_MouseButtonEvent,
    /// Mouse wheel event data
    pub wheel: SDL_MouseWheelEvent,
    /// Joystick device change event data
    pub jdevice: SDL_JoyDeviceEvent,
    /// Joystick axis event data
    pub jaxis: SDL_JoyAxisEvent,
    /// Joystick ball event data
    pub jball: SDL_JoyBallEvent,
    /// Joystick hat event data
    pub jhat: SDL_JoyHatEvent,
    /// Joystick button event data
    pub jbutton: SDL_JoyButtonEvent,
    /// Joystick battery event data
    pub jbattery: SDL_JoyBatteryEvent,
    /// Gamepad device event data
    pub gdevice: SDL_GamepadDeviceEvent,
    /// Gamepad axis event data
    pub gaxis: SDL_GamepadAxisEvent,
    /// Gamepad button event data
    pub gbutton: SDL_GamepadButtonEvent,
    /// Gamepad touchpad event data
    pub gtouchpad: SDL_GamepadTouchpadEvent,
    /// Gamepad sensor event data
    pub gsensor: SDL_GamepadSensorEvent,
    /// Audio device event data
    pub adevice: SDL_AudioDeviceEvent,
    /// Camera device event data
    pub cdevice: SDL_CameraDeviceEvent,
    /// Sensor event data
    pub sensor: SDL_SensorEvent,
    /// Quit request event data
    pub quit: SDL_QuitEvent,
    /// Custom event data
    pub user: SDL_UserEvent,
    /// Touch finger event data
    pub tfinger: SDL_TouchFingerEvent,
    /// Pinch event data
    pub pinch: SDL_PinchFingerEvent,
    /// Pen proximity event data
    pub pproximity: SDL_PenProximityEvent,
    /// Pen tip touching event data
    pub ptouch: SDL_PenTouchEvent,
    /// Pen motion event data
    pub pmotion: SDL_PenMotionEvent,
    /// Pen button event data
    pub pbutton: SDL_PenButtonEvent,
    /// Pen axis event data
    pub paxis: SDL_PenAxisEvent,
    /// Render event data
    pub render: SDL_RenderEvent,
    /// Drag and drop event data
    pub drop: SDL_DropEvent,
    /// Clipboard event data
    pub clipboard: SDL_ClipboardEvent,
    #[deprecated(note = "padding fields are exempt from semver; init with `..Default::default()`")]
    pub padding: [Uint8; 128],
}

impl ::core::default::Default for SDL_Event {
    /// Initialize all fields to zero
    #[inline(always)]
    fn default() -> Self {
        unsafe { ::core::mem::MaybeUninit::<Self>::zeroed().assume_init() }
    }
}

const _: () = ::core::assert!(
    (::core::mem::size_of::<SDL_Event>() == crate::size_of_field!(SDL_Event, padding))
);

unsafe extern "C" {
    /// Pump the event loop, gathering events from the input devices.
    ///
    /// This function updates the event queue and internal input device state.
    ///
    /// [`SDL_PumpEvents()`] gathers all the pending input information from devices and
    /// places it in the event queue. Without calls to [`SDL_PumpEvents()`] no events
    /// would ever be placed on the queue. Often the need for calls to
    /// [`SDL_PumpEvents()`] is hidden from the user since [`SDL_PollEvent()`] and
    /// [`SDL_WaitEvent()`] implicitly call [`SDL_PumpEvents()`]. However, if you are not
    /// polling or waiting for events (e.g. you are filtering them), then you must
    /// call [`SDL_PumpEvents()`] to force an event queue update.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_PollEvent`]
    /// - [`SDL_WaitEvent`]
    pub fn SDL_PumpEvents();
}

/// The type of action to request from [`SDL_PeepEvents()`].
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`ADDEVENT`](SDL_EventAction::ADDEVENT) | [`SDL_ADDEVENT`] | Add events to the back of the queue. |
/// | [`PEEKEVENT`](SDL_EventAction::PEEKEVENT) | [`SDL_PEEKEVENT`] | Check but don't remove events from the queue front. |
/// | [`GETEVENT`](SDL_EventAction::GETEVENT) | [`SDL_GETEVENT`] | Retrieve/remove events from the front of the queue. |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_EventAction(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_EventAction {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_EventAction> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_EventAction) -> bool {
        self == &other.0
    }
}

impl From<SDL_EventAction> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_EventAction) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_EventAction {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::ADDEVENT => "SDL_ADDEVENT",
            Self::PEEKEVENT => "SDL_PEEKEVENT",
            Self::GETEVENT => "SDL_GETEVENT",

            _ => return write!(f, "SDL_EventAction({})", self.0),
        })
    }
}

impl SDL_EventAction {
    /// Add events to the back of the queue.
    pub const ADDEVENT: Self = Self((0 as ::core::ffi::c_int));
    /// Check but don't remove events from the queue front.
    pub const PEEKEVENT: Self = Self((1 as ::core::ffi::c_int));
    /// Retrieve/remove events from the front of the queue.
    pub const GETEVENT: Self = Self((2 as ::core::ffi::c_int));
}

/// Add events to the back of the queue.
pub const SDL_ADDEVENT: SDL_EventAction = SDL_EventAction::ADDEVENT;
/// Check but don't remove events from the queue front.
pub const SDL_PEEKEVENT: SDL_EventAction = SDL_EventAction::PEEKEVENT;
/// Retrieve/remove events from the front of the queue.
pub const SDL_GETEVENT: SDL_EventAction = SDL_EventAction::GETEVENT;

impl SDL_EventAction {
    /// Initialize a `SDL_EventAction` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_EventAction {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_EventAction {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::events::METADATA_SDL_EventAction;
}

unsafe extern "C" {
    /// Check the event queue for messages and optionally return them.
    ///
    /// `action` may be any of the following:
    ///
    /// - [`SDL_ADDEVENT`]\: up to `numevents` events will be added to the back of the
    ///   event queue.
    /// - [`SDL_PEEKEVENT`]\: `numevents` events at the front of the event queue,
    ///   within the specified minimum and maximum type, will be returned to the
    ///   caller and will _not_ be removed from the queue. If you pass NULL for
    ///   `events`, then `numevents` is ignored and the total number of matching
    ///   events will be returned.
    /// - [`SDL_GETEVENT`]\: up to `numevents` events at the front of the event queue,
    ///   within the specified minimum and maximum type, will be returned to the
    ///   caller and will be removed from the queue.
    ///
    /// You may have to call [`SDL_PumpEvents()`] before calling this function.
    /// Otherwise, the events may not be ready to be filtered when you call
    /// [`SDL_PeepEvents()`].
    ///
    /// ## Parameters
    /// - `events`: destination buffer for the retrieved events, may be NULL to
    ///   leave the events in the queue and return the number of events
    ///   that would have been stored.
    /// - `numevents`: if action is [`SDL_ADDEVENT`], the number of events to add
    ///   back to the event queue; if action is [`SDL_PEEKEVENT`] or
    ///   [`SDL_GETEVENT`], the maximum number of events to retrieve.
    /// - `action`: action to take; see [Remarks](#remarks) for details.
    /// - `minType`: minimum value of the event type to be considered;
    ///   [`SDL_EVENT_FIRST`] is a safe choice.
    /// - `maxType`: maximum value of the event type to be considered;
    ///   [`SDL_EVENT_LAST`] is a safe choice.
    ///
    /// ## Return value
    /// Returns the number of events actually stored or -1 on failure; call
    ///   [`SDL_GetError()`] for more information.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_PollEvent`]
    /// - [`SDL_PumpEvents`]
    /// - [`SDL_PushEvent`]
    pub fn SDL_PeepEvents(
        events: *mut SDL_Event,
        numevents: ::core::ffi::c_int,
        action: SDL_EventAction,
        minType: Uint32,
        maxType: Uint32,
    ) -> ::core::ffi::c_int;
}

unsafe extern "C" {
    /// Check for the existence of a certain event type in the event queue.
    ///
    /// If you need to check for a range of event types, use [`SDL_HasEvents()`]
    /// instead.
    ///
    /// ## Parameters
    /// - `type`: the type of event to be queried; see [`SDL_EventType`] for details.
    ///
    /// ## Return value
    /// Returns true if events matching `type` are present, or false if events
    ///   matching `type` are not present.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_HasEvents`]
    pub fn SDL_HasEvent(r#type: Uint32) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Check for the existence of certain event types in the event queue.
    ///
    /// If you need to check for a single event type, use [`SDL_HasEvent()`] instead.
    ///
    /// ## Parameters
    /// - `minType`: the low end of event type to be queried, inclusive; see
    ///   [`SDL_EventType`] for details.
    /// - `maxType`: the high end of event type to be queried, inclusive; see
    ///   [`SDL_EventType`] for details.
    ///
    /// ## Return value
    /// Returns true if events with type >= `minType` and <= `maxType` are
    ///   present, or false if not.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_HasEvents`]
    pub fn SDL_HasEvents(minType: Uint32, maxType: Uint32) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Clear events of a specific type from the event queue.
    ///
    /// This will unconditionally remove any events from the queue that match
    /// `type`. If you need to remove a range of event types, use [`SDL_FlushEvents()`]
    /// instead.
    ///
    /// It's also normal to just ignore events you don't care about in your event
    /// loop without calling this function.
    ///
    /// This function only affects currently queued events. If you want to make
    /// sure that all pending OS events are flushed, you can call [`SDL_PumpEvents()`]
    /// on the main thread immediately before the flush call.
    ///
    /// If you have user events with custom data that needs to be freed, you should
    /// use [`SDL_PeepEvents()`] to remove and clean up those events before calling
    /// this function.
    ///
    /// ## Parameters
    /// - `type`: the type of event to be cleared; see [`SDL_EventType`] for details.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_FlushEvents`]
    pub fn SDL_FlushEvent(r#type: Uint32);
}

unsafe extern "C" {
    /// Clear events of a range of types from the event queue.
    ///
    /// This will unconditionally remove any events from the queue that are in the
    /// range of `minType` to `maxType`, inclusive. If you need to remove a single
    /// event type, use [`SDL_FlushEvent()`] instead.
    ///
    /// It's also normal to just ignore events you don't care about in your event
    /// loop without calling this function.
    ///
    /// This function only affects currently queued events. If you want to make
    /// sure that all pending OS events are flushed, you can call [`SDL_PumpEvents()`]
    /// on the main thread immediately before the flush call.
    ///
    /// ## Parameters
    /// - `minType`: the low end of event type to be cleared, inclusive; see
    ///   [`SDL_EventType`] for details.
    /// - `maxType`: the high end of event type to be cleared, inclusive; see
    ///   [`SDL_EventType`] for details.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_FlushEvent`]
    pub fn SDL_FlushEvents(minType: Uint32, maxType: Uint32);
}

unsafe extern "C" {
    /// Poll for currently pending events.
    ///
    /// If `event` is not NULL, the next event is removed from the queue and stored
    /// in the [`SDL_Event`] structure pointed to by `event`.
    ///
    /// If `event` is NULL, it simply returns true if there is an event in the
    /// queue, but will not remove it from the queue.
    ///
    /// As this function may implicitly call [`SDL_PumpEvents()`], you can only call
    /// this function in the thread that initialized the video subsystem.
    ///
    /// [`SDL_PollEvent()`] is the favored way of receiving system events since it can
    /// be done from the main loop and does not suspend the main loop while waiting
    /// on an event to be posted.
    ///
    /// The common practice is to fully process the event queue once every frame,
    /// usually as a first step before updating the game's state:
    ///
    /// ```c
    /// while (game_is_still_running) {
    ///     SDL_Event event;
    ///     while (SDL_PollEvent(&event)) {  // poll until all events are handled!
    ///         // decide what to do with this event.
    ///     }
    ///
    ///     // update game state, draw the current frame
    /// }
    /// ```
    ///
    /// Note that Windows (and possibly other platforms) has a quirk about how it
    /// handles events while dragging/resizing a window, which can cause this
    /// function to block for significant amounts of time. Technical explanations
    /// and solutions are discussed on the wiki:
    ///
    /// <https://wiki.libsdl.org/SDL3/AppFreezeDuringDrag>
    ///
    /// ## Parameters
    /// - `event`: the [`SDL_Event`] structure to be filled with the next event from
    ///   the queue, or NULL.
    ///
    /// ## Return value
    /// Returns true if this got an event or false if there are none available.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_PushEvent`]
    /// - [`SDL_WaitEvent`]
    /// - [`SDL_WaitEventTimeout`]
    pub fn SDL_PollEvent(event: *mut SDL_Event) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Wait indefinitely for the next available event.
    ///
    /// If `event` is not NULL, the next event is removed from the queue and stored
    /// in the [`SDL_Event`] structure pointed to by `event`.
    ///
    /// As this function may implicitly call [`SDL_PumpEvents()`], you can only call
    /// this function in the thread that initialized the video subsystem.
    ///
    /// ## Parameters
    /// - `event`: the [`SDL_Event`] structure to be filled in with the next event
    ///   from the queue, or NULL.
    ///
    /// ## Return value
    /// Returns true on success or false if there was an error while waiting for
    ///   events; call [`SDL_GetError()`] for more information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_PollEvent`]
    /// - [`SDL_PushEvent`]
    /// - [`SDL_WaitEventTimeout`]
    pub fn SDL_WaitEvent(event: *mut SDL_Event) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Wait until the specified timeout (in milliseconds) for the next available
    /// event.
    ///
    /// If `event` is not NULL, the next event is removed from the queue and stored
    /// in the [`SDL_Event`] structure pointed to by `event`.
    ///
    /// As this function may implicitly call [`SDL_PumpEvents()`], you can only call
    /// this function in the thread that initialized the video subsystem.
    ///
    /// The timeout is not guaranteed, the actual wait time could be longer due to
    /// system scheduling.
    ///
    /// ## Parameters
    /// - `event`: the [`SDL_Event`] structure to be filled in with the next event
    ///   from the queue, or NULL.
    /// - `timeoutMS`: the maximum number of milliseconds to wait for the next
    ///   available event.
    ///
    /// ## Return value
    /// Returns true if this got an event or false if the timeout elapsed without
    ///   any events available.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_PollEvent`]
    /// - [`SDL_PushEvent`]
    /// - [`SDL_WaitEvent`]
    pub fn SDL_WaitEventTimeout(
        event: *mut SDL_Event,
        timeoutMS: Sint32,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Add an event to the event queue.
    ///
    /// The event queue can actually be used as a two way communication channel.
    /// Not only can events be read from the queue, but the user can also push
    /// their own events onto it. `event` is a pointer to the event structure you
    /// wish to push onto the queue. The event is copied into the queue, and the
    /// caller may dispose of the memory pointed to after [`SDL_PushEvent()`] returns.
    ///
    /// Note: Pushing device input events onto the queue doesn't modify the state
    /// of the device within SDL.
    ///
    /// Note: Events pushed onto the queue with [`SDL_PushEvent()`] get passed through
    /// the event filter but events added with [`SDL_PeepEvents()`] do not.
    ///
    /// For pushing application-specific events, please use [`SDL_RegisterEvents()`] to
    /// get an event type that does not conflict with other code that also wants
    /// its own custom event types.
    ///
    /// ## Parameters
    /// - `event`: the [`SDL_Event`] to be added to the queue.
    ///
    /// ## Return value
    /// Returns true on success, false if the event was filtered or on failure;
    ///   call [`SDL_GetError()`] for more information. A common reason for
    ///   error is the event queue being full.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_PeepEvents`]
    /// - [`SDL_PollEvent`]
    /// - [`SDL_RegisterEvents`]
    pub fn SDL_PushEvent(event: *mut SDL_Event) -> ::core::primitive::bool;
}

/// A function pointer used for callbacks that watch the event queue.
///
/// ## Parameters
/// - `userdata`: what was passed as `userdata` to [`SDL_SetEventFilter()`] or
///   [`SDL_AddEventWatch`], etc.
/// - `event`: the event that triggered the callback.
///
/// ## Return value
/// Returns true to permit event to be added to the queue, and false to
///   disallow it. When used with [`SDL_AddEventWatch`], the return value is
///   ignored.
///
/// ## Thread safety
/// SDL may call this callback at any time from any thread; the
///   application is responsible for locking resources the callback
///   touches that need to be protected.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_SetEventFilter`]
/// - [`SDL_AddEventWatch`]
pub type SDL_EventFilter = ::core::option::Option<
    unsafe extern "C" fn(
        userdata: *mut ::core::ffi::c_void,
        event: *mut SDL_Event,
    ) -> ::core::primitive::bool,
>;

unsafe extern "C" {
    /// Set up a filter to process all events before they are added to the internal
    /// event queue.
    ///
    /// If you just want to see events without modifying them or preventing them
    /// from being queued, you should use [`SDL_AddEventWatch()`] instead.
    ///
    /// If the filter function returns true when called, then the event will be
    /// added to the internal queue. If it returns false, then the event will be
    /// dropped from the queue, but the internal state will still be updated. This
    /// allows selective filtering of dynamically arriving events.
    ///
    /// **WARNING**: Be very careful of what you do in the event filter function,
    /// as it may run in a different thread! The exception is handling of
    /// [`SDL_EVENT_WINDOW_EXPOSED`], which is guaranteed to be sent from the OS on the
    /// main thread and you are expected to redraw your window in response to this
    /// event.
    ///
    /// On platforms that support it, if the quit event is generated by an
    /// interrupt signal (e.g. pressing Ctrl-C), it will be delivered to the
    /// application at the next event poll.
    ///
    /// Note: Disabled events never make it to the event filter function; see
    /// [`SDL_SetEventEnabled()`].
    ///
    /// Note: Events pushed onto the queue with [`SDL_PushEvent()`] get passed through
    /// the event filter, but events pushed onto the queue with [`SDL_PeepEvents()`] do
    /// not.
    ///
    /// ## Parameters
    /// - `filter`: a function to call when an event happens.
    /// - `userdata`: a pointer that is passed to `filter`.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_AddEventWatch`]
    /// - [`SDL_SetEventEnabled`]
    /// - [`SDL_GetEventFilter`]
    /// - [`SDL_PeepEvents`]
    /// - [`SDL_PushEvent`]
    pub fn SDL_SetEventFilter(filter: SDL_EventFilter, userdata: *mut ::core::ffi::c_void);
}

unsafe extern "C" {
    /// Query the current event filter.
    ///
    /// This function can be used to "chain" filters, by saving the existing filter
    /// before replacing it with a function that will call that saved filter.
    ///
    /// ## Parameters
    /// - `filter`: the current callback function will be stored here.
    /// - `userdata`: the pointer that is passed to the current event filter will
    ///   be stored here.
    ///
    /// ## Return value
    /// Returns true on success or false if there is no event filter set.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_SetEventFilter`]
    pub fn SDL_GetEventFilter(
        filter: *mut SDL_EventFilter,
        userdata: *mut *mut ::core::ffi::c_void,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Add a callback to be triggered when an event is added to the event queue.
    ///
    /// `filter` will be called when an event happens, and its return value is
    /// ignored.
    ///
    /// **WARNING**: Be very careful of what you do in the event filter function,
    /// as it may run in a different thread!
    ///
    /// If the quit event is generated by a signal (e.g. SIGINT), it will bypass
    /// the internal queue and be delivered to the watch callback immediately, and
    /// arrive at the next event poll.
    ///
    /// Note: the callback is called for events posted by the user through
    /// [`SDL_PushEvent()`], but not for disabled events, nor for events by a filter
    /// callback set with [`SDL_SetEventFilter()`], nor for events posted by the user
    /// through [`SDL_PeepEvents()`].
    ///
    /// ## Parameters
    /// - `filter`: an [`SDL_EventFilter`] function to call when an event happens.
    /// - `userdata`: a pointer that is passed to `filter`.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_RemoveEventWatch`]
    /// - [`SDL_SetEventFilter`]
    pub fn SDL_AddEventWatch(
        filter: SDL_EventFilter,
        userdata: *mut ::core::ffi::c_void,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Remove an event watch callback added with [`SDL_AddEventWatch()`].
    ///
    /// This function takes the same input as [`SDL_AddEventWatch()`] to identify and
    /// delete the corresponding callback.
    ///
    /// ## Parameters
    /// - `filter`: the function originally passed to [`SDL_AddEventWatch()`].
    /// - `userdata`: the pointer originally passed to [`SDL_AddEventWatch()`].
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_AddEventWatch`]
    pub fn SDL_RemoveEventWatch(filter: SDL_EventFilter, userdata: *mut ::core::ffi::c_void);
}

unsafe extern "C" {
    /// Run a specific filter function on the current event queue, removing any
    /// events for which the filter returns false.
    ///
    /// See [`SDL_SetEventFilter()`] for more information. Unlike [`SDL_SetEventFilter()`],
    /// this function does not change the filter permanently, it only uses the
    /// supplied filter until this function returns.
    ///
    /// ## Parameters
    /// - `filter`: the [`SDL_EventFilter`] function to call when an event happens.
    /// - `userdata`: a pointer that is passed to `filter`.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetEventFilter`]
    /// - [`SDL_SetEventFilter`]
    pub fn SDL_FilterEvents(filter: SDL_EventFilter, userdata: *mut ::core::ffi::c_void);
}

unsafe extern "C" {
    /// Set the state of processing events by type.
    ///
    /// ## Parameters
    /// - `type`: the type of event; see [`SDL_EventType`] for details.
    /// - `enabled`: whether to process the event or not.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_EventEnabled`]
    pub fn SDL_SetEventEnabled(r#type: Uint32, enabled: ::core::primitive::bool);
}

unsafe extern "C" {
    /// Query the state of processing events by type.
    ///
    /// ## Parameters
    /// - `type`: the type of event; see [`SDL_EventType`] for details.
    ///
    /// ## Return value
    /// Returns true if the event is being processed, false otherwise.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_SetEventEnabled`]
    pub fn SDL_EventEnabled(r#type: Uint32) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Allocate a set of user-defined events, and return the beginning event
    /// number for that set of events.
    ///
    /// ## Parameters
    /// - `numevents`: the number of events to be allocated.
    ///
    /// ## Return value
    /// Returns the beginning event number, or 0 if numevents is invalid or if
    ///   there are not enough user-defined events left.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_PushEvent`]
    pub fn SDL_RegisterEvents(numevents: ::core::ffi::c_int) -> Uint32;
}

unsafe extern "C" {
    /// Get window associated with an event.
    ///
    /// ## Parameters
    /// - `event`: an event containing a `windowID`.
    ///
    /// ## Return value
    /// Returns the associated window on success or NULL if there is none.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_PollEvent`]
    /// - [`SDL_WaitEvent`]
    /// - [`SDL_WaitEventTimeout`]
    pub fn SDL_GetWindowFromEvent(event: *const SDL_Event) -> *mut SDL_Window;
}

unsafe extern "C" {
    /// Generate an English description of an event.
    ///
    /// This will fill `buf` with a null-terminated string that might look
    /// something like this:
    ///
    /// ```text
    /// SDL_EVENT_MOUSE_MOTION (timestamp=1140256324 windowid=2 which=0 state=0 x=492.99 y=139.09 xrel=52 yrel=6)
    /// ```
    ///
    /// The exact format of the string is not guaranteed; it is intended for
    /// logging purposes, to be read by a human, and not parsed by a computer.
    ///
    /// The returned value follows the same rules as [`SDL_snprintf()`]\: `buf` will
    /// always be NULL-terminated (unless `buflen` is zero), and will be truncated
    /// if `buflen` is too small. The return code is the number of bytes needed for
    /// the complete string, not counting the NULL-terminator, whether the string
    /// was truncated or not. Unlike [`SDL_snprintf()`], though, this function never
    /// returns -1.
    ///
    /// ## Parameters
    /// - `event`: an event to describe. May be NULL.
    /// - `buf`: the buffer to fill with the description string. May be NULL.
    /// - `buflen`: the maximum bytes that can be written to `buf`.
    ///
    /// ## Return value
    /// Returns number of bytes needed for the full string, not counting the
    ///   null-terminator byte.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.4.0.
    pub fn SDL_GetEventDescription(
        event: *const SDL_Event,
        buf: *mut ::core::ffi::c_char,
        buflen: ::core::ffi::c_int,
    ) -> ::core::ffi::c_int;
}

#[cfg(doc)]
use crate::everything::*;
