/// A macro to determine if an [`SDL_PixelFormat`] is an indexed format.
///
/// Note that this macro double-evaluates its parameter, so do not use
/// expressions with side-effects here.
///
/// ## Parameters
/// - `format`: an [`SDL_PixelFormat`] to check.
///
/// ## Return value
/// Returns true if the format is indexed, false otherwise.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_ISPIXELFORMAT_INDEXED(format: SDL_PixelFormat) -> ::core::primitive::bool {
    (!(SDL_ISPIXELFORMAT_FOURCC(format))
        && ((((SDL_PIXELTYPE(format).0 == SDL_PIXELTYPE_INDEX1.0)
            || (SDL_PIXELTYPE(format).0 == SDL_PIXELTYPE_INDEX2.0))
            || (SDL_PIXELTYPE(format).0 == SDL_PIXELTYPE_INDEX4.0))
            || (SDL_PIXELTYPE(format).0 == SDL_PIXELTYPE_INDEX8.0)))
}

/// A macro to determine if an [`SDL_PixelFormat`] is a packed format.
///
/// Note that this macro double-evaluates its parameter, so do not use
/// expressions with side-effects here.
///
/// ## Parameters
/// - `format`: an [`SDL_PixelFormat`] to check.
///
/// ## Return value
/// Returns true if the format is packed, false otherwise.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_ISPIXELFORMAT_PACKED(format: SDL_PixelFormat) -> ::core::primitive::bool {
    (!(SDL_ISPIXELFORMAT_FOURCC(format))
        && (((SDL_PIXELTYPE(format).0 == SDL_PIXELTYPE_PACKED8.0)
            || (SDL_PIXELTYPE(format).0 == SDL_PIXELTYPE_PACKED16.0))
            || (SDL_PIXELTYPE(format).0 == SDL_PIXELTYPE_PACKED32.0)))
}

/// A macro to determine if an [`SDL_PixelFormat`] is an array format.
///
/// Note that this macro double-evaluates its parameter, so do not use
/// expressions with side-effects here.
///
/// ## Parameters
/// - `format`: an [`SDL_PixelFormat`] to check.
///
/// ## Return value
/// Returns true if the format is an array, false otherwise.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_ISPIXELFORMAT_ARRAY(format: SDL_PixelFormat) -> ::core::primitive::bool {
    (!(SDL_ISPIXELFORMAT_FOURCC(format))
        && (((((SDL_PIXELTYPE(format).0 == SDL_PIXELTYPE_ARRAYU8.0)
            || (SDL_PIXELTYPE(format).0 == SDL_PIXELTYPE_ARRAYU16.0))
            || (SDL_PIXELTYPE(format).0 == SDL_PIXELTYPE_ARRAYU32.0))
            || (SDL_PIXELTYPE(format).0 == SDL_PIXELTYPE_ARRAYF16.0))
            || (SDL_PIXELTYPE(format).0 == SDL_PIXELTYPE_ARRAYF32.0)))
}

/// A macro to determine if an [`SDL_PixelFormat`] is a floating point format.
///
/// Note that this macro double-evaluates its parameter, so do not use
/// expressions with side-effects here.
///
/// ## Parameters
/// - `format`: an [`SDL_PixelFormat`] to check.
///
/// ## Return value
/// Returns true if the format is a floating point, false otherwise.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_ISPIXELFORMAT_FLOAT(format: SDL_PixelFormat) -> ::core::primitive::bool {
    (!(SDL_ISPIXELFORMAT_FOURCC(format))
        && ((SDL_PIXELTYPE(format).0 == SDL_PIXELTYPE_ARRAYF16.0)
            || (SDL_PIXELTYPE(format).0 == SDL_PIXELTYPE_ARRAYF32.0)))
}

/// A macro to determine if an [`SDL_PixelFormat`] has an alpha channel.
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
pub const fn SDL_ISPIXELFORMAT_ALPHA(format: SDL_PixelFormat) -> ::core::primitive::bool {
    ((SDL_ISPIXELFORMAT_PACKED(format)
        && ((((SDL_PIXELORDER(format) == SDL_PACKEDORDER_ARGB.0)
            || (SDL_PIXELORDER(format) == SDL_PACKEDORDER_RGBA.0))
            || (SDL_PIXELORDER(format) == SDL_PACKEDORDER_ABGR.0))
            || (SDL_PIXELORDER(format) == SDL_PACKEDORDER_BGRA.0)))
        || (SDL_ISPIXELFORMAT_ARRAY(format)
            && ((((SDL_PIXELORDER(format) == SDL_ARRAYORDER_ARGB.0)
                || (SDL_PIXELORDER(format) == SDL_ARRAYORDER_RGBA.0))
                || (SDL_PIXELORDER(format) == SDL_ARRAYORDER_ABGR.0))
                || (SDL_PIXELORDER(format) == SDL_ARRAYORDER_BGRA.0))))
}

/// A macro to determine if an [`SDL_PixelFormat`] is a 10-bit format.
///
/// Note that this macro double-evaluates its parameter, so do not use
/// expressions with side-effects here.
///
/// ## Parameters
/// - `format`: an [`SDL_PixelFormat`] to check.
///
/// ## Return value
/// Returns true if the format is 10-bit, false otherwise.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_ISPIXELFORMAT_10BIT(format: SDL_PixelFormat) -> ::core::primitive::bool {
    (!(SDL_ISPIXELFORMAT_FOURCC(format))
        && ((SDL_PIXELTYPE(format).0 == SDL_PIXELTYPE_PACKED32.0)
            && (SDL_PIXELLAYOUT(format).0 == SDL_PACKEDLAYOUT_2101010.0)))
}

/// A macro to determine an SDL_PixelFormat's bytes per pixel.
///
/// Note that this macro double-evaluates its parameter, so do not use
/// expressions with side-effects here.
///
/// FourCC formats do their best here, but many of them don't have a meaningful
/// measurement of bytes per pixel.
///
/// ## Parameters
/// - `format`: an [`SDL_PixelFormat`] to check.
///
/// ## Return value
/// Returns the bytes-per-pixel of `format`.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_BITSPERPIXEL`]
#[inline(always)]
pub const fn SDL_BYTESPERPIXEL(format: SDL_PixelFormat) -> ::core::primitive::u8 {
    (if SDL_ISPIXELFORMAT_FOURCC(format) {
        if ((((format.0 == SDL_PIXELFORMAT_YUY2.0) || (format.0 == SDL_PIXELFORMAT_UYVY.0))
            || (format.0 == SDL_PIXELFORMAT_YVYU.0))
            || (format.0 == SDL_PIXELFORMAT_P010.0))
        {
            2
        } else {
            1
        }
    } else {
        ((format.0 >> 0) & 255_i32)
    } as ::core::primitive::u8)
}

/// Colorspace color type.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`UNKNOWN`](SDL_ColorType::UNKNOWN) | [`SDL_COLOR_TYPE_UNKNOWN`] | |
/// | [`RGB`](SDL_ColorType::RGB) | [`SDL_COLOR_TYPE_RGB`] | |
/// | [`YCBCR`](SDL_ColorType::YCBCR) | [`SDL_COLOR_TYPE_YCBCR`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_ColorType(pub ::core::ffi::c_uint);

impl ::core::cmp::PartialEq<::core::ffi::c_uint> for SDL_ColorType {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_uint) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_ColorType> for ::core::ffi::c_uint {
    #[inline(always)]
    fn eq(&self, other: &SDL_ColorType) -> bool {
        self == &other.0
    }
}

impl From<SDL_ColorType> for ::core::ffi::c_uint {
    #[inline(always)]
    fn from(value: SDL_ColorType) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_ColorType {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::UNKNOWN => "SDL_COLOR_TYPE_UNKNOWN",
            Self::RGB => "SDL_COLOR_TYPE_RGB",
            Self::YCBCR => "SDL_COLOR_TYPE_YCBCR",

            _ => return write!(f, "SDL_ColorType({})", self.0),
        })
    }
}

impl SDL_ColorType {
    pub const UNKNOWN: Self = Self((0 as ::core::ffi::c_uint));
    pub const RGB: Self = Self((1 as ::core::ffi::c_uint));
    pub const YCBCR: Self = Self((2 as ::core::ffi::c_uint));
}

pub const SDL_COLOR_TYPE_UNKNOWN: SDL_ColorType = SDL_ColorType::UNKNOWN;
pub const SDL_COLOR_TYPE_RGB: SDL_ColorType = SDL_ColorType::RGB;
pub const SDL_COLOR_TYPE_YCBCR: SDL_ColorType = SDL_ColorType::YCBCR;

impl SDL_ColorType {
    /// Initialize a `SDL_ColorType` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_uint) -> Self {
        Self(value)
    }
}

impl SDL_ColorType {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_uint {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_ColorType {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::pixels::METADATA_SDL_ColorType;
}

/// Colorspace color range, as described by
/// <https://www.itu.int/rec/R-REC-BT.2100-2-201807-I/en>
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`UNKNOWN`](SDL_ColorRange::UNKNOWN) | [`SDL_COLOR_RANGE_UNKNOWN`] | |
/// | [`LIMITED`](SDL_ColorRange::LIMITED) | [`SDL_COLOR_RANGE_LIMITED`] | Narrow range, e.g. 16-235 for 8-bit RGB and luma, and 16-240 for 8-bit chroma |
/// | [`FULL`](SDL_ColorRange::FULL) | [`SDL_COLOR_RANGE_FULL`] | Full range, e.g. 0-255 for 8-bit RGB and luma, and 1-255 for 8-bit chroma |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_ColorRange(pub ::core::ffi::c_uint);

impl ::core::cmp::PartialEq<::core::ffi::c_uint> for SDL_ColorRange {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_uint) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_ColorRange> for ::core::ffi::c_uint {
    #[inline(always)]
    fn eq(&self, other: &SDL_ColorRange) -> bool {
        self == &other.0
    }
}

impl From<SDL_ColorRange> for ::core::ffi::c_uint {
    #[inline(always)]
    fn from(value: SDL_ColorRange) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_ColorRange {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::UNKNOWN => "SDL_COLOR_RANGE_UNKNOWN",
            Self::LIMITED => "SDL_COLOR_RANGE_LIMITED",
            Self::FULL => "SDL_COLOR_RANGE_FULL",

            _ => return write!(f, "SDL_ColorRange({})", self.0),
        })
    }
}

impl SDL_ColorRange {
    pub const UNKNOWN: Self = Self((0 as ::core::ffi::c_uint));
    /// Narrow range, e.g. 16-235 for 8-bit RGB and luma, and 16-240 for 8-bit chroma
    pub const LIMITED: Self = Self((1 as ::core::ffi::c_uint));
    /// Full range, e.g. 0-255 for 8-bit RGB and luma, and 1-255 for 8-bit chroma
    pub const FULL: Self = Self((2 as ::core::ffi::c_uint));
}

pub const SDL_COLOR_RANGE_UNKNOWN: SDL_ColorRange = SDL_ColorRange::UNKNOWN;
/// Narrow range, e.g. 16-235 for 8-bit RGB and luma, and 16-240 for 8-bit chroma
pub const SDL_COLOR_RANGE_LIMITED: SDL_ColorRange = SDL_ColorRange::LIMITED;
/// Full range, e.g. 0-255 for 8-bit RGB and luma, and 1-255 for 8-bit chroma
pub const SDL_COLOR_RANGE_FULL: SDL_ColorRange = SDL_ColorRange::FULL;

impl SDL_ColorRange {
    /// Initialize a `SDL_ColorRange` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_uint) -> Self {
        Self(value)
    }
}

impl SDL_ColorRange {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_uint {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_ColorRange {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::pixels::METADATA_SDL_ColorRange;
}

/// Colorspace color primaries, as described by
/// <https://www.itu.int/rec/T-REC-H.273-201612-S/en>
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`UNKNOWN`](SDL_ColorPrimaries::UNKNOWN) | [`SDL_COLOR_PRIMARIES_UNKNOWN`] | |
/// | [`BT709`](SDL_ColorPrimaries::BT709) | [`SDL_COLOR_PRIMARIES_BT709`] | ITU-R BT.709-6 |
/// | [`UNSPECIFIED`](SDL_ColorPrimaries::UNSPECIFIED) | [`SDL_COLOR_PRIMARIES_UNSPECIFIED`] | |
/// | [`BT470M`](SDL_ColorPrimaries::BT470M) | [`SDL_COLOR_PRIMARIES_BT470M`] | ITU-R BT.470-6 System M |
/// | [`BT470BG`](SDL_ColorPrimaries::BT470BG) | [`SDL_COLOR_PRIMARIES_BT470BG`] | ITU-R BT.470-6 System B, G / ITU-R BT.601-7 625 |
/// | [`BT601`](SDL_ColorPrimaries::BT601) | [`SDL_COLOR_PRIMARIES_BT601`] | ITU-R BT.601-7 525, SMPTE 170M |
/// | [`SMPTE240`](SDL_ColorPrimaries::SMPTE240) | [`SDL_COLOR_PRIMARIES_SMPTE240`] | SMPTE 240M, functionally the same as [`SDL_COLOR_PRIMARIES_BT601`] |
/// | [`GENERIC_FILM`](SDL_ColorPrimaries::GENERIC_FILM) | [`SDL_COLOR_PRIMARIES_GENERIC_FILM`] | Generic film (color filters using Illuminant C) |
/// | [`BT2020`](SDL_ColorPrimaries::BT2020) | [`SDL_COLOR_PRIMARIES_BT2020`] | ITU-R BT.2020-2 / ITU-R BT.2100-0 |
/// | [`XYZ`](SDL_ColorPrimaries::XYZ) | [`SDL_COLOR_PRIMARIES_XYZ`] | SMPTE ST 428-1 |
/// | [`SMPTE431`](SDL_ColorPrimaries::SMPTE431) | [`SDL_COLOR_PRIMARIES_SMPTE431`] | SMPTE RP 431-2 |
/// | [`SMPTE432`](SDL_ColorPrimaries::SMPTE432) | [`SDL_COLOR_PRIMARIES_SMPTE432`] | SMPTE EG 432-1 / DCI P3 |
/// | [`EBU3213`](SDL_ColorPrimaries::EBU3213) | [`SDL_COLOR_PRIMARIES_EBU3213`] | EBU Tech. 3213-E |
/// | [`CUSTOM`](SDL_ColorPrimaries::CUSTOM) | [`SDL_COLOR_PRIMARIES_CUSTOM`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_ColorPrimaries(pub ::core::ffi::c_uint);

impl ::core::cmp::PartialEq<::core::ffi::c_uint> for SDL_ColorPrimaries {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_uint) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_ColorPrimaries> for ::core::ffi::c_uint {
    #[inline(always)]
    fn eq(&self, other: &SDL_ColorPrimaries) -> bool {
        self == &other.0
    }
}

impl From<SDL_ColorPrimaries> for ::core::ffi::c_uint {
    #[inline(always)]
    fn from(value: SDL_ColorPrimaries) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_ColorPrimaries {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::UNKNOWN => "SDL_COLOR_PRIMARIES_UNKNOWN",
            Self::BT709 => "SDL_COLOR_PRIMARIES_BT709",
            Self::UNSPECIFIED => "SDL_COLOR_PRIMARIES_UNSPECIFIED",
            Self::BT470M => "SDL_COLOR_PRIMARIES_BT470M",
            Self::BT470BG => "SDL_COLOR_PRIMARIES_BT470BG",
            Self::BT601 => "SDL_COLOR_PRIMARIES_BT601",
            Self::SMPTE240 => "SDL_COLOR_PRIMARIES_SMPTE240",
            Self::GENERIC_FILM => "SDL_COLOR_PRIMARIES_GENERIC_FILM",
            Self::BT2020 => "SDL_COLOR_PRIMARIES_BT2020",
            Self::XYZ => "SDL_COLOR_PRIMARIES_XYZ",
            Self::SMPTE431 => "SDL_COLOR_PRIMARIES_SMPTE431",
            Self::SMPTE432 => "SDL_COLOR_PRIMARIES_SMPTE432",
            Self::EBU3213 => "SDL_COLOR_PRIMARIES_EBU3213",
            Self::CUSTOM => "SDL_COLOR_PRIMARIES_CUSTOM",

            _ => return write!(f, "SDL_ColorPrimaries({})", self.0),
        })
    }
}

impl SDL_ColorPrimaries {
    pub const UNKNOWN: Self = Self((0 as ::core::ffi::c_uint));
    /// ITU-R BT.709-6
    pub const BT709: Self = Self((1 as ::core::ffi::c_uint));
    pub const UNSPECIFIED: Self = Self((2 as ::core::ffi::c_uint));
    /// ITU-R BT.470-6 System M
    pub const BT470M: Self = Self((4 as ::core::ffi::c_uint));
    /// ITU-R BT.470-6 System B, G / ITU-R BT.601-7 625
    pub const BT470BG: Self = Self((5 as ::core::ffi::c_uint));
    /// ITU-R BT.601-7 525, SMPTE 170M
    pub const BT601: Self = Self((6 as ::core::ffi::c_uint));
    /// SMPTE 240M, functionally the same as [`SDL_COLOR_PRIMARIES_BT601`]
    pub const SMPTE240: Self = Self((7 as ::core::ffi::c_uint));
    /// Generic film (color filters using Illuminant C)
    pub const GENERIC_FILM: Self = Self((8 as ::core::ffi::c_uint));
    /// ITU-R BT.2020-2 / ITU-R BT.2100-0
    pub const BT2020: Self = Self((9 as ::core::ffi::c_uint));
    /// SMPTE ST 428-1
    pub const XYZ: Self = Self((10 as ::core::ffi::c_uint));
    /// SMPTE RP 431-2
    pub const SMPTE431: Self = Self((11 as ::core::ffi::c_uint));
    /// SMPTE EG 432-1 / DCI P3
    pub const SMPTE432: Self = Self((12 as ::core::ffi::c_uint));
    /// EBU Tech. 3213-E
    pub const EBU3213: Self = Self((22 as ::core::ffi::c_uint));
    pub const CUSTOM: Self = Self((31 as ::core::ffi::c_uint));
}

pub const SDL_COLOR_PRIMARIES_UNKNOWN: SDL_ColorPrimaries = SDL_ColorPrimaries::UNKNOWN;
/// ITU-R BT.709-6
pub const SDL_COLOR_PRIMARIES_BT709: SDL_ColorPrimaries = SDL_ColorPrimaries::BT709;
pub const SDL_COLOR_PRIMARIES_UNSPECIFIED: SDL_ColorPrimaries = SDL_ColorPrimaries::UNSPECIFIED;
/// ITU-R BT.470-6 System M
pub const SDL_COLOR_PRIMARIES_BT470M: SDL_ColorPrimaries = SDL_ColorPrimaries::BT470M;
/// ITU-R BT.470-6 System B, G / ITU-R BT.601-7 625
pub const SDL_COLOR_PRIMARIES_BT470BG: SDL_ColorPrimaries = SDL_ColorPrimaries::BT470BG;
/// ITU-R BT.601-7 525, SMPTE 170M
pub const SDL_COLOR_PRIMARIES_BT601: SDL_ColorPrimaries = SDL_ColorPrimaries::BT601;
/// SMPTE 240M, functionally the same as [`SDL_COLOR_PRIMARIES_BT601`]
pub const SDL_COLOR_PRIMARIES_SMPTE240: SDL_ColorPrimaries = SDL_ColorPrimaries::SMPTE240;
/// Generic film (color filters using Illuminant C)
pub const SDL_COLOR_PRIMARIES_GENERIC_FILM: SDL_ColorPrimaries = SDL_ColorPrimaries::GENERIC_FILM;
/// ITU-R BT.2020-2 / ITU-R BT.2100-0
pub const SDL_COLOR_PRIMARIES_BT2020: SDL_ColorPrimaries = SDL_ColorPrimaries::BT2020;
/// SMPTE ST 428-1
pub const SDL_COLOR_PRIMARIES_XYZ: SDL_ColorPrimaries = SDL_ColorPrimaries::XYZ;
/// SMPTE RP 431-2
pub const SDL_COLOR_PRIMARIES_SMPTE431: SDL_ColorPrimaries = SDL_ColorPrimaries::SMPTE431;
/// SMPTE EG 432-1 / DCI P3
pub const SDL_COLOR_PRIMARIES_SMPTE432: SDL_ColorPrimaries = SDL_ColorPrimaries::SMPTE432;
/// EBU Tech. 3213-E
pub const SDL_COLOR_PRIMARIES_EBU3213: SDL_ColorPrimaries = SDL_ColorPrimaries::EBU3213;
pub const SDL_COLOR_PRIMARIES_CUSTOM: SDL_ColorPrimaries = SDL_ColorPrimaries::CUSTOM;

impl SDL_ColorPrimaries {
    /// Initialize a `SDL_ColorPrimaries` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_uint) -> Self {
        Self(value)
    }
}

impl SDL_ColorPrimaries {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_uint {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_ColorPrimaries {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::pixels::METADATA_SDL_ColorPrimaries;
}

/// Colorspace transfer characteristics.
///
/// These are as described by <https://www.itu.int/rec/T-REC-H.273-201612-S/en>
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`UNKNOWN`](SDL_TransferCharacteristics::UNKNOWN) | [`SDL_TRANSFER_CHARACTERISTICS_UNKNOWN`] | |
/// | [`BT709`](SDL_TransferCharacteristics::BT709) | [`SDL_TRANSFER_CHARACTERISTICS_BT709`] | Rec. ITU-R BT.709-6 / ITU-R BT1361 |
/// | [`UNSPECIFIED`](SDL_TransferCharacteristics::UNSPECIFIED) | [`SDL_TRANSFER_CHARACTERISTICS_UNSPECIFIED`] | |
/// | [`GAMMA22`](SDL_TransferCharacteristics::GAMMA22) | [`SDL_TRANSFER_CHARACTERISTICS_GAMMA22`] | ITU-R BT.470-6 System M / ITU-R BT1700 625 PAL & SECAM |
/// | [`GAMMA28`](SDL_TransferCharacteristics::GAMMA28) | [`SDL_TRANSFER_CHARACTERISTICS_GAMMA28`] | ITU-R BT.470-6 System B, G |
/// | [`BT601`](SDL_TransferCharacteristics::BT601) | [`SDL_TRANSFER_CHARACTERISTICS_BT601`] | SMPTE ST 170M / ITU-R BT.601-7 525 or 625 |
/// | [`SMPTE240`](SDL_TransferCharacteristics::SMPTE240) | [`SDL_TRANSFER_CHARACTERISTICS_SMPTE240`] | SMPTE ST 240M |
/// | [`LINEAR`](SDL_TransferCharacteristics::LINEAR) | [`SDL_TRANSFER_CHARACTERISTICS_LINEAR`] | |
/// | [`LOG100`](SDL_TransferCharacteristics::LOG100) | [`SDL_TRANSFER_CHARACTERISTICS_LOG100`] | |
/// | [`LOG100_SQRT10`](SDL_TransferCharacteristics::LOG100_SQRT10) | [`SDL_TRANSFER_CHARACTERISTICS_LOG100_SQRT10`] | |
/// | [`IEC61966`](SDL_TransferCharacteristics::IEC61966) | [`SDL_TRANSFER_CHARACTERISTICS_IEC61966`] | IEC 61966-2-4 |
/// | [`BT1361`](SDL_TransferCharacteristics::BT1361) | [`SDL_TRANSFER_CHARACTERISTICS_BT1361`] | ITU-R BT1361 Extended Colour Gamut |
/// | [`SRGB`](SDL_TransferCharacteristics::SRGB) | [`SDL_TRANSFER_CHARACTERISTICS_SRGB`] | IEC 61966-2-1 (sRGB or sYCC) |
/// | [`BT2020_10BIT`](SDL_TransferCharacteristics::BT2020_10BIT) | [`SDL_TRANSFER_CHARACTERISTICS_BT2020_10BIT`] | ITU-R BT2020 for 10-bit system |
/// | [`BT2020_12BIT`](SDL_TransferCharacteristics::BT2020_12BIT) | [`SDL_TRANSFER_CHARACTERISTICS_BT2020_12BIT`] | ITU-R BT2020 for 12-bit system |
/// | [`PQ`](SDL_TransferCharacteristics::PQ) | [`SDL_TRANSFER_CHARACTERISTICS_PQ`] | SMPTE ST 2084 for 10-, 12-, 14- and 16-bit systems |
/// | [`SMPTE428`](SDL_TransferCharacteristics::SMPTE428) | [`SDL_TRANSFER_CHARACTERISTICS_SMPTE428`] | SMPTE ST 428-1 |
/// | [`HLG`](SDL_TransferCharacteristics::HLG) | [`SDL_TRANSFER_CHARACTERISTICS_HLG`] | ARIB STD-B67, known as "hybrid log-gamma" (HLG) |
/// | [`CUSTOM`](SDL_TransferCharacteristics::CUSTOM) | [`SDL_TRANSFER_CHARACTERISTICS_CUSTOM`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_TransferCharacteristics(pub ::core::ffi::c_uint);

impl ::core::cmp::PartialEq<::core::ffi::c_uint> for SDL_TransferCharacteristics {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_uint) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_TransferCharacteristics> for ::core::ffi::c_uint {
    #[inline(always)]
    fn eq(&self, other: &SDL_TransferCharacteristics) -> bool {
        self == &other.0
    }
}

impl From<SDL_TransferCharacteristics> for ::core::ffi::c_uint {
    #[inline(always)]
    fn from(value: SDL_TransferCharacteristics) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_TransferCharacteristics {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::UNKNOWN => "SDL_TRANSFER_CHARACTERISTICS_UNKNOWN",
            Self::BT709 => "SDL_TRANSFER_CHARACTERISTICS_BT709",
            Self::UNSPECIFIED => "SDL_TRANSFER_CHARACTERISTICS_UNSPECIFIED",
            Self::GAMMA22 => "SDL_TRANSFER_CHARACTERISTICS_GAMMA22",
            Self::GAMMA28 => "SDL_TRANSFER_CHARACTERISTICS_GAMMA28",
            Self::BT601 => "SDL_TRANSFER_CHARACTERISTICS_BT601",
            Self::SMPTE240 => "SDL_TRANSFER_CHARACTERISTICS_SMPTE240",
            Self::LINEAR => "SDL_TRANSFER_CHARACTERISTICS_LINEAR",
            Self::LOG100 => "SDL_TRANSFER_CHARACTERISTICS_LOG100",
            Self::LOG100_SQRT10 => "SDL_TRANSFER_CHARACTERISTICS_LOG100_SQRT10",
            Self::IEC61966 => "SDL_TRANSFER_CHARACTERISTICS_IEC61966",
            Self::BT1361 => "SDL_TRANSFER_CHARACTERISTICS_BT1361",
            Self::SRGB => "SDL_TRANSFER_CHARACTERISTICS_SRGB",
            Self::BT2020_10BIT => "SDL_TRANSFER_CHARACTERISTICS_BT2020_10BIT",
            Self::BT2020_12BIT => "SDL_TRANSFER_CHARACTERISTICS_BT2020_12BIT",
            Self::PQ => "SDL_TRANSFER_CHARACTERISTICS_PQ",
            Self::SMPTE428 => "SDL_TRANSFER_CHARACTERISTICS_SMPTE428",
            Self::HLG => "SDL_TRANSFER_CHARACTERISTICS_HLG",
            Self::CUSTOM => "SDL_TRANSFER_CHARACTERISTICS_CUSTOM",

            _ => return write!(f, "SDL_TransferCharacteristics({})", self.0),
        })
    }
}

impl SDL_TransferCharacteristics {
    pub const UNKNOWN: Self = Self((0 as ::core::ffi::c_uint));
    /// Rec. ITU-R BT.709-6 / ITU-R BT1361
    pub const BT709: Self = Self((1 as ::core::ffi::c_uint));
    pub const UNSPECIFIED: Self = Self((2 as ::core::ffi::c_uint));
    /// ITU-R BT.470-6 System M / ITU-R BT1700 625 PAL & SECAM
    pub const GAMMA22: Self = Self((4 as ::core::ffi::c_uint));
    /// ITU-R BT.470-6 System B, G
    pub const GAMMA28: Self = Self((5 as ::core::ffi::c_uint));
    /// SMPTE ST 170M / ITU-R BT.601-7 525 or 625
    pub const BT601: Self = Self((6 as ::core::ffi::c_uint));
    /// SMPTE ST 240M
    pub const SMPTE240: Self = Self((7 as ::core::ffi::c_uint));
    pub const LINEAR: Self = Self((8 as ::core::ffi::c_uint));
    pub const LOG100: Self = Self((9 as ::core::ffi::c_uint));
    pub const LOG100_SQRT10: Self = Self((10 as ::core::ffi::c_uint));
    /// IEC 61966-2-4
    pub const IEC61966: Self = Self((11 as ::core::ffi::c_uint));
    /// ITU-R BT1361 Extended Colour Gamut
    pub const BT1361: Self = Self((12 as ::core::ffi::c_uint));
    /// IEC 61966-2-1 (sRGB or sYCC)
    pub const SRGB: Self = Self((13 as ::core::ffi::c_uint));
    /// ITU-R BT2020 for 10-bit system
    pub const BT2020_10BIT: Self = Self((14 as ::core::ffi::c_uint));
    /// ITU-R BT2020 for 12-bit system
    pub const BT2020_12BIT: Self = Self((15 as ::core::ffi::c_uint));
    /// SMPTE ST 2084 for 10-, 12-, 14- and 16-bit systems
    pub const PQ: Self = Self((16 as ::core::ffi::c_uint));
    /// SMPTE ST 428-1
    pub const SMPTE428: Self = Self((17 as ::core::ffi::c_uint));
    /// ARIB STD-B67, known as "hybrid log-gamma" (HLG)
    pub const HLG: Self = Self((18 as ::core::ffi::c_uint));
    pub const CUSTOM: Self = Self((31 as ::core::ffi::c_uint));
}

pub const SDL_TRANSFER_CHARACTERISTICS_UNKNOWN: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::UNKNOWN;
/// Rec. ITU-R BT.709-6 / ITU-R BT1361
pub const SDL_TRANSFER_CHARACTERISTICS_BT709: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::BT709;
pub const SDL_TRANSFER_CHARACTERISTICS_UNSPECIFIED: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::UNSPECIFIED;
/// ITU-R BT.470-6 System M / ITU-R BT1700 625 PAL & SECAM
pub const SDL_TRANSFER_CHARACTERISTICS_GAMMA22: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::GAMMA22;
/// ITU-R BT.470-6 System B, G
pub const SDL_TRANSFER_CHARACTERISTICS_GAMMA28: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::GAMMA28;
/// SMPTE ST 170M / ITU-R BT.601-7 525 or 625
pub const SDL_TRANSFER_CHARACTERISTICS_BT601: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::BT601;
/// SMPTE ST 240M
pub const SDL_TRANSFER_CHARACTERISTICS_SMPTE240: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::SMPTE240;
pub const SDL_TRANSFER_CHARACTERISTICS_LINEAR: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::LINEAR;
pub const SDL_TRANSFER_CHARACTERISTICS_LOG100: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::LOG100;
pub const SDL_TRANSFER_CHARACTERISTICS_LOG100_SQRT10: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::LOG100_SQRT10;
/// IEC 61966-2-4
pub const SDL_TRANSFER_CHARACTERISTICS_IEC61966: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::IEC61966;
/// ITU-R BT1361 Extended Colour Gamut
pub const SDL_TRANSFER_CHARACTERISTICS_BT1361: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::BT1361;
/// IEC 61966-2-1 (sRGB or sYCC)
pub const SDL_TRANSFER_CHARACTERISTICS_SRGB: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::SRGB;
/// ITU-R BT2020 for 10-bit system
pub const SDL_TRANSFER_CHARACTERISTICS_BT2020_10BIT: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::BT2020_10BIT;
/// ITU-R BT2020 for 12-bit system
pub const SDL_TRANSFER_CHARACTERISTICS_BT2020_12BIT: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::BT2020_12BIT;
/// SMPTE ST 2084 for 10-, 12-, 14- and 16-bit systems
pub const SDL_TRANSFER_CHARACTERISTICS_PQ: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::PQ;
/// SMPTE ST 428-1
pub const SDL_TRANSFER_CHARACTERISTICS_SMPTE428: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::SMPTE428;
/// ARIB STD-B67, known as "hybrid log-gamma" (HLG)
pub const SDL_TRANSFER_CHARACTERISTICS_HLG: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::HLG;
pub const SDL_TRANSFER_CHARACTERISTICS_CUSTOM: SDL_TransferCharacteristics =
    SDL_TransferCharacteristics::CUSTOM;

impl SDL_TransferCharacteristics {
    /// Initialize a `SDL_TransferCharacteristics` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_uint) -> Self {
        Self(value)
    }
}

impl SDL_TransferCharacteristics {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_uint {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_TransferCharacteristics {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::pixels::METADATA_SDL_TransferCharacteristics;
}

/// Colorspace matrix coefficients.
///
/// These are as described by <https://www.itu.int/rec/T-REC-H.273-201612-S/en>
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`IDENTITY`](SDL_MatrixCoefficients::IDENTITY) | [`SDL_MATRIX_COEFFICIENTS_IDENTITY`] | |
/// | [`BT709`](SDL_MatrixCoefficients::BT709) | [`SDL_MATRIX_COEFFICIENTS_BT709`] | ITU-R BT.709-6 |
/// | [`UNSPECIFIED`](SDL_MatrixCoefficients::UNSPECIFIED) | [`SDL_MATRIX_COEFFICIENTS_UNSPECIFIED`] | |
/// | [`FCC`](SDL_MatrixCoefficients::FCC) | [`SDL_MATRIX_COEFFICIENTS_FCC`] | US FCC Title 47 |
/// | [`BT470BG`](SDL_MatrixCoefficients::BT470BG) | [`SDL_MATRIX_COEFFICIENTS_BT470BG`] | ITU-R BT.470-6 System B, G / ITU-R BT.601-7 625, functionally the same as [`SDL_MATRIX_COEFFICIENTS_BT601`] |
/// | [`BT601`](SDL_MatrixCoefficients::BT601) | [`SDL_MATRIX_COEFFICIENTS_BT601`] | ITU-R BT.601-7 525 |
/// | [`SMPTE240`](SDL_MatrixCoefficients::SMPTE240) | [`SDL_MATRIX_COEFFICIENTS_SMPTE240`] | SMPTE 240M |
/// | [`YCGCO`](SDL_MatrixCoefficients::YCGCO) | [`SDL_MATRIX_COEFFICIENTS_YCGCO`] | |
/// | [`BT2020_NCL`](SDL_MatrixCoefficients::BT2020_NCL) | [`SDL_MATRIX_COEFFICIENTS_BT2020_NCL`] | ITU-R BT.2020-2 non-constant luminance |
/// | [`BT2020_CL`](SDL_MatrixCoefficients::BT2020_CL) | [`SDL_MATRIX_COEFFICIENTS_BT2020_CL`] | ITU-R BT.2020-2 constant luminance |
/// | [`SMPTE2085`](SDL_MatrixCoefficients::SMPTE2085) | [`SDL_MATRIX_COEFFICIENTS_SMPTE2085`] | SMPTE ST 2085 |
/// | [`CHROMA_DERIVED_NCL`](SDL_MatrixCoefficients::CHROMA_DERIVED_NCL) | [`SDL_MATRIX_COEFFICIENTS_CHROMA_DERIVED_NCL`] | |
/// | [`CHROMA_DERIVED_CL`](SDL_MatrixCoefficients::CHROMA_DERIVED_CL) | [`SDL_MATRIX_COEFFICIENTS_CHROMA_DERIVED_CL`] | |
/// | [`ICTCP`](SDL_MatrixCoefficients::ICTCP) | [`SDL_MATRIX_COEFFICIENTS_ICTCP`] | ITU-R BT.2100-0 ICTCP |
/// | [`CUSTOM`](SDL_MatrixCoefficients::CUSTOM) | [`SDL_MATRIX_COEFFICIENTS_CUSTOM`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_MatrixCoefficients(pub ::core::ffi::c_uint);

impl ::core::cmp::PartialEq<::core::ffi::c_uint> for SDL_MatrixCoefficients {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_uint) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_MatrixCoefficients> for ::core::ffi::c_uint {
    #[inline(always)]
    fn eq(&self, other: &SDL_MatrixCoefficients) -> bool {
        self == &other.0
    }
}

impl From<SDL_MatrixCoefficients> for ::core::ffi::c_uint {
    #[inline(always)]
    fn from(value: SDL_MatrixCoefficients) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_MatrixCoefficients {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::IDENTITY => "SDL_MATRIX_COEFFICIENTS_IDENTITY",
            Self::BT709 => "SDL_MATRIX_COEFFICIENTS_BT709",
            Self::UNSPECIFIED => "SDL_MATRIX_COEFFICIENTS_UNSPECIFIED",
            Self::FCC => "SDL_MATRIX_COEFFICIENTS_FCC",
            Self::BT470BG => "SDL_MATRIX_COEFFICIENTS_BT470BG",
            Self::BT601 => "SDL_MATRIX_COEFFICIENTS_BT601",
            Self::SMPTE240 => "SDL_MATRIX_COEFFICIENTS_SMPTE240",
            Self::YCGCO => "SDL_MATRIX_COEFFICIENTS_YCGCO",
            Self::BT2020_NCL => "SDL_MATRIX_COEFFICIENTS_BT2020_NCL",
            Self::BT2020_CL => "SDL_MATRIX_COEFFICIENTS_BT2020_CL",
            Self::SMPTE2085 => "SDL_MATRIX_COEFFICIENTS_SMPTE2085",
            Self::CHROMA_DERIVED_NCL => "SDL_MATRIX_COEFFICIENTS_CHROMA_DERIVED_NCL",
            Self::CHROMA_DERIVED_CL => "SDL_MATRIX_COEFFICIENTS_CHROMA_DERIVED_CL",
            Self::ICTCP => "SDL_MATRIX_COEFFICIENTS_ICTCP",
            Self::CUSTOM => "SDL_MATRIX_COEFFICIENTS_CUSTOM",

            _ => return write!(f, "SDL_MatrixCoefficients({})", self.0),
        })
    }
}

impl SDL_MatrixCoefficients {
    pub const IDENTITY: Self = Self((0 as ::core::ffi::c_uint));
    /// ITU-R BT.709-6
    pub const BT709: Self = Self((1 as ::core::ffi::c_uint));
    pub const UNSPECIFIED: Self = Self((2 as ::core::ffi::c_uint));
    /// US FCC Title 47
    pub const FCC: Self = Self((4 as ::core::ffi::c_uint));
    /// ITU-R BT.470-6 System B, G / ITU-R BT.601-7 625, functionally the same as [`SDL_MATRIX_COEFFICIENTS_BT601`]
    pub const BT470BG: Self = Self((5 as ::core::ffi::c_uint));
    /// ITU-R BT.601-7 525
    pub const BT601: Self = Self((6 as ::core::ffi::c_uint));
    /// SMPTE 240M
    pub const SMPTE240: Self = Self((7 as ::core::ffi::c_uint));
    pub const YCGCO: Self = Self((8 as ::core::ffi::c_uint));
    /// ITU-R BT.2020-2 non-constant luminance
    pub const BT2020_NCL: Self = Self((9 as ::core::ffi::c_uint));
    /// ITU-R BT.2020-2 constant luminance
    pub const BT2020_CL: Self = Self((10 as ::core::ffi::c_uint));
    /// SMPTE ST 2085
    pub const SMPTE2085: Self = Self((11 as ::core::ffi::c_uint));
    pub const CHROMA_DERIVED_NCL: Self = Self((12 as ::core::ffi::c_uint));
    pub const CHROMA_DERIVED_CL: Self = Self((13 as ::core::ffi::c_uint));
    /// ITU-R BT.2100-0 ICTCP
    pub const ICTCP: Self = Self((14 as ::core::ffi::c_uint));
    pub const CUSTOM: Self = Self((31 as ::core::ffi::c_uint));
}

pub const SDL_MATRIX_COEFFICIENTS_IDENTITY: SDL_MatrixCoefficients =
    SDL_MatrixCoefficients::IDENTITY;
/// ITU-R BT.709-6
pub const SDL_MATRIX_COEFFICIENTS_BT709: SDL_MatrixCoefficients = SDL_MatrixCoefficients::BT709;
pub const SDL_MATRIX_COEFFICIENTS_UNSPECIFIED: SDL_MatrixCoefficients =
    SDL_MatrixCoefficients::UNSPECIFIED;
/// US FCC Title 47
pub const SDL_MATRIX_COEFFICIENTS_FCC: SDL_MatrixCoefficients = SDL_MatrixCoefficients::FCC;
/// ITU-R BT.470-6 System B, G / ITU-R BT.601-7 625, functionally the same as [`SDL_MATRIX_COEFFICIENTS_BT601`]
pub const SDL_MATRIX_COEFFICIENTS_BT470BG: SDL_MatrixCoefficients = SDL_MatrixCoefficients::BT470BG;
/// ITU-R BT.601-7 525
pub const SDL_MATRIX_COEFFICIENTS_BT601: SDL_MatrixCoefficients = SDL_MatrixCoefficients::BT601;
/// SMPTE 240M
pub const SDL_MATRIX_COEFFICIENTS_SMPTE240: SDL_MatrixCoefficients =
    SDL_MatrixCoefficients::SMPTE240;
pub const SDL_MATRIX_COEFFICIENTS_YCGCO: SDL_MatrixCoefficients = SDL_MatrixCoefficients::YCGCO;
/// ITU-R BT.2020-2 non-constant luminance
pub const SDL_MATRIX_COEFFICIENTS_BT2020_NCL: SDL_MatrixCoefficients =
    SDL_MatrixCoefficients::BT2020_NCL;
/// ITU-R BT.2020-2 constant luminance
pub const SDL_MATRIX_COEFFICIENTS_BT2020_CL: SDL_MatrixCoefficients =
    SDL_MatrixCoefficients::BT2020_CL;
/// SMPTE ST 2085
pub const SDL_MATRIX_COEFFICIENTS_SMPTE2085: SDL_MatrixCoefficients =
    SDL_MatrixCoefficients::SMPTE2085;
pub const SDL_MATRIX_COEFFICIENTS_CHROMA_DERIVED_NCL: SDL_MatrixCoefficients =
    SDL_MatrixCoefficients::CHROMA_DERIVED_NCL;
pub const SDL_MATRIX_COEFFICIENTS_CHROMA_DERIVED_CL: SDL_MatrixCoefficients =
    SDL_MatrixCoefficients::CHROMA_DERIVED_CL;
/// ITU-R BT.2100-0 ICTCP
pub const SDL_MATRIX_COEFFICIENTS_ICTCP: SDL_MatrixCoefficients = SDL_MatrixCoefficients::ICTCP;
pub const SDL_MATRIX_COEFFICIENTS_CUSTOM: SDL_MatrixCoefficients = SDL_MatrixCoefficients::CUSTOM;

impl SDL_MatrixCoefficients {
    /// Initialize a `SDL_MatrixCoefficients` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_uint) -> Self {
        Self(value)
    }
}

impl SDL_MatrixCoefficients {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_uint {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_MatrixCoefficients {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::pixels::METADATA_SDL_MatrixCoefficients;
}

/// Colorspace chroma sample location.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`NONE`](SDL_ChromaLocation::NONE) | [`SDL_CHROMA_LOCATION_NONE`] | RGB, no chroma sampling |
/// | [`LEFT`](SDL_ChromaLocation::LEFT) | [`SDL_CHROMA_LOCATION_LEFT`] | In MPEG-2, MPEG-4, and AVC, Cb and Cr are taken on midpoint of the left-edge of the 2x2 square. In other words, they have the same horizontal location as the top-left pixel, but is shifted one-half pixel down vertically. |
/// | [`CENTER`](SDL_ChromaLocation::CENTER) | [`SDL_CHROMA_LOCATION_CENTER`] | In JPEG/JFIF, H.261, and MPEG-1, Cb and Cr are taken at the center of the 2x2 square. In other words, they are offset one-half pixel to the right and one-half pixel down compared to the top-left pixel. |
/// | [`TOPLEFT`](SDL_ChromaLocation::TOPLEFT) | [`SDL_CHROMA_LOCATION_TOPLEFT`] | In HEVC for BT.2020 and BT.2100 content (in particular on Blu-rays), Cb and Cr are sampled at the same location as the group's top-left Y pixel ("co-sited", "co-located"). |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_ChromaLocation(pub ::core::ffi::c_uint);

impl ::core::cmp::PartialEq<::core::ffi::c_uint> for SDL_ChromaLocation {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_uint) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_ChromaLocation> for ::core::ffi::c_uint {
    #[inline(always)]
    fn eq(&self, other: &SDL_ChromaLocation) -> bool {
        self == &other.0
    }
}

impl From<SDL_ChromaLocation> for ::core::ffi::c_uint {
    #[inline(always)]
    fn from(value: SDL_ChromaLocation) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_ChromaLocation {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::NONE => "SDL_CHROMA_LOCATION_NONE",
            Self::LEFT => "SDL_CHROMA_LOCATION_LEFT",
            Self::CENTER => "SDL_CHROMA_LOCATION_CENTER",
            Self::TOPLEFT => "SDL_CHROMA_LOCATION_TOPLEFT",

            _ => return write!(f, "SDL_ChromaLocation({})", self.0),
        })
    }
}

impl SDL_ChromaLocation {
    /// RGB, no chroma sampling
    pub const NONE: Self = Self((0 as ::core::ffi::c_uint));
    /// In MPEG-2, MPEG-4, and AVC, Cb and Cr are taken on midpoint of the left-edge of the 2x2 square. In other words, they have the same horizontal location as the top-left pixel, but is shifted one-half pixel down vertically.
    pub const LEFT: Self = Self((1 as ::core::ffi::c_uint));
    /// In JPEG/JFIF, H.261, and MPEG-1, Cb and Cr are taken at the center of the 2x2 square. In other words, they are offset one-half pixel to the right and one-half pixel down compared to the top-left pixel.
    pub const CENTER: Self = Self((2 as ::core::ffi::c_uint));
    /// In HEVC for BT.2020 and BT.2100 content (in particular on Blu-rays), Cb and Cr are sampled at the same location as the group's top-left Y pixel ("co-sited", "co-located").
    pub const TOPLEFT: Self = Self((3 as ::core::ffi::c_uint));
}

/// RGB, no chroma sampling
pub const SDL_CHROMA_LOCATION_NONE: SDL_ChromaLocation = SDL_ChromaLocation::NONE;
/// In MPEG-2, MPEG-4, and AVC, Cb and Cr are taken on midpoint of the left-edge of the 2x2 square. In other words, they have the same horizontal location as the top-left pixel, but is shifted one-half pixel down vertically.
pub const SDL_CHROMA_LOCATION_LEFT: SDL_ChromaLocation = SDL_ChromaLocation::LEFT;
/// In JPEG/JFIF, H.261, and MPEG-1, Cb and Cr are taken at the center of the 2x2 square. In other words, they are offset one-half pixel to the right and one-half pixel down compared to the top-left pixel.
pub const SDL_CHROMA_LOCATION_CENTER: SDL_ChromaLocation = SDL_ChromaLocation::CENTER;
/// In HEVC for BT.2020 and BT.2100 content (in particular on Blu-rays), Cb and Cr are sampled at the same location as the group's top-left Y pixel ("co-sited", "co-located").
pub const SDL_CHROMA_LOCATION_TOPLEFT: SDL_ChromaLocation = SDL_ChromaLocation::TOPLEFT;

impl SDL_ChromaLocation {
    /// Initialize a `SDL_ChromaLocation` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_uint) -> Self {
        Self(value)
    }
}

impl SDL_ChromaLocation {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_uint {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_ChromaLocation {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::pixels::METADATA_SDL_ChromaLocation;
}

/// Colorspace definitions.
///
/// Since similar colorspaces may vary in their details (matrix, transfer
/// function, etc.), this is not an exhaustive list, but rather a
/// representative sample of the kinds of colorspaces supported in SDL.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_ColorPrimaries`]
/// - [`SDL_ColorRange`]
/// - [`SDL_ColorType`]
/// - [`SDL_MatrixCoefficients`]
/// - [`SDL_TransferCharacteristics`]
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`UNKNOWN`](SDL_Colorspace::UNKNOWN) | [`SDL_COLORSPACE_UNKNOWN`] | |
/// | [`SRGB`](SDL_Colorspace::SRGB) | [`SDL_COLORSPACE_SRGB`] | Equivalent to DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709 |
/// | [`SRGB_LINEAR`](SDL_Colorspace::SRGB_LINEAR) | [`SDL_COLORSPACE_SRGB_LINEAR`] | Equivalent to DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709 |
/// | [`HDR10`](SDL_Colorspace::HDR10) | [`SDL_COLORSPACE_HDR10`] | Equivalent to DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020 |
/// | [`JPEG`](SDL_Colorspace::JPEG) | [`SDL_COLORSPACE_JPEG`] | Equivalent to DXGI_COLOR_SPACE_YCBCR_FULL_G22_NONE_P709_X601 |
/// | [`BT601_LIMITED`](SDL_Colorspace::BT601_LIMITED) | [`SDL_COLORSPACE_BT601_LIMITED`] | Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601 |
/// | [`BT601_FULL`](SDL_Colorspace::BT601_FULL) | [`SDL_COLORSPACE_BT601_FULL`] | Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601 |
/// | [`BT709_LIMITED`](SDL_Colorspace::BT709_LIMITED) | [`SDL_COLORSPACE_BT709_LIMITED`] | Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709 |
/// | [`BT709_FULL`](SDL_Colorspace::BT709_FULL) | [`SDL_COLORSPACE_BT709_FULL`] | Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709 |
/// | [`BT2020_LIMITED`](SDL_Colorspace::BT2020_LIMITED) | [`SDL_COLORSPACE_BT2020_LIMITED`] | Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P2020 |
/// | [`BT2020_FULL`](SDL_Colorspace::BT2020_FULL) | [`SDL_COLORSPACE_BT2020_FULL`] | Equivalent to DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P2020 |
/// | [`RGB_DEFAULT`](SDL_Colorspace::RGB_DEFAULT) | [`SDL_COLORSPACE_RGB_DEFAULT`] | The default colorspace for RGB surfaces if no colorspace is specified |
/// | [`YUV_DEFAULT`](SDL_Colorspace::YUV_DEFAULT) | [`SDL_COLORSPACE_YUV_DEFAULT`] | The default colorspace for YUV surfaces if no colorspace is specified |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_Colorspace(pub Uint32);

impl ::core::cmp::PartialEq<Uint32> for SDL_Colorspace {
    #[inline(always)]
    fn eq(&self, other: &Uint32) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_Colorspace> for Uint32 {
    #[inline(always)]
    fn eq(&self, other: &SDL_Colorspace) -> bool {
        self == &other.0
    }
}

impl From<SDL_Colorspace> for Uint32 {
    #[inline(always)]
    fn from(value: SDL_Colorspace) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_Colorspace {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::UNKNOWN => "SDL_COLORSPACE_UNKNOWN",
            Self::SRGB => "SDL_COLORSPACE_SRGB",
            Self::SRGB_LINEAR => "SDL_COLORSPACE_SRGB_LINEAR",
            Self::HDR10 => "SDL_COLORSPACE_HDR10",
            Self::JPEG => "SDL_COLORSPACE_JPEG",
            Self::BT601_LIMITED => "SDL_COLORSPACE_BT601_LIMITED",
            Self::BT601_FULL => "SDL_COLORSPACE_BT601_FULL",
            Self::BT709_LIMITED => "SDL_COLORSPACE_BT709_LIMITED",
            Self::BT709_FULL => "SDL_COLORSPACE_BT709_FULL",
            Self::BT2020_LIMITED => "SDL_COLORSPACE_BT2020_LIMITED",
            Self::BT2020_FULL => "SDL_COLORSPACE_BT2020_FULL",
            Self::RGB_DEFAULT => "SDL_COLORSPACE_RGB_DEFAULT",
            Self::YUV_DEFAULT => "SDL_COLORSPACE_YUV_DEFAULT",

            _ => return write!(f, "SDL_Colorspace({})", self.0),
        })
    }
}

impl SDL_Colorspace {
    pub const UNKNOWN: Self = Self((0 as Uint32));
    /// Equivalent to DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709
    pub const SRGB: Self = Self((0x120005a0 as Uint32));
    /// Equivalent to DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709
    pub const SRGB_LINEAR: Self = Self((0x12000500 as Uint32));
    /// Equivalent to DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
    pub const HDR10: Self = Self((0x12002600 as Uint32));
    /// Equivalent to DXGI_COLOR_SPACE_YCBCR_FULL_G22_NONE_P709_X601
    pub const JPEG: Self = Self((0x220004c6 as Uint32));
    /// Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601
    pub const BT601_LIMITED: Self = Self((0x211018c6 as Uint32));
    /// Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601
    pub const BT601_FULL: Self = Self((0x221018c6 as Uint32));
    /// Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709
    pub const BT709_LIMITED: Self = Self((0x21100421 as Uint32));
    /// Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709
    pub const BT709_FULL: Self = Self((0x22100421 as Uint32));
    /// Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P2020
    pub const BT2020_LIMITED: Self = Self((0x21102609 as Uint32));
    /// Equivalent to DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P2020
    pub const BT2020_FULL: Self = Self((0x22102609 as Uint32));
    /// The default colorspace for RGB surfaces if no colorspace is specified
    pub const RGB_DEFAULT: Self = SDL_COLORSPACE_SRGB;
    /// The default colorspace for YUV surfaces if no colorspace is specified
    pub const YUV_DEFAULT: Self = SDL_COLORSPACE_BT601_LIMITED;
}

pub const SDL_COLORSPACE_UNKNOWN: SDL_Colorspace = SDL_Colorspace::UNKNOWN;
/// Equivalent to DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709
pub const SDL_COLORSPACE_SRGB: SDL_Colorspace = SDL_Colorspace::SRGB;
/// Equivalent to DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709
pub const SDL_COLORSPACE_SRGB_LINEAR: SDL_Colorspace = SDL_Colorspace::SRGB_LINEAR;
/// Equivalent to DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
pub const SDL_COLORSPACE_HDR10: SDL_Colorspace = SDL_Colorspace::HDR10;
/// Equivalent to DXGI_COLOR_SPACE_YCBCR_FULL_G22_NONE_P709_X601
pub const SDL_COLORSPACE_JPEG: SDL_Colorspace = SDL_Colorspace::JPEG;
/// Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601
pub const SDL_COLORSPACE_BT601_LIMITED: SDL_Colorspace = SDL_Colorspace::BT601_LIMITED;
/// Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601
pub const SDL_COLORSPACE_BT601_FULL: SDL_Colorspace = SDL_Colorspace::BT601_FULL;
/// Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709
pub const SDL_COLORSPACE_BT709_LIMITED: SDL_Colorspace = SDL_Colorspace::BT709_LIMITED;
/// Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709
pub const SDL_COLORSPACE_BT709_FULL: SDL_Colorspace = SDL_Colorspace::BT709_FULL;
/// Equivalent to DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P2020
pub const SDL_COLORSPACE_BT2020_LIMITED: SDL_Colorspace = SDL_Colorspace::BT2020_LIMITED;
/// Equivalent to DXGI_COLOR_SPACE_YCBCR_FULL_G22_LEFT_P2020
pub const SDL_COLORSPACE_BT2020_FULL: SDL_Colorspace = SDL_Colorspace::BT2020_FULL;
/// The default colorspace for RGB surfaces if no colorspace is specified
pub const SDL_COLORSPACE_RGB_DEFAULT: SDL_Colorspace = SDL_Colorspace::RGB_DEFAULT;
/// The default colorspace for YUV surfaces if no colorspace is specified
pub const SDL_COLORSPACE_YUV_DEFAULT: SDL_Colorspace = SDL_Colorspace::YUV_DEFAULT;

impl SDL_Colorspace {
    /// Initialize a `SDL_Colorspace` from a raw value.
    #[inline(always)]
    pub const fn new(value: Uint32) -> Self {
        Self(value)
    }
}

impl SDL_Colorspace {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> Uint32 {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_Colorspace {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::pixels::METADATA_SDL_Colorspace;
}

/// A macro for defining custom [`SDL_Colorspace`] formats.
///
/// For example, defining [`SDL_COLORSPACE_SRGB`] looks like this:
///
/// ```c
/// SDL_DEFINE_COLORSPACE(SDL_COLOR_TYPE_RGB,
///                       SDL_COLOR_RANGE_FULL,
///                       SDL_COLOR_PRIMARIES_BT709,
///                       SDL_TRANSFER_CHARACTERISTICS_SRGB,
///                       SDL_MATRIX_COEFFICIENTS_IDENTITY,
///                       SDL_CHROMA_LOCATION_NONE)
/// ```
///
/// ## Parameters
/// - `type`: the type of the new format, probably an [`SDL_ColorType`] value.
/// - `range`: the range of the new format, probably a [`SDL_ColorRange`] value.
/// - `primaries`: the primaries of the new format, probably an
///   [`SDL_ColorPrimaries`] value.
/// - `transfer`: the transfer characteristics of the new format, probably an
///   [`SDL_TransferCharacteristics`] value.
/// - `matrix`: the matrix coefficients of the new format, probably an
///   [`SDL_MatrixCoefficients`] value.
/// - `chroma`: the chroma sample location of the new format, probably an
///   [`SDL_ChromaLocation`] value.
///
/// ## Return value
/// Returns a format value in the style of [`SDL_Colorspace`].
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_DEFINE_COLORSPACE(
    r#type: SDL_ColorType,
    range: SDL_ColorRange,
    primaries: SDL_ColorPrimaries,
    transfer: SDL_TransferCharacteristics,
    matrix: SDL_MatrixCoefficients,
    chroma: SDL_ChromaLocation,
) -> SDL_Colorspace {
    SDL_Colorspace(
        (((((((r#type.0 as Uint32) << 28) | ((range.0 as Uint32) << 24))
            | ((chroma.0 as Uint32) << 20))
            | ((primaries.0 as Uint32) << 10))
            | ((transfer.0 as Uint32) << 5))
            | ((matrix.0 as Uint32) << 0)),
    )
}

/// A macro to retrieve the type of an [`SDL_Colorspace`].
///
/// ## Parameters
/// - `cspace`: an [`SDL_Colorspace`] to check.
///
/// ## Return value
/// Returns the [`SDL_ColorType`] for `cspace`.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_COLORSPACETYPE(cspace: SDL_Colorspace) -> SDL_ColorType {
    SDL_ColorType((((cspace.0 >> 28) & 15_u32) as ::core::ffi::c_uint))
}

/// A macro to retrieve the range of an [`SDL_Colorspace`].
///
/// ## Parameters
/// - `cspace`: an [`SDL_Colorspace`] to check.
///
/// ## Return value
/// Returns the [`SDL_ColorRange`] of `cspace`.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_COLORSPACERANGE(cspace: SDL_Colorspace) -> SDL_ColorRange {
    SDL_ColorRange((((cspace.0 >> 24) & 15_u32) as ::core::ffi::c_uint))
}

/// A macro to retrieve the chroma sample location of an [`SDL_Colorspace`].
///
/// ## Parameters
/// - `cspace`: an [`SDL_Colorspace`] to check.
///
/// ## Return value
/// Returns the [`SDL_ChromaLocation`] of `cspace`.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_COLORSPACECHROMA(cspace: SDL_Colorspace) -> SDL_ChromaLocation {
    SDL_ChromaLocation((((cspace.0 >> 20) & 15_u32) as ::core::ffi::c_uint))
}

/// A macro to retrieve the primaries of an [`SDL_Colorspace`].
///
/// ## Parameters
/// - `cspace`: an [`SDL_Colorspace`] to check.
///
/// ## Return value
/// Returns the [`SDL_ColorPrimaries`] of `cspace`.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_COLORSPACEPRIMARIES(cspace: SDL_Colorspace) -> SDL_ColorPrimaries {
    SDL_ColorPrimaries((((cspace.0 >> 10) & 31_u32) as ::core::ffi::c_uint))
}

/// A macro to retrieve the transfer characteristics of an [`SDL_Colorspace`].
///
/// ## Parameters
/// - `cspace`: an [`SDL_Colorspace`] to check.
///
/// ## Return value
/// Returns the [`SDL_TransferCharacteristics`] of `cspace`.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_COLORSPACETRANSFER(cspace: SDL_Colorspace) -> SDL_TransferCharacteristics {
    SDL_TransferCharacteristics((((cspace.0 >> 5) & 31_u32) as ::core::ffi::c_uint))
}

/// A macro to retrieve the matrix coefficients of an [`SDL_Colorspace`].
///
/// ## Parameters
/// - `cspace`: an [`SDL_Colorspace`] to check.
///
/// ## Return value
/// Returns the [`SDL_MatrixCoefficients`] of `cspace`.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_COLORSPACEMATRIX(cspace: SDL_Colorspace) -> SDL_MatrixCoefficients {
    SDL_MatrixCoefficients(((cspace.0 & 31_u32) as ::core::ffi::c_uint))
}

/// A macro to determine if an [`SDL_Colorspace`] has a limited range.
///
/// ## Parameters
/// - `cspace`: an [`SDL_Colorspace`] to check.
///
/// ## Return value
/// Returns true if limited range, false otherwise.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_ISCOLORSPACE_LIMITED_RANGE(cspace: SDL_Colorspace) -> ::core::primitive::bool {
    (SDL_COLORSPACERANGE(cspace).0 != SDL_COLOR_RANGE_FULL.0)
}

/// A macro to determine if an [`SDL_Colorspace`] has a full range.
///
/// ## Parameters
/// - `cspace`: an [`SDL_Colorspace`] to check.
///
/// ## Return value
/// Returns true if full range, false otherwise.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_ISCOLORSPACE_FULL_RANGE(cspace: SDL_Colorspace) -> ::core::primitive::bool {
    (SDL_COLORSPACERANGE(cspace).0 == SDL_COLOR_RANGE_FULL.0)
}

/// A macro to determine if an [`SDL_Colorspace`] uses BT601 (or BT470BG) matrix
/// coefficients.
///
/// Note that this macro double-evaluates its parameter, so do not use
/// expressions with side-effects here.
///
/// ## Parameters
/// - `cspace`: an [`SDL_Colorspace`] to check.
///
/// ## Return value
/// Returns true if BT601 or BT470BG, false otherwise.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_ISCOLORSPACE_MATRIX_BT601(cspace: SDL_Colorspace) -> ::core::primitive::bool {
    ((SDL_COLORSPACEMATRIX(cspace).0 == SDL_MATRIX_COEFFICIENTS_BT601.0)
        || (SDL_COLORSPACEMATRIX(cspace).0 == SDL_MATRIX_COEFFICIENTS_BT470BG.0))
}

/// A macro to determine if an [`SDL_Colorspace`] uses BT709 matrix coefficients.
///
/// ## Parameters
/// - `cspace`: an [`SDL_Colorspace`] to check.
///
/// ## Return value
/// Returns true if BT709, false otherwise.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_ISCOLORSPACE_MATRIX_BT709(cspace: SDL_Colorspace) -> ::core::primitive::bool {
    (SDL_COLORSPACEMATRIX(cspace).0 == SDL_MATRIX_COEFFICIENTS_BT709.0)
}

/// A macro to determine if an [`SDL_Colorspace`] uses BT2020_NCL matrix
/// coefficients.
///
/// ## Parameters
/// - `cspace`: an [`SDL_Colorspace`] to check.
///
/// ## Return value
/// Returns true if BT2020_NCL, false otherwise.
///
/// ## Thread safety
/// It is safe to call this macro from any thread.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
#[inline(always)]
pub const fn SDL_ISCOLORSPACE_MATRIX_BT2020_NCL(cspace: SDL_Colorspace) -> ::core::primitive::bool {
    (SDL_COLORSPACEMATRIX(cspace).0 == SDL_MATRIX_COEFFICIENTS_BT2020_NCL.0)
}

/// A structure that represents a color as RGBA components.
///
/// The bits of this structure can be directly reinterpreted as an
/// integer-packed color which uses the [`SDL_PIXELFORMAT_RGBA32`] format
/// ([`SDL_PIXELFORMAT_ABGR8888`] on little-endian systems and
/// [`SDL_PIXELFORMAT_RGBA8888`] on big-endian systems).
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_Color {
    pub r: Uint8,
    pub g: Uint8,
    pub b: Uint8,
    pub a: Uint8,
}

/// The bits of this structure can be directly reinterpreted as a float-packed
/// color which uses the [`SDL_PIXELFORMAT_RGBA128_FLOAT`] format
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_FColor {
    pub r: ::core::ffi::c_float,
    pub g: ::core::ffi::c_float,
    pub b: ::core::ffi::c_float,
    pub a: ::core::ffi::c_float,
}

/// A set of indexed colors representing a palette.
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_SetPaletteColors`]
///
/// ## Notes for `sdl3-sys`
/// This struct can't be created manually. Use the corresponding SDL functions.
#[repr(C)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_Palette {
    /// number of elements in `colors`.
    pub ncolors: ::core::ffi::c_int,
    /// an array of colors, `ncolors` long.
    pub colors: *mut SDL_Color,
    /// internal use only, do not touch.
    pub version: Uint32,
    /// internal use only, do not touch.
    pub refcount: ::core::ffi::c_int,
    #[doc(hidden)]
    __non_exhaustive: ::sdl3_sys::NonExhaustive,
}

/// Details about the format of a pixel.
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
///
/// ## Notes for `sdl3-sys`
/// This struct has padding fields which shouldn't be accessed directly; use struct update syntax with e.g. `..Default::default()` for manual construction.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_PixelFormatDetails {
    pub format: SDL_PixelFormat,
    pub bits_per_pixel: Uint8,
    pub bytes_per_pixel: Uint8,
    #[deprecated(note = "padding fields are exempt from semver; init with `..Default::default()`")]
    pub padding: [Uint8; 2],
    pub Rmask: Uint32,
    pub Gmask: Uint32,
    pub Bmask: Uint32,
    pub Amask: Uint32,
    pub Rbits: Uint8,
    pub Gbits: Uint8,
    pub Bbits: Uint8,
    pub Abits: Uint8,
    pub Rshift: Uint8,
    pub Gshift: Uint8,
    pub Bshift: Uint8,
    pub Ashift: Uint8,
}

unsafe extern "C" {
    /// Get the human readable name of a pixel format.
    ///
    /// ## Parameters
    /// - `format`: the pixel format to query.
    ///
    /// ## Return value
    /// Returns the human readable name of the specified pixel format or
    ///   "SDL_PIXELFORMAT_UNKNOWN" if the format isn't recognized.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    pub safe fn SDL_GetPixelFormatName(format: SDL_PixelFormat) -> *const ::core::ffi::c_char;
}

unsafe extern "C" {
    /// Convert one of the enumerated pixel formats to a bpp value and RGBA masks.
    ///
    /// ## Parameters
    /// - `format`: one of the [`SDL_PixelFormat`] values.
    /// - `bpp`: a bits per pixel value; usually 15, 16, or 32.
    /// - `Rmask`: a pointer filled in with the red mask for the format.
    /// - `Gmask`: a pointer filled in with the green mask for the format.
    /// - `Bmask`: a pointer filled in with the blue mask for the format.
    /// - `Amask`: a pointer filled in with the alpha mask for the format.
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
    /// - [`SDL_GetPixelFormatForMasks`]
    pub fn SDL_GetMasksForPixelFormat(
        format: SDL_PixelFormat,
        bpp: *mut ::core::ffi::c_int,
        Rmask: *mut Uint32,
        Gmask: *mut Uint32,
        Bmask: *mut Uint32,
        Amask: *mut Uint32,
    ) -> ::core::primitive::bool;
}

