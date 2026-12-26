/// An enumeration of OpenGL configuration attributes.
///
/// While you can set most OpenGL attributes normally, the attributes listed
/// above must be known before SDL creates the window that will be used with
/// the OpenGL context. These attributes are set and read with
/// [`SDL_GL_SetAttribute()`] and [`SDL_GL_GetAttribute()`].
///
/// In some cases, these attributes are minimum requests; the GL does not
/// promise to give you exactly what you asked for. It's possible to ask for a
/// 16-bit depth buffer and get a 24-bit one instead, for example, or to ask
/// for no stencil buffer and still have one available. Context creation should
/// fail if the GL can't provide your requested attributes at a minimum, but
/// you should check to see exactly what you got.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`RED_SIZE`](SDL_GLAttr::RED_SIZE) | [`SDL_GL_RED_SIZE`] | the minimum number of bits for the red channel of the color buffer; defaults to 8. |
/// | [`GREEN_SIZE`](SDL_GLAttr::GREEN_SIZE) | [`SDL_GL_GREEN_SIZE`] | the minimum number of bits for the green channel of the color buffer; defaults to 8. |
/// | [`BLUE_SIZE`](SDL_GLAttr::BLUE_SIZE) | [`SDL_GL_BLUE_SIZE`] | the minimum number of bits for the blue channel of the color buffer; defaults to 8. |
/// | [`ALPHA_SIZE`](SDL_GLAttr::ALPHA_SIZE) | [`SDL_GL_ALPHA_SIZE`] | the minimum number of bits for the alpha channel of the color buffer; defaults to 8. |
/// | [`BUFFER_SIZE`](SDL_GLAttr::BUFFER_SIZE) | [`SDL_GL_BUFFER_SIZE`] | the minimum number of bits for frame buffer size; defaults to 0. |
/// | [`DOUBLEBUFFER`](SDL_GLAttr::DOUBLEBUFFER) | [`SDL_GL_DOUBLEBUFFER`] | whether the output is single or double buffered; defaults to double buffering on. |
/// | [`DEPTH_SIZE`](SDL_GLAttr::DEPTH_SIZE) | [`SDL_GL_DEPTH_SIZE`] | the minimum number of bits in the depth buffer; defaults to 16. |
/// | [`STENCIL_SIZE`](SDL_GLAttr::STENCIL_SIZE) | [`SDL_GL_STENCIL_SIZE`] | the minimum number of bits in the stencil buffer; defaults to 0. |
/// | [`ACCUM_RED_SIZE`](SDL_GLAttr::ACCUM_RED_SIZE) | [`SDL_GL_ACCUM_RED_SIZE`] | the minimum number of bits for the red channel of the accumulation buffer; defaults to 0. |
/// | [`ACCUM_GREEN_SIZE`](SDL_GLAttr::ACCUM_GREEN_SIZE) | [`SDL_GL_ACCUM_GREEN_SIZE`] | the minimum number of bits for the green channel of the accumulation buffer; defaults to 0. |
/// | [`ACCUM_BLUE_SIZE`](SDL_GLAttr::ACCUM_BLUE_SIZE) | [`SDL_GL_ACCUM_BLUE_SIZE`] | the minimum number of bits for the blue channel of the accumulation buffer; defaults to 0. |
/// | [`ACCUM_ALPHA_SIZE`](SDL_GLAttr::ACCUM_ALPHA_SIZE) | [`SDL_GL_ACCUM_ALPHA_SIZE`] | the minimum number of bits for the alpha channel of the accumulation buffer; defaults to 0. |
/// | [`STEREO`](SDL_GLAttr::STEREO) | [`SDL_GL_STEREO`] | whether the output is stereo 3D; defaults to off. |
/// | [`MULTISAMPLEBUFFERS`](SDL_GLAttr::MULTISAMPLEBUFFERS) | [`SDL_GL_MULTISAMPLEBUFFERS`] | the number of buffers used for multisample anti-aliasing; defaults to 0. |
/// | [`MULTISAMPLESAMPLES`](SDL_GLAttr::MULTISAMPLESAMPLES) | [`SDL_GL_MULTISAMPLESAMPLES`] | the number of samples used around the current pixel used for multisample anti-aliasing. |
/// | [`ACCELERATED_VISUAL`](SDL_GLAttr::ACCELERATED_VISUAL) | [`SDL_GL_ACCELERATED_VISUAL`] | set to 1 to require hardware acceleration, set to 0 to force software rendering; defaults to allow either. |
/// | [`RETAINED_BACKING`](SDL_GLAttr::RETAINED_BACKING) | [`SDL_GL_RETAINED_BACKING`] | not used (deprecated). |
/// | [`CONTEXT_MAJOR_VERSION`](SDL_GLAttr::CONTEXT_MAJOR_VERSION) | [`SDL_GL_CONTEXT_MAJOR_VERSION`] | OpenGL context major version. |
/// | [`CONTEXT_MINOR_VERSION`](SDL_GLAttr::CONTEXT_MINOR_VERSION) | [`SDL_GL_CONTEXT_MINOR_VERSION`] | OpenGL context minor version. |
/// | [`CONTEXT_FLAGS`](SDL_GLAttr::CONTEXT_FLAGS) | [`SDL_GL_CONTEXT_FLAGS`] | some combination of 0 or more of elements of the [`SDL_GLContextFlag`] enumeration; defaults to 0. |
/// | [`CONTEXT_PROFILE_MASK`](SDL_GLAttr::CONTEXT_PROFILE_MASK) | [`SDL_GL_CONTEXT_PROFILE_MASK`] | type of GL context (Core, Compatibility, ES). See [`SDL_GLProfile`]; default value depends on platform. |
/// | [`SHARE_WITH_CURRENT_CONTEXT`](SDL_GLAttr::SHARE_WITH_CURRENT_CONTEXT) | [`SDL_GL_SHARE_WITH_CURRENT_CONTEXT`] | OpenGL context sharing; defaults to 0. |
/// | [`FRAMEBUFFER_SRGB_CAPABLE`](SDL_GLAttr::FRAMEBUFFER_SRGB_CAPABLE) | [`SDL_GL_FRAMEBUFFER_SRGB_CAPABLE`] | requests sRGB-capable visual if 1. Defaults to -1 ("don't care"). This is a request; GL drivers might not comply! |
/// | [`CONTEXT_RELEASE_BEHAVIOR`](SDL_GLAttr::CONTEXT_RELEASE_BEHAVIOR) | [`SDL_GL_CONTEXT_RELEASE_BEHAVIOR`] | sets context the release behavior. See [`SDL_GLContextReleaseFlag`]; defaults to FLUSH. |
/// | [`CONTEXT_RESET_NOTIFICATION`](SDL_GLAttr::CONTEXT_RESET_NOTIFICATION) | [`SDL_GL_CONTEXT_RESET_NOTIFICATION`] | set context reset notification. See [`SDL_GLContextResetNotification`]; defaults to NO_NOTIFICATION. |
/// | [`CONTEXT_NO_ERROR`](SDL_GLAttr::CONTEXT_NO_ERROR) | [`SDL_GL_CONTEXT_NO_ERROR`] | |
/// | [`FLOATBUFFERS`](SDL_GLAttr::FLOATBUFFERS) | [`SDL_GL_FLOATBUFFERS`] | |
/// | [`EGL_PLATFORM`](SDL_GLAttr::EGL_PLATFORM) | [`SDL_GL_EGL_PLATFORM`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_GLAttr(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_GLAttr {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_GLAttr> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_GLAttr) -> bool {
        self == &other.0
    }
}

impl From<SDL_GLAttr> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_GLAttr) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_GLAttr {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::RED_SIZE => "SDL_GL_RED_SIZE",
            Self::GREEN_SIZE => "SDL_GL_GREEN_SIZE",
            Self::BLUE_SIZE => "SDL_GL_BLUE_SIZE",
            Self::ALPHA_SIZE => "SDL_GL_ALPHA_SIZE",
            Self::BUFFER_SIZE => "SDL_GL_BUFFER_SIZE",
            Self::DOUBLEBUFFER => "SDL_GL_DOUBLEBUFFER",
            Self::DEPTH_SIZE => "SDL_GL_DEPTH_SIZE",
            Self::STENCIL_SIZE => "SDL_GL_STENCIL_SIZE",
            Self::ACCUM_RED_SIZE => "SDL_GL_ACCUM_RED_SIZE",
            Self::ACCUM_GREEN_SIZE => "SDL_GL_ACCUM_GREEN_SIZE",
            Self::ACCUM_BLUE_SIZE => "SDL_GL_ACCUM_BLUE_SIZE",
            Self::ACCUM_ALPHA_SIZE => "SDL_GL_ACCUM_ALPHA_SIZE",
            Self::STEREO => "SDL_GL_STEREO",
            Self::MULTISAMPLEBUFFERS => "SDL_GL_MULTISAMPLEBUFFERS",
            Self::MULTISAMPLESAMPLES => "SDL_GL_MULTISAMPLESAMPLES",
            Self::ACCELERATED_VISUAL => "SDL_GL_ACCELERATED_VISUAL",
            Self::RETAINED_BACKING => "SDL_GL_RETAINED_BACKING",
            Self::CONTEXT_MAJOR_VERSION => "SDL_GL_CONTEXT_MAJOR_VERSION",
            Self::CONTEXT_MINOR_VERSION => "SDL_GL_CONTEXT_MINOR_VERSION",
            Self::CONTEXT_FLAGS => "SDL_GL_CONTEXT_FLAGS",
            Self::CONTEXT_PROFILE_MASK => "SDL_GL_CONTEXT_PROFILE_MASK",
            Self::SHARE_WITH_CURRENT_CONTEXT => "SDL_GL_SHARE_WITH_CURRENT_CONTEXT",
            Self::FRAMEBUFFER_SRGB_CAPABLE => "SDL_GL_FRAMEBUFFER_SRGB_CAPABLE",
            Self::CONTEXT_RELEASE_BEHAVIOR => "SDL_GL_CONTEXT_RELEASE_BEHAVIOR",
            Self::CONTEXT_RESET_NOTIFICATION => "SDL_GL_CONTEXT_RESET_NOTIFICATION",
            Self::CONTEXT_NO_ERROR => "SDL_GL_CONTEXT_NO_ERROR",
            Self::FLOATBUFFERS => "SDL_GL_FLOATBUFFERS",
            Self::EGL_PLATFORM => "SDL_GL_EGL_PLATFORM",

            _ => return write!(f, "SDL_GLAttr({})", self.0),
        })
    }
}

impl SDL_GLAttr {
    /// the minimum number of bits for the red channel of the color buffer; defaults to 8.
    pub const RED_SIZE: Self = Self((0 as ::core::ffi::c_int));
    /// the minimum number of bits for the green channel of the color buffer; defaults to 8.
    pub const GREEN_SIZE: Self = Self((1 as ::core::ffi::c_int));
    /// the minimum number of bits for the blue channel of the color buffer; defaults to 8.
    pub const BLUE_SIZE: Self = Self((2 as ::core::ffi::c_int));
    /// the minimum number of bits for the alpha channel of the color buffer; defaults to 8.
    pub const ALPHA_SIZE: Self = Self((3 as ::core::ffi::c_int));
    /// the minimum number of bits for frame buffer size; defaults to 0.
    pub const BUFFER_SIZE: Self = Self((4 as ::core::ffi::c_int));
    /// whether the output is single or double buffered; defaults to double buffering on.
    pub const DOUBLEBUFFER: Self = Self((5 as ::core::ffi::c_int));
    /// the minimum number of bits in the depth buffer; defaults to 16.
    pub const DEPTH_SIZE: Self = Self((6 as ::core::ffi::c_int));
    /// the minimum number of bits in the stencil buffer; defaults to 0.
    pub const STENCIL_SIZE: Self = Self((7 as ::core::ffi::c_int));
    /// the minimum number of bits for the red channel of the accumulation buffer; defaults to 0.
    pub const ACCUM_RED_SIZE: Self = Self((8 as ::core::ffi::c_int));
    /// the minimum number of bits for the green channel of the accumulation buffer; defaults to 0.
    pub const ACCUM_GREEN_SIZE: Self = Self((9 as ::core::ffi::c_int));
    /// the minimum number of bits for the blue channel of the accumulation buffer; defaults to 0.
    pub const ACCUM_BLUE_SIZE: Self = Self((10 as ::core::ffi::c_int));
    /// the minimum number of bits for the alpha channel of the accumulation buffer; defaults to 0.
    pub const ACCUM_ALPHA_SIZE: Self = Self((11 as ::core::ffi::c_int));
    /// whether the output is stereo 3D; defaults to off.
    pub const STEREO: Self = Self((12 as ::core::ffi::c_int));
    /// the number of buffers used for multisample anti-aliasing; defaults to 0.
    pub const MULTISAMPLEBUFFERS: Self = Self((13 as ::core::ffi::c_int));
    /// the number of samples used around the current pixel used for multisample anti-aliasing.
    pub const MULTISAMPLESAMPLES: Self = Self((14 as ::core::ffi::c_int));
    /// set to 1 to require hardware acceleration, set to 0 to force software rendering; defaults to allow either.
    pub const ACCELERATED_VISUAL: Self = Self((15 as ::core::ffi::c_int));
    /// not used (deprecated).
    pub const RETAINED_BACKING: Self = Self((16 as ::core::ffi::c_int));
    /// OpenGL context major version.
    pub const CONTEXT_MAJOR_VERSION: Self = Self((17 as ::core::ffi::c_int));
    /// OpenGL context minor version.
    pub const CONTEXT_MINOR_VERSION: Self = Self((18 as ::core::ffi::c_int));
    /// some combination of 0 or more of elements of the [`SDL_GLContextFlag`] enumeration; defaults to 0.
    pub const CONTEXT_FLAGS: Self = Self((19 as ::core::ffi::c_int));
    /// type of GL context (Core, Compatibility, ES). See [`SDL_GLProfile`]; default value depends on platform.
    pub const CONTEXT_PROFILE_MASK: Self = Self((20 as ::core::ffi::c_int));
    /// OpenGL context sharing; defaults to 0.
    pub const SHARE_WITH_CURRENT_CONTEXT: Self = Self((21 as ::core::ffi::c_int));
    /// requests sRGB-capable visual if 1. Defaults to -1 ("don't care"). This is a request; GL drivers might not comply!
    pub const FRAMEBUFFER_SRGB_CAPABLE: Self = Self((22 as ::core::ffi::c_int));
    /// sets context the release behavior. See [`SDL_GLContextReleaseFlag`]; defaults to FLUSH.
    pub const CONTEXT_RELEASE_BEHAVIOR: Self = Self((23 as ::core::ffi::c_int));
    /// set context reset notification. See [`SDL_GLContextResetNotification`]; defaults to NO_NOTIFICATION.
    pub const CONTEXT_RESET_NOTIFICATION: Self = Self((24 as ::core::ffi::c_int));
    pub const CONTEXT_NO_ERROR: Self = Self((25 as ::core::ffi::c_int));
    pub const FLOATBUFFERS: Self = Self((26 as ::core::ffi::c_int));
    pub const EGL_PLATFORM: Self = Self((27 as ::core::ffi::c_int));
}

/// the minimum number of bits for the red channel of the color buffer; defaults to 8.
pub const SDL_GL_RED_SIZE: SDL_GLAttr = SDL_GLAttr::RED_SIZE;
/// the minimum number of bits for the green channel of the color buffer; defaults to 8.
pub const SDL_GL_GREEN_SIZE: SDL_GLAttr = SDL_GLAttr::GREEN_SIZE;
/// the minimum number of bits for the blue channel of the color buffer; defaults to 8.
pub const SDL_GL_BLUE_SIZE: SDL_GLAttr = SDL_GLAttr::BLUE_SIZE;
/// the minimum number of bits for the alpha channel of the color buffer; defaults to 8.
pub const SDL_GL_ALPHA_SIZE: SDL_GLAttr = SDL_GLAttr::ALPHA_SIZE;
/// the minimum number of bits for frame buffer size; defaults to 0.
pub const SDL_GL_BUFFER_SIZE: SDL_GLAttr = SDL_GLAttr::BUFFER_SIZE;
/// whether the output is single or double buffered; defaults to double buffering on.
pub const SDL_GL_DOUBLEBUFFER: SDL_GLAttr = SDL_GLAttr::DOUBLEBUFFER;
/// the minimum number of bits in the depth buffer; defaults to 16.
pub const SDL_GL_DEPTH_SIZE: SDL_GLAttr = SDL_GLAttr::DEPTH_SIZE;
/// the minimum number of bits in the stencil buffer; defaults to 0.
pub const SDL_GL_STENCIL_SIZE: SDL_GLAttr = SDL_GLAttr::STENCIL_SIZE;
/// the minimum number of bits for the red channel of the accumulation buffer; defaults to 0.
pub const SDL_GL_ACCUM_RED_SIZE: SDL_GLAttr = SDL_GLAttr::ACCUM_RED_SIZE;
/// the minimum number of bits for the green channel of the accumulation buffer; defaults to 0.
pub const SDL_GL_ACCUM_GREEN_SIZE: SDL_GLAttr = SDL_GLAttr::ACCUM_GREEN_SIZE;
/// the minimum number of bits for the blue channel of the accumulation buffer; defaults to 0.
pub const SDL_GL_ACCUM_BLUE_SIZE: SDL_GLAttr = SDL_GLAttr::ACCUM_BLUE_SIZE;
/// the minimum number of bits for the alpha channel of the accumulation buffer; defaults to 0.
pub const SDL_GL_ACCUM_ALPHA_SIZE: SDL_GLAttr = SDL_GLAttr::ACCUM_ALPHA_SIZE;
/// whether the output is stereo 3D; defaults to off.
pub const SDL_GL_STEREO: SDL_GLAttr = SDL_GLAttr::STEREO;
/// the number of buffers used for multisample anti-aliasing; defaults to 0.
pub const SDL_GL_MULTISAMPLEBUFFERS: SDL_GLAttr = SDL_GLAttr::MULTISAMPLEBUFFERS;
/// the number of samples used around the current pixel used for multisample anti-aliasing.
pub const SDL_GL_MULTISAMPLESAMPLES: SDL_GLAttr = SDL_GLAttr::MULTISAMPLESAMPLES;
/// set to 1 to require hardware acceleration, set to 0 to force software rendering; defaults to allow either.
pub const SDL_GL_ACCELERATED_VISUAL: SDL_GLAttr = SDL_GLAttr::ACCELERATED_VISUAL;
/// not used (deprecated).
pub const SDL_GL_RETAINED_BACKING: SDL_GLAttr = SDL_GLAttr::RETAINED_BACKING;
/// OpenGL context major version.
pub const SDL_GL_CONTEXT_MAJOR_VERSION: SDL_GLAttr = SDL_GLAttr::CONTEXT_MAJOR_VERSION;
/// OpenGL context minor version.
pub const SDL_GL_CONTEXT_MINOR_VERSION: SDL_GLAttr = SDL_GLAttr::CONTEXT_MINOR_VERSION;
/// some combination of 0 or more of elements of the [`SDL_GLContextFlag`] enumeration; defaults to 0.
pub const SDL_GL_CONTEXT_FLAGS: SDL_GLAttr = SDL_GLAttr::CONTEXT_FLAGS;
/// type of GL context (Core, Compatibility, ES). See [`SDL_GLProfile`]; default value depends on platform.
pub const SDL_GL_CONTEXT_PROFILE_MASK: SDL_GLAttr = SDL_GLAttr::CONTEXT_PROFILE_MASK;
/// OpenGL context sharing; defaults to 0.
pub const SDL_GL_SHARE_WITH_CURRENT_CONTEXT: SDL_GLAttr = SDL_GLAttr::SHARE_WITH_CURRENT_CONTEXT;
/// requests sRGB-capable visual if 1. Defaults to -1 ("don't care"). This is a request; GL drivers might not comply!
pub const SDL_GL_FRAMEBUFFER_SRGB_CAPABLE: SDL_GLAttr = SDL_GLAttr::FRAMEBUFFER_SRGB_CAPABLE;
/// sets context the release behavior. See [`SDL_GLContextReleaseFlag`]; defaults to FLUSH.
pub const SDL_GL_CONTEXT_RELEASE_BEHAVIOR: SDL_GLAttr = SDL_GLAttr::CONTEXT_RELEASE_BEHAVIOR;
/// set context reset notification. See [`SDL_GLContextResetNotification`]; defaults to NO_NOTIFICATION.
pub const SDL_GL_CONTEXT_RESET_NOTIFICATION: SDL_GLAttr = SDL_GLAttr::CONTEXT_RESET_NOTIFICATION;
pub const SDL_GL_CONTEXT_NO_ERROR: SDL_GLAttr = SDL_GLAttr::CONTEXT_NO_ERROR;
pub const SDL_GL_FLOATBUFFERS: SDL_GLAttr = SDL_GLAttr::FLOATBUFFERS;
pub const SDL_GL_EGL_PLATFORM: SDL_GLAttr = SDL_GLAttr::EGL_PLATFORM;

impl SDL_GLAttr {
    /// Initialize a `SDL_GLAttr` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_GLAttr {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_GLAttr {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::video::METADATA_SDL_GLAttr;
}

/// Possible values to be set for the [`SDL_GL_CONTEXT_PROFILE_MASK`] attribute.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`CORE`](SDL_GLProfile::CORE) | [`SDL_GL_CONTEXT_PROFILE_CORE`] | OpenGL Core Profile context |
/// | [`COMPATIBILITY`](SDL_GLProfile::COMPATIBILITY) | [`SDL_GL_CONTEXT_PROFILE_COMPATIBILITY`] | OpenGL Compatibility Profile context |
/// | [`ES`](SDL_GLProfile::ES) | [`SDL_GL_CONTEXT_PROFILE_ES`] | GLX_CONTEXT_ES2_PROFILE_BIT_EXT |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct SDL_GLProfile(pub Sint32);

impl ::core::cmp::PartialEq<Sint32> for SDL_GLProfile {
    #[inline(always)]
    fn eq(&self, other: &Sint32) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_GLProfile> for Sint32 {
    #[inline(always)]
    fn eq(&self, other: &SDL_GLProfile) -> bool {
        self == &other.0
    }
}

impl From<SDL_GLProfile> for Sint32 {
    #[inline(always)]
    fn from(value: SDL_GLProfile) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_GLProfile {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        let mut first = true;
        let all_bits = 0;
        write!(f, "SDL_GLProfile(")?;
        let all_bits = all_bits | Self::CORE.0;
        if (Self::CORE != 0 || self.0 == 0) && *self & Self::CORE == Self::CORE {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "CORE")?;
        }
        let all_bits = all_bits | Self::COMPATIBILITY.0;
        if (Self::COMPATIBILITY != 0 || self.0 == 0)
            && *self & Self::COMPATIBILITY == Self::COMPATIBILITY
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "COMPATIBILITY")?;
        }
        let all_bits = all_bits | Self::ES.0;
        if (Self::ES != 0 || self.0 == 0) && *self & Self::ES == Self::ES {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "ES")?;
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

impl ::core::ops::BitAnd for SDL_GLProfile {
    type Output = Self;

    #[inline(always)]
    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl ::core::ops::BitAndAssign for SDL_GLProfile {
    #[inline(always)]
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl ::core::ops::BitOr for SDL_GLProfile {
    type Output = Self;

    #[inline(always)]
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl ::core::ops::BitOrAssign for SDL_GLProfile {
    #[inline(always)]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl ::core::ops::BitXor for SDL_GLProfile {
    type Output = Self;

    #[inline(always)]
    fn bitxor(self, rhs: Self) -> Self::Output {
        Self(self.0 ^ rhs.0)
    }
}

impl ::core::ops::BitXorAssign for SDL_GLProfile {
    #[inline(always)]
    fn bitxor_assign(&mut self, rhs: Self) {
        self.0 ^= rhs.0;
    }
}

impl ::core::ops::Not for SDL_GLProfile {
    type Output = Self;

    #[inline(always)]
    fn not(self) -> Self::Output {
        Self(!self.0)
    }
}

impl SDL_GLProfile {
    /// OpenGL Core Profile context
    pub const CORE: Self = Self((0x0001 as Sint32));
    /// OpenGL Compatibility Profile context
    pub const COMPATIBILITY: Self = Self((0x0002 as Sint32));
    /// GLX_CONTEXT_ES2_PROFILE_BIT_EXT
    pub const ES: Self = Self((0x0004 as Sint32));
}

/// OpenGL Core Profile context
pub const SDL_GL_CONTEXT_PROFILE_CORE: SDL_GLProfile = SDL_GLProfile::CORE;
/// OpenGL Compatibility Profile context
pub const SDL_GL_CONTEXT_PROFILE_COMPATIBILITY: SDL_GLProfile = SDL_GLProfile::COMPATIBILITY;
/// GLX_CONTEXT_ES2_PROFILE_BIT_EXT
pub const SDL_GL_CONTEXT_PROFILE_ES: SDL_GLProfile = SDL_GLProfile::ES;

impl SDL_GLProfile {
    /// Initialize a `SDL_GLProfile` from a raw value.
    #[inline(always)]
    pub const fn new(value: Sint32) -> Self {
        Self(value)
    }
}

impl SDL_GLProfile {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> Sint32 {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_GLProfile {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::video::METADATA_SDL_GLProfile;
}

/// Possible flags to be set for the [`SDL_GL_CONTEXT_FLAGS`] attribute.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`DEBUG_FLAG`](SDL_GLContextFlag::DEBUG_FLAG) | [`SDL_GL_CONTEXT_DEBUG_FLAG`] | |
/// | [`FORWARD_COMPATIBLE_FLAG`](SDL_GLContextFlag::FORWARD_COMPATIBLE_FLAG) | [`SDL_GL_CONTEXT_FORWARD_COMPATIBLE_FLAG`] | |
/// | [`ROBUST_ACCESS_FLAG`](SDL_GLContextFlag::ROBUST_ACCESS_FLAG) | [`SDL_GL_CONTEXT_ROBUST_ACCESS_FLAG`] | |
/// | [`RESET_ISOLATION_FLAG`](SDL_GLContextFlag::RESET_ISOLATION_FLAG) | [`SDL_GL_CONTEXT_RESET_ISOLATION_FLAG`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct SDL_GLContextFlag(pub Sint32);

impl ::core::cmp::PartialEq<Sint32> for SDL_GLContextFlag {
    #[inline(always)]
    fn eq(&self, other: &Sint32) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_GLContextFlag> for Sint32 {
    #[inline(always)]
    fn eq(&self, other: &SDL_GLContextFlag) -> bool {
        self == &other.0
    }
}

impl From<SDL_GLContextFlag> for Sint32 {
    #[inline(always)]
    fn from(value: SDL_GLContextFlag) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_GLContextFlag {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        let mut first = true;
        let all_bits = 0;
        write!(f, "SDL_GLContextFlag(")?;
        let all_bits = all_bits | Self::DEBUG_FLAG.0;
        if (Self::DEBUG_FLAG != 0 || self.0 == 0) && *self & Self::DEBUG_FLAG == Self::DEBUG_FLAG {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "DEBUG_FLAG")?;
        }
        let all_bits = all_bits | Self::FORWARD_COMPATIBLE_FLAG.0;
        if (Self::FORWARD_COMPATIBLE_FLAG != 0 || self.0 == 0)
            && *self & Self::FORWARD_COMPATIBLE_FLAG == Self::FORWARD_COMPATIBLE_FLAG
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "FORWARD_COMPATIBLE_FLAG")?;
        }
        let all_bits = all_bits | Self::ROBUST_ACCESS_FLAG.0;
        if (Self::ROBUST_ACCESS_FLAG != 0 || self.0 == 0)
            && *self & Self::ROBUST_ACCESS_FLAG == Self::ROBUST_ACCESS_FLAG
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "ROBUST_ACCESS_FLAG")?;
        }
        let all_bits = all_bits | Self::RESET_ISOLATION_FLAG.0;
        if (Self::RESET_ISOLATION_FLAG != 0 || self.0 == 0)
            && *self & Self::RESET_ISOLATION_FLAG == Self::RESET_ISOLATION_FLAG
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "RESET_ISOLATION_FLAG")?;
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

impl ::core::ops::BitAnd for SDL_GLContextFlag {
    type Output = Self;

    #[inline(always)]
    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl ::core::ops::BitAndAssign for SDL_GLContextFlag {
    #[inline(always)]
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl ::core::ops::BitOr for SDL_GLContextFlag {
    type Output = Self;

    #[inline(always)]
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl ::core::ops::BitOrAssign for SDL_GLContextFlag {
    #[inline(always)]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl ::core::ops::BitXor for SDL_GLContextFlag {
    type Output = Self;

    #[inline(always)]
    fn bitxor(self, rhs: Self) -> Self::Output {
        Self(self.0 ^ rhs.0)
    }
}

impl ::core::ops::BitXorAssign for SDL_GLContextFlag {
    #[inline(always)]
    fn bitxor_assign(&mut self, rhs: Self) {
        self.0 ^= rhs.0;
    }
}

impl ::core::ops::Not for SDL_GLContextFlag {
    type Output = Self;

    #[inline(always)]
    fn not(self) -> Self::Output {
        Self(!self.0)
    }
}

impl SDL_GLContextFlag {
    pub const DEBUG_FLAG: Self = Self((0x0001 as Sint32));
    pub const FORWARD_COMPATIBLE_FLAG: Self = Self((0x0002 as Sint32));
    pub const ROBUST_ACCESS_FLAG: Self = Self((0x0004 as Sint32));
    pub const RESET_ISOLATION_FLAG: Self = Self((0x0008 as Sint32));
}

pub const SDL_GL_CONTEXT_DEBUG_FLAG: SDL_GLContextFlag = SDL_GLContextFlag::DEBUG_FLAG;
pub const SDL_GL_CONTEXT_FORWARD_COMPATIBLE_FLAG: SDL_GLContextFlag =
    SDL_GLContextFlag::FORWARD_COMPATIBLE_FLAG;
pub const SDL_GL_CONTEXT_ROBUST_ACCESS_FLAG: SDL_GLContextFlag =
    SDL_GLContextFlag::ROBUST_ACCESS_FLAG;
pub const SDL_GL_CONTEXT_RESET_ISOLATION_FLAG: SDL_GLContextFlag =
    SDL_GLContextFlag::RESET_ISOLATION_FLAG;

impl SDL_GLContextFlag {
    /// Initialize a `SDL_GLContextFlag` from a raw value.
    #[inline(always)]
    pub const fn new(value: Sint32) -> Self {
        Self(value)
    }
}

impl SDL_GLContextFlag {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> Sint32 {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_GLContextFlag {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::video::METADATA_SDL_GLContextFlag;
}

/// Possible values to be set for the [`SDL_GL_CONTEXT_RELEASE_BEHAVIOR`]
/// attribute.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`NONE`](SDL_GLContextReleaseFlag::NONE) | [`SDL_GL_CONTEXT_RELEASE_BEHAVIOR_NONE`] | |
/// | [`FLUSH`](SDL_GLContextReleaseFlag::FLUSH) | [`SDL_GL_CONTEXT_RELEASE_BEHAVIOR_FLUSH`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct SDL_GLContextReleaseFlag(pub Sint32);

impl ::core::cmp::PartialEq<Sint32> for SDL_GLContextReleaseFlag {
    #[inline(always)]
    fn eq(&self, other: &Sint32) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_GLContextReleaseFlag> for Sint32 {
    #[inline(always)]
    fn eq(&self, other: &SDL_GLContextReleaseFlag) -> bool {
        self == &other.0
    }
}

impl From<SDL_GLContextReleaseFlag> for Sint32 {
    #[inline(always)]
    fn from(value: SDL_GLContextReleaseFlag) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_GLContextReleaseFlag {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        let mut first = true;
        let all_bits = 0;
        write!(f, "SDL_GLContextReleaseFlag(")?;
        let all_bits = all_bits | Self::NONE.0;
        if (Self::NONE != 0 || self.0 == 0) && *self & Self::NONE == Self::NONE {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "NONE")?;
        }
        let all_bits = all_bits | Self::FLUSH.0;
        if (Self::FLUSH != 0 || self.0 == 0) && *self & Self::FLUSH == Self::FLUSH {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "FLUSH")?;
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

impl ::core::ops::BitAnd for SDL_GLContextReleaseFlag {
    type Output = Self;

    #[inline(always)]
    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl ::core::ops::BitAndAssign for SDL_GLContextReleaseFlag {
    #[inline(always)]
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl ::core::ops::BitOr for SDL_GLContextReleaseFlag {
    type Output = Self;

    #[inline(always)]
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl ::core::ops::BitOrAssign for SDL_GLContextReleaseFlag {
    #[inline(always)]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl ::core::ops::BitXor for SDL_GLContextReleaseFlag {
    type Output = Self;

    #[inline(always)]
    fn bitxor(self, rhs: Self) -> Self::Output {
        Self(self.0 ^ rhs.0)
    }
}

impl ::core::ops::BitXorAssign for SDL_GLContextReleaseFlag {
    #[inline(always)]
    fn bitxor_assign(&mut self, rhs: Self) {
        self.0 ^= rhs.0;
    }
}

impl ::core::ops::Not for SDL_GLContextReleaseFlag {
    type Output = Self;

    #[inline(always)]
    fn not(self) -> Self::Output {
        Self(!self.0)
    }
}

impl SDL_GLContextReleaseFlag {
    pub const NONE: Self = Self((0x0000 as Sint32));
    pub const FLUSH: Self = Self((0x0001 as Sint32));
}

pub const SDL_GL_CONTEXT_RELEASE_BEHAVIOR_NONE: SDL_GLContextReleaseFlag =
    SDL_GLContextReleaseFlag::NONE;
pub const SDL_GL_CONTEXT_RELEASE_BEHAVIOR_FLUSH: SDL_GLContextReleaseFlag =
    SDL_GLContextReleaseFlag::FLUSH;

impl SDL_GLContextReleaseFlag {
    /// Initialize a `SDL_GLContextReleaseFlag` from a raw value.
    #[inline(always)]
    pub const fn new(value: Sint32) -> Self {
        Self(value)
    }
}

impl SDL_GLContextReleaseFlag {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> Sint32 {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_GLContextReleaseFlag {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::video::METADATA_SDL_GLContextReleaseFlag;
}

/// Possible values to be set [`SDL_GL_CONTEXT_RESET_NOTIFICATION`] attribute.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`NO_NOTIFICATION`](SDL_GLContextResetNotification::NO_NOTIFICATION) | [`SDL_GL_CONTEXT_RESET_NO_NOTIFICATION`] | |
/// | [`LOSE_CONTEXT`](SDL_GLContextResetNotification::LOSE_CONTEXT) | [`SDL_GL_CONTEXT_RESET_LOSE_CONTEXT`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct SDL_GLContextResetNotification(pub Sint32);

impl ::core::cmp::PartialEq<Sint32> for SDL_GLContextResetNotification {
    #[inline(always)]
    fn eq(&self, other: &Sint32) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_GLContextResetNotification> for Sint32 {
    #[inline(always)]
    fn eq(&self, other: &SDL_GLContextResetNotification) -> bool {
        self == &other.0
    }
}

impl From<SDL_GLContextResetNotification> for Sint32 {
    #[inline(always)]
    fn from(value: SDL_GLContextResetNotification) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_GLContextResetNotification {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        let mut first = true;
        let all_bits = 0;
        write!(f, "SDL_GLContextResetNotification(")?;
        let all_bits = all_bits | Self::NO_NOTIFICATION.0;
        if (Self::NO_NOTIFICATION != 0 || self.0 == 0)
            && *self & Self::NO_NOTIFICATION == Self::NO_NOTIFICATION
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "NO_NOTIFICATION")?;
        }
        let all_bits = all_bits | Self::LOSE_CONTEXT.0;
        if (Self::LOSE_CONTEXT != 0 || self.0 == 0)
            && *self & Self::LOSE_CONTEXT == Self::LOSE_CONTEXT
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "LOSE_CONTEXT")?;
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

impl ::core::ops::BitAnd for SDL_GLContextResetNotification {
    type Output = Self;

    #[inline(always)]
    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl ::core::ops::BitAndAssign for SDL_GLContextResetNotification {
    #[inline(always)]
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl ::core::ops::BitOr for SDL_GLContextResetNotification {
    type Output = Self;

    #[inline(always)]
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl ::core::ops::BitOrAssign for SDL_GLContextResetNotification {
    #[inline(always)]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl ::core::ops::BitXor for SDL_GLContextResetNotification {
    type Output = Self;

    #[inline(always)]
    fn bitxor(self, rhs: Self) -> Self::Output {
        Self(self.0 ^ rhs.0)
    }
}

impl ::core::ops::BitXorAssign for SDL_GLContextResetNotification {
    #[inline(always)]
    fn bitxor_assign(&mut self, rhs: Self) {
        self.0 ^= rhs.0;
    }
}

impl ::core::ops::Not for SDL_GLContextResetNotification {
    type Output = Self;

    #[inline(always)]
    fn not(self) -> Self::Output {
        Self(!self.0)
    }
}

impl SDL_GLContextResetNotification {
    pub const NO_NOTIFICATION: Self = Self((0x0000 as Sint32));
    pub const LOSE_CONTEXT: Self = Self((0x0001 as Sint32));
}

pub const SDL_GL_CONTEXT_RESET_NO_NOTIFICATION: SDL_GLContextResetNotification =
    SDL_GLContextResetNotification::NO_NOTIFICATION;
pub const SDL_GL_CONTEXT_RESET_LOSE_CONTEXT: SDL_GLContextResetNotification =
    SDL_GLContextResetNotification::LOSE_CONTEXT;

impl SDL_GLContextResetNotification {
    /// Initialize a `SDL_GLContextResetNotification` from a raw value.
    #[inline(always)]
    pub const fn new(value: Sint32) -> Self {
        Self(value)
    }
}

impl SDL_GLContextResetNotification {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> Sint32 {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_GLContextResetNotification {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::video::METADATA_SDL_GLContextResetNotification;
}

unsafe extern "C" {
    /// Get the number of video drivers compiled into SDL.
    ///
    /// ## Return value
    /// Returns the number of built in video drivers.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetVideoDriver`]
    pub fn SDL_GetNumVideoDrivers() -> ::core::ffi::c_int;
}

unsafe extern "C" {
    /// Get the name of a built in video driver.
    ///
    /// The video drivers are presented in the order in which they are normally
    /// checked during initialization.
    ///
    /// The names of drivers are all simple, low-ASCII identifiers, like "cocoa",
    /// "x11" or "windows". These never have Unicode characters, and are not meant
    /// to be proper names.
    ///
    /// ## Parameters
    /// - `index`: the index of a video driver.
    ///
    /// ## Return value
    /// Returns the name of the video driver with the given **index**, or NULL if
    ///   index is out of bounds.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetNumVideoDrivers`]
    pub fn SDL_GetVideoDriver(index: ::core::ffi::c_int) -> *const ::core::ffi::c_char;
}

unsafe extern "C" {
    /// Get the name of the currently initialized video driver.
    ///
    /// The names of drivers are all simple, low-ASCII identifiers, like "cocoa",
    /// "x11" or "windows". These never have Unicode characters, and are not meant
    /// to be proper names.
    ///
    /// ## Return value
    /// Returns the name of the current video driver or NULL if no driver has been
    ///   initialized.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetNumVideoDrivers`]
    /// - [`SDL_GetVideoDriver`]
    pub fn SDL_GetCurrentVideoDriver() -> *const ::core::ffi::c_char;
}

unsafe extern "C" {
    /// Get the current system theme.
    ///
    /// ## Return value
    /// Returns the current system theme, light, dark, or unknown.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    pub fn SDL_GetSystemTheme() -> SDL_SystemTheme;
}

unsafe extern "C" {
    /// Get a list of currently connected displays.
    ///
    /// ## Parameters
    /// - `count`: a pointer filled in with the number of displays returned, may
    ///   be NULL.
    ///
    /// ## Return value
    /// Returns a 0 terminated array of display instance IDs or NULL on failure;
    ///   call [`SDL_GetError()`] for more information. This should be freed
    ///   with [`SDL_free()`] when it is no longer needed.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    pub fn SDL_GetDisplays(count: *mut ::core::ffi::c_int) -> *mut SDL_DisplayID;
}

unsafe extern "C" {
    /// Return the primary display.
    ///
    /// ## Return value
    /// Returns the instance ID of the primary display on success or 0 on failure;
    ///   call [`SDL_GetError()`] for more information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetDisplays`]
    pub fn SDL_GetPrimaryDisplay() -> SDL_DisplayID;
}

unsafe extern "C" {
    /// Get the properties associated with a display.
    ///
    /// The following read-only properties are provided by SDL:
    ///
    /// - [`SDL_PROP_DISPLAY_HDR_ENABLED_BOOLEAN`]\: true if the display has HDR
    ///   headroom above the SDR white point. This is for informational and
    ///   diagnostic purposes only, as not all platforms provide this information
    ///   at the display level.
    ///
    /// On KMS/DRM:
    ///
    /// - [`SDL_PROP_DISPLAY_KMSDRM_PANEL_ORIENTATION_NUMBER`]\: the "panel
    ///   orientation" property for the display in degrees of clockwise rotation.
    ///   Note that this is provided only as a hint, and the application is
    ///   responsible for any coordinate transformations needed to conform to the
    ///   requested display orientation.
    ///
    /// On Wayland:
    ///
    /// - [`SDL_PROP_DISPLAY_WAYLAND_WL_OUTPUT_POINTER`]\: the wl_output associated
    ///   with the display
    ///
    /// On Windows:
    ///
    /// - [`SDL_PROP_DISPLAY_WINDOWS_HMONITOR_POINTER`]\: the monitor handle
    ///   (HMONITOR) associated with the display
    ///
    /// ## Parameters
    /// - `displayID`: the instance ID of the display to query.
    ///
    /// ## Return value
    /// Returns a valid property ID on success or 0 on failure; call
    ///   [`SDL_GetError()`] for more information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    pub fn SDL_GetDisplayProperties(displayID: SDL_DisplayID) -> SDL_PropertiesID;
}

pub const SDL_PROP_DISPLAY_HDR_ENABLED_BOOLEAN: *const ::core::ffi::c_char =
    c"SDL.display.HDR_enabled".as_ptr();

pub const SDL_PROP_DISPLAY_KMSDRM_PANEL_ORIENTATION_NUMBER: *const ::core::ffi::c_char =
    c"SDL.display.KMSDRM.panel_orientation".as_ptr();

pub const SDL_PROP_DISPLAY_WAYLAND_WL_OUTPUT_POINTER: *const ::core::ffi::c_char =
    c"SDL.display.wayland.wl_output".as_ptr();

pub const SDL_PROP_DISPLAY_WINDOWS_HMONITOR_POINTER: *const ::core::ffi::c_char =
    c"SDL.display.windows.hmonitor".as_ptr();

unsafe extern "C" {
    /// Get the name of a display in UTF-8 encoding.
    ///
    /// ## Parameters
    /// - `displayID`: the instance ID of the display to query.
    ///
    /// ## Return value
    /// Returns the name of a display or NULL on failure; call [`SDL_GetError()`] for
    ///   more information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetDisplays`]
    pub fn SDL_GetDisplayName(displayID: SDL_DisplayID) -> *const ::core::ffi::c_char;
}

unsafe extern "C" {
    /// Get the desktop area represented by a display.
    ///
    /// The primary display is often located at (0,0), but may be placed at a
    /// different location depending on monitor layout.
    ///
    /// ## Parameters
    /// - `displayID`: the instance ID of the display to query.
    /// - `rect`: the [`SDL_Rect`] structure filled in with the display bounds.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetDisplayUsableBounds`]
    /// - [`SDL_GetDisplays`]
    pub fn SDL_GetDisplayBounds(
        displayID: SDL_DisplayID,
        rect: *mut SDL_Rect,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Get the usable desktop area represented by a display, in screen
    /// coordinates.
    ///
    /// This is the same area as [`SDL_GetDisplayBounds()`] reports, but with portions
    /// reserved by the system removed. For example, on Apple's macOS, this
    /// subtracts the area occupied by the menu bar and dock.
    ///
    /// Setting a window to be fullscreen generally bypasses these unusable areas,
    /// so these are good guidelines for the maximum space available to a
    /// non-fullscreen window.
    ///
    /// ## Parameters
    /// - `displayID`: the instance ID of the display to query.
    /// - `rect`: the [`SDL_Rect`] structure filled in with the display bounds.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetDisplayBounds`]
    /// - [`SDL_GetDisplays`]
    pub fn SDL_GetDisplayUsableBounds(
        displayID: SDL_DisplayID,
        rect: *mut SDL_Rect,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Get the orientation of a display when it is unrotated.
    ///
    /// ## Parameters
    /// - `displayID`: the instance ID of the display to query.
    ///
    /// ## Return value
    /// Returns the [`SDL_DisplayOrientation`] enum value of the display, or
    ///   [`SDL_ORIENTATION_UNKNOWN`] if it isn't available.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetDisplays`]
    pub fn SDL_GetNaturalDisplayOrientation(displayID: SDL_DisplayID) -> SDL_DisplayOrientation;
}

unsafe extern "C" {
    /// Get the orientation of a display.
    ///
    /// ## Parameters
    /// - `displayID`: the instance ID of the display to query.
    ///
    /// ## Return value
    /// Returns the [`SDL_DisplayOrientation`] enum value of the display, or
    ///   [`SDL_ORIENTATION_UNKNOWN`] if it isn't available.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetDisplays`]
    pub fn SDL_GetCurrentDisplayOrientation(displayID: SDL_DisplayID) -> SDL_DisplayOrientation;
}

unsafe extern "C" {
    /// Get the content scale of a display.
    ///
    /// The content scale is the expected scale for content based on the DPI
    /// settings of the display. For example, a 4K display might have a 2.0 (200%)
    /// display scale, which means that the user expects UI elements to be twice as
    /// big on this display, to aid in readability.
    ///
    /// After window creation, [`SDL_GetWindowDisplayScale()`] should be used to query
    /// the content scale factor for individual windows instead of querying the
    /// display for a window and calling this function, as the per-window content
    /// scale factor may differ from the base value of the display it is on,
    /// particularly on high-DPI and/or multi-monitor desktop configurations.
    ///
    /// ## Parameters
    /// - `displayID`: the instance ID of the display to query.
    ///
    /// ## Return value
    /// Returns the content scale of the display, or 0.0f on failure; call
    ///   [`SDL_GetError()`] for more information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetWindowDisplayScale`]
    /// - [`SDL_GetDisplays`]
    pub fn SDL_GetDisplayContentScale(displayID: SDL_DisplayID) -> ::core::ffi::c_float;
}

unsafe extern "C" {
    /// Get a list of fullscreen display modes available on a display.
    ///
    /// The display modes are sorted in this priority:
    ///
    /// - w -> largest to smallest
    /// - h -> largest to smallest
    /// - bits per pixel -> more colors to fewer colors
    /// - packed pixel layout -> largest to smallest
    /// - refresh rate -> highest to lowest
    /// - pixel density -> lowest to highest
    ///
    /// ## Parameters
    /// - `displayID`: the instance ID of the display to query.
    /// - `count`: a pointer filled in with the number of display modes returned,
    ///   may be NULL.
    ///
    /// ## Return value
    /// Returns a NULL terminated array of display mode pointers or NULL on
    ///   failure; call [`SDL_GetError()`] for more information. This is a
    ///   single allocation that should be freed with [`SDL_free()`] when it is
    ///   no longer needed.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetDisplays`]
    pub fn SDL_GetFullscreenDisplayModes(
        displayID: SDL_DisplayID,
        count: *mut ::core::ffi::c_int,
    ) -> *mut *mut SDL_DisplayMode;
}

unsafe extern "C" {
    /// Get the closest match to the requested display mode.
    ///
    /// The available display modes are scanned and `closest` is filled in with the
    /// closest mode matching the requested mode and returned. The mode format and
    /// refresh rate default to the desktop mode if they are set to 0. The modes
    /// are scanned with size being first priority, format being second priority,
    /// and finally checking the refresh rate. If all the available modes are too
    /// small, then false is returned.
    ///
    /// ## Parameters
    /// - `displayID`: the instance ID of the display to query.
    /// - `w`: the width in pixels of the desired display mode.
    /// - `h`: the height in pixels of the desired display mode.
    /// - `refresh_rate`: the refresh rate of the desired display mode, or 0.0f
    ///   for the desktop refresh rate.
    /// - `include_high_density_modes`: boolean to include high density modes in
    ///   the search.
    /// - `closest`: a pointer filled in with the closest display mode equal to
    ///   or larger than the desired mode.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetDisplays`]
    /// - [`SDL_GetFullscreenDisplayModes`]
    pub fn SDL_GetClosestFullscreenDisplayMode(
        displayID: SDL_DisplayID,
        w: ::core::ffi::c_int,
        h: ::core::ffi::c_int,
        refresh_rate: ::core::ffi::c_float,
        include_high_density_modes: ::core::primitive::bool,
        closest: *mut SDL_DisplayMode,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Get information about the desktop's display mode.
    ///
    /// There's a difference between this function and [`SDL_GetCurrentDisplayMode()`]
    /// when SDL runs fullscreen and has changed the resolution. In that case this
    /// function will return the previous native display mode, and not the current
    /// display mode.
    ///
    /// ## Parameters
    /// - `displayID`: the instance ID of the display to query.
    ///
    /// ## Return value
    /// Returns a pointer to the desktop display mode or NULL on failure; call
    ///   [`SDL_GetError()`] for more information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetCurrentDisplayMode`]
    /// - [`SDL_GetDisplays`]
    pub fn SDL_GetDesktopDisplayMode(displayID: SDL_DisplayID) -> *const SDL_DisplayMode;
}

unsafe extern "C" {
    /// Get information about the current display mode.
    ///
    /// There's a difference between this function and [`SDL_GetDesktopDisplayMode()`]
    /// when SDL runs fullscreen and has changed the resolution. In that case this
    /// function will return the current display mode, and not the previous native
    /// display mode.
    ///
    /// ## Parameters
    /// - `displayID`: the instance ID of the display to query.
    ///
    /// ## Return value
    /// Returns a pointer to the desktop display mode or NULL on failure; call
    ///   [`SDL_GetError()`] for more information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetDesktopDisplayMode`]
    /// - [`SDL_GetDisplays`]
    pub fn SDL_GetCurrentDisplayMode(displayID: SDL_DisplayID) -> *const SDL_DisplayMode;
}

unsafe extern "C" {
    /// Get the display containing a point.
    ///
    /// ## Parameters
    /// - `point`: the point to query.
    ///
    /// ## Return value
    /// Returns the instance ID of the display containing the point or 0 on
    ///   failure; call [`SDL_GetError()`] for more information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetDisplayBounds`]
    /// - [`SDL_GetDisplays`]
    pub fn SDL_GetDisplayForPoint(point: *const SDL_Point) -> SDL_DisplayID;
}

unsafe extern "C" {
    /// Get the display primarily containing a rect.
    ///
    /// ## Parameters
    /// - `rect`: the rect to query.
    ///
    /// ## Return value
    /// Returns the instance ID of the display entirely containing the rect or
    ///   closest to the center of the rect on success or 0 on failure; call
    ///   [`SDL_GetError()`] for more information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetDisplayBounds`]
    /// - [`SDL_GetDisplays`]
    pub fn SDL_GetDisplayForRect(rect: *const SDL_Rect) -> SDL_DisplayID;
}

unsafe extern "C" {
    /// Get the display associated with a window.
    ///
    /// ## Parameters
    /// - `window`: the window to query.
    ///
    /// ## Return value
    /// Returns the instance ID of the display containing the center of the window
    ///   on success or 0 on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetDisplayBounds`]
    /// - [`SDL_GetDisplays`]
    pub fn SDL_GetDisplayForWindow(window: *mut SDL_Window) -> SDL_DisplayID;
}

unsafe extern "C" {
    /// Get the pixel density of a window.
    ///
    /// This is a ratio of pixel size to window size. For example, if the window is
    /// 1920x1080 and it has a high density back buffer of 3840x2160 pixels, it
    /// would have a pixel density of 2.0.
    ///
    /// ## Parameters
    /// - `window`: the window to query.
    ///
    /// ## Return value
    /// Returns the pixel density or 0.0f on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetWindowDisplayScale`]
    pub fn SDL_GetWindowPixelDensity(window: *mut SDL_Window) -> ::core::ffi::c_float;
}

unsafe extern "C" {
    /// Get the content display scale relative to a window's pixel size.
    ///
    /// This is a combination of the window pixel density and the display content
    /// scale, and is the expected scale for displaying content in this window. For
    /// example, if a 3840x2160 window had a display scale of 2.0, the user expects
    /// the content to take twice as many pixels and be the same physical size as
    /// if it were being displayed in a 1920x1080 window with a display scale of
    /// 1.0.
    ///
    /// Conceptually this value corresponds to the scale display setting, and is
    /// updated when that setting is changed, or the window moves to a display with
    /// a different scale setting.
    ///
    /// ## Parameters
    /// - `window`: the window to query.
    ///
    /// ## Return value
    /// Returns the display scale, or 0.0f on failure; call [`SDL_GetError()`] for
    ///   more information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    pub fn SDL_GetWindowDisplayScale(window: *mut SDL_Window) -> ::core::ffi::c_float;
}

unsafe extern "C" {
    /// Set the display mode to use when a window is visible and fullscreen.
    ///
    /// This only affects the display mode used when the window is fullscreen. To
    /// change the window size when the window is not fullscreen, use
    /// [`SDL_SetWindowSize()`].
    ///
    /// If the window is currently in the fullscreen state, this request is
    /// asynchronous on some windowing systems and the new mode dimensions may not
    /// be applied immediately upon the return of this function. If an immediate
    /// change is required, call [`SDL_SyncWindow()`] to block until the changes have
    /// taken effect.
    ///
    /// When the new mode takes effect, an [`SDL_EVENT_WINDOW_RESIZED`] and/or an
    /// [`SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED`] event will be emitted with the new mode
    /// dimensions.
    ///
    /// ## Parameters
    /// - `window`: the window to affect.
    /// - `mode`: a pointer to the display mode to use, which can be NULL for
    ///   borderless fullscreen desktop mode, or one of the fullscreen
    ///   modes returned by [`SDL_GetFullscreenDisplayModes()`] to set an
    ///   exclusive fullscreen mode.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetWindowFullscreenMode`]
    /// - [`SDL_SetWindowFullscreen`]
    /// - [`SDL_SyncWindow`]
    pub fn SDL_SetWindowFullscreenMode(
        window: *mut SDL_Window,
        mode: *const SDL_DisplayMode,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Query the display mode to use when a window is visible at fullscreen.
    ///
    /// ## Parameters
    /// - `window`: the window to query.
    ///
    /// ## Return value
    /// Returns a pointer to the exclusive fullscreen mode to use or NULL for
    ///   borderless fullscreen desktop mode.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_SetWindowFullscreenMode`]
    /// - [`SDL_SetWindowFullscreen`]
    pub fn SDL_GetWindowFullscreenMode(window: *mut SDL_Window) -> *const SDL_DisplayMode;
}

unsafe extern "C" {
    /// Get the raw ICC profile data for the screen the window is currently on.
    ///
    /// ## Parameters
    /// - `window`: the window to query.
    /// - `size`: the size of the ICC profile.
    ///
    /// ## Return value
    /// Returns the raw ICC profile data on success or NULL on failure; call
    ///   [`SDL_GetError()`] for more information. This should be freed with
    ///   [`SDL_free()`] when it is no longer needed.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    pub fn SDL_GetWindowICCProfile(
        window: *mut SDL_Window,
        size: *mut ::core::primitive::usize,
    ) -> *mut ::core::ffi::c_void;
}

