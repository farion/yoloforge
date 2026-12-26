/// A fully opaque 8-bit alpha value.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_ALPHA_TRANSPARENT`]
pub const SDL_ALPHA_OPAQUE: Uint8 = (255 as Uint8);

/// A fully opaque floating point alpha value.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_ALPHA_TRANSPARENT_FLOAT`]
pub const SDL_ALPHA_OPAQUE_FLOAT: ::core::ffi::c_float = 1.0_f32;

/// A fully transparent 8-bit alpha value.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_ALPHA_OPAQUE`]
pub const SDL_ALPHA_TRANSPARENT: Uint8 = (0 as Uint8);

/// A fully transparent floating point alpha value.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_ALPHA_OPAQUE_FLOAT`]
pub const SDL_ALPHA_TRANSPARENT_FLOAT: ::core::ffi::c_float = 0.0_f32;

/// Pixel type.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`UNKNOWN`](SDL_PixelType::UNKNOWN) | [`SDL_PIXELTYPE_UNKNOWN`] | |
/// | [`INDEX1`](SDL_PixelType::INDEX1) | [`SDL_PIXELTYPE_INDEX1`] | |
/// | [`INDEX4`](SDL_PixelType::INDEX4) | [`SDL_PIXELTYPE_INDEX4`] | |
/// | [`INDEX8`](SDL_PixelType::INDEX8) | [`SDL_PIXELTYPE_INDEX8`] | |
/// | [`PACKED8`](SDL_PixelType::PACKED8) | [`SDL_PIXELTYPE_PACKED8`] | |
/// | [`PACKED16`](SDL_PixelType::PACKED16) | [`SDL_PIXELTYPE_PACKED16`] | |
/// | [`PACKED32`](SDL_PixelType::PACKED32) | [`SDL_PIXELTYPE_PACKED32`] | |
/// | [`ARRAYU8`](SDL_PixelType::ARRAYU8) | [`SDL_PIXELTYPE_ARRAYU8`] | |
/// | [`ARRAYU16`](SDL_PixelType::ARRAYU16) | [`SDL_PIXELTYPE_ARRAYU16`] | |
/// | [`ARRAYU32`](SDL_PixelType::ARRAYU32) | [`SDL_PIXELTYPE_ARRAYU32`] | |
/// | [`ARRAYF16`](SDL_PixelType::ARRAYF16) | [`SDL_PIXELTYPE_ARRAYF16`] | |
/// | [`ARRAYF32`](SDL_PixelType::ARRAYF32) | [`SDL_PIXELTYPE_ARRAYF32`] | |
/// | [`INDEX2`](SDL_PixelType::INDEX2) | [`SDL_PIXELTYPE_INDEX2`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_PixelType(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_PixelType {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_PixelType> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_PixelType) -> bool {
        self == &other.0
    }
}

impl From<SDL_PixelType> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_PixelType) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_PixelType {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::UNKNOWN => "SDL_PIXELTYPE_UNKNOWN",
            Self::INDEX1 => "SDL_PIXELTYPE_INDEX1",
            Self::INDEX4 => "SDL_PIXELTYPE_INDEX4",
            Self::INDEX8 => "SDL_PIXELTYPE_INDEX8",
            Self::PACKED8 => "SDL_PIXELTYPE_PACKED8",
            Self::PACKED16 => "SDL_PIXELTYPE_PACKED16",
            Self::PACKED32 => "SDL_PIXELTYPE_PACKED32",
            Self::ARRAYU8 => "SDL_PIXELTYPE_ARRAYU8",
            Self::ARRAYU16 => "SDL_PIXELTYPE_ARRAYU16",
            Self::ARRAYU32 => "SDL_PIXELTYPE_ARRAYU32",
            Self::ARRAYF16 => "SDL_PIXELTYPE_ARRAYF16",
            Self::ARRAYF32 => "SDL_PIXELTYPE_ARRAYF32",
            Self::INDEX2 => "SDL_PIXELTYPE_INDEX2",

            _ => return write!(f, "SDL_PixelType({})", self.0),
        })
    }
}

impl SDL_PixelType {
    pub const UNKNOWN: Self = Self((0 as ::core::ffi::c_int));
    pub const INDEX1: Self = Self((1 as ::core::ffi::c_int));
    pub const INDEX4: Self = Self((2 as ::core::ffi::c_int));
    pub const INDEX8: Self = Self((3 as ::core::ffi::c_int));
    pub const PACKED8: Self = Self((4 as ::core::ffi::c_int));
    pub const PACKED16: Self = Self((5 as ::core::ffi::c_int));
    pub const PACKED32: Self = Self((6 as ::core::ffi::c_int));
    pub const ARRAYU8: Self = Self((7 as ::core::ffi::c_int));
    pub const ARRAYU16: Self = Self((8 as ::core::ffi::c_int));
    pub const ARRAYU32: Self = Self((9 as ::core::ffi::c_int));
    pub const ARRAYF16: Self = Self((10 as ::core::ffi::c_int));
    pub const ARRAYF32: Self = Self((11 as ::core::ffi::c_int));
    pub const INDEX2: Self = Self((12 as ::core::ffi::c_int));
}

pub const SDL_PIXELTYPE_UNKNOWN: SDL_PixelType = SDL_PixelType::UNKNOWN;
pub const SDL_PIXELTYPE_INDEX1: SDL_PixelType = SDL_PixelType::INDEX1;
pub const SDL_PIXELTYPE_INDEX4: SDL_PixelType = SDL_PixelType::INDEX4;
pub const SDL_PIXELTYPE_INDEX8: SDL_PixelType = SDL_PixelType::INDEX8;
pub const SDL_PIXELTYPE_PACKED8: SDL_PixelType = SDL_PixelType::PACKED8;
pub const SDL_PIXELTYPE_PACKED16: SDL_PixelType = SDL_PixelType::PACKED16;
pub const SDL_PIXELTYPE_PACKED32: SDL_PixelType = SDL_PixelType::PACKED32;
pub const SDL_PIXELTYPE_ARRAYU8: SDL_PixelType = SDL_PixelType::ARRAYU8;
pub const SDL_PIXELTYPE_ARRAYU16: SDL_PixelType = SDL_PixelType::ARRAYU16;
pub const SDL_PIXELTYPE_ARRAYU32: SDL_PixelType = SDL_PixelType::ARRAYU32;
pub const SDL_PIXELTYPE_ARRAYF16: SDL_PixelType = SDL_PixelType::ARRAYF16;
pub const SDL_PIXELTYPE_ARRAYF32: SDL_PixelType = SDL_PixelType::ARRAYF32;
pub const SDL_PIXELTYPE_INDEX2: SDL_PixelType = SDL_PixelType::INDEX2;

impl SDL_PixelType {
    /// Initialize a `SDL_PixelType` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_PixelType {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_PixelType {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::pixels::METADATA_SDL_PixelType;
}

/// Bitmap pixel order, high bit -> low bit.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`NONE`](SDL_BitmapOrder::NONE) | [`SDL_BITMAPORDER_NONE`] | |
/// | [`_4321`](SDL_BitmapOrder::_4321) | [`SDL_BITMAPORDER_4321`] | |
/// | [`_1234`](SDL_BitmapOrder::_1234) | [`SDL_BITMAPORDER_1234`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_BitmapOrder(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_BitmapOrder {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_BitmapOrder> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_BitmapOrder) -> bool {
        self == &other.0
    }
}

impl From<SDL_BitmapOrder> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_BitmapOrder) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_BitmapOrder {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::NONE => "SDL_BITMAPORDER_NONE",
            Self::_4321 => "SDL_BITMAPORDER_4321",
            Self::_1234 => "SDL_BITMAPORDER_1234",

            _ => return write!(f, "SDL_BitmapOrder({})", self.0),
        })
    }
}

impl SDL_BitmapOrder {
    pub const NONE: Self = Self((0 as ::core::ffi::c_int));
    pub const _4321: Self = Self((1 as ::core::ffi::c_int));
    pub const _1234: Self = Self((2 as ::core::ffi::c_int));
}

pub const SDL_BITMAPORDER_NONE: SDL_BitmapOrder = SDL_BitmapOrder::NONE;
pub const SDL_BITMAPORDER_4321: SDL_BitmapOrder = SDL_BitmapOrder::_4321;
pub const SDL_BITMAPORDER_1234: SDL_BitmapOrder = SDL_BitmapOrder::_1234;

impl SDL_BitmapOrder {
    /// Initialize a `SDL_BitmapOrder` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_BitmapOrder {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_BitmapOrder {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::pixels::METADATA_SDL_BitmapOrder;
}

/// Packed component order, high bit -> low bit.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`NONE`](SDL_PackedOrder::NONE) | [`SDL_PACKEDORDER_NONE`] | |
/// | [`XRGB`](SDL_PackedOrder::XRGB) | [`SDL_PACKEDORDER_XRGB`] | |
/// | [`RGBX`](SDL_PackedOrder::RGBX) | [`SDL_PACKEDORDER_RGBX`] | |
/// | [`ARGB`](SDL_PackedOrder::ARGB) | [`SDL_PACKEDORDER_ARGB`] | |
/// | [`RGBA`](SDL_PackedOrder::RGBA) | [`SDL_PACKEDORDER_RGBA`] | |
/// | [`XBGR`](SDL_PackedOrder::XBGR) | [`SDL_PACKEDORDER_XBGR`] | |
/// | [`BGRX`](SDL_PackedOrder::BGRX) | [`SDL_PACKEDORDER_BGRX`] | |
/// | [`ABGR`](SDL_PackedOrder::ABGR) | [`SDL_PACKEDORDER_ABGR`] | |
/// | [`BGRA`](SDL_PackedOrder::BGRA) | [`SDL_PACKEDORDER_BGRA`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_PackedOrder(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_PackedOrder {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_PackedOrder> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_PackedOrder) -> bool {
        self == &other.0
    }
}

impl From<SDL_PackedOrder> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_PackedOrder) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_PackedOrder {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::NONE => "SDL_PACKEDORDER_NONE",
            Self::XRGB => "SDL_PACKEDORDER_XRGB",
            Self::RGBX => "SDL_PACKEDORDER_RGBX",
            Self::ARGB => "SDL_PACKEDORDER_ARGB",
            Self::RGBA => "SDL_PACKEDORDER_RGBA",
            Self::XBGR => "SDL_PACKEDORDER_XBGR",
            Self::BGRX => "SDL_PACKEDORDER_BGRX",
            Self::ABGR => "SDL_PACKEDORDER_ABGR",
            Self::BGRA => "SDL_PACKEDORDER_BGRA",

            _ => return write!(f, "SDL_PackedOrder({})", self.0),
        })
    }
}

impl SDL_PackedOrder {
    pub const NONE: Self = Self((0 as ::core::ffi::c_int));
    pub const XRGB: Self = Self((1 as ::core::ffi::c_int));
    pub const RGBX: Self = Self((2 as ::core::ffi::c_int));
    pub const ARGB: Self = Self((3 as ::core::ffi::c_int));
    pub const RGBA: Self = Self((4 as ::core::ffi::c_int));
    pub const XBGR: Self = Self((5 as ::core::ffi::c_int));
    pub const BGRX: Self = Self((6 as ::core::ffi::c_int));
    pub const ABGR: Self = Self((7 as ::core::ffi::c_int));
    pub const BGRA: Self = Self((8 as ::core::ffi::c_int));
}

pub const SDL_PACKEDORDER_NONE: SDL_PackedOrder = SDL_PackedOrder::NONE;
pub const SDL_PACKEDORDER_XRGB: SDL_PackedOrder = SDL_PackedOrder::XRGB;
pub const SDL_PACKEDORDER_RGBX: SDL_PackedOrder = SDL_PackedOrder::RGBX;
pub const SDL_PACKEDORDER_ARGB: SDL_PackedOrder = SDL_PackedOrder::ARGB;
pub const SDL_PACKEDORDER_RGBA: SDL_PackedOrder = SDL_PackedOrder::RGBA;
pub const SDL_PACKEDORDER_XBGR: SDL_PackedOrder = SDL_PackedOrder::XBGR;
pub const SDL_PACKEDORDER_BGRX: SDL_PackedOrder = SDL_PackedOrder::BGRX;
pub const SDL_PACKEDORDER_ABGR: SDL_PackedOrder = SDL_PackedOrder::ABGR;
pub const SDL_PACKEDORDER_BGRA: SDL_PackedOrder = SDL_PackedOrder::BGRA;

impl SDL_PackedOrder {
    /// Initialize a `SDL_PackedOrder` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_PackedOrder {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_PackedOrder {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::pixels::METADATA_SDL_PackedOrder;
}

/// Array component order, low byte -> high byte.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`NONE`](SDL_ArrayOrder::NONE) | [`SDL_ARRAYORDER_NONE`] | |
/// | [`RGB`](SDL_ArrayOrder::RGB) | [`SDL_ARRAYORDER_RGB`] | |
/// | [`RGBA`](SDL_ArrayOrder::RGBA) | [`SDL_ARRAYORDER_RGBA`] | |
/// | [`ARGB`](SDL_ArrayOrder::ARGB) | [`SDL_ARRAYORDER_ARGB`] | |
/// | [`BGR`](SDL_ArrayOrder::BGR) | [`SDL_ARRAYORDER_BGR`] | |
/// | [`BGRA`](SDL_ArrayOrder::BGRA) | [`SDL_ARRAYORDER_BGRA`] | |
/// | [`ABGR`](SDL_ArrayOrder::ABGR) | [`SDL_ARRAYORDER_ABGR`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_ArrayOrder(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_ArrayOrder {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_ArrayOrder> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_ArrayOrder) -> bool {
        self == &other.0
    }
}

impl From<SDL_ArrayOrder> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_ArrayOrder) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_ArrayOrder {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::NONE => "SDL_ARRAYORDER_NONE",
            Self::RGB => "SDL_ARRAYORDER_RGB",
            Self::RGBA => "SDL_ARRAYORDER_RGBA",
            Self::ARGB => "SDL_ARRAYORDER_ARGB",
            Self::BGR => "SDL_ARRAYORDER_BGR",
            Self::BGRA => "SDL_ARRAYORDER_BGRA",
            Self::ABGR => "SDL_ARRAYORDER_ABGR",

            _ => return write!(f, "SDL_ArrayOrder({})", self.0),
        })
    }
}

impl SDL_ArrayOrder {
    pub const NONE: Self = Self((0 as ::core::ffi::c_int));
    pub const RGB: Self = Self((1 as ::core::ffi::c_int));
    pub const RGBA: Self = Self((2 as ::core::ffi::c_int));
    pub const ARGB: Self = Self((3 as ::core::ffi::c_int));
    pub const BGR: Self = Self((4 as ::core::ffi::c_int));
    pub const BGRA: Self = Self((5 as ::core::ffi::c_int));
    pub const ABGR: Self = Self((6 as ::core::ffi::c_int));
}

pub const SDL_ARRAYORDER_NONE: SDL_ArrayOrder = SDL_ArrayOrder::NONE;
pub const SDL_ARRAYORDER_RGB: SDL_ArrayOrder = SDL_ArrayOrder::RGB;
pub const SDL_ARRAYORDER_RGBA: SDL_ArrayOrder = SDL_ArrayOrder::RGBA;
pub const SDL_ARRAYORDER_ARGB: SDL_ArrayOrder = SDL_ArrayOrder::ARGB;
pub const SDL_ARRAYORDER_BGR: SDL_ArrayOrder = SDL_ArrayOrder::BGR;
pub const SDL_ARRAYORDER_BGRA: SDL_ArrayOrder = SDL_ArrayOrder::BGRA;
pub const SDL_ARRAYORDER_ABGR: SDL_ArrayOrder = SDL_ArrayOrder::ABGR;

impl SDL_ArrayOrder {
    /// Initialize a `SDL_ArrayOrder` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_ArrayOrder {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_ArrayOrder {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::pixels::METADATA_SDL_ArrayOrder;
}

/// Packed component layout.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`NONE`](SDL_PackedLayout::NONE) | [`SDL_PACKEDLAYOUT_NONE`] | |
/// | [`_332`](SDL_PackedLayout::_332) | [`SDL_PACKEDLAYOUT_332`] | |
/// | [`_4444`](SDL_PackedLayout::_4444) | [`SDL_PACKEDLAYOUT_4444`] | |
/// | [`_1555`](SDL_PackedLayout::_1555) | [`SDL_PACKEDLAYOUT_1555`] | |
/// | [`_5551`](SDL_PackedLayout::_5551) | [`SDL_PACKEDLAYOUT_5551`] | |
/// | [`_565`](SDL_PackedLayout::_565) | [`SDL_PACKEDLAYOUT_565`] | |
/// | [`_8888`](SDL_PackedLayout::_8888) | [`SDL_PACKEDLAYOUT_8888`] | |
/// | [`_2101010`](SDL_PackedLayout::_2101010) | [`SDL_PACKEDLAYOUT_2101010`] | |
/// | [`_1010102`](SDL_PackedLayout::_1010102) | [`SDL_PACKEDLAYOUT_1010102`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_PackedLayout(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_PackedLayout {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_PackedLayout> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_PackedLayout) -> bool {
        self == &other.0
    }
}

impl From<SDL_PackedLayout> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_PackedLayout) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_PackedLayout {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::NONE => "SDL_PACKEDLAYOUT_NONE",
            Self::_332 => "SDL_PACKEDLAYOUT_332",
            Self::_4444 => "SDL_PACKEDLAYOUT_4444",
            Self::_1555 => "SDL_PACKEDLAYOUT_1555",
            Self::_5551 => "SDL_PACKEDLAYOUT_5551",
            Self::_565 => "SDL_PACKEDLAYOUT_565",
            Self::_8888 => "SDL_PACKEDLAYOUT_8888",
            Self::_2101010 => "SDL_PACKEDLAYOUT_2101010",
            Self::_1010102 => "SDL_PACKEDLAYOUT_1010102",

            _ => return write!(f, "SDL_PackedLayout({})", self.0),
        })
    }
}

impl SDL_PackedLayout {
    pub const NONE: Self = Self((0 as ::core::ffi::c_int));
    pub const _332: Self = Self((1 as ::core::ffi::c_int));
    pub const _4444: Self = Self((2 as ::core::ffi::c_int));
    pub const _1555: Self = Self((3 as ::core::ffi::c_int));
    pub const _5551: Self = Self((4 as ::core::ffi::c_int));
    pub const _565: Self = Self((5 as ::core::ffi::c_int));
    pub const _8888: Self = Self((6 as ::core::ffi::c_int));
    pub const _2101010: Self = Self((7 as ::core::ffi::c_int));
    pub const _1010102: Self = Self((8 as ::core::ffi::c_int));
}

pub const SDL_PACKEDLAYOUT_NONE: SDL_PackedLayout = SDL_PackedLayout::NONE;
pub const SDL_PACKEDLAYOUT_332: SDL_PackedLayout = SDL_PackedLayout::_332;
pub const SDL_PACKEDLAYOUT_4444: SDL_PackedLayout = SDL_PackedLayout::_4444;
pub const SDL_PACKEDLAYOUT_1555: SDL_PackedLayout = SDL_PackedLayout::_1555;
pub const SDL_PACKEDLAYOUT_5551: SDL_PackedLayout = SDL_PackedLayout::_5551;
pub const SDL_PACKEDLAYOUT_565: SDL_PackedLayout = SDL_PackedLayout::_565;
pub const SDL_PACKEDLAYOUT_8888: SDL_PackedLayout = SDL_PackedLayout::_8888;
pub const SDL_PACKEDLAYOUT_2101010: SDL_PackedLayout = SDL_PackedLayout::_2101010;
pub const SDL_PACKEDLAYOUT_1010102: SDL_PackedLayout = SDL_PackedLayout::_1010102;

impl SDL_PackedLayout {
    /// Initialize a `SDL_PackedLayout` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_PackedLayout {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_PackedLayout {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::pixels::METADATA_SDL_PackedLayout;
}

/// A macro for defining custom FourCC pixel formats.
///
/// For example, defining [`SDL_PIXELFORMAT_YV12`] looks like this:
///
/// ```c
/// SDL_DEFINE_PIXELFOURCC('Y', 'V', '1', '2')
/// ```
///
/// ## Parameters
/// - `A`: the first character of the FourCC code.
/// - `B`: the second character of the FourCC code.
/// - `C`: the third character of the FourCC code.
/// - `D`: the fourth character of the FourCC code.
///
/// ## Return value
/// Returns a format value in the style of [`SDL_PixelFormat`].
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_DEFINE_PIXELFOURCC(A: Uint8, B: Uint8, C: Uint8, D: Uint8) -> Uint32 {
    SDL_FOURCC(A, B, C, D)
}

/// Pixel format.
///
/// SDL's pixel formats have the following naming convention:
///
/// - Names with a list of components and a single bit count, such as RGB24 and
///   ABGR32, define a platform-independent encoding into bytes in the order
///   specified. For example, in RGB24 data, each pixel is encoded in 3 bytes
///   (red, green, blue) in that order, and in ABGR32 data, each pixel is
///   encoded in 4 bytes (alpha, blue, green, red) in that order. Use these
///   names if the property of a format that is important to you is the order
///   of the bytes in memory or on disk.
/// - Names with a bit count per component, such as ARGB8888 and XRGB1555, are
///   "packed" into an appropriately-sized integer in the platform's native
///   endianness. For example, ARGB8888 is a sequence of 32-bit integers; in
///   each integer, the most significant bits are alpha, and the least
///   significant bits are blue. On a little-endian CPU such as x86, the least
///   significant bits of each integer are arranged first in memory, but on a
///   big-endian CPU such as s390x, the most significant bits are arranged
///   first. Use these names if the property of a format that is important to
///   you is the meaning of each bit position within a native-endianness
///   integer.
/// - In indexed formats such as INDEX4LSB, each pixel is represented by
///   encoding an index into the palette into the indicated number of bits,
///   with multiple pixels packed into each byte if appropriate. In LSB
///   formats, the first (leftmost) pixel is stored in the least-significant
///   bits of the byte; in MSB formats, it's stored in the most-significant
///   bits. INDEX8 does not need LSB/MSB variants, because each pixel exactly
///   fills one byte.
///
/// The 32-bit byte-array encodings such as RGBA32 are aliases for the
/// appropriate 8888 encoding for the current platform. For example, RGBA32 is
/// an alias for ABGR8888 on little-endian CPUs like x86, or an alias for
/// RGBA8888 on big-endian CPUs.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`UNKNOWN`](SDL_PixelFormat::UNKNOWN) | [`SDL_PIXELFORMAT_UNKNOWN`] | |
/// | [`INDEX1LSB`](SDL_PixelFormat::INDEX1LSB) | [`SDL_PIXELFORMAT_INDEX1LSB`] | |
/// | [`INDEX1MSB`](SDL_PixelFormat::INDEX1MSB) | [`SDL_PIXELFORMAT_INDEX1MSB`] | |
/// | [`INDEX2LSB`](SDL_PixelFormat::INDEX2LSB) | [`SDL_PIXELFORMAT_INDEX2LSB`] | |
/// | [`INDEX2MSB`](SDL_PixelFormat::INDEX2MSB) | [`SDL_PIXELFORMAT_INDEX2MSB`] | |
/// | [`INDEX4LSB`](SDL_PixelFormat::INDEX4LSB) | [`SDL_PIXELFORMAT_INDEX4LSB`] | |
/// | [`INDEX4MSB`](SDL_PixelFormat::INDEX4MSB) | [`SDL_PIXELFORMAT_INDEX4MSB`] | |
/// | [`INDEX8`](SDL_PixelFormat::INDEX8) | [`SDL_PIXELFORMAT_INDEX8`] | |
/// | [`RGB332`](SDL_PixelFormat::RGB332) | [`SDL_PIXELFORMAT_RGB332`] | |
/// | [`XRGB4444`](SDL_PixelFormat::XRGB4444) | [`SDL_PIXELFORMAT_XRGB4444`] | |
/// | [`XBGR4444`](SDL_PixelFormat::XBGR4444) | [`SDL_PIXELFORMAT_XBGR4444`] | |
/// | [`XRGB1555`](SDL_PixelFormat::XRGB1555) | [`SDL_PIXELFORMAT_XRGB1555`] | |
/// | [`XBGR1555`](SDL_PixelFormat::XBGR1555) | [`SDL_PIXELFORMAT_XBGR1555`] | |
/// | [`ARGB4444`](SDL_PixelFormat::ARGB4444) | [`SDL_PIXELFORMAT_ARGB4444`] | |
/// | [`RGBA4444`](SDL_PixelFormat::RGBA4444) | [`SDL_PIXELFORMAT_RGBA4444`] | |
/// | [`ABGR4444`](SDL_PixelFormat::ABGR4444) | [`SDL_PIXELFORMAT_ABGR4444`] | |
/// | [`BGRA4444`](SDL_PixelFormat::BGRA4444) | [`SDL_PIXELFORMAT_BGRA4444`] | |
/// | [`ARGB1555`](SDL_PixelFormat::ARGB1555) | [`SDL_PIXELFORMAT_ARGB1555`] | |
/// | [`RGBA5551`](SDL_PixelFormat::RGBA5551) | [`SDL_PIXELFORMAT_RGBA5551`] | |
/// | [`ABGR1555`](SDL_PixelFormat::ABGR1555) | [`SDL_PIXELFORMAT_ABGR1555`] | |
/// | [`BGRA5551`](SDL_PixelFormat::BGRA5551) | [`SDL_PIXELFORMAT_BGRA5551`] | |
/// | [`RGB565`](SDL_PixelFormat::RGB565) | [`SDL_PIXELFORMAT_RGB565`] | |
/// | [`BGR565`](SDL_PixelFormat::BGR565) | [`SDL_PIXELFORMAT_BGR565`] | |
/// | [`RGB24`](SDL_PixelFormat::RGB24) | [`SDL_PIXELFORMAT_RGB24`] | |
/// | [`BGR24`](SDL_PixelFormat::BGR24) | [`SDL_PIXELFORMAT_BGR24`] | |
/// | [`XRGB8888`](SDL_PixelFormat::XRGB8888) | [`SDL_PIXELFORMAT_XRGB8888`] | |
/// | [`RGBX8888`](SDL_PixelFormat::RGBX8888) | [`SDL_PIXELFORMAT_RGBX8888`] | |
/// | [`XBGR8888`](SDL_PixelFormat::XBGR8888) | [`SDL_PIXELFORMAT_XBGR8888`] | |
/// | [`BGRX8888`](SDL_PixelFormat::BGRX8888) | [`SDL_PIXELFORMAT_BGRX8888`] | |
/// | [`ARGB8888`](SDL_PixelFormat::ARGB8888) | [`SDL_PIXELFORMAT_ARGB8888`] | |
/// | [`RGBA8888`](SDL_PixelFormat::RGBA8888) | [`SDL_PIXELFORMAT_RGBA8888`] | |
/// | [`ABGR8888`](SDL_PixelFormat::ABGR8888) | [`SDL_PIXELFORMAT_ABGR8888`] | |
/// | [`BGRA8888`](SDL_PixelFormat::BGRA8888) | [`SDL_PIXELFORMAT_BGRA8888`] | |
/// | [`XRGB2101010`](SDL_PixelFormat::XRGB2101010) | [`SDL_PIXELFORMAT_XRGB2101010`] | |
/// | [`XBGR2101010`](SDL_PixelFormat::XBGR2101010) | [`SDL_PIXELFORMAT_XBGR2101010`] | |
/// | [`ARGB2101010`](SDL_PixelFormat::ARGB2101010) | [`SDL_PIXELFORMAT_ARGB2101010`] | |
/// | [`ABGR2101010`](SDL_PixelFormat::ABGR2101010) | [`SDL_PIXELFORMAT_ABGR2101010`] | |
/// | [`RGB48`](SDL_PixelFormat::RGB48) | [`SDL_PIXELFORMAT_RGB48`] | |
/// | [`BGR48`](SDL_PixelFormat::BGR48) | [`SDL_PIXELFORMAT_BGR48`] | |
/// | [`RGBA64`](SDL_PixelFormat::RGBA64) | [`SDL_PIXELFORMAT_RGBA64`] | |
/// | [`ARGB64`](SDL_PixelFormat::ARGB64) | [`SDL_PIXELFORMAT_ARGB64`] | |
/// | [`BGRA64`](SDL_PixelFormat::BGRA64) | [`SDL_PIXELFORMAT_BGRA64`] | |
/// | [`ABGR64`](SDL_PixelFormat::ABGR64) | [`SDL_PIXELFORMAT_ABGR64`] | |
/// | [`RGB48_FLOAT`](SDL_PixelFormat::RGB48_FLOAT) | [`SDL_PIXELFORMAT_RGB48_FLOAT`] | |
/// | [`BGR48_FLOAT`](SDL_PixelFormat::BGR48_FLOAT) | [`SDL_PIXELFORMAT_BGR48_FLOAT`] | |
/// | [`RGBA64_FLOAT`](SDL_PixelFormat::RGBA64_FLOAT) | [`SDL_PIXELFORMAT_RGBA64_FLOAT`] | |
/// | [`ARGB64_FLOAT`](SDL_PixelFormat::ARGB64_FLOAT) | [`SDL_PIXELFORMAT_ARGB64_FLOAT`] | |
/// | [`BGRA64_FLOAT`](SDL_PixelFormat::BGRA64_FLOAT) | [`SDL_PIXELFORMAT_BGRA64_FLOAT`] | |
/// | [`ABGR64_FLOAT`](SDL_PixelFormat::ABGR64_FLOAT) | [`SDL_PIXELFORMAT_ABGR64_FLOAT`] | |
/// | [`RGB96_FLOAT`](SDL_PixelFormat::RGB96_FLOAT) | [`SDL_PIXELFORMAT_RGB96_FLOAT`] | |
/// | [`BGR96_FLOAT`](SDL_PixelFormat::BGR96_FLOAT) | [`SDL_PIXELFORMAT_BGR96_FLOAT`] | |
/// | [`RGBA128_FLOAT`](SDL_PixelFormat::RGBA128_FLOAT) | [`SDL_PIXELFORMAT_RGBA128_FLOAT`] | |
/// | [`ARGB128_FLOAT`](SDL_PixelFormat::ARGB128_FLOAT) | [`SDL_PIXELFORMAT_ARGB128_FLOAT`] | |
/// | [`BGRA128_FLOAT`](SDL_PixelFormat::BGRA128_FLOAT) | [`SDL_PIXELFORMAT_BGRA128_FLOAT`] | |
/// | [`ABGR128_FLOAT`](SDL_PixelFormat::ABGR128_FLOAT) | [`SDL_PIXELFORMAT_ABGR128_FLOAT`] | |
/// | [`YV12`](SDL_PixelFormat::YV12) | [`SDL_PIXELFORMAT_YV12`] | Planar mode: Y + V + U  (3 planes) |
/// | [`IYUV`](SDL_PixelFormat::IYUV) | [`SDL_PIXELFORMAT_IYUV`] | Planar mode: Y + U + V  (3 planes) |
/// | [`YUY2`](SDL_PixelFormat::YUY2) | [`SDL_PIXELFORMAT_YUY2`] | Packed mode: Y0+U0+Y1+V0 (1 plane) |
/// | [`UYVY`](SDL_PixelFormat::UYVY) | [`SDL_PIXELFORMAT_UYVY`] | Packed mode: U0+Y0+V0+Y1 (1 plane) |
/// | [`YVYU`](SDL_PixelFormat::YVYU) | [`SDL_PIXELFORMAT_YVYU`] | Packed mode: Y0+V0+Y1+U0 (1 plane) |
/// | [`NV12`](SDL_PixelFormat::NV12) | [`SDL_PIXELFORMAT_NV12`] | Planar mode: Y + U/V interleaved  (2 planes) |
/// | [`NV21`](SDL_PixelFormat::NV21) | [`SDL_PIXELFORMAT_NV21`] | Planar mode: Y + V/U interleaved  (2 planes) |
/// | [`P010`](SDL_PixelFormat::P010) | [`SDL_PIXELFORMAT_P010`] | Planar mode: Y + U/V interleaved  (2 planes) |
/// | [`EXTERNAL_OES`](SDL_PixelFormat::EXTERNAL_OES) | [`SDL_PIXELFORMAT_EXTERNAL_OES`] | Android video texture format |
/// | [`MJPG`](SDL_PixelFormat::MJPG) | [`SDL_PIXELFORMAT_MJPG`] | Motion JPEG |
/// | [`RGBA32`](SDL_PixelFormat::RGBA32) | [`SDL_PIXELFORMAT_RGBA32`] | (target dependent) |
/// | [`ARGB32`](SDL_PixelFormat::ARGB32) | [`SDL_PIXELFORMAT_ARGB32`] | (target dependent) |
/// | [`BGRA32`](SDL_PixelFormat::BGRA32) | [`SDL_PIXELFORMAT_BGRA32`] | (target dependent) |
/// | [`ABGR32`](SDL_PixelFormat::ABGR32) | [`SDL_PIXELFORMAT_ABGR32`] | (target dependent) |
/// | [`RGBX32`](SDL_PixelFormat::RGBX32) | [`SDL_PIXELFORMAT_RGBX32`] | (target dependent) |
/// | [`XRGB32`](SDL_PixelFormat::XRGB32) | [`SDL_PIXELFORMAT_XRGB32`] | (target dependent) |
/// | [`BGRX32`](SDL_PixelFormat::BGRX32) | [`SDL_PIXELFORMAT_BGRX32`] | (target dependent) |
/// | [`XBGR32`](SDL_PixelFormat::XBGR32) | [`SDL_PIXELFORMAT_XBGR32`] | (target dependent) |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_PixelFormat(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_PixelFormat {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_PixelFormat> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_PixelFormat) -> bool {
        self == &other.0
    }
}

impl From<SDL_PixelFormat> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_PixelFormat) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_PixelFormat {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::UNKNOWN => "SDL_PIXELFORMAT_UNKNOWN",
            Self::INDEX1LSB => "SDL_PIXELFORMAT_INDEX1LSB",
            Self::INDEX1MSB => "SDL_PIXELFORMAT_INDEX1MSB",
            Self::INDEX2LSB => "SDL_PIXELFORMAT_INDEX2LSB",
            Self::INDEX2MSB => "SDL_PIXELFORMAT_INDEX2MSB",
            Self::INDEX4LSB => "SDL_PIXELFORMAT_INDEX4LSB",
            Self::INDEX4MSB => "SDL_PIXELFORMAT_INDEX4MSB",
            Self::INDEX8 => "SDL_PIXELFORMAT_INDEX8",
            Self::RGB332 => "SDL_PIXELFORMAT_RGB332",
            Self::XRGB4444 => "SDL_PIXELFORMAT_XRGB4444",
            Self::XBGR4444 => "SDL_PIXELFORMAT_XBGR4444",
            Self::XRGB1555 => "SDL_PIXELFORMAT_XRGB1555",
            Self::XBGR1555 => "SDL_PIXELFORMAT_XBGR1555",
            Self::ARGB4444 => "SDL_PIXELFORMAT_ARGB4444",
            Self::RGBA4444 => "SDL_PIXELFORMAT_RGBA4444",
            Self::ABGR4444 => "SDL_PIXELFORMAT_ABGR4444",
            Self::BGRA4444 => "SDL_PIXELFORMAT_BGRA4444",
            Self::ARGB1555 => "SDL_PIXELFORMAT_ARGB1555",
            Self::RGBA5551 => "SDL_PIXELFORMAT_RGBA5551",
            Self::ABGR1555 => "SDL_PIXELFORMAT_ABGR1555",
            Self::BGRA5551 => "SDL_PIXELFORMAT_BGRA5551",
            Self::RGB565 => "SDL_PIXELFORMAT_RGB565",
            Self::BGR565 => "SDL_PIXELFORMAT_BGR565",
            Self::RGB24 => "SDL_PIXELFORMAT_RGB24",
            Self::BGR24 => "SDL_PIXELFORMAT_BGR24",
            Self::XRGB8888 => "SDL_PIXELFORMAT_XRGB8888",
            Self::RGBX8888 => "SDL_PIXELFORMAT_RGBX8888",
            Self::XBGR8888 => "SDL_PIXELFORMAT_XBGR8888",
            Self::BGRX8888 => "SDL_PIXELFORMAT_BGRX8888",
            Self::ARGB8888 => "SDL_PIXELFORMAT_ARGB8888",
            Self::RGBA8888 => "SDL_PIXELFORMAT_RGBA8888",
            Self::ABGR8888 => "SDL_PIXELFORMAT_ABGR8888",
            Self::BGRA8888 => "SDL_PIXELFORMAT_BGRA8888",
            Self::XRGB2101010 => "SDL_PIXELFORMAT_XRGB2101010",
            Self::XBGR2101010 => "SDL_PIXELFORMAT_XBGR2101010",
            Self::ARGB2101010 => "SDL_PIXELFORMAT_ARGB2101010",
            Self::ABGR2101010 => "SDL_PIXELFORMAT_ABGR2101010",
            Self::RGB48 => "SDL_PIXELFORMAT_RGB48",
            Self::BGR48 => "SDL_PIXELFORMAT_BGR48",
            Self::RGBA64 => "SDL_PIXELFORMAT_RGBA64",
            Self::ARGB64 => "SDL_PIXELFORMAT_ARGB64",
            Self::BGRA64 => "SDL_PIXELFORMAT_BGRA64",
            Self::ABGR64 => "SDL_PIXELFORMAT_ABGR64",
            Self::RGB48_FLOAT => "SDL_PIXELFORMAT_RGB48_FLOAT",
            Self::BGR48_FLOAT => "SDL_PIXELFORMAT_BGR48_FLOAT",
            Self::RGBA64_FLOAT => "SDL_PIXELFORMAT_RGBA64_FLOAT",
            Self::ARGB64_FLOAT => "SDL_PIXELFORMAT_ARGB64_FLOAT",
            Self::BGRA64_FLOAT => "SDL_PIXELFORMAT_BGRA64_FLOAT",
            Self::ABGR64_FLOAT => "SDL_PIXELFORMAT_ABGR64_FLOAT",
            Self::RGB96_FLOAT => "SDL_PIXELFORMAT_RGB96_FLOAT",
            Self::BGR96_FLOAT => "SDL_PIXELFORMAT_BGR96_FLOAT",
            Self::RGBA128_FLOAT => "SDL_PIXELFORMAT_RGBA128_FLOAT",
            Self::ARGB128_FLOAT => "SDL_PIXELFORMAT_ARGB128_FLOAT",
            Self::BGRA128_FLOAT => "SDL_PIXELFORMAT_BGRA128_FLOAT",
            Self::ABGR128_FLOAT => "SDL_PIXELFORMAT_ABGR128_FLOAT",
            Self::YV12 => "SDL_PIXELFORMAT_YV12",
            Self::IYUV => "SDL_PIXELFORMAT_IYUV",
            Self::YUY2 => "SDL_PIXELFORMAT_YUY2",
            Self::UYVY => "SDL_PIXELFORMAT_UYVY",
            Self::YVYU => "SDL_PIXELFORMAT_YVYU",
            Self::NV12 => "SDL_PIXELFORMAT_NV12",
            Self::NV21 => "SDL_PIXELFORMAT_NV21",
            Self::P010 => "SDL_PIXELFORMAT_P010",
            Self::EXTERNAL_OES => "SDL_PIXELFORMAT_EXTERNAL_OES",
            Self::MJPG => "SDL_PIXELFORMAT_MJPG",
            Self::RGBA32 => "SDL_PIXELFORMAT_RGBA32",
            Self::ARGB32 => "SDL_PIXELFORMAT_ARGB32",
            Self::BGRA32 => "SDL_PIXELFORMAT_BGRA32",
            Self::ABGR32 => "SDL_PIXELFORMAT_ABGR32",
            Self::RGBX32 => "SDL_PIXELFORMAT_RGBX32",
            Self::XRGB32 => "SDL_PIXELFORMAT_XRGB32",
            Self::BGRX32 => "SDL_PIXELFORMAT_BGRX32",
            Self::XBGR32 => "SDL_PIXELFORMAT_XBGR32",
            Self::RGBA32 => "SDL_PIXELFORMAT_RGBA32",
            Self::ARGB32 => "SDL_PIXELFORMAT_ARGB32",
            Self::BGRA32 => "SDL_PIXELFORMAT_BGRA32",
            Self::ABGR32 => "SDL_PIXELFORMAT_ABGR32",
            Self::RGBX32 => "SDL_PIXELFORMAT_RGBX32",
            Self::XRGB32 => "SDL_PIXELFORMAT_XRGB32",
            Self::BGRX32 => "SDL_PIXELFORMAT_BGRX32",
            Self::XBGR32 => "SDL_PIXELFORMAT_XBGR32",

            _ => return write!(f, "SDL_PixelFormat({})", self.0),
        })
    }
}

impl SDL_PixelFormat {
    pub const UNKNOWN: Self = Self((0 as ::core::ffi::c_int));
    pub const INDEX1LSB: Self = Self((0x11100100 as ::core::ffi::c_int));
    pub const INDEX1MSB: Self = Self((0x11200100 as ::core::ffi::c_int));
    pub const INDEX2LSB: Self = Self((0x1c100200 as ::core::ffi::c_int));
    pub const INDEX2MSB: Self = Self((0x1c200200 as ::core::ffi::c_int));
    pub const INDEX4LSB: Self = Self((0x12100400 as ::core::ffi::c_int));
    pub const INDEX4MSB: Self = Self((0x12200400 as ::core::ffi::c_int));
    pub const INDEX8: Self = Self((0x13000801 as ::core::ffi::c_int));
    pub const RGB332: Self = Self((0x14110801 as ::core::ffi::c_int));
    pub const XRGB4444: Self = Self((0x15120c02 as ::core::ffi::c_int));
    pub const XBGR4444: Self = Self((0x15520c02 as ::core::ffi::c_int));
    pub const XRGB1555: Self = Self((0x15130f02 as ::core::ffi::c_int));
    pub const XBGR1555: Self = Self((0x15530f02 as ::core::ffi::c_int));
    pub const ARGB4444: Self = Self((0x15321002 as ::core::ffi::c_int));
    pub const RGBA4444: Self = Self((0x15421002 as ::core::ffi::c_int));
    pub const ABGR4444: Self = Self((0x15721002 as ::core::ffi::c_int));
    pub const BGRA4444: Self = Self((0x15821002 as ::core::ffi::c_int));
    pub const ARGB1555: Self = Self((0x15331002 as ::core::ffi::c_int));
    pub const RGBA5551: Self = Self((0x15441002 as ::core::ffi::c_int));
    pub const ABGR1555: Self = Self((0x15731002 as ::core::ffi::c_int));
    pub const BGRA5551: Self = Self((0x15841002 as ::core::ffi::c_int));
    pub const RGB565: Self = Self((0x15151002 as ::core::ffi::c_int));
    pub const BGR565: Self = Self((0x15551002 as ::core::ffi::c_int));
    pub const RGB24: Self = Self((0x17101803 as ::core::ffi::c_int));
    pub const BGR24: Self = Self((0x17401803 as ::core::ffi::c_int));
    pub const XRGB8888: Self = Self((0x16161804 as ::core::ffi::c_int));
    pub const RGBX8888: Self = Self((0x16261804 as ::core::ffi::c_int));
    pub const XBGR8888: Self = Self((0x16561804 as ::core::ffi::c_int));
    pub const BGRX8888: Self = Self((0x16661804 as ::core::ffi::c_int));
    pub const ARGB8888: Self = Self((0x16362004 as ::core::ffi::c_int));
    pub const RGBA8888: Self = Self((0x16462004 as ::core::ffi::c_int));
    pub const ABGR8888: Self = Self((0x16762004 as ::core::ffi::c_int));
    pub const BGRA8888: Self = Self((0x16862004 as ::core::ffi::c_int));
    pub const XRGB2101010: Self = Self((0x16172004 as ::core::ffi::c_int));
    pub const XBGR2101010: Self = Self((0x16572004 as ::core::ffi::c_int));
    pub const ARGB2101010: Self = Self((0x16372004 as ::core::ffi::c_int));
    pub const ABGR2101010: Self = Self((0x16772004 as ::core::ffi::c_int));
    pub const RGB48: Self = Self((0x18103006 as ::core::ffi::c_int));
    pub const BGR48: Self = Self((0x18403006 as ::core::ffi::c_int));
    pub const RGBA64: Self = Self((0x18204008 as ::core::ffi::c_int));
    pub const ARGB64: Self = Self((0x18304008 as ::core::ffi::c_int));
    pub const BGRA64: Self = Self((0x18504008 as ::core::ffi::c_int));
    pub const ABGR64: Self = Self((0x18604008 as ::core::ffi::c_int));
    pub const RGB48_FLOAT: Self = Self((0x1a103006 as ::core::ffi::c_int));
    pub const BGR48_FLOAT: Self = Self((0x1a403006 as ::core::ffi::c_int));
    pub const RGBA64_FLOAT: Self = Self((0x1a204008 as ::core::ffi::c_int));
    pub const ARGB64_FLOAT: Self = Self((0x1a304008 as ::core::ffi::c_int));
    pub const BGRA64_FLOAT: Self = Self((0x1a504008 as ::core::ffi::c_int));
    pub const ABGR64_FLOAT: Self = Self((0x1a604008 as ::core::ffi::c_int));
    pub const RGB96_FLOAT: Self = Self((0x1b10600c as ::core::ffi::c_int));
    pub const BGR96_FLOAT: Self = Self((0x1b40600c as ::core::ffi::c_int));
    pub const RGBA128_FLOAT: Self = Self((0x1b208010 as ::core::ffi::c_int));
    pub const ARGB128_FLOAT: Self = Self((0x1b308010 as ::core::ffi::c_int));
    pub const BGRA128_FLOAT: Self = Self((0x1b508010 as ::core::ffi::c_int));
    pub const ABGR128_FLOAT: Self = Self((0x1b608010 as ::core::ffi::c_int));
    /// Planar mode: Y + V + U  (3 planes)
    pub const YV12: Self = Self((0x32315659 as ::core::ffi::c_int));
    /// Planar mode: Y + U + V  (3 planes)
    pub const IYUV: Self = Self((0x56555949 as ::core::ffi::c_int));
    /// Packed mode: Y0+U0+Y1+V0 (1 plane)
    pub const YUY2: Self = Self((0x32595559 as ::core::ffi::c_int));
    /// Packed mode: U0+Y0+V0+Y1 (1 plane)
    pub const UYVY: Self = Self((0x59565955 as ::core::ffi::c_int));
    /// Packed mode: Y0+V0+Y1+U0 (1 plane)
    pub const YVYU: Self = Self((0x55595659 as ::core::ffi::c_int));
    /// Planar mode: Y + U/V interleaved  (2 planes)
    pub const NV12: Self = Self((0x3231564e as ::core::ffi::c_int));
    /// Planar mode: Y + V/U interleaved  (2 planes)
    pub const NV21: Self = Self((0x3132564e as ::core::ffi::c_int));
    /// Planar mode: Y + U/V interleaved  (2 planes)
    pub const P010: Self = Self((0x30313050 as ::core::ffi::c_int));
    /// Android video texture format
    pub const EXTERNAL_OES: Self = Self((0x2053454f as ::core::ffi::c_int));
    /// Motion JPEG
    pub const MJPG: Self = Self((0x47504a4d as ::core::ffi::c_int));
    #[cfg(target_endian = "big")]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const RGBA32: Self = SDL_PIXELFORMAT_RGBA8888;
    #[cfg(target_endian = "big")]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const ARGB32: Self = SDL_PIXELFORMAT_ARGB8888;
    #[cfg(target_endian = "big")]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const BGRA32: Self = SDL_PIXELFORMAT_BGRA8888;
    #[cfg(target_endian = "big")]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const ABGR32: Self = SDL_PIXELFORMAT_ABGR8888;
    #[cfg(target_endian = "big")]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const RGBX32: Self = SDL_PIXELFORMAT_RGBX8888;
    #[cfg(target_endian = "big")]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const XRGB32: Self = SDL_PIXELFORMAT_XRGB8888;
    #[cfg(target_endian = "big")]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const BGRX32: Self = SDL_PIXELFORMAT_BGRX8888;
    #[cfg(target_endian = "big")]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const XBGR32: Self = SDL_PIXELFORMAT_XBGR8888;
    #[cfg(not(target_endian = "big"))]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const RGBA32: Self = SDL_PIXELFORMAT_ABGR8888;
    #[cfg(not(target_endian = "big"))]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const ARGB32: Self = SDL_PIXELFORMAT_BGRA8888;
    #[cfg(not(target_endian = "big"))]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const BGRA32: Self = SDL_PIXELFORMAT_ARGB8888;
    #[cfg(not(target_endian = "big"))]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const ABGR32: Self = SDL_PIXELFORMAT_RGBA8888;
    #[cfg(not(target_endian = "big"))]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const RGBX32: Self = SDL_PIXELFORMAT_XBGR8888;
    #[cfg(not(target_endian = "big"))]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const XRGB32: Self = SDL_PIXELFORMAT_BGRX8888;
    #[cfg(not(target_endian = "big"))]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const BGRX32: Self = SDL_PIXELFORMAT_XRGB8888;
    #[cfg(not(target_endian = "big"))]
    #[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
    pub const XBGR32: Self = SDL_PIXELFORMAT_RGBX8888;
}

pub const SDL_PIXELFORMAT_UNKNOWN: SDL_PixelFormat = SDL_PixelFormat::UNKNOWN;
pub const SDL_PIXELFORMAT_INDEX1LSB: SDL_PixelFormat = SDL_PixelFormat::INDEX1LSB;
pub const SDL_PIXELFORMAT_INDEX1MSB: SDL_PixelFormat = SDL_PixelFormat::INDEX1MSB;
pub const SDL_PIXELFORMAT_INDEX2LSB: SDL_PixelFormat = SDL_PixelFormat::INDEX2LSB;
pub const SDL_PIXELFORMAT_INDEX2MSB: SDL_PixelFormat = SDL_PixelFormat::INDEX2MSB;
pub const SDL_PIXELFORMAT_INDEX4LSB: SDL_PixelFormat = SDL_PixelFormat::INDEX4LSB;
pub const SDL_PIXELFORMAT_INDEX4MSB: SDL_PixelFormat = SDL_PixelFormat::INDEX4MSB;
pub const SDL_PIXELFORMAT_INDEX8: SDL_PixelFormat = SDL_PixelFormat::INDEX8;
pub const SDL_PIXELFORMAT_RGB332: SDL_PixelFormat = SDL_PixelFormat::RGB332;
pub const SDL_PIXELFORMAT_XRGB4444: SDL_PixelFormat = SDL_PixelFormat::XRGB4444;
pub const SDL_PIXELFORMAT_XBGR4444: SDL_PixelFormat = SDL_PixelFormat::XBGR4444;
pub const SDL_PIXELFORMAT_XRGB1555: SDL_PixelFormat = SDL_PixelFormat::XRGB1555;
pub const SDL_PIXELFORMAT_XBGR1555: SDL_PixelFormat = SDL_PixelFormat::XBGR1555;
pub const SDL_PIXELFORMAT_ARGB4444: SDL_PixelFormat = SDL_PixelFormat::ARGB4444;
pub const SDL_PIXELFORMAT_RGBA4444: SDL_PixelFormat = SDL_PixelFormat::RGBA4444;
pub const SDL_PIXELFORMAT_ABGR4444: SDL_PixelFormat = SDL_PixelFormat::ABGR4444;
pub const SDL_PIXELFORMAT_BGRA4444: SDL_PixelFormat = SDL_PixelFormat::BGRA4444;
pub const SDL_PIXELFORMAT_ARGB1555: SDL_PixelFormat = SDL_PixelFormat::ARGB1555;
pub const SDL_PIXELFORMAT_RGBA5551: SDL_PixelFormat = SDL_PixelFormat::RGBA5551;
pub const SDL_PIXELFORMAT_ABGR1555: SDL_PixelFormat = SDL_PixelFormat::ABGR1555;
pub const SDL_PIXELFORMAT_BGRA5551: SDL_PixelFormat = SDL_PixelFormat::BGRA5551;
pub const SDL_PIXELFORMAT_RGB565: SDL_PixelFormat = SDL_PixelFormat::RGB565;
pub const SDL_PIXELFORMAT_BGR565: SDL_PixelFormat = SDL_PixelFormat::BGR565;
pub const SDL_PIXELFORMAT_RGB24: SDL_PixelFormat = SDL_PixelFormat::RGB24;
pub const SDL_PIXELFORMAT_BGR24: SDL_PixelFormat = SDL_PixelFormat::BGR24;
pub const SDL_PIXELFORMAT_XRGB8888: SDL_PixelFormat = SDL_PixelFormat::XRGB8888;
pub const SDL_PIXELFORMAT_RGBX8888: SDL_PixelFormat = SDL_PixelFormat::RGBX8888;
pub const SDL_PIXELFORMAT_XBGR8888: SDL_PixelFormat = SDL_PixelFormat::XBGR8888;
pub const SDL_PIXELFORMAT_BGRX8888: SDL_PixelFormat = SDL_PixelFormat::BGRX8888;
pub const SDL_PIXELFORMAT_ARGB8888: SDL_PixelFormat = SDL_PixelFormat::ARGB8888;
pub const SDL_PIXELFORMAT_RGBA8888: SDL_PixelFormat = SDL_PixelFormat::RGBA8888;
pub const SDL_PIXELFORMAT_ABGR8888: SDL_PixelFormat = SDL_PixelFormat::ABGR8888;
pub const SDL_PIXELFORMAT_BGRA8888: SDL_PixelFormat = SDL_PixelFormat::BGRA8888;
pub const SDL_PIXELFORMAT_XRGB2101010: SDL_PixelFormat = SDL_PixelFormat::XRGB2101010;
pub const SDL_PIXELFORMAT_XBGR2101010: SDL_PixelFormat = SDL_PixelFormat::XBGR2101010;
pub const SDL_PIXELFORMAT_ARGB2101010: SDL_PixelFormat = SDL_PixelFormat::ARGB2101010;
pub const SDL_PIXELFORMAT_ABGR2101010: SDL_PixelFormat = SDL_PixelFormat::ABGR2101010;
pub const SDL_PIXELFORMAT_RGB48: SDL_PixelFormat = SDL_PixelFormat::RGB48;
pub const SDL_PIXELFORMAT_BGR48: SDL_PixelFormat = SDL_PixelFormat::BGR48;
pub const SDL_PIXELFORMAT_RGBA64: SDL_PixelFormat = SDL_PixelFormat::RGBA64;
pub const SDL_PIXELFORMAT_ARGB64: SDL_PixelFormat = SDL_PixelFormat::ARGB64;
pub const SDL_PIXELFORMAT_BGRA64: SDL_PixelFormat = SDL_PixelFormat::BGRA64;
pub const SDL_PIXELFORMAT_ABGR64: SDL_PixelFormat = SDL_PixelFormat::ABGR64;
pub const SDL_PIXELFORMAT_RGB48_FLOAT: SDL_PixelFormat = SDL_PixelFormat::RGB48_FLOAT;
pub const SDL_PIXELFORMAT_BGR48_FLOAT: SDL_PixelFormat = SDL_PixelFormat::BGR48_FLOAT;
pub const SDL_PIXELFORMAT_RGBA64_FLOAT: SDL_PixelFormat = SDL_PixelFormat::RGBA64_FLOAT;
pub const SDL_PIXELFORMAT_ARGB64_FLOAT: SDL_PixelFormat = SDL_PixelFormat::ARGB64_FLOAT;
pub const SDL_PIXELFORMAT_BGRA64_FLOAT: SDL_PixelFormat = SDL_PixelFormat::BGRA64_FLOAT;
pub const SDL_PIXELFORMAT_ABGR64_FLOAT: SDL_PixelFormat = SDL_PixelFormat::ABGR64_FLOAT;
pub const SDL_PIXELFORMAT_RGB96_FLOAT: SDL_PixelFormat = SDL_PixelFormat::RGB96_FLOAT;
pub const SDL_PIXELFORMAT_BGR96_FLOAT: SDL_PixelFormat = SDL_PixelFormat::BGR96_FLOAT;
pub const SDL_PIXELFORMAT_RGBA128_FLOAT: SDL_PixelFormat = SDL_PixelFormat::RGBA128_FLOAT;
pub const SDL_PIXELFORMAT_ARGB128_FLOAT: SDL_PixelFormat = SDL_PixelFormat::ARGB128_FLOAT;
pub const SDL_PIXELFORMAT_BGRA128_FLOAT: SDL_PixelFormat = SDL_PixelFormat::BGRA128_FLOAT;
pub const SDL_PIXELFORMAT_ABGR128_FLOAT: SDL_PixelFormat = SDL_PixelFormat::ABGR128_FLOAT;
/// Planar mode: Y + V + U  (3 planes)
pub const SDL_PIXELFORMAT_YV12: SDL_PixelFormat = SDL_PixelFormat::YV12;
/// Planar mode: Y + U + V  (3 planes)
pub const SDL_PIXELFORMAT_IYUV: SDL_PixelFormat = SDL_PixelFormat::IYUV;
/// Packed mode: Y0+U0+Y1+V0 (1 plane)
pub const SDL_PIXELFORMAT_YUY2: SDL_PixelFormat = SDL_PixelFormat::YUY2;
/// Packed mode: U0+Y0+V0+Y1 (1 plane)
pub const SDL_PIXELFORMAT_UYVY: SDL_PixelFormat = SDL_PixelFormat::UYVY;
/// Packed mode: Y0+V0+Y1+U0 (1 plane)
pub const SDL_PIXELFORMAT_YVYU: SDL_PixelFormat = SDL_PixelFormat::YVYU;
/// Planar mode: Y + U/V interleaved  (2 planes)
pub const SDL_PIXELFORMAT_NV12: SDL_PixelFormat = SDL_PixelFormat::NV12;
/// Planar mode: Y + V/U interleaved  (2 planes)
pub const SDL_PIXELFORMAT_NV21: SDL_PixelFormat = SDL_PixelFormat::NV21;
/// Planar mode: Y + U/V interleaved  (2 planes)
pub const SDL_PIXELFORMAT_P010: SDL_PixelFormat = SDL_PixelFormat::P010;
/// Android video texture format
pub const SDL_PIXELFORMAT_EXTERNAL_OES: SDL_PixelFormat = SDL_PixelFormat::EXTERNAL_OES;
/// Motion JPEG
pub const SDL_PIXELFORMAT_MJPG: SDL_PixelFormat = SDL_PixelFormat::MJPG;
#[cfg(target_endian = "big")]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_RGBA32: SDL_PixelFormat = SDL_PixelFormat::RGBA32;
#[cfg(target_endian = "big")]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_ARGB32: SDL_PixelFormat = SDL_PixelFormat::ARGB32;
#[cfg(target_endian = "big")]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_BGRA32: SDL_PixelFormat = SDL_PixelFormat::BGRA32;
#[cfg(target_endian = "big")]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_ABGR32: SDL_PixelFormat = SDL_PixelFormat::ABGR32;
#[cfg(target_endian = "big")]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_RGBX32: SDL_PixelFormat = SDL_PixelFormat::RGBX32;
#[cfg(target_endian = "big")]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_XRGB32: SDL_PixelFormat = SDL_PixelFormat::XRGB32;
#[cfg(target_endian = "big")]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_BGRX32: SDL_PixelFormat = SDL_PixelFormat::BGRX32;
#[cfg(target_endian = "big")]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_XBGR32: SDL_PixelFormat = SDL_PixelFormat::XBGR32;
#[cfg(not(target_endian = "big"))]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_RGBA32: SDL_PixelFormat = SDL_PixelFormat::RGBA32;
#[cfg(not(target_endian = "big"))]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_ARGB32: SDL_PixelFormat = SDL_PixelFormat::ARGB32;
#[cfg(not(target_endian = "big"))]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_BGRA32: SDL_PixelFormat = SDL_PixelFormat::BGRA32;
#[cfg(not(target_endian = "big"))]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_ABGR32: SDL_PixelFormat = SDL_PixelFormat::ABGR32;
#[cfg(not(target_endian = "big"))]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_RGBX32: SDL_PixelFormat = SDL_PixelFormat::RGBX32;
#[cfg(not(target_endian = "big"))]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_XRGB32: SDL_PixelFormat = SDL_PixelFormat::XRGB32;
#[cfg(not(target_endian = "big"))]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_BGRX32: SDL_PixelFormat = SDL_PixelFormat::BGRX32;
#[cfg(not(target_endian = "big"))]
#[cfg_attr(all(feature = "nightly", doc), doc(cfg(all())))]
pub const SDL_PIXELFORMAT_XBGR32: SDL_PixelFormat = SDL_PixelFormat::XBGR32;

impl SDL_PixelFormat {
    /// Initialize a `SDL_PixelFormat` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_PixelFormat {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_PixelFormat {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::pixels::METADATA_SDL_PixelFormat;
}

/// A macro for defining custom non-FourCC pixel formats.
///
/// For example, defining [`SDL_PIXELFORMAT_RGBA8888`] looks like this:
///
/// ```c
/// SDL_DEFINE_PIXELFORMAT(SDL_PIXELTYPE_PACKED32, SDL_PACKEDORDER_RGBA, SDL_PACKEDLAYOUT_8888, 32, 4)
/// ```
///
/// ## Parameters
/// - `type`: the type of the new format, probably a [`SDL_PixelType`] value.
/// - `order`: the order of the new format, probably a [`SDL_BitmapOrder`],
///   [`SDL_PackedOrder`], or [`SDL_ArrayOrder`] value.
/// - `layout`: the layout of the new format, probably an [`SDL_PackedLayout`]
///   value or zero.
/// - `bits`: the number of bits per pixel of the new format.
/// - `bytes`: the number of bytes per pixel of the new format.
///
/// ## Return value
/// Returns a format value in the style of [`SDL_PixelFormat`].
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_DEFINE_PIXELFORMAT(
    r#type: SDL_PixelType,
    order: ::core::ffi::c_int,
    layout: SDL_PackedLayout,
    bits: ::core::primitive::u8,
    bytes: ::core::primitive::u8,
) -> SDL_PixelFormat {
    SDL_PixelFormat(
        ((((((268435456_i32 | (r#type.0 << 24)) | (order << 20)) | (layout.0 << 16))
            | ((bits as ::core::ffi::c_int) << 8))
            | ((bytes as ::core::ffi::c_int) << 0)) as ::core::ffi::c_int),
    )
}

/// A macro to retrieve the flags of an [`SDL_PixelFormat`].
///
/// This macro is generally not needed directly by an app, which should use
/// specific tests, like [`SDL_ISPIXELFORMAT_FOURCC`], instead.
///
/// ## Parameters
/// - `format`: an [`SDL_PixelFormat`] to check.
///
/// ## Return value
/// Returns the flags of `format`.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_PIXELFLAG(format: SDL_PixelFormat) -> ::core::ffi::c_int {
    ((format.0 >> 28) & 15_i32)
}

/// A macro to retrieve the type of an [`SDL_PixelFormat`].
///
/// This is usually a value from the [`SDL_PixelType`] enumeration.
///
/// ## Parameters
/// - `format`: an [`SDL_PixelFormat`] to check.
///
/// ## Return value
/// Returns the type of `format`.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_PIXELTYPE(format: SDL_PixelFormat) -> SDL_PixelType {
    SDL_PixelType(((format.0 >> 24) & 15_i32))
}

/// A macro to retrieve the order of an [`SDL_PixelFormat`].
///
/// This is usually a value from the [`SDL_BitmapOrder`], [`SDL_PackedOrder`], or
/// [`SDL_ArrayOrder`] enumerations, depending on the format type.
///
/// ## Parameters
/// - `format`: an [`SDL_PixelFormat`] to check.
///
/// ## Return value
/// Returns the order of `format`.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_PIXELORDER(format: SDL_PixelFormat) -> ::core::ffi::c_int {
    ((format.0 >> 20) & 15_i32)
}

/// A macro to retrieve the layout of an [`SDL_PixelFormat`].
///
/// This is usually a value from the [`SDL_PackedLayout`] enumeration, or zero if a
/// layout doesn't make sense for the format type.
///
/// ## Parameters
/// - `format`: an [`SDL_PixelFormat`] to check.
///
/// ## Return value
/// Returns the layout of `format`.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_PIXELLAYOUT(format: SDL_PixelFormat) -> SDL_PackedLayout {
    SDL_PackedLayout(((format.0 >> 16) & 15_i32))
}

/// A macro to determine if an [`SDL_PixelFormat`] is a "FourCC" format.
///
/// This covers custom and other unusual formats.
///
/// Note that this macro double-evaluates its parameter, so do not use
/// expressions with side-effects here.
///
/// ## Parameters
/// - `format`: an [`SDL_PixelFormat`] to check.
///
/// ## Return value
/// Returns true if the format has alpha, false otherwise.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_ISPIXELFORMAT_FOURCC(format: SDL_PixelFormat) -> ::core::primitive::bool {
    ((format.0 != 0) && (SDL_PIXELFLAG(format) != 1_i32))
}

/// A macro to determine an SDL_PixelFormat's bits per pixel.
///
/// Note that this macro double-evaluates its parameter, so do not use
/// expressions with side-effects here.
///
/// FourCC formats will report zero here, as it rarely makes sense to measure
/// them per-pixel.
///
/// ## Parameters
/// - `format`: an [`SDL_PixelFormat`] to check.
///
/// ## Return value
/// Returns the bits-per-pixel of `format`.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_BYTESPERPIXEL`]
#[inline(always)]
pub const fn SDL_BITSPERPIXEL(format: SDL_PixelFormat) -> ::core::primitive::u8 {
    (if SDL_ISPIXELFORMAT_FOURCC(format) {
        0_i32
    } else {
        ((format.0 >> 8) & 255_i32)
    } as ::core::primitive::u8)
}

