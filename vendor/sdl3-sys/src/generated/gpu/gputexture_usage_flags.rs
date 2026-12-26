#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_GPUTextureUsageFlags {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        let mut first = true;
        let all_bits = 0;
        write!(f, "SDL_GPUTextureUsageFlags(")?;
        let all_bits = all_bits | Self::SAMPLER.0;
        if (Self::SAMPLER != 0 || self.0 == 0) && *self & Self::SAMPLER == Self::SAMPLER {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "SAMPLER")?;
        }
        let all_bits = all_bits | Self::COLOR_TARGET.0;
        if (Self::COLOR_TARGET != 0 || self.0 == 0)
            && *self & Self::COLOR_TARGET == Self::COLOR_TARGET
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "COLOR_TARGET")?;
        }
        let all_bits = all_bits | Self::DEPTH_STENCIL_TARGET.0;
        if (Self::DEPTH_STENCIL_TARGET != 0 || self.0 == 0)
            && *self & Self::DEPTH_STENCIL_TARGET == Self::DEPTH_STENCIL_TARGET
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "DEPTH_STENCIL_TARGET")?;
        }
        let all_bits = all_bits | Self::GRAPHICS_STORAGE_READ.0;
        if (Self::GRAPHICS_STORAGE_READ != 0 || self.0 == 0)
            && *self & Self::GRAPHICS_STORAGE_READ == Self::GRAPHICS_STORAGE_READ
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "GRAPHICS_STORAGE_READ")?;
        }
        let all_bits = all_bits | Self::COMPUTE_STORAGE_READ.0;
        if (Self::COMPUTE_STORAGE_READ != 0 || self.0 == 0)
            && *self & Self::COMPUTE_STORAGE_READ == Self::COMPUTE_STORAGE_READ
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "COMPUTE_STORAGE_READ")?;
        }
        let all_bits = all_bits | Self::COMPUTE_STORAGE_WRITE.0;
        if (Self::COMPUTE_STORAGE_WRITE != 0 || self.0 == 0)
            && *self & Self::COMPUTE_STORAGE_WRITE == Self::COMPUTE_STORAGE_WRITE
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "COMPUTE_STORAGE_WRITE")?;
        }
        let all_bits = all_bits | Self::COMPUTE_STORAGE_SIMULTANEOUS_READ_WRITE.0;
        if (Self::COMPUTE_STORAGE_SIMULTANEOUS_READ_WRITE != 0 || self.0 == 0)
            && *self & Self::COMPUTE_STORAGE_SIMULTANEOUS_READ_WRITE
                == Self::COMPUTE_STORAGE_SIMULTANEOUS_READ_WRITE
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "COMPUTE_STORAGE_SIMULTANEOUS_READ_WRITE")?;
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

impl ::core::ops::BitAnd for SDL_GPUTextureUsageFlags {
    type Output = Self;

    #[inline(always)]
    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl ::core::ops::BitAndAssign for SDL_GPUTextureUsageFlags {
    #[inline(always)]
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl ::core::ops::BitOr for SDL_GPUTextureUsageFlags {
    type Output = Self;

    #[inline(always)]
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl ::core::ops::BitOrAssign for SDL_GPUTextureUsageFlags {
    #[inline(always)]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl ::core::ops::BitXor for SDL_GPUTextureUsageFlags {
    type Output = Self;

    #[inline(always)]
    fn bitxor(self, rhs: Self) -> Self::Output {
        Self(self.0 ^ rhs.0)
    }
}

impl ::core::ops::BitXorAssign for SDL_GPUTextureUsageFlags {
    #[inline(always)]
    fn bitxor_assign(&mut self, rhs: Self) {
        self.0 ^= rhs.0;
    }
}

impl ::core::ops::Not for SDL_GPUTextureUsageFlags {
    type Output = Self;

    #[inline(always)]
    fn not(self) -> Self::Output {
        Self(!self.0)
    }
}

impl SDL_GPUTextureUsageFlags {
    /// Texture supports sampling.
    pub const SAMPLER: Self = Self((1_u32 as Uint32));
    /// Texture is a color render target.
    pub const COLOR_TARGET: Self = Self((2_u32 as Uint32));
    /// Texture is a depth stencil target.
    pub const DEPTH_STENCIL_TARGET: Self = Self((4_u32 as Uint32));
    /// Texture supports storage reads in graphics stages.
    pub const GRAPHICS_STORAGE_READ: Self = Self((8_u32 as Uint32));
    /// Texture supports storage reads in the compute stage.
    pub const COMPUTE_STORAGE_READ: Self = Self((16_u32 as Uint32));
    /// Texture supports storage writes in the compute stage.
    pub const COMPUTE_STORAGE_WRITE: Self = Self((32_u32 as Uint32));
    /// Texture supports reads and writes in the same compute shader. This is NOT equivalent to READ | WRITE.
    pub const COMPUTE_STORAGE_SIMULTANEOUS_READ_WRITE: Self = Self((64_u32 as Uint32));
}

/// Texture supports sampling.
pub const SDL_GPU_TEXTUREUSAGE_SAMPLER: SDL_GPUTextureUsageFlags =
    SDL_GPUTextureUsageFlags::SAMPLER;
/// Texture is a color render target.
pub const SDL_GPU_TEXTUREUSAGE_COLOR_TARGET: SDL_GPUTextureUsageFlags =
    SDL_GPUTextureUsageFlags::COLOR_TARGET;
/// Texture is a depth stencil target.
pub const SDL_GPU_TEXTUREUSAGE_DEPTH_STENCIL_TARGET: SDL_GPUTextureUsageFlags =
    SDL_GPUTextureUsageFlags::DEPTH_STENCIL_TARGET;
/// Texture supports storage reads in graphics stages.
pub const SDL_GPU_TEXTUREUSAGE_GRAPHICS_STORAGE_READ: SDL_GPUTextureUsageFlags =
    SDL_GPUTextureUsageFlags::GRAPHICS_STORAGE_READ;
/// Texture supports storage reads in the compute stage.
pub const SDL_GPU_TEXTUREUSAGE_COMPUTE_STORAGE_READ: SDL_GPUTextureUsageFlags =
    SDL_GPUTextureUsageFlags::COMPUTE_STORAGE_READ;
/// Texture supports storage writes in the compute stage.
pub const SDL_GPU_TEXTUREUSAGE_COMPUTE_STORAGE_WRITE: SDL_GPUTextureUsageFlags =
    SDL_GPUTextureUsageFlags::COMPUTE_STORAGE_WRITE;
/// Texture supports reads and writes in the same compute shader. This is NOT equivalent to READ | WRITE.
pub const SDL_GPU_TEXTUREUSAGE_COMPUTE_STORAGE_SIMULTANEOUS_READ_WRITE: SDL_GPUTextureUsageFlags =
    SDL_GPUTextureUsageFlags::COMPUTE_STORAGE_SIMULTANEOUS_READ_WRITE;

impl SDL_GPUTextureUsageFlags {
    /// Initialize a `SDL_GPUTextureUsageFlags` from a raw value.
    #[inline(always)]
    pub const fn new(value: Uint32) -> Self {
        Self(value)
    }
}

impl SDL_GPUTextureUsageFlags {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> Uint32 {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_GPUTextureUsageFlags {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::gpu::METADATA_SDL_GPUTextureUsageFlags;
}

/// Specifies the type of a texture.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_CreateGPUTexture`]
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`_2D`](SDL_GPUTextureType::_2D) | [`SDL_GPU_TEXTURETYPE_2D`] | The texture is a 2-dimensional image. |
/// | [`_2D_ARRAY`](SDL_GPUTextureType::_2D_ARRAY) | [`SDL_GPU_TEXTURETYPE_2D_ARRAY`] | The texture is a 2-dimensional array image. |
/// | [`_3D`](SDL_GPUTextureType::_3D) | [`SDL_GPU_TEXTURETYPE_3D`] | The texture is a 3-dimensional image. |
/// | [`CUBE`](SDL_GPUTextureType::CUBE) | [`SDL_GPU_TEXTURETYPE_CUBE`] | The texture is a cube image. |
/// | [`CUBE_ARRAY`](SDL_GPUTextureType::CUBE_ARRAY) | [`SDL_GPU_TEXTURETYPE_CUBE_ARRAY`] | The texture is a cube array image. |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_GPUTextureType(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_GPUTextureType {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_GPUTextureType> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_GPUTextureType) -> bool {
        self == &other.0
    }
}

impl From<SDL_GPUTextureType> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_GPUTextureType) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_GPUTextureType {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::_2D => "SDL_GPU_TEXTURETYPE_2D",
            Self::_2D_ARRAY => "SDL_GPU_TEXTURETYPE_2D_ARRAY",
            Self::_3D => "SDL_GPU_TEXTURETYPE_3D",
            Self::CUBE => "SDL_GPU_TEXTURETYPE_CUBE",
            Self::CUBE_ARRAY => "SDL_GPU_TEXTURETYPE_CUBE_ARRAY",

            _ => return write!(f, "SDL_GPUTextureType({})", self.0),
        })
    }
}

impl SDL_GPUTextureType {
    /// The texture is a 2-dimensional image.
    pub const _2D: Self = Self((0 as ::core::ffi::c_int));
    /// The texture is a 2-dimensional array image.
    pub const _2D_ARRAY: Self = Self((1 as ::core::ffi::c_int));
    /// The texture is a 3-dimensional image.
    pub const _3D: Self = Self((2 as ::core::ffi::c_int));
    /// The texture is a cube image.
    pub const CUBE: Self = Self((3 as ::core::ffi::c_int));
    /// The texture is a cube array image.
    pub const CUBE_ARRAY: Self = Self((4 as ::core::ffi::c_int));
}

/// The texture is a 2-dimensional image.
pub const SDL_GPU_TEXTURETYPE_2D: SDL_GPUTextureType = SDL_GPUTextureType::_2D;
/// The texture is a 2-dimensional array image.
pub const SDL_GPU_TEXTURETYPE_2D_ARRAY: SDL_GPUTextureType = SDL_GPUTextureType::_2D_ARRAY;
/// The texture is a 3-dimensional image.
pub const SDL_GPU_TEXTURETYPE_3D: SDL_GPUTextureType = SDL_GPUTextureType::_3D;
/// The texture is a cube image.
pub const SDL_GPU_TEXTURETYPE_CUBE: SDL_GPUTextureType = SDL_GPUTextureType::CUBE;
/// The texture is a cube array image.
pub const SDL_GPU_TEXTURETYPE_CUBE_ARRAY: SDL_GPUTextureType = SDL_GPUTextureType::CUBE_ARRAY;

impl SDL_GPUTextureType {
    /// Initialize a `SDL_GPUTextureType` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_GPUTextureType {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_GPUTextureType {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::gpu::METADATA_SDL_GPUTextureType;
}

/// Specifies the sample count of a texture.
///
/// Used in multisampling. Note that this value only applies when the texture
/// is used as a render target.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_CreateGPUTexture`]
/// - [`SDL_GPUTextureSupportsSampleCount`]
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`_1`](SDL_GPUSampleCount::_1) | [`SDL_GPU_SAMPLECOUNT_1`] | No multisampling. |
/// | [`_2`](SDL_GPUSampleCount::_2) | [`SDL_GPU_SAMPLECOUNT_2`] | MSAA 2x |
/// | [`_4`](SDL_GPUSampleCount::_4) | [`SDL_GPU_SAMPLECOUNT_4`] | MSAA 4x |
/// | [`_8`](SDL_GPUSampleCount::_8) | [`SDL_GPU_SAMPLECOUNT_8`] | MSAA 8x |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_GPUSampleCount(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_GPUSampleCount {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_GPUSampleCount> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_GPUSampleCount) -> bool {
        self == &other.0
    }
}

impl From<SDL_GPUSampleCount> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_GPUSampleCount) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_GPUSampleCount {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::_1 => "SDL_GPU_SAMPLECOUNT_1",
            Self::_2 => "SDL_GPU_SAMPLECOUNT_2",
            Self::_4 => "SDL_GPU_SAMPLECOUNT_4",
            Self::_8 => "SDL_GPU_SAMPLECOUNT_8",

            _ => return write!(f, "SDL_GPUSampleCount({})", self.0),
        })
    }
}

impl SDL_GPUSampleCount {
    /// No multisampling.
    pub const _1: Self = Self((0 as ::core::ffi::c_int));
    /// MSAA 2x
    pub const _2: Self = Self((1 as ::core::ffi::c_int));
    /// MSAA 4x
    pub const _4: Self = Self((2 as ::core::ffi::c_int));
    /// MSAA 8x
    pub const _8: Self = Self((3 as ::core::ffi::c_int));
}

/// No multisampling.
pub const SDL_GPU_SAMPLECOUNT_1: SDL_GPUSampleCount = SDL_GPUSampleCount::_1;
/// MSAA 2x
pub const SDL_GPU_SAMPLECOUNT_2: SDL_GPUSampleCount = SDL_GPUSampleCount::_2;
/// MSAA 4x
pub const SDL_GPU_SAMPLECOUNT_4: SDL_GPUSampleCount = SDL_GPUSampleCount::_4;
/// MSAA 8x
pub const SDL_GPU_SAMPLECOUNT_8: SDL_GPUSampleCount = SDL_GPUSampleCount::_8;

impl SDL_GPUSampleCount {
    /// Initialize a `SDL_GPUSampleCount` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_GPUSampleCount {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_GPUSampleCount {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::gpu::METADATA_SDL_GPUSampleCount;
}

/// Specifies the face of a cube map.
///
/// Can be passed in as the layer field in texture-related structs.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`POSITIVEX`](SDL_GPUCubeMapFace::POSITIVEX) | [`SDL_GPU_CUBEMAPFACE_POSITIVEX`] | |
/// | [`NEGATIVEX`](SDL_GPUCubeMapFace::NEGATIVEX) | [`SDL_GPU_CUBEMAPFACE_NEGATIVEX`] | |
/// | [`POSITIVEY`](SDL_GPUCubeMapFace::POSITIVEY) | [`SDL_GPU_CUBEMAPFACE_POSITIVEY`] | |
/// | [`NEGATIVEY`](SDL_GPUCubeMapFace::NEGATIVEY) | [`SDL_GPU_CUBEMAPFACE_NEGATIVEY`] | |
/// | [`POSITIVEZ`](SDL_GPUCubeMapFace::POSITIVEZ) | [`SDL_GPU_CUBEMAPFACE_POSITIVEZ`] | |
/// | [`NEGATIVEZ`](SDL_GPUCubeMapFace::NEGATIVEZ) | [`SDL_GPU_CUBEMAPFACE_NEGATIVEZ`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_GPUCubeMapFace(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_GPUCubeMapFace {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_GPUCubeMapFace> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_GPUCubeMapFace) -> bool {
        self == &other.0
    }
}

impl From<SDL_GPUCubeMapFace> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_GPUCubeMapFace) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_GPUCubeMapFace {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::POSITIVEX => "SDL_GPU_CUBEMAPFACE_POSITIVEX",
            Self::NEGATIVEX => "SDL_GPU_CUBEMAPFACE_NEGATIVEX",
            Self::POSITIVEY => "SDL_GPU_CUBEMAPFACE_POSITIVEY",
            Self::NEGATIVEY => "SDL_GPU_CUBEMAPFACE_NEGATIVEY",
            Self::POSITIVEZ => "SDL_GPU_CUBEMAPFACE_POSITIVEZ",
            Self::NEGATIVEZ => "SDL_GPU_CUBEMAPFACE_NEGATIVEZ",

            _ => return write!(f, "SDL_GPUCubeMapFace({})", self.0),
        })
    }
}

impl SDL_GPUCubeMapFace {
    pub const POSITIVEX: Self = Self((0 as ::core::ffi::c_int));
    pub const NEGATIVEX: Self = Self((1 as ::core::ffi::c_int));
    pub const POSITIVEY: Self = Self((2 as ::core::ffi::c_int));
    pub const NEGATIVEY: Self = Self((3 as ::core::ffi::c_int));
    pub const POSITIVEZ: Self = Self((4 as ::core::ffi::c_int));
    pub const NEGATIVEZ: Self = Self((5 as ::core::ffi::c_int));
}

pub const SDL_GPU_CUBEMAPFACE_POSITIVEX: SDL_GPUCubeMapFace = SDL_GPUCubeMapFace::POSITIVEX;
pub const SDL_GPU_CUBEMAPFACE_NEGATIVEX: SDL_GPUCubeMapFace = SDL_GPUCubeMapFace::NEGATIVEX;
pub const SDL_GPU_CUBEMAPFACE_POSITIVEY: SDL_GPUCubeMapFace = SDL_GPUCubeMapFace::POSITIVEY;
pub const SDL_GPU_CUBEMAPFACE_NEGATIVEY: SDL_GPUCubeMapFace = SDL_GPUCubeMapFace::NEGATIVEY;
pub const SDL_GPU_CUBEMAPFACE_POSITIVEZ: SDL_GPUCubeMapFace = SDL_GPUCubeMapFace::POSITIVEZ;
pub const SDL_GPU_CUBEMAPFACE_NEGATIVEZ: SDL_GPUCubeMapFace = SDL_GPUCubeMapFace::NEGATIVEZ;

impl SDL_GPUCubeMapFace {
    /// Initialize a `SDL_GPUCubeMapFace` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_GPUCubeMapFace {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_GPUCubeMapFace {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::gpu::METADATA_SDL_GPUCubeMapFace;
}

/// Specifies how a buffer is intended to be used by the client.
///
/// A buffer must have at least one usage flag.
///
/// If a buffer has multiple read usages, this may lead to a performance penalty
/// due to more conservative memory barriers, but it also may not necessarily affect the performance.
///
/// Unlike textures, READ | WRITE can be used for simultaneous read-write
/// usage. The same data synchronization concerns as textures apply.
///
/// If you use a STORAGE flag, the data in the buffer must respect std140
/// layout conventions. In practical terms this means you must ensure that vec3
/// and vec4 fields are 16-byte aligned.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_CreateGPUBuffer`]
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`VERTEX`](SDL_GPUBufferUsageFlags::VERTEX) | [`SDL_GPU_BUFFERUSAGE_VERTEX`] | Buffer is a vertex buffer. |
/// | [`INDEX`](SDL_GPUBufferUsageFlags::INDEX) | [`SDL_GPU_BUFFERUSAGE_INDEX`] | Buffer is an index buffer. |
/// | [`INDIRECT`](SDL_GPUBufferUsageFlags::INDIRECT) | [`SDL_GPU_BUFFERUSAGE_INDIRECT`] | Buffer is an indirect buffer. |
/// | [`GRAPHICS_STORAGE_READ`](SDL_GPUBufferUsageFlags::GRAPHICS_STORAGE_READ) | [`SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ`] | Buffer supports storage reads in graphics stages. |
/// | [`COMPUTE_STORAGE_READ`](SDL_GPUBufferUsageFlags::COMPUTE_STORAGE_READ) | [`SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ`] | Buffer supports storage reads in the compute stage. |
/// | [`COMPUTE_STORAGE_WRITE`](SDL_GPUBufferUsageFlags::COMPUTE_STORAGE_WRITE) | [`SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_WRITE`] | Buffer supports storage writes in the compute stage. |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct SDL_GPUBufferUsageFlags(pub Uint32);

impl ::core::cmp::PartialEq<Uint32> for SDL_GPUBufferUsageFlags {
    #[inline(always)]
    fn eq(&self, other: &Uint32) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_GPUBufferUsageFlags> for Uint32 {
    #[inline(always)]
    fn eq(&self, other: &SDL_GPUBufferUsageFlags) -> bool {
        self == &other.0
    }
}

impl From<SDL_GPUBufferUsageFlags> for Uint32 {
    #[inline(always)]
    fn from(value: SDL_GPUBufferUsageFlags) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_GPUBufferUsageFlags {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        let mut first = true;
        let all_bits = 0;
        write!(f, "SDL_GPUBufferUsageFlags(")?;
        let all_bits = all_bits | Self::VERTEX.0;
        if (Self::VERTEX != 0 || self.0 == 0) && *self & Self::VERTEX == Self::VERTEX {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "VERTEX")?;
        }
        let all_bits = all_bits | Self::INDEX.0;
        if (Self::INDEX != 0 || self.0 == 0) && *self & Self::INDEX == Self::INDEX {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "INDEX")?;
        }
        let all_bits = all_bits | Self::INDIRECT.0;
        if (Self::INDIRECT != 0 || self.0 == 0) && *self & Self::INDIRECT == Self::INDIRECT {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "INDIRECT")?;
        }
        let all_bits = all_bits | Self::GRAPHICS_STORAGE_READ.0;
        if (Self::GRAPHICS_STORAGE_READ != 0 || self.0 == 0)
            && *self & Self::GRAPHICS_STORAGE_READ == Self::GRAPHICS_STORAGE_READ
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "GRAPHICS_STORAGE_READ")?;
        }
        let all_bits = all_bits | Self::COMPUTE_STORAGE_READ.0;
        if (Self::COMPUTE_STORAGE_READ != 0 || self.0 == 0)
            && *self & Self::COMPUTE_STORAGE_READ == Self::COMPUTE_STORAGE_READ
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "COMPUTE_STORAGE_READ")?;
        }
        let all_bits = all_bits | Self::COMPUTE_STORAGE_WRITE.0;
        if (Self::COMPUTE_STORAGE_WRITE != 0 || self.0 == 0)
            && *self & Self::COMPUTE_STORAGE_WRITE == Self::COMPUTE_STORAGE_WRITE
        {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "COMPUTE_STORAGE_WRITE")?;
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

impl ::core::ops::BitAnd for SDL_GPUBufferUsageFlags {
    type Output = Self;

    #[inline(always)]
    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl ::core::ops::BitAndAssign for SDL_GPUBufferUsageFlags {
    #[inline(always)]
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl ::core::ops::BitOr for SDL_GPUBufferUsageFlags {
    type Output = Self;

    #[inline(always)]
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl ::core::ops::BitOrAssign for SDL_GPUBufferUsageFlags {
    #[inline(always)]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl ::core::ops::BitXor for SDL_GPUBufferUsageFlags {
    type Output = Self;

    #[inline(always)]
    fn bitxor(self, rhs: Self) -> Self::Output {
        Self(self.0 ^ rhs.0)
    }
}

impl ::core::ops::BitXorAssign for SDL_GPUBufferUsageFlags {
    #[inline(always)]
    fn bitxor_assign(&mut self, rhs: Self) {
        self.0 ^= rhs.0;
    }
}

impl ::core::ops::Not for SDL_GPUBufferUsageFlags {
    type Output = Self;

    #[inline(always)]
    fn not(self) -> Self::Output {
        Self(!self.0)
    }
}

impl SDL_GPUBufferUsageFlags {
    /// Buffer is a vertex buffer.
    pub const VERTEX: Self = Self((1_u32 as Uint32));
    /// Buffer is an index buffer.
    pub const INDEX: Self = Self((2_u32 as Uint32));
    /// Buffer is an indirect buffer.
    pub const INDIRECT: Self = Self((4_u32 as Uint32));
    /// Buffer supports storage reads in graphics stages.
    pub const GRAPHICS_STORAGE_READ: Self = Self((8_u32 as Uint32));
    /// Buffer supports storage reads in the compute stage.
    pub const COMPUTE_STORAGE_READ: Self = Self((16_u32 as Uint32));
    /// Buffer supports storage writes in the compute stage.
    pub const COMPUTE_STORAGE_WRITE: Self = Self((32_u32 as Uint32));
}

/// Buffer is a vertex buffer.
pub const SDL_GPU_BUFFERUSAGE_VERTEX: SDL_GPUBufferUsageFlags = SDL_GPUBufferUsageFlags::VERTEX;
/// Buffer is an index buffer.
pub const SDL_GPU_BUFFERUSAGE_INDEX: SDL_GPUBufferUsageFlags = SDL_GPUBufferUsageFlags::INDEX;
/// Buffer is an indirect buffer.
pub const SDL_GPU_BUFFERUSAGE_INDIRECT: SDL_GPUBufferUsageFlags = SDL_GPUBufferUsageFlags::INDIRECT;
/// Buffer supports storage reads in graphics stages.
pub const SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ: SDL_GPUBufferUsageFlags =
    SDL_GPUBufferUsageFlags::GRAPHICS_STORAGE_READ;
/// Buffer supports storage reads in the compute stage.
pub const SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ: SDL_GPUBufferUsageFlags =
    SDL_GPUBufferUsageFlags::COMPUTE_STORAGE_READ;
/// Buffer supports storage writes in the compute stage.
pub const SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_WRITE: SDL_GPUBufferUsageFlags =
    SDL_GPUBufferUsageFlags::COMPUTE_STORAGE_WRITE;

impl SDL_GPUBufferUsageFlags {
    /// Initialize a `SDL_GPUBufferUsageFlags` from a raw value.
    #[inline(always)]
    pub const fn new(value: Uint32) -> Self {
        Self(value)
    }
}

impl SDL_GPUBufferUsageFlags {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> Uint32 {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_GPUBufferUsageFlags {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::gpu::METADATA_SDL_GPUBufferUsageFlags;
}

/// Specifies how a transfer buffer is intended to be used by the client.
///
/// Note that mapping and copying FROM an upload transfer buffer or TO a
/// download transfer buffer is undefined behavior.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_CreateGPUTransferBuffer`]
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`UPLOAD`](SDL_GPUTransferBufferUsage::UPLOAD) | [`SDL_GPU_TRANSFERBUFFERUSAGE_UPLOAD`] | |
/// | [`DOWNLOAD`](SDL_GPUTransferBufferUsage::DOWNLOAD) | [`SDL_GPU_TRANSFERBUFFERUSAGE_DOWNLOAD`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_GPUTransferBufferUsage(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_GPUTransferBufferUsage {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_GPUTransferBufferUsage> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_GPUTransferBufferUsage) -> bool {
        self == &other.0
    }
}

impl From<SDL_GPUTransferBufferUsage> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_GPUTransferBufferUsage) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_GPUTransferBufferUsage {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::UPLOAD => "SDL_GPU_TRANSFERBUFFERUSAGE_UPLOAD",
            Self::DOWNLOAD => "SDL_GPU_TRANSFERBUFFERUSAGE_DOWNLOAD",

            _ => return write!(f, "SDL_GPUTransferBufferUsage({})", self.0),
        })
    }
}

impl SDL_GPUTransferBufferUsage {
    pub const UPLOAD: Self = Self((0 as ::core::ffi::c_int));
    pub const DOWNLOAD: Self = Self((1 as ::core::ffi::c_int));
}

pub const SDL_GPU_TRANSFERBUFFERUSAGE_UPLOAD: SDL_GPUTransferBufferUsage =
    SDL_GPUTransferBufferUsage::UPLOAD;
pub const SDL_GPU_TRANSFERBUFFERUSAGE_DOWNLOAD: SDL_GPUTransferBufferUsage =
    SDL_GPUTransferBufferUsage::DOWNLOAD;

impl SDL_GPUTransferBufferUsage {
    /// Initialize a `SDL_GPUTransferBufferUsage` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_GPUTransferBufferUsage {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_GPUTransferBufferUsage {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::gpu::METADATA_SDL_GPUTransferBufferUsage;
}

/// Specifies which stage a shader program corresponds to.
///
/// ## Availability
/// This enum is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_CreateGPUShader`]
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`VERTEX`](SDL_GPUShaderStage::VERTEX) | [`SDL_GPU_SHADERSTAGE_VERTEX`] | |
/// | [`FRAGMENT`](SDL_GPUShaderStage::FRAGMENT) | [`SDL_GPU_SHADERSTAGE_FRAGMENT`] | |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SDL_GPUShaderStage(pub ::core::ffi::c_int);

impl ::core::cmp::PartialEq<::core::ffi::c_int> for SDL_GPUShaderStage {
    #[inline(always)]
    fn eq(&self, other: &::core::ffi::c_int) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_GPUShaderStage> for ::core::ffi::c_int {
    #[inline(always)]
    fn eq(&self, other: &SDL_GPUShaderStage) -> bool {
        self == &other.0
    }
}

impl From<SDL_GPUShaderStage> for ::core::ffi::c_int {
    #[inline(always)]
    fn from(value: SDL_GPUShaderStage) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_GPUShaderStage {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        #[allow(unreachable_patterns)]
        f.write_str(match *self {
            Self::VERTEX => "SDL_GPU_SHADERSTAGE_VERTEX",
            Self::FRAGMENT => "SDL_GPU_SHADERSTAGE_FRAGMENT",

            _ => return write!(f, "SDL_GPUShaderStage({})", self.0),
        })
    }
}

impl SDL_GPUShaderStage {
    pub const VERTEX: Self = Self((0 as ::core::ffi::c_int));
    pub const FRAGMENT: Self = Self((1 as ::core::ffi::c_int));
}

pub const SDL_GPU_SHADERSTAGE_VERTEX: SDL_GPUShaderStage = SDL_GPUShaderStage::VERTEX;
pub const SDL_GPU_SHADERSTAGE_FRAGMENT: SDL_GPUShaderStage = SDL_GPUShaderStage::FRAGMENT;

impl SDL_GPUShaderStage {
    /// Initialize a `SDL_GPUShaderStage` from a raw value.
    #[inline(always)]
    pub const fn new(value: ::core::ffi::c_int) -> Self {
        Self(value)
    }
}

impl SDL_GPUShaderStage {
    /// Get a copy of the inner raw value.
    #[inline(always)]
    pub const fn value(&self) -> ::core::ffi::c_int {
        self.0
    }
}

#[cfg(feature = "metadata")]
impl sdl3_sys::metadata::GroupMetadata for SDL_GPUShaderStage {
    const GROUP_METADATA: &'static sdl3_sys::metadata::Group =
        &crate::metadata::gpu::METADATA_SDL_GPUShaderStage;
}

/// Specifies the format of shader code.
///
/// Each format corresponds to a specific backend that accepts it.
///
/// ## Availability
/// This datatype is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_CreateGPUShader`]
///
/// ## Known values (`sdl3-sys`)
/// | Associated constant | Global constant | Description |
/// | ------------------- | --------------- | ----------- |
/// | [`INVALID`](SDL_GPUShaderFormat::INVALID) | [`SDL_GPU_SHADERFORMAT_INVALID`] | |
/// | [`PRIVATE`](SDL_GPUShaderFormat::PRIVATE) | [`SDL_GPU_SHADERFORMAT_PRIVATE`] | Shaders for NDA'd platforms. |
/// | [`SPIRV`](SDL_GPUShaderFormat::SPIRV) | [`SDL_GPU_SHADERFORMAT_SPIRV`] | SPIR-V shaders for Vulkan. |
/// | [`DXBC`](SDL_GPUShaderFormat::DXBC) | [`SDL_GPU_SHADERFORMAT_DXBC`] | DXBC SM5_1 shaders for D3D12. |
/// | [`DXIL`](SDL_GPUShaderFormat::DXIL) | [`SDL_GPU_SHADERFORMAT_DXIL`] | DXIL SM6_0 shaders for D3D12. |
/// | [`MSL`](SDL_GPUShaderFormat::MSL) | [`SDL_GPU_SHADERFORMAT_MSL`] | MSL shaders for Metal. |
/// | [`METALLIB`](SDL_GPUShaderFormat::METALLIB) | [`SDL_GPU_SHADERFORMAT_METALLIB`] | Precompiled metallib shaders for Metal. |
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct SDL_GPUShaderFormat(pub Uint32);

impl ::core::cmp::PartialEq<Uint32> for SDL_GPUShaderFormat {
    #[inline(always)]
    fn eq(&self, other: &Uint32) -> bool {
        &self.0 == other
    }
}

impl ::core::cmp::PartialEq<SDL_GPUShaderFormat> for Uint32 {
    #[inline(always)]
    fn eq(&self, other: &SDL_GPUShaderFormat) -> bool {
        self == &other.0
    }
}

impl From<SDL_GPUShaderFormat> for Uint32 {
    #[inline(always)]
    fn from(value: SDL_GPUShaderFormat) -> Self {
        value.0
    }
}

#[cfg(feature = "debug-impls")]
impl ::core::fmt::Debug for SDL_GPUShaderFormat {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        let mut first = true;
        let all_bits = 0;
        write!(f, "SDL_GPUShaderFormat(")?;
        let all_bits = all_bits | Self::INVALID.0;
        if (Self::INVALID != 0 || self.0 == 0) && *self & Self::INVALID == Self::INVALID {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "INVALID")?;
        }
        let all_bits = all_bits | Self::PRIVATE.0;
        if (Self::PRIVATE != 0 || self.0 == 0) && *self & Self::PRIVATE == Self::PRIVATE {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "PRIVATE")?;
        }
        let all_bits = all_bits | Self::SPIRV.0;
        if (Self::SPIRV != 0 || self.0 == 0) && *self & Self::SPIRV == Self::SPIRV {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "SPIRV")?;
        }
        let all_bits = all_bits | Self::DXBC.0;
        if (Self::DXBC != 0 || self.0 == 0) && *self & Self::DXBC == Self::DXBC {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "DXBC")?;
        }
        let all_bits = all_bits | Self::DXIL.0;
        if (Self::DXIL != 0 || self.0 == 0) && *self & Self::DXIL == Self::DXIL {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "DXIL")?;
        }
        let all_bits = all_bits | Self::MSL.0;
        if (Self::MSL != 0 || self.0 == 0) && *self & Self::MSL == Self::MSL {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "MSL")?;
        }
        let all_bits = all_bits | Self::METALLIB.0;
        if (Self::METALLIB != 0 || self.0 == 0) && *self & Self::METALLIB == Self::METALLIB {
            if !first {
                write!(f, " | ")?;
            }
            first = false;
            write!(f, "METALLIB")?;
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

impl ::core::ops::BitAnd for SDL_GPUShaderFormat {
    type Output = Self;

    #[inline(always)]
    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl ::core::ops::BitAndAssign for SDL_GPUShaderFormat {
    #[inline(always)]
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl ::core::ops::BitOr for SDL_GPUShaderFormat {
    type Output = Self;

    #[inline(always)]
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl ::core::ops::BitOrAssign for SDL_GPUShaderFormat {
    #[inline(always)]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl ::core::ops::BitXor for SDL_GPUShaderFormat {
    type Output = Self;

    #[inline(always)]
    fn bitxor(self, rhs: Self) -> Self::Output {
        Self(self.0 ^ rhs.0)
    }
}

