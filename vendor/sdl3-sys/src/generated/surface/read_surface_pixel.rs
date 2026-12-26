unsafe extern "C" {
    /// Retrieves a single pixel from a surface.
    ///
    /// This function prioritizes correctness over speed: it is suitable for unit
    /// tests, but is not intended for use in a game engine.
    ///
    /// Like [`SDL_GetRGBA`], this uses the entire 0..255 range when converting color
    /// components from pixel formats with less than 8 bits per RGB component.
    ///
    /// ## Parameters
    /// - `surface`: the surface to read.
    /// - `x`: the horizontal coordinate, 0 <= x < width.
    /// - `y`: the vertical coordinate, 0 <= y < height.
    /// - `r`: a pointer filled in with the red channel, 0-255, or NULL to ignore
    ///   this channel.
    /// - `g`: a pointer filled in with the green channel, 0-255, or NULL to
    ///   ignore this channel.
    /// - `b`: a pointer filled in with the blue channel, 0-255, or NULL to
    ///   ignore this channel.
    /// - `a`: a pointer filled in with the alpha channel, 0-255, or NULL to
    ///   ignore this channel.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function can be called on different threads with
    ///   different surfaces.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    pub fn SDL_ReadSurfacePixel(
        surface: *mut SDL_Surface,
        x: ::core::ffi::c_int,
        y: ::core::ffi::c_int,
        r: *mut Uint8,
        g: *mut Uint8,
        b: *mut Uint8,
        a: *mut Uint8,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Retrieves a single pixel from a surface.
    ///
    /// This function prioritizes correctness over speed: it is suitable for unit
    /// tests, but is not intended for use in a game engine.
    ///
    /// ## Parameters
    /// - `surface`: the surface to read.
    /// - `x`: the horizontal coordinate, 0 <= x < width.
    /// - `y`: the vertical coordinate, 0 <= y < height.
    /// - `r`: a pointer filled in with the red channel, normally in the range
    ///   0-1, or NULL to ignore this channel.
    /// - `g`: a pointer filled in with the green channel, normally in the range
    ///   0-1, or NULL to ignore this channel.
    /// - `b`: a pointer filled in with the blue channel, normally in the range
    ///   0-1, or NULL to ignore this channel.
    /// - `a`: a pointer filled in with the alpha channel, normally in the range
    ///   0-1, or NULL to ignore this channel.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function can be called on different threads with
    ///   different surfaces.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    pub fn SDL_ReadSurfacePixelFloat(
        surface: *mut SDL_Surface,
        x: ::core::ffi::c_int,
        y: ::core::ffi::c_int,
        r: *mut ::core::ffi::c_float,
        g: *mut ::core::ffi::c_float,
        b: *mut ::core::ffi::c_float,
        a: *mut ::core::ffi::c_float,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Writes a single pixel to a surface.
    ///
    /// This function prioritizes correctness over speed: it is suitable for unit
    /// tests, but is not intended for use in a game engine.
    ///
    /// Like [`SDL_MapRGBA`], this uses the entire 0..255 range when converting color
    /// components from pixel formats with less than 8 bits per RGB component.
    ///
    /// ## Parameters
    /// - `surface`: the surface to write.
    /// - `x`: the horizontal coordinate, 0 <= x < width.
    /// - `y`: the vertical coordinate, 0 <= y < height.
    /// - `r`: the red channel value, 0-255.
    /// - `g`: the green channel value, 0-255.
    /// - `b`: the blue channel value, 0-255.
    /// - `a`: the alpha channel value, 0-255.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function can be called on different threads with
    ///   different surfaces.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    pub fn SDL_WriteSurfacePixel(
        surface: *mut SDL_Surface,
        x: ::core::ffi::c_int,
        y: ::core::ffi::c_int,
        r: Uint8,
        g: Uint8,
        b: Uint8,
        a: Uint8,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Writes a single pixel to a surface.
    ///
    /// This function prioritizes correctness over speed: it is suitable for unit
    /// tests, but is not intended for use in a game engine.
    ///
    /// ## Parameters
    /// - `surface`: the surface to write.
    /// - `x`: the horizontal coordinate, 0 <= x < width.
    /// - `y`: the vertical coordinate, 0 <= y < height.
    /// - `r`: the red channel value, normally in the range 0-1.
    /// - `g`: the green channel value, normally in the range 0-1.
    /// - `b`: the blue channel value, normally in the range 0-1.
    /// - `a`: the alpha channel value, normally in the range 0-1.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function can be called on different threads with
    ///   different surfaces.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    pub fn SDL_WriteSurfacePixelFloat(
        surface: *mut SDL_Surface,
        x: ::core::ffi::c_int,
        y: ::core::ffi::c_int,
        r: ::core::ffi::c_float,
        g: ::core::ffi::c_float,
        b: ::core::ffi::c_float,
        a: ::core::ffi::c_float,
    ) -> ::core::primitive::bool;
}

#[cfg(doc)]
use crate::everything::*;
