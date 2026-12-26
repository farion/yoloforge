unsafe extern "C" {
    /// Convert a bpp value and RGBA masks to an enumerated pixel format.
    ///
    /// This will return [`SDL_PIXELFORMAT_UNKNOWN`] if the conversion wasn't
    /// possible.
    ///
    /// ## Parameters
    /// - `bpp`: a bits per pixel value; usually 15, 16, or 32.
    /// - `Rmask`: the red mask for the format.
    /// - `Gmask`: the green mask for the format.
    /// - `Bmask`: the blue mask for the format.
    /// - `Amask`: the alpha mask for the format.
    ///
    /// ## Return value
    /// Returns the [`SDL_PixelFormat`] value corresponding to the format masks, or
    ///   [`SDL_PIXELFORMAT_UNKNOWN`] if there isn't a match.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetMasksForPixelFormat`]
    pub safe fn SDL_GetPixelFormatForMasks(
        bpp: ::core::ffi::c_int,
        Rmask: Uint32,
        Gmask: Uint32,
        Bmask: Uint32,
        Amask: Uint32,
    ) -> SDL_PixelFormat;
}

unsafe extern "C" {
    /// Create an [`SDL_PixelFormatDetails`] structure corresponding to a pixel format.
    ///
    /// Returned structure may come from a shared global cache (i.e. not newly
    /// allocated), and hence should not be modified, especially the palette. Weird
    /// errors such as `Blit combination not supported` may occur.
    ///
    /// ## Parameters
    /// - `format`: one of the [`SDL_PixelFormat`] values.
    ///
    /// ## Return value
    /// Returns a pointer to a [`SDL_PixelFormatDetails`] structure or NULL on
    ///   failure; call [`SDL_GetError()`] for more information.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    pub fn SDL_GetPixelFormatDetails(format: SDL_PixelFormat) -> *const SDL_PixelFormatDetails;
}

unsafe extern "C" {
    /// Create a palette structure with the specified number of color entries.
    ///
    /// The palette entries are initialized to white.
    ///
    /// ## Parameters
    /// - `ncolors`: represents the number of color entries in the color palette.
    ///
    /// ## Return value
    /// Returns a new [`SDL_Palette`] structure on success or NULL on failure (e.g. if
    ///   there wasn't enough memory); call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_DestroyPalette`]
    /// - [`SDL_SetPaletteColors`]
    /// - [`SDL_SetSurfacePalette`]
    pub fn SDL_CreatePalette(ncolors: ::core::ffi::c_int) -> *mut SDL_Palette;
}

unsafe extern "C" {
    /// Set a range of colors in a palette.
    ///
    /// ## Parameters
    /// - `palette`: the [`SDL_Palette`] structure to modify.
    /// - `colors`: an array of [`SDL_Color`] structures to copy into the palette.
    /// - `firstcolor`: the index of the first palette entry to modify.
    /// - `ncolors`: the number of entries to modify.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread, as long as
    ///   the palette is not modified or destroyed in another thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    pub fn SDL_SetPaletteColors(
        palette: *mut SDL_Palette,
        colors: *const SDL_Color,
        firstcolor: ::core::ffi::c_int,
        ncolors: ::core::ffi::c_int,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Free a palette created with [`SDL_CreatePalette()`].
    ///
    /// ## Parameters
    /// - `palette`: the [`SDL_Palette`] structure to be freed.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread, as long as
    ///   the palette is not modified or destroyed in another thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_CreatePalette`]
    pub fn SDL_DestroyPalette(palette: *mut SDL_Palette);
}

unsafe extern "C" {
    /// Map an RGB triple to an opaque pixel value for a given pixel format.
    ///
    /// This function maps the RGB color value to the specified pixel format and
    /// returns the pixel value best approximating the given RGB color value for
    /// the given pixel format.
    ///
    /// If the format has a palette (8-bit) the index of the closest matching color
    /// in the palette will be returned.
    ///
    /// If the specified pixel format has an alpha component it will be returned as
    /// all 1 bits (fully opaque).
    ///
    /// If the pixel format bpp (color depth) is less than 32-bpp then the unused
    /// upper bits of the return value can safely be ignored (e.g., with a 16-bpp
    /// format the return value can be assigned to a Uint16, and similarly a Uint8
    /// for an 8-bpp format).
    ///
    /// ## Parameters
    /// - `format`: a pointer to [`SDL_PixelFormatDetails`] describing the pixel
    ///   format.
    /// - `palette`: an optional palette for indexed formats, may be NULL.
    /// - `r`: the red component of the pixel in the range 0-255.
    /// - `g`: the green component of the pixel in the range 0-255.
    /// - `b`: the blue component of the pixel in the range 0-255.
    ///
    /// ## Return value
    /// Returns a pixel value.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread, as long as
    ///   the palette is not modified.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetPixelFormatDetails`]
    /// - [`SDL_GetRGB`]
    /// - [`SDL_MapRGBA`]
    /// - [`SDL_MapSurfaceRGB`]
    pub fn SDL_MapRGB(
        format: *const SDL_PixelFormatDetails,
        palette: *const SDL_Palette,
        r: Uint8,
        g: Uint8,
        b: Uint8,
    ) -> Uint32;
}

unsafe extern "C" {
    /// Map an RGBA quadruple to a pixel value for a given pixel format.
    ///
    /// This function maps the RGBA color value to the specified pixel format and
    /// returns the pixel value best approximating the given RGBA color value for
    /// the given pixel format.
    ///
    /// If the specified pixel format has no alpha component the alpha value will
    /// be ignored (as it will be in formats with a palette).
    ///
    /// If the format has a palette (8-bit) the index of the closest matching color
    /// in the palette will be returned.
    ///
    /// If the pixel format bpp (color depth) is less than 32-bpp then the unused
    /// upper bits of the return value can safely be ignored (e.g., with a 16-bpp
    /// format the return value can be assigned to a Uint16, and similarly a Uint8
    /// for an 8-bpp format).
    ///
    /// ## Parameters
    /// - `format`: a pointer to [`SDL_PixelFormatDetails`] describing the pixel
    ///   format.
    /// - `palette`: an optional palette for indexed formats, may be NULL.
    /// - `r`: the red component of the pixel in the range 0-255.
    /// - `g`: the green component of the pixel in the range 0-255.
    /// - `b`: the blue component of the pixel in the range 0-255.
    /// - `a`: the alpha component of the pixel in the range 0-255.
    ///
    /// ## Return value
    /// Returns a pixel value.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread, as long as
    ///   the palette is not modified.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetPixelFormatDetails`]
    /// - [`SDL_GetRGBA`]
    /// - [`SDL_MapRGB`]
    /// - [`SDL_MapSurfaceRGBA`]
    pub fn SDL_MapRGBA(
        format: *const SDL_PixelFormatDetails,
        palette: *const SDL_Palette,
        r: Uint8,
        g: Uint8,
        b: Uint8,
        a: Uint8,
    ) -> Uint32;
}

unsafe extern "C" {
    /// Get RGB values from a pixel in the specified format.
    ///
    /// This function uses the entire 8-bit \[0..255\] range when converting color
    /// components from pixel formats with less than 8-bits per RGB component
    /// (e.g., a completely white pixel in 16-bit RGB565 format would return [0xff,
    /// 0xff, 0xff\] not \[0xf8, 0xfc, 0xf8\]).
    ///
    /// ## Parameters
    /// - `pixelvalue`: a pixel value.
    /// - `format`: a pointer to [`SDL_PixelFormatDetails`] describing the pixel
    ///   format.
    /// - `palette`: an optional palette for indexed formats, may be NULL.
    /// - `r`: a pointer filled in with the red component, may be NULL.
    /// - `g`: a pointer filled in with the green component, may be NULL.
    /// - `b`: a pointer filled in with the blue component, may be NULL.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread, as long as
    ///   the palette is not modified.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetPixelFormatDetails`]
    /// - [`SDL_GetRGBA`]
    /// - [`SDL_MapRGB`]
    /// - [`SDL_MapRGBA`]
    pub fn SDL_GetRGB(
        pixelvalue: Uint32,
        format: *const SDL_PixelFormatDetails,
        palette: *const SDL_Palette,
        r: *mut Uint8,
        g: *mut Uint8,
        b: *mut Uint8,
    );
}

unsafe extern "C" {
    /// Get RGBA values from a pixel in the specified format.
    ///
    /// This function uses the entire 8-bit \[0..255\] range when converting color
    /// components from pixel formats with less than 8-bits per RGB component
    /// (e.g., a completely white pixel in 16-bit RGB565 format would return [0xff,
    /// 0xff, 0xff\] not \[0xf8, 0xfc, 0xf8\]).
    ///
    /// If the surface has no alpha component, the alpha will be returned as 0xff
    /// (100% opaque).
    ///
    /// ## Parameters
    /// - `pixelvalue`: a pixel value.
    /// - `format`: a pointer to [`SDL_PixelFormatDetails`] describing the pixel
    ///   format.
    /// - `palette`: an optional palette for indexed formats, may be NULL.
    /// - `r`: a pointer filled in with the red component, may be NULL.
    /// - `g`: a pointer filled in with the green component, may be NULL.
    /// - `b`: a pointer filled in with the blue component, may be NULL.
    /// - `a`: a pointer filled in with the alpha component, may be NULL.
    ///
    /// ## Thread safety
    /// It is safe to call this function from any thread, as long as
    ///   the palette is not modified.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetPixelFormatDetails`]
    /// - [`SDL_GetRGB`]
    /// - [`SDL_MapRGB`]
    /// - [`SDL_MapRGBA`]
    pub fn SDL_GetRGBA(
        pixelvalue: Uint32,
        format: *const SDL_PixelFormatDetails,
        palette: *const SDL_Palette,
        r: *mut Uint8,
        g: *mut Uint8,
        b: *mut Uint8,
        a: *mut Uint8,
    );
}

#[cfg(doc)]
use crate::everything::*;
