/// This is a unique ID for a display for the time it is connected to the
/// system, and is never reused for the lifetime of the application.
///
/// If the display is disconnected and reconnected, it will get a new ID.
///
/// The value 0 is an invalid ID.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_DisplayID(pub Uint32);

impl ::core::cmp::PartialEq<Uint32> for SDL_DisplayID {
    #[inline(always)]
    fn eq(&self, other: &Uint32) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_DisplayID> for Uint32 {
    #[inline(always)]
    fn eq(&self, other: &SDL_DisplayID) -> bool {
        self == &other.0
    }
}

impl From<SDL_DisplayID> for Uint32 {
    #[inline(always)]
    fn from(value: SDL_DisplayID) -> Self {
        value.0
    }
}

#[cfg(feature = "display-impls")]
impl ::core::fmt::Display for SDL_DisplayID {
    #[inline(always)]
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        <Uint32 as ::core::fmt::Display>::fmt(&self.0, f)
    }
}

impl SDL_DisplayID {
    /// Initialize a `SDL_DisplayID` from a raw value.
    #[inline(always)]
    pub const fn new(value: Uint32) -> Self {
        Self(value)
    }
}

impl SDL_DisplayID {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> Uint32 {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_DisplayID {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::video::METADATA_SDL_DisplayID;
}

/// This is a unique ID for a window.
///
/// The value 0 is an invalid ID.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_WindowID(pub Uint32);

impl ::core::cmp::PartialEq<Uint32> for SDL_WindowID {
    #[inline(always)]
    fn eq(&self, other: &Uint32) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_WindowID> for Uint32 {
    #[inline(always)]
    fn eq(&self, other: &SDL_WindowID) -> bool {
        self == &other.0
    }
}

impl From<SDL_WindowID> for Uint32 {
    #[inline(always)]
    fn from(value: SDL_WindowID) -> Self {
        value.0
    }
}

#[cfg(feature = "display-impls")]
impl ::core::fmt::Display for SDL_WindowID {
    #[inline(always)]
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        <Uint32 as ::core::fmt::Display>::fmt(&self.0, f)
    }
}

impl SDL_WindowID {
    /// Initialize a `SDL_WindowID` from a raw value.
    #[inline(always)]
    pub const fn new(value: Uint32) -> Self {
        Self(value)
    }
}

impl SDL_WindowID {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> Uint32 {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_WindowID {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::video::METADATA_SDL_WindowID;
}

/// The pointer to the global `wl_display` object used by the Wayland video
/// backend.
///
/// Can be set before the video subsystem is initialized to import an external
/// `wl_display` object from an application or toolkit for use in SDL, or read
/// after initialization to export the `wl_display` used by the Wayland video
/// backend. Setting this property after the video subsystem has been
/// initialized has no effect, and reading it when the video subsystem is
/// uninitialized will either return the user provided value, if one was set
/// prior to initialization, or NULL. See docs/README-wayland.md for more
/// information.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
pub const SDL_PROP_GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER: *const ::core::ffi::c_char =
    c"SDL.video.wayland.wl_display".as_ptr();

/// System theme.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`UNKNOWN`](SDL_SystemTheme::UNKNOWN) | [`SDL_SYSTEM_THEME_UNKNOWN`] | Unknown system theme |
/// | [`LIGHT`](SDL_SystemTheme::LIGHT) | [`SDL_SYSTEM_THEME_LIGHT`] | Light colored system theme |
/// | [`DARK`](SDL_SystemTheme::DARK) | [`SDL_SYSTEM_THEME_DARK`] | Dark colored system theme |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_SystemTheme(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_SystemTheme {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_SystemTheme> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_SystemTheme) -> bool {
        self == &other.0
    }
}

impl From<SDL_SystemTheme> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_SystemTheme) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_SystemTheme {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::UNKNOWN => "SDL_SYSTEM_THEME_UNKNOWN",
            Self::LIGHT => "SDL_SYSTEM_THEME_LIGHT",
            Self::DARK => "SDL_SYSTEM_THEME_DARK",

            _ => return write!(f, "SDL_SystemTheme({})", self.0),
        })
    }
}

impl SDL_SystemTheme {
    /// Unknown system theme
    pub const UNKNOWN: Self = Self((0 as ::core::ffi::c_int));
    /// Light colored system theme
    pub const LIGHT: Self = Self((1 as ::core::ffi::c_int));
    /// Dark colored system theme
    pub const DARK: Self = Self((2 as ::core::ffi::c_int));
}

/// Unknown system theme
pub const SDL_SYSTEM_THEME_UNKNOWN: SDL_SystemTheme = SDL_SystemTheme::UNKNOWN;
/// Light colored system theme
pub const SDL_SYSTEM_THEME_LIGHT: SDL_SystemTheme = SDL_SystemTheme::LIGHT;
/// Dark colored system theme
pub const SDL_SYSTEM_THEME_DARK: SDL_SystemTheme = SDL_SystemTheme::DARK;

impl SDL_SystemTheme {
    /// Initialize a `SDL_SystemTheme` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_SystemTheme {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_SystemTheme {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::video::METADATA_SDL_SystemTheme;
}

/// The structure that defines a display mode.
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_GetFullscreenDisplayModes`]
/// - [`SDL_GetDesktopDisplayMode`]
/// - [`SDL_GetCurrentDisplayMode`]
/// - [`SDL_SetWindowFullscreenMode`]
/// - [`SDL_GetWindowFullscreenMode`]
///
/// ## Notes for `sdl3-sys`
/// This struct can't be created manually. Use the corresponding SDL functions.
#[repr(C)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_DisplayMode {
    /// the display this mode is associated with
    pub displayID: SDL_DisplayID,
    /// pixel format
    pub format: SDL_PixelFormat,
    /// width
    pub w: ::core::ffi::c_int,
    /// height
    pub h: ::core::ffi::c_int,
    /// scale converting size to pixels (e.g. a 1920x1080 mode with 2.0 scale would have 3840x2160 pixels)
    pub pixel_density: ::core::ffi::c_float,
    /// refresh rate (or 0.0f for unspecified)
    pub refresh_rate: ::core::ffi::c_float,
    /// precise refresh rate numerator (or 0 for unspecified)
    pub refresh_rate_numerator: ::core::ffi::c_int,
    /// precise refresh rate denominator
    pub refresh_rate_denominator: ::core::ffi::c_int,
    /// Private
    pub internal: *mut SDL_DisplayModeData,
    #[doc(hidden)]
    __non_exhaustive: ::sdl3_sys::NonExhaustive,
}

/// Display orientation values; the way a display is rotated.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`UNKNOWN`](SDL_DisplayOrientation::UNKNOWN) | [`SDL_ORIENTATION_UNKNOWN`] | The display orientation can't be determined |
/// | [`LANDSCAPE`](SDL_DisplayOrientation::LANDSCAPE) | [`SDL_ORIENTATION_LANDSCAPE`] | The display is in landscape mode, with the right side up, relative to portrait mode |
/// | [`LANDSCAPE_FLIPPED`](SDL_DisplayOrientation::LANDSCAPE_FLIPPED) | [`SDL_ORIENTATION_LANDSCAPE_FLIPPED`] | The display is in landscape mode, with the left side up, relative to portrait mode |
/// | [`PORTRAIT`](SDL_DisplayOrientation::PORTRAIT) | [`SDL_ORIENTATION_PORTRAIT`] | The display is in portrait mode |
/// | [`PORTRAIT_FLIPPED`](SDL_DisplayOrientation::PORTRAIT_FLIPPED) | [`SDL_ORIENTATION_PORTRAIT_FLIPPED`] | The display is in portrait mode, upside down |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_DisplayOrientation(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_DisplayOrientation {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_DisplayOrientation> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_DisplayOrientation) -> bool {
        self == &other.0
    }
}

impl From<SDL_DisplayOrientation> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_DisplayOrientation) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_DisplayOrientation {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::UNKNOWN => "SDL_ORIENTATION_UNKNOWN",
            Self::LANDSCAPE => "SDL_ORIENTATION_LANDSCAPE",
            Self::LANDSCAPE_FLIPPED => "SDL_ORIENTATION_LANDSCAPE_FLIPPED",
            Self::PORTRAIT => "SDL_ORIENTATION_PORTRAIT",
            Self::PORTRAIT_FLIPPED => "SDL_ORIENTATION_PORTRAIT_FLIPPED",

            _ => return write!(f, "SDL_DisplayOrientation({})", self.0),
        })
    }
}

impl SDL_DisplayOrientation {
    /// The display orientation can't be determined
    pub const UNKNOWN: Self = Self((0 as ::core::ffi::c_int));
    /// The display is in landscape mode, with the right side up, relative to portrait mode
    pub const LANDSCAPE: Self = Self((1 as ::core::ffi::c_int));
    /// The display is in landscape mode, with the left side up, relative to portrait mode
    pub const LANDSCAPE_FLIPPED: Self = Self((2 as ::core::ffi::c_int));
    /// The display is in portrait mode
    pub const PORTRAIT: Self = Self((3 as ::core::ffi::c_int));
    /// The display is in portrait mode, upside down
    pub const PORTRAIT_FLIPPED: Self = Self((4 as ::core::ffi::c_int));
}

/// The display orientation can't be determined
pub const SDL_ORIENTATION_UNKNOWN: SDL_DisplayOrientation = SDL_DisplayOrientation::UNKNOWN;
/// The display is in landscape mode, with the right side up, relative to portrait mode
pub const SDL_ORIENTATION_LANDSCAPE: SDL_DisplayOrientation = SDL_DisplayOrientation::LANDSCAPE;
/// The display is in landscape mode, with the left side up, relative to portrait mode
pub const SDL_ORIENTATION_LANDSCAPE_FLIPPED: SDL_DisplayOrientation =
    SDL_DisplayOrientation::LANDSCAPE_FLIPPED;
/// The display is in portrait mode
pub const SDL_ORIENTATION_PORTRAIT: SDL_DisplayOrientation = SDL_DisplayOrientation::PORTRAIT;
/// The display is in portrait mode, upside down
pub const SDL_ORIENTATION_PORTRAIT_FLIPPED: SDL_DisplayOrientation =
    SDL_DisplayOrientation::PORTRAIT_FLIPPED;

impl SDL_DisplayOrientation {
    /// Initialize a `SDL_DisplayOrientation` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_DisplayOrientation {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_DisplayOrientation {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::video::METADATA_SDL_DisplayOrientation;
}

/// The flags on a window.
///
/// These cover a lot of true/false, or on/off, window state. Some of it is
/// immutable after being set through [`SDL_CreateWindow()`], some of it can be
/// changed on existing windows by the app, and some of it might be altered by
/// the user or system outside of the app's control.
///
/// When creating windows with [`SDL_WINDOW_RESIZABLE`], SDL will constrain
/// resizable windows to the dimensions recommended by the compositor to fit it
/// within the usable desktop space, although some compositors will do this
/// automatically without intervention as well. Use [`SDL_SetWindowResizable`]
/// after creation instead if you wish to create a window with a specific size.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_GetWindowFlags`]
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`FULLSCREEN`](SDL_WindowFlags::FULLSCREEN) | [`SDL_WINDOW_FULLSCREEN`] | window is in fullscreen mode |
/// | [`OPENGL`](SDL_WindowFlags::OPENGL) | [`SDL_WINDOW_OPENGL`] | window usable with OpenGL context |
/// | [`OCCLUDED`](SDL_WindowFlags::OCCLUDED) | [`SDL_WINDOW_OCCLUDED`] | window is occluded |
/// | [`HIDDEN`](SDL_WindowFlags::HIDDEN) | [`SDL_WINDOW_HIDDEN`] | window is neither mapped onto the desktop nor shown in the taskbar/dock/window list; [`SDL_ShowWindow()`] is required for it to become visible |
/// | [`BORDERLESS`](SDL_WindowFlags::BORDERLESS) | [`SDL_WINDOW_BORDERLESS`] | no window decoration |
/// | [`RESIZABLE`](SDL_WindowFlags::RESIZABLE) | [`SDL_WINDOW_RESIZABLE`] | window can be resized |
/// | [`MINIMIZED`](SDL_WindowFlags::MINIMIZED) | [`SDL_WINDOW_MINIMIZED`] | window is minimized |
/// | [`MAXIMIZED`](SDL_WindowFlags::MAXIMIZED) | [`SDL_WINDOW_MAXIMIZED`] | window is maximized |
/// | [`MOUSE_GRABBED`](SDL_WindowFlags::MOUSE_GRABBED) | [`SDL_WINDOW_MOUSE_GRABBED`] | window has grabbed mouse input |
/// | [`INPUT_FOCUS`](SDL_WindowFlags::INPUT_FOCUS) | [`SDL_WINDOW_INPUT_FOCUS`] | window has input focus |
/// | [`MOUSE_FOCUS`](SDL_WindowFlags::MOUSE_FOCUS) | [`SDL_WINDOW_MOUSE_FOCUS`] | window has mouse focus |
/// | [`EXTERNAL`](SDL_WindowFlags::EXTERNAL) | [`SDL_WINDOW_EXTERNAL`] | window not created by SDL |
/// | [`MODAL`](SDL_WindowFlags::MODAL) | [`SDL_WINDOW_MODAL`] | window is modal |
/// | [`HIGH_PIXEL_DENSITY`](SDL_WindowFlags::HIGH_PIXEL_DENSITY) | [`SDL_WINDOW_HIGH_PIXEL_DENSITY`] | window uses high pixel density back buffer if possible |
/// | [`MOUSE_CAPTURE`](SDL_WindowFlags::MOUSE_CAPTURE) | [`SDL_WINDOW_MOUSE_CAPTURE`] | window has mouse captured (unrelated to MOUSE_GRABBED) |
/// | [`MOUSE_RELATIVE_MODE`](SDL_WindowFlags::MOUSE_RELATIVE_MODE) | [`SDL_WINDOW_MOUSE_RELATIVE_MODE`] | window has relative mode enabled |
/// | [`ALWAYS_ON_TOP`](SDL_WindowFlags::ALWAYS_ON_TOP) | [`SDL_WINDOW_ALWAYS_ON_TOP`] | window should always be above others |
/// | [`UTILITY`](SDL_WindowFlags::UTILITY) | [`SDL_WINDOW_UTILITY`] | window should be treated as a utility window, not showing in the task bar and window list |
/// | [`TOOLTIP`](SDL_WindowFlags::TOOLTIP) | [`SDL_WINDOW_TOOLTIP`] | window should be treated as a tooltip and does not get mouse or keyboard focus, requires a parent window |
/// | [`POPUP_MENU`](SDL_WindowFlags::POPUP_MENU) | [`SDL_WINDOW_POPUP_MENU`] | window should be treated as a popup menu, requires a parent window |
/// | [`KEYBOARD_GRABBED`](SDL_WindowFlags::KEYBOARD_GRABBED) | [`SDL_WINDOW_KEYBOARD_GRABBED`] | window has grabbed keyboard input |
/// | [`FILL_DOCUMENT`](SDL_WindowFlags::FILL_DOCUMENT) | [`SDL_WINDOW_FILL_DOCUMENT`] | window is in fill-document mode (Emscripten only), since SDL 3.4.0 |
/// | [`VULKAN`](SDL_WindowFlags::VULKAN) | [`SDL_WINDOW_VULKAN`] | window usable for Vulkan surface |
/// | [`METAL`](SDL_WindowFlags::METAL) | [`SDL_WINDOW_METAL`] | window usable for Metal view |
/// | [`TRANSPARENT`](SDL_WindowFlags::TRANSPARENT) | [`SDL_WINDOW_TRANSPARENT`] | window with transparent buffer |
/// | [`NOT_FOCUSABLE`](SDL_WindowFlags::NOT_FOCUSABLE) | [`SDL_WINDOW_NOT_FOCUSABLE`] | window should not be focusable |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct SDL_WindowFlags(pub Uint64);

impl ::core::cmp::PartialEq<Uint64> for SDL_WindowFlags {
    #[inline(always)]
    fn eq(&self, other: &Uint64) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_WindowFlags> for Uint64 {
    #[inline(always)]
    fn eq(&self, other: &SDL_WindowFlags) -> bool {
        self == &other.0
    }
}

impl From<SDL_WindowFlags> for Uint64 {
    #[inline(always)]
    fn from(value: SDL_WindowFlags) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_WindowFlags {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        let mut first = true;
        let all_bits = 0;
        write!(f, "SDL_WindowFlags(")?;
        let all_bits = all_bits | Self::FULLSCREEN.0;
        if (Self::FULLSCREEN != 0 || self.0 == 0) && *self & Self::FULLSCREEN == Self::FULLSCREEN {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "FULLSCREEN")?;
        }
        let all_bits = all_bits | Self::OPENGL.0;
        if (Self::OPENGL != 0 || self.0 == 0) && *self & Self::OPENGL == Self::OPENGL {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "OPENGL")?;
        }
        let all_bits = all_bits | Self::OCCLUDED.0;
        if (Self::OCCLUDED != 0 || self.0 == 0) && *self & Self::OCCLUDED == Self::OCCLUDED {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "OCCLUDED")?;
        }
        let all_bits = all_bits | Self::HIDDEN.0;
        if (Self::HIDDEN != 0 || self.0 == 0) && *self & Self::HIDDEN == Self::HIDDEN {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "HIDDEN")?;
        }
        let all_bits = all_bits | Self::BORDERLESS.0;
        if (Self::BORDERLESS != 0 || self.0 == 0) && *self & Self::BORDERLESS == Self::BORDERLESS {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "BORDERLESS")?;
        }
        let all_bits = all_bits | Self::RESIZABLE.0;
        if (Self::RESIZABLE != 0 || self.0 == 0) && *self & Self::RESIZABLE == Self::RESIZABLE {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "RESIZABLE")?;
        }
        let all_bits = all_bits | Self::MINIMIZED.0;
        if (Self::MINIMIZED != 0 || self.0 == 0) && *self & Self::MINIMIZED == Self::MINIMIZED {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "MINIMIZED")?;
        }
        let all_bits = all_bits | Self::MAXIMIZED.0;
        if (Self::MAXIMIZED != 0 || self.0 == 0) && *self & Self::MAXIMIZED == Self::MAXIMIZED {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "MAXIMIZED")?;
        }
        let all_bits = all_bits | Self::MOUSE_GRABBED.0;
        if (Self::MOUSE_GRABBED != 0 || self.0 == 0)
            && *self & Self::MOUSE_GRABBED == Self::MOUSE_GRABBED
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "MOUSE_GRABBED")?;
        }
        let all_bits = all_bits | Self::INPUT_FOCUS.0;
        if (Self::INPUT_FOCUS != 0 || self.0 == 0) && *self & Self::INPUT_FOCUS == Self::INPUT_FOCUS
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "INPUT_FOCUS")?;
        }
        let all_bits = all_bits | Self::MOUSE_FOCUS.0;
        if (Self::MOUSE_FOCUS != 0 || self.0 == 0) && *self & Self::MOUSE_FOCUS == Self::MOUSE_FOCUS
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "MOUSE_FOCUS")?;
        }
        let all_bits = all_bits | Self::EXTERNAL.0;
        if (Self::EXTERNAL != 0 || self.0 == 0) && *self & Self::EXTERNAL == Self::EXTERNAL {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "EXTERNAL")?;
        }
        let all_bits = all_bits | Self::MODAL.0;
        if (Self::MODAL != 0 || self.0 == 0) && *self & Self::MODAL == Self::MODAL {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "MODAL")?;
        }
        let all_bits = all_bits | Self::HIGH_PIXEL_DENSITY.0;
        if (Self::HIGH_PIXEL_DENSITY != 0 || self.0 == 0)
            && *self & Self::HIGH_PIXEL_DENSITY == Self::HIGH_PIXEL_DENSITY
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "HIGH_PIXEL_DENSITY")?;
        }
        let all_bits = all_bits | Self::MOUSE_CAPTURE.0;
        if (Self::MOUSE_CAPTURE != 0 || self.0 == 0)
            && *self & Self::MOUSE_CAPTURE == Self::MOUSE_CAPTURE
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "MOUSE_CAPTURE")?;
        }
        let all_bits = all_bits | Self::MOUSE_RELATIVE_MODE.0;
        if (Self::MOUSE_RELATIVE_MODE != 0 || self.0 == 0)
            && *self & Self::MOUSE_RELATIVE_MODE == Self::MOUSE_RELATIVE_MODE
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "MOUSE_RELATIVE_MODE")?;
        }
        let all_bits = all_bits | Self::ALWAYS_ON_TOP.0;
        if (Self::ALWAYS_ON_TOP != 0 || self.0 == 0)
            && *self & Self::ALWAYS_ON_TOP == Self::ALWAYS_ON_TOP
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "ALWAYS_ON_TOP")?;
        }
        let all_bits = all_bits | Self::UTILITY.0;
        if (Self::UTILITY != 0 || self.0 == 0) && *self & Self::UTILITY == Self::UTILITY {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "UTILITY")?;
        }
        let all_bits = all_bits | Self::TOOLTIP.0;
        if (Self::TOOLTIP != 0 || self.0 == 0) && *self & Self::TOOLTIP == Self::TOOLTIP {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "TOOLTIP")?;
        }
        let all_bits = all_bits | Self::POPUP_MENU.0;
        if (Self::POPUP_MENU != 0 || self.0 == 0) && *self & Self::POPUP_MENU == Self::POPUP_MENU {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "POPUP_MENU")?;
        }
        let all_bits = all_bits | Self::KEYBOARD_GRABBED.0;
        if (Self::KEYBOARD_GRABBED != 0 || self.0 == 0)
            && *self & Self::KEYBOARD_GRABBED == Self::KEYBOARD_GRABBED
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "KEYBOARD_GRABBED")?;
        }
        let all_bits = all_bits | Self::FILL_DOCUMENT.0;
        if (Self::FILL_DOCUMENT != 0 || self.0 == 0)
            && *self & Self::FILL_DOCUMENT == Self::FILL_DOCUMENT
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "FILL_DOCUMENT")?;
        }
        let all_bits = all_bits | Self::VULKAN.0;
        if (Self::VULKAN != 0 || self.0 == 0) && *self & Self::VULKAN == Self::VULKAN {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "VULKAN")?;
        }
        let all_bits = all_bits | Self::METAL.0;
        if (Self::METAL != 0 || self.0 == 0) && *self & Self::METAL == Self::METAL {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "METAL")?;
        }
        let all_bits = all_bits | Self::TRANSPARENT.0;
        if (Self::TRANSPARENT != 0 || self.0 == 0) && *self & Self::TRANSPARENT == Self::TRANSPARENT
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "TRANSPARENT")?;
        }
        let all_bits = all_bits | Self::NOT_FOCUSABLE.0;
        if (Self::NOT_FOCUSABLE != 0 || self.0 == 0)
            && *self & Self::NOT_FOCUSABLE == Self::NOT_FOCUSABLE
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "NOT_FOCUSABLE")?;
        }

        if self.0 & !all_bits != 0 {
            if !first {
                write!(f, " | ")?;
            }
            write!(f, "{:#x}", self.0)?;
        } else if first {
            write!(f, "0")?;
        }
        write!(f, ")")
    }
}

impl ::core::ops::BitAnd for SDL_WindowFlags {
    type Output = Self;

    #[inline(always)]
    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl ::core::ops::BitAndAssign for SDL_WindowFlags {
    #[inline(always)]
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl ::core::ops::BitOr for SDL_WindowFlags {
    type Output = Self;

    #[inline(always)]
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl ::core::ops::BitOrAssign for SDL_WindowFlags {
    #[inline(always)]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl ::core::ops::BitXor for SDL_WindowFlags {
    type Output = Self;

    #[inline(always)]
    fn bitxor(self, rhs: Self) -> Self::Output {
        Self(self.0 ^ rhs.0)
    }
}

impl ::core::ops::BitXorAssign for SDL_WindowFlags {
    #[inline(always)]
    fn bitxor_assign(&mut self, rhs: Self) {
        self.0 ^= rhs.0;
    }
}

impl ::core::ops::Not for SDL_WindowFlags {
    type Output = Self;

    #[inline(always)]
    fn not(self) -> Self::Output {
        Self(!self.0)
    }
}

impl SDL_WindowFlags {
    /// window is in fullscreen mode
    pub const FULLSCREEN: Self = Self((1_u64 as Uint64));
    /// window usable with OpenGL context
    pub const OPENGL: Self = Self((2_u64 as Uint64));
    /// window is occluded
    pub const OCCLUDED: Self = Self((4_u64 as Uint64));
    /// window is neither mapped onto the desktop nor shown in the taskbar/dock/window list; [`SDL_ShowWindow()`] is required for it to become visible
    pub const HIDDEN: Self = Self((8_u64 as Uint64));
    /// no window decoration
    pub const BORDERLESS: Self = Self((16_u64 as Uint64));
    /// window can be resized
    pub const RESIZABLE: Self = Self((32_u64 as Uint64));
    /// window is minimized
    pub const MINIMIZED: Self = Self((64_u64 as Uint64));
    /// window is maximized
    pub const MAXIMIZED: Self = Self((128_u64 as Uint64));
    /// window has grabbed mouse input
    pub const MOUSE_GRABBED: Self = Self((256_u64 as Uint64));
    /// window has input focus
    pub const INPUT_FOCUS: Self = Self((512_u64 as Uint64));
    /// window has mouse focus
    pub const MOUSE_FOCUS: Self = Self((1024_u64 as Uint64));
    /// window not created by SDL
    pub const EXTERNAL: Self = Self((2048_u64 as Uint64));
    /// window is modal
    pub const MODAL: Self = Self((4096_u64 as Uint64));
    /// window uses high pixel density back buffer if possible
    pub const HIGH_PIXEL_DENSITY: Self = Self((8192_u64 as Uint64));
    /// window has mouse captured (unrelated to MOUSE_GRABBED)
    pub const MOUSE_CAPTURE: Self = Self((16384_u64 as Uint64));
    /// window has relative mode enabled
    pub const MOUSE_RELATIVE_MODE: Self = Self((32768_u64 as Uint64));
    /// window should always be above others
    pub const ALWAYS_ON_TOP: Self = Self((65536_u64 as Uint64));
    /// window should be treated as a utility window, not showing in the task bar and window list
    pub const UTILITY: Self = Self((131072_u64 as Uint64));
    /// window should be treated as a tooltip and does not get mouse or keyboard focus, requires a parent window
    pub const TOOLTIP: Self = Self((262144_u64 as Uint64));
    /// window should be treated as a popup menu, requires a parent window
    pub const POPUP_MENU: Self = Self((524288_u64 as Uint64));
    /// window has grabbed keyboard input
    pub const KEYBOARD_GRABBED: Self = Self((1048576_u64 as Uint64));
    /// window is in fill-document mode (Emscripten only), since SDL 3.4.0
    pub const FILL_DOCUMENT: Self = Self((2097152_u64 as Uint64));
    /// window usable for Vulkan surface
    pub const VULKAN: Self = Self((268435456_u64 as Uint64));
    /// window usable for Metal view
    pub const METAL: Self = Self((536870912_u64 as Uint64));
    /// window with transparent buffer
    pub const TRANSPARENT: Self = Self((1073741824_u64 as Uint64));
    /// window should not be focusable
    pub const NOT_FOCUSABLE: Self = Self((2147483648_u64 as Uint64));
}

/// window is in fullscreen mode
pub const SDL_WINDOW_FULLSCREEN: SDL_WindowFlags = SDL_WindowFlags::FULLSCREEN;
/// window usable with OpenGL context
pub const SDL_WINDOW_OPENGL: SDL_WindowFlags = SDL_WindowFlags::OPENGL;
/// window is occluded
pub const SDL_WINDOW_OCCLUDED: SDL_WindowFlags = SDL_WindowFlags::OCCLUDED;
/// window is neither mapped onto the desktop nor shown in the taskbar/dock/window list; [`SDL_ShowWindow()`] is required for it to become visible
pub const SDL_WINDOW_HIDDEN: SDL_WindowFlags = SDL_WindowFlags::HIDDEN;
/// no window decoration
pub const SDL_WINDOW_BORDERLESS: SDL_WindowFlags = SDL_WindowFlags::BORDERLESS;
/// window can be resized
pub const SDL_WINDOW_RESIZABLE: SDL_WindowFlags = SDL_WindowFlags::RESIZABLE;
/// window is minimized
pub const SDL_WINDOW_MINIMIZED: SDL_WindowFlags = SDL_WindowFlags::MINIMIZED;
/// window is maximized
pub const SDL_WINDOW_MAXIMIZED: SDL_WindowFlags = SDL_WindowFlags::MAXIMIZED;
/// window has grabbed mouse input
pub const SDL_WINDOW_MOUSE_GRABBED: SDL_WindowFlags = SDL_WindowFlags::MOUSE_GRABBED;
/// window has input focus
pub const SDL_WINDOW_INPUT_FOCUS: SDL_WindowFlags = SDL_WindowFlags::INPUT_FOCUS;
/// window has mouse focus
pub const SDL_WINDOW_MOUSE_FOCUS: SDL_WindowFlags = SDL_WindowFlags::MOUSE_FOCUS;
/// window not created by SDL
pub const SDL_WINDOW_EXTERNAL: SDL_WindowFlags = SDL_WindowFlags::EXTERNAL;
/// window is modal
pub const SDL_WINDOW_MODAL: SDL_WindowFlags = SDL_WindowFlags::MODAL;
/// window uses high pixel density back buffer if possible
pub const SDL_WINDOW_HIGH_PIXEL_DENSITY: SDL_WindowFlags = SDL_WindowFlags::HIGH_PIXEL_DENSITY;
/// window has mouse captured (unrelated to MOUSE_GRABBED)
pub const SDL_WINDOW_MOUSE_CAPTURE: SDL_WindowFlags = SDL_WindowFlags::MOUSE_CAPTURE;
/// window has relative mode enabled
pub const SDL_WINDOW_MOUSE_RELATIVE_MODE: SDL_WindowFlags = SDL_WindowFlags::MOUSE_RELATIVE_MODE;
/// window should always be above others
pub const SDL_WINDOW_ALWAYS_ON_TOP: SDL_WindowFlags = SDL_WindowFlags::ALWAYS_ON_TOP;
/// window should be treated as a utility window, not showing in the task bar and window list
pub const SDL_WINDOW_UTILITY: SDL_WindowFlags = SDL_WindowFlags::UTILITY;
/// window should be treated as a tooltip and does not get mouse or keyboard focus, requires a parent window
pub const SDL_WINDOW_TOOLTIP: SDL_WindowFlags = SDL_WindowFlags::TOOLTIP;
/// window should be treated as a popup menu, requires a parent window
pub const SDL_WINDOW_POPUP_MENU: SDL_WindowFlags = SDL_WindowFlags::POPUP_MENU;
/// window has grabbed keyboard input
pub const SDL_WINDOW_KEYBOARD_GRABBED: SDL_WindowFlags = SDL_WindowFlags::KEYBOARD_GRABBED;
/// window is in fill-document mode (Emscripten only), since SDL 3.4.0
pub const SDL_WINDOW_FILL_DOCUMENT: SDL_WindowFlags = SDL_WindowFlags::FILL_DOCUMENT;
/// window usable for Vulkan surface
pub const SDL_WINDOW_VULKAN: SDL_WindowFlags = SDL_WindowFlags::VULKAN;
/// window usable for Metal view
pub const SDL_WINDOW_METAL: SDL_WindowFlags = SDL_WindowFlags::METAL;
/// window with transparent buffer
pub const SDL_WINDOW_TRANSPARENT: SDL_WindowFlags = SDL_WindowFlags::TRANSPARENT;
/// window should not be focusable
pub const SDL_WINDOW_NOT_FOCUSABLE: SDL_WindowFlags = SDL_WindowFlags::NOT_FOCUSABLE;

impl SDL_WindowFlags {
    /// Initialize a `SDL_WindowFlags` from a raw value.
    #[inline(always)]
    pub const fn new(value: Uint64) -> Self {
        Self(value)
    }
}

impl SDL_WindowFlags {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> Uint64 {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_WindowFlags {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::video::METADATA_SDL_WindowFlags;
}

/// A magic value used with [`SDL_WINDOWPOS_UNDEFINED`].
///
/// Generally this macro isn't used directly, but rather through
/// [`SDL_WINDOWPOS_UNDEFINED`] or [`SDL_WINDOWPOS_UNDEFINED_DISPLAY`].
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_SetWindowPosition`]
pub const SDL_WINDOWPOS_UNDEFINED_MASK: ::core::primitive::u32 = 536805376_u32;

/// Used to indicate that you don't care what the window position is.
///
/// If you _really_ don't care, [`SDL_WINDOWPOS_UNDEFINED`] is the same, but always
/// uses the primary display instead of specifying one.
///
/// ## Parameters
/// - `X`: the [`SDL_DisplayID`] of the display to use.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_SetWindowPosition`]
#[inline(always)]
pub const fn SDL_WINDOWPOS_UNDEFINED_DISPLAY(X: SDL_DisplayID) -> ::core::ffi::c_int {
    ((SDL_WINDOWPOS_UNDEFINED_MASK | X.0) as ::core::ffi::c_int)
}

/// Used to indicate that you don't care what the window position/display is.
///
/// This always uses the primary display.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_SetWindowPosition`]
pub const SDL_WINDOWPOS_UNDEFINED: ::core::ffi::c_int =
    SDL_WINDOWPOS_UNDEFINED_DISPLAY(SDL_DisplayID((0 as Uint32)));

/// A macro to test if the window position is marked as "undefined."
///
/// ## Parameters
/// - `X`: the window position value.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_SetWindowPosition`]
#[inline(always)]
pub const fn SDL_WINDOWPOS_ISUNDEFINED(X: ::core::ffi::c_int) -> ::core::primitive::bool {
    (((X as ::core::primitive::u32) & 4294901760_u32) == SDL_WINDOWPOS_UNDEFINED_MASK)
}

/// A magic value used with [`SDL_WINDOWPOS_CENTERED`].
///
/// Generally this macro isn't used directly, but rather through
/// [`SDL_WINDOWPOS_CENTERED`] or [`SDL_WINDOWPOS_CENTERED_DISPLAY`].
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_SetWindowPosition`]
pub const SDL_WINDOWPOS_CENTERED_MASK: ::core::primitive::u32 = 805240832_u32;

/// Used to indicate that the window position should be centered.
///
/// [`SDL_WINDOWPOS_CENTERED`] is the same, but always uses the primary display
/// instead of specifying one.
///
/// ## Parameters
/// - `X`: the [`SDL_DisplayID`] of the display to use.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_SetWindowPosition`]
#[inline(always)]
pub const fn SDL_WINDOWPOS_CENTERED_DISPLAY(X: SDL_DisplayID) -> ::core::ffi::c_int {
    ((SDL_WINDOWPOS_CENTERED_MASK | X.0) as ::core::ffi::c_int)
}

/// Used to indicate that the window position should be centered.
///
/// This always uses the primary display.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_SetWindowPosition`]
pub const SDL_WINDOWPOS_CENTERED: ::core::ffi::c_int =
    SDL_WINDOWPOS_CENTERED_DISPLAY(SDL_DisplayID((0 as Uint32)));

/// A macro to test if the window position is marked as "centered."
///
/// ## Parameters
/// - `X`: the window position value.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_GetWindowPosition`]
#[inline(always)]
pub const fn SDL_WINDOWPOS_ISCENTERED(X: ::core::ffi::c_int) -> ::core::primitive::bool {
    (((X as ::core::primitive::u32) & 4294901760_u32) == SDL_WINDOWPOS_CENTERED_MASK)
}

/// Window flash operation.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`CANCEL`](SDL_FlashOperation::CANCEL) | [`SDL_FLASH_CANCEL`] | Cancel any window flash state |
/// | [`BRIEFLY`](SDL_FlashOperation::BRIEFLY) | [`SDL_FLASH_BRIEFLY`] | Flash the window briefly to get attention |
/// | [`UNTIL_FOCUSED`](SDL_FlashOperation::UNTIL_FOCUSED) | [`SDL_FLASH_UNTIL_FOCUSED`] | Flash the window until it gets focus |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_FlashOperation(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_FlashOperation {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_FlashOperation> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_FlashOperation) -> bool {
        self == &other.0
    }
}

impl From<SDL_FlashOperation> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_FlashOperation) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_FlashOperation {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::CANCEL => "SDL_FLASH_CANCEL",
            Self::BRIEFLY => "SDL_FLASH_BRIEFLY",
            Self::UNTIL_FOCUSED => "SDL_FLASH_UNTIL_FOCUSED",

            _ => return write!(f, "SDL_FlashOperation({})", self.0),
        })
    }
}

impl SDL_FlashOperation {
    /// Cancel any window flash state
    pub const CANCEL: Self = Self((0 as ::core::ffi::c_int));
    /// Flash the window briefly to get attention
    pub const BRIEFLY: Self = Self((1 as ::core::ffi::c_int));
    /// Flash the window until it gets focus
    pub const UNTIL_FOCUSED: Self = Self((2 as ::core::ffi::c_int));
}

/// Cancel any window flash state
pub const SDL_FLASH_CANCEL: SDL_FlashOperation = SDL_FlashOperation::CANCEL;
/// Flash the window briefly to get attention
pub const SDL_FLASH_BRIEFLY: SDL_FlashOperation = SDL_FlashOperation::BRIEFLY;
/// Flash the window until it gets focus
pub const SDL_FLASH_UNTIL_FOCUSED: SDL_FlashOperation = SDL_FlashOperation::UNTIL_FOCUSED;

impl SDL_FlashOperation {
    /// Initialize a `SDL_FlashOperation` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_FlashOperation {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_FlashOperation {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::video::METADATA_SDL_FlashOperation;
}

/// Window progress state
///
/// ## Availability
/// This enum is available since SDL 3.2.8.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`INVALID`](SDL_ProgressState::INVALID) | [`SDL_PROGRESS_STATE_INVALID`] | An invalid progress state indicating an error; check [`SDL_GetError()`] |
/// | [`NONE`](SDL_ProgressState::NONE) | [`SDL_PROGRESS_STATE_NONE`] | No progress bar is shown |
/// | [`INDETERMINATE`](SDL_ProgressState::INDETERMINATE) | [`SDL_PROGRESS_STATE_INDETERMINATE`] | The progress bar is shown in a indeterminate state |
/// | [`NORMAL`](SDL_ProgressState::NORMAL) | [`SDL_PROGRESS_STATE_NORMAL`] | The progress bar is shown in a normal state |
/// | [`PAUSED`](SDL_ProgressState::PAUSED) | [`SDL_PROGRESS_STATE_PAUSED`] | The progress bar is shown in a paused state |
/// | [`ERROR`](SDL_ProgressState::ERROR) | [`SDL_PROGRESS_STATE_ERROR`] | The progress bar is shown in a state indicating the application had an error |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_ProgressState(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_ProgressState {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_ProgressState> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_ProgressState) -> bool {
        self == &other.0
    }
}

impl From<SDL_ProgressState> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_ProgressState) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_ProgressState {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::INVALID => "SDL_PROGRESS_STATE_INVALID",
            Self::NONE => "SDL_PROGRESS_STATE_NONE",
            Self::INDETERMINATE => "SDL_PROGRESS_STATE_INDETERMINATE",
            Self::NORMAL => "SDL_PROGRESS_STATE_NORMAL",
            Self::PAUSED => "SDL_PROGRESS_STATE_PAUSED",
            Self::ERROR => "SDL_PROGRESS_STATE_ERROR",

            _ => return write!(f, "SDL_ProgressState({})", self.0),
        })
    }
}

impl SDL_ProgressState {
    /// An invalid progress state indicating an error; check [`SDL_GetError()`]
    pub const INVALID: Self = Self((-1_i32 as ::core::ffi::c_int));
    /// No progress bar is shown
    pub const NONE: Self = Self((0_i32 as ::core::ffi::c_int));
    /// The progress bar is shown in a indeterminate state
    pub const INDETERMINATE: Self = Self((1_i32 as ::core::ffi::c_int));
    /// The progress bar is shown in a normal state
    pub const NORMAL: Self = Self((2_i32 as ::core::ffi::c_int));
    /// The progress bar is shown in a paused state
    pub const PAUSED: Self = Self((3_i32 as ::core::ffi::c_int));
    /// The progress bar is shown in a state indicating the application had an error
    pub const ERROR: Self = Self((4_i32 as ::core::ffi::c_int));
}

/// An invalid progress state indicating an error; check [`SDL_GetError()`]
pub const SDL_PROGRESS_STATE_INVALID: SDL_ProgressState = SDL_ProgressState::INVALID;
/// No progress bar is shown
pub const SDL_PROGRESS_STATE_NONE: SDL_ProgressState = SDL_ProgressState::NONE;
/// The progress bar is shown in a indeterminate state
pub const SDL_PROGRESS_STATE_INDETERMINATE: SDL_ProgressState = SDL_ProgressState::INDETERMINATE;
/// The progress bar is shown in a normal state
pub const SDL_PROGRESS_STATE_NORMAL: SDL_ProgressState = SDL_ProgressState::NORMAL;
/// The progress bar is shown in a paused state
pub const SDL_PROGRESS_STATE_PAUSED: SDL_ProgressState = SDL_ProgressState::PAUSED;
/// The progress bar is shown in a state indicating the application had an error
pub const SDL_PROGRESS_STATE_ERROR: SDL_ProgressState = SDL_ProgressState::ERROR;

impl SDL_ProgressState {
    /// Initialize a `SDL_ProgressState` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_ProgressState {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_ProgressState {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::video::METADATA_SDL_ProgressState;
}

/// An opaque handle to an OpenGL context.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_GL_CreateContext`]
/// - [`SDL_GL_SetAttribute`]
/// - [`SDL_GL_MakeCurrent`]
/// - [`SDL_GL_DestroyContext`]
pub type SDL_GLContext = *mut SDL_GLContextState;

/// Opaque type for an EGL display.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
pub type SDL_EGLDisplay = *mut ::core::ffi::c_void;

/// Opaque type for an EGL config.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
pub type SDL_EGLConfig = *mut ::core::ffi::c_void;

/// Opaque type for an EGL surface.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
pub type SDL_EGLSurface = *mut ::core::ffi::c_void;

/// An EGL attribute, used when creating an EGL context.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
pub type SDL_EGLAttrib = ::core::primitive::isize;

/// An EGL integer attribute, used when creating an EGL surface.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
pub type SDL_EGLint = ::core::ffi::c_int;

/// EGL platform attribute initialization callback.
///
/// This is called when SDL is attempting to create an EGL context, to let the
/// app add extra attributes to its eglGetPlatformDisplay() call.
///
/// The callback should return a pointer to an EGL attribute array terminated
/// with `EGL_NONE`. If this function returns NULL, the [`SDL_CreateWindow`]
/// process will fail gracefully.
///
/// The returned pointer should be allocated with [`SDL_malloc()`] and will be
/// passed to [`SDL_free()`].
///
/// The arrays returned by each callback will be appended to the existing
/// attribute arrays defined by SDL.
///
/// ## Parameters
/// - `userdata`: an app-controlled pointer that is passed to the callback.
///
/// ## Return value
/// Returns a newly-allocated array of attributes, terminated with `EGL_NONE`.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_EGL_SetAttributeCallbacks`]
pub type SDL_EGLAttribArrayCallback = ::core::option::Option<
    unsafe extern "C" fn(userdata: *mut ::core::ffi::c_void) -> *mut SDL_EGLAttrib,
>;

/// EGL surface/context attribute initialization callback types.
///
/// This is called when SDL is attempting to create an EGL surface, to let the
/// app add extra attributes to its eglCreateWindowSurface() or
/// eglCreateContext calls.
///
/// For convenience, the EGLDisplay and EGLConfig to use are provided to the
/// callback.
///
/// The callback should return a pointer to an EGL attribute array terminated
/// with `EGL_NONE`. If this function returns NULL, the [`SDL_CreateWindow`]
/// process will fail gracefully.
///
/// The returned pointer should be allocated with [`SDL_malloc()`] and will be
/// passed to [`SDL_free()`].
///
/// The arrays returned by each callback will be appended to the existing
/// attribute arrays defined by SDL.
///
/// ## Parameters
/// - `userdata`: an app-controlled pointer that is passed to the callback.
/// - `display`: the EGL display to be used.
/// - `config`: the EGL config to be used.
///
/// ## Return value
/// Returns a newly-allocated array of attributes, terminated with `EGL_NONE`.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_EGL_SetAttributeCallbacks`]
pub type SDL_EGLIntArrayCallback = ::core::option::Option<
    unsafe extern "C" fn(
        userdata: *mut ::core::ffi::c_void,
        display: SDL_EGLDisplay,
        config: SDL_EGLConfig,
    ) -> *mut SDL_EGLint,
>;

