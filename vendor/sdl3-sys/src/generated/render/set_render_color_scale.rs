unsafe extern "C" {
    /// Set the color scale used for render operations.
    ///
    /// The color scale is an additional scale multiplied into the pixel color
    /// value while rendering. This can be used to adjust the brightness of colors
    /// during HDR rendering, or changing HDR video brightness when playing on an
    /// SDR display.
    ///
    /// The color scale does not affect the alpha channel, only the color
    /// brightness.
    ///
    /// ## Parameters
    /// - `renderer`: the rendering context.
    /// - `scale`: the color scale value.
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
    /// - [`SDL_GetRenderColorScale`]
    pub fn SDL_SetRenderColorScale(
        renderer: *mut SDL_Renderer,
        scale: ::core::ffi::c_float,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Get the color scale used for render operations.
    ///
    /// ## Parameters
    /// - `renderer`: the rendering context.
    /// - `scale`: a pointer filled in with the current color scale value.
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
    /// - [`SDL_SetRenderColorScale`]
    pub fn SDL_GetRenderColorScale(
        renderer: *mut SDL_Renderer,
        scale: *mut ::core::ffi::c_float,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Set the blend mode used for drawing operations (Fill and Line).
    ///
    /// If the blend mode is not supported, the closest supported mode is chosen.
    ///
    /// ## Parameters
    /// - `renderer`: the rendering context.
    /// - `blendMode`: the [`SDL_BlendMode`] to use for blending.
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
    /// - [`SDL_GetRenderDrawBlendMode`]
    pub fn SDL_SetRenderDrawBlendMode(
        renderer: *mut SDL_Renderer,
        blendMode: SDL_BlendMode,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Get the blend mode used for drawing operations.
    ///
    /// ## Parameters
    /// - `renderer`: the rendering context.
    /// - `blendMode`: a pointer filled in with the current [`SDL_BlendMode`].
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
    /// - [`SDL_SetRenderDrawBlendMode`]
    pub fn SDL_GetRenderDrawBlendMode(
        renderer: *mut SDL_Renderer,
        blendMode: *mut SDL_BlendMode,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Clear the current rendering target with the drawing color.
    ///
    /// This function clears the entire rendering target, ignoring the viewport and
    /// the clip rectangle. Note, that clearing will also set/fill all pixels of
    /// the rendering target to current renderer draw color, so make sure to invoke
    /// [`SDL_SetRenderDrawColor()`] when needed.
    ///
    /// ## Parameters
    /// - `renderer`: the rendering context.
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
    /// - [`SDL_SetRenderDrawColor`]
    pub fn SDL_RenderClear(renderer: *mut SDL_Renderer) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Draw a point on the current rendering target at subpixel precision.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should draw a point.
    /// - `x`: the x coordinate of the point.
    /// - `y`: the y coordinate of the point.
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
    /// - [`SDL_RenderPoints`]
    pub fn SDL_RenderPoint(
        renderer: *mut SDL_Renderer,
        x: ::core::ffi::c_float,
        y: ::core::ffi::c_float,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Draw multiple points on the current rendering target at subpixel precision.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should draw multiple points.
    /// - `points`: the points to draw.
    /// - `count`: the number of points to draw.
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
    /// - [`SDL_RenderPoint`]
    pub fn SDL_RenderPoints(
        renderer: *mut SDL_Renderer,
        points: *const SDL_FPoint,
        count: ::core::ffi::c_int,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Draw a line on the current rendering target at subpixel precision.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should draw a line.
    /// - `x1`: the x coordinate of the start point.
    /// - `y1`: the y coordinate of the start point.
    /// - `x2`: the x coordinate of the end point.
    /// - `y2`: the y coordinate of the end point.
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
    /// - [`SDL_RenderLines`]
    pub fn SDL_RenderLine(
        renderer: *mut SDL_Renderer,
        x1: ::core::ffi::c_float,
        y1: ::core::ffi::c_float,
        x2: ::core::ffi::c_float,
        y2: ::core::ffi::c_float,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Draw a series of connected lines on the current rendering target at
    /// subpixel precision.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should draw multiple lines.
    /// - `points`: the points along the lines.
    /// - `count`: the number of points, drawing count-1 lines.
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
    /// - [`SDL_RenderLine`]
    pub fn SDL_RenderLines(
        renderer: *mut SDL_Renderer,
        points: *const SDL_FPoint,
        count: ::core::ffi::c_int,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Draw a rectangle on the current rendering target at subpixel precision.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should draw a rectangle.
    /// - `rect`: a pointer to the destination rectangle, or NULL to outline the
    ///   entire rendering target.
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
    /// - [`SDL_RenderRects`]
    pub fn SDL_RenderRect(
        renderer: *mut SDL_Renderer,
        rect: *const SDL_FRect,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Draw some number of rectangles on the current rendering target at subpixel
    /// precision.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should draw multiple rectangles.
    /// - `rects`: a pointer to an array of destination rectangles.
    /// - `count`: the number of rectangles.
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
    /// - [`SDL_RenderRect`]
    pub fn SDL_RenderRects(
        renderer: *mut SDL_Renderer,
        rects: *const SDL_FRect,
        count: ::core::ffi::c_int,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Fill a rectangle on the current rendering target with the drawing color at
    /// subpixel precision.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should fill a rectangle.
    /// - `rect`: a pointer to the destination rectangle, or NULL for the entire
    ///   rendering target.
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
    /// - [`SDL_RenderFillRects`]
    pub fn SDL_RenderFillRect(
        renderer: *mut SDL_Renderer,
        rect: *const SDL_FRect,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Fill some number of rectangles on the current rendering target with the
    /// drawing color at subpixel precision.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should fill multiple rectangles.
    /// - `rects`: a pointer to an array of destination rectangles.
    /// - `count`: the number of rectangles.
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
    /// - [`SDL_RenderFillRect`]
    pub fn SDL_RenderFillRects(
        renderer: *mut SDL_Renderer,
        rects: *const SDL_FRect,
        count: ::core::ffi::c_int,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Copy a portion of the texture to the current rendering target at subpixel
    /// precision.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should copy parts of a texture.
    /// - `texture`: the source texture.
    /// - `srcrect`: a pointer to the source rectangle, or NULL for the entire
    ///   texture.
    /// - `dstrect`: a pointer to the destination rectangle, or NULL for the
    ///   entire rendering target.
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
    /// - [`SDL_RenderTextureRotated`]
    /// - [`SDL_RenderTextureTiled`]
    pub fn SDL_RenderTexture(
        renderer: *mut SDL_Renderer,
        texture: *mut SDL_Texture,
        srcrect: *const SDL_FRect,
        dstrect: *const SDL_FRect,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Copy a portion of the source texture to the current rendering target, with
    /// rotation and flipping, at subpixel precision.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should copy parts of a texture.
    /// - `texture`: the source texture.
    /// - `srcrect`: a pointer to the source rectangle, or NULL for the entire
    ///   texture.
    /// - `dstrect`: a pointer to the destination rectangle, or NULL for the
    ///   entire rendering target.
    /// - `angle`: an angle in degrees that indicates the rotation that will be
    ///   applied to dstrect, rotating it in a clockwise direction.
    /// - `center`: a pointer to a point indicating the point around which
    ///   dstrect will be rotated (if NULL, rotation will be done
    ///   around dstrect.w/2, dstrect.h/2).
    /// - `flip`: an [`SDL_FlipMode`] value stating which flipping actions should be
    ///   performed on the texture.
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
    /// - [`SDL_RenderTexture`]
    pub fn SDL_RenderTextureRotated(
        renderer: *mut SDL_Renderer,
        texture: *mut SDL_Texture,
        srcrect: *const SDL_FRect,
        dstrect: *const SDL_FRect,
        angle: ::core::ffi::c_double,
        center: *const SDL_FPoint,
        flip: SDL_FlipMode,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Copy a portion of the source texture to the current rendering target, with
    /// affine transform, at subpixel precision.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should copy parts of a texture.
    /// - `texture`: the source texture.
    /// - `srcrect`: a pointer to the source rectangle, or NULL for the entire
    ///   texture.
    /// - `origin`: a pointer to a point indicating where the top-left corner of
    ///   srcrect should be mapped to, or NULL for the rendering
    ///   target's origin.
    /// - `right`: a pointer to a point indicating where the top-right corner of
    ///   srcrect should be mapped to, or NULL for the rendering
    ///   target's top-right corner.
    /// - `down`: a pointer to a point indicating where the bottom-left corner of
    ///   srcrect should be mapped to, or NULL for the rendering target's
    ///   bottom-left corner.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// You may only call this function from the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_RenderTexture`]
    pub fn SDL_RenderTextureAffine(
        renderer: *mut SDL_Renderer,
        texture: *mut SDL_Texture,
        srcrect: *const SDL_FRect,
        origin: *const SDL_FPoint,
        right: *const SDL_FPoint,
        down: *const SDL_FPoint,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Tile a portion of the texture to the current rendering target at subpixel
    /// precision.
    ///
    /// The pixels in `srcrect` will be repeated as many times as needed to
    /// completely fill `dstrect`.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should copy parts of a texture.
    /// - `texture`: the source texture.
    /// - `srcrect`: a pointer to the source rectangle, or NULL for the entire
    ///   texture.
    /// - `scale`: the scale used to transform srcrect into the destination
    ///   rectangle, e.g. a 32x32 texture with a scale of 2 would fill
    ///   64x64 tiles.
    /// - `dstrect`: a pointer to the destination rectangle, or NULL for the
    ///   entire rendering target.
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
    /// - [`SDL_RenderTexture`]
    pub fn SDL_RenderTextureTiled(
        renderer: *mut SDL_Renderer,
        texture: *mut SDL_Texture,
        srcrect: *const SDL_FRect,
        scale: ::core::ffi::c_float,
        dstrect: *const SDL_FRect,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Perform a scaled copy using the 9-grid algorithm to the current rendering
    /// target at subpixel precision.
    ///
    /// The pixels in the texture are split into a 3x3 grid, using the different
    /// corner sizes for each corner, and the sides and center making up the
    /// remaining pixels. The corners are then scaled using `scale` and fit into
    /// the corners of the destination rectangle. The sides and center are then
    /// stretched into place to cover the remaining destination rectangle.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should copy parts of a texture.
    /// - `texture`: the source texture.
    /// - `srcrect`: the [`SDL_Rect`] structure representing the rectangle to be used
    ///   for the 9-grid, or NULL to use the entire texture.
    /// - `left_width`: the width, in pixels, of the left corners in `srcrect`.
    /// - `right_width`: the width, in pixels, of the right corners in `srcrect`.
    /// - `top_height`: the height, in pixels, of the top corners in `srcrect`.
    /// - `bottom_height`: the height, in pixels, of the bottom corners in
    ///   `srcrect`.
    /// - `scale`: the scale used to transform the corner of `srcrect` into the
    ///   corner of `dstrect`, or 0.0f for an unscaled copy.
    /// - `dstrect`: a pointer to the destination rectangle, or NULL for the
    ///   entire rendering target.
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
    /// - [`SDL_RenderTexture`]
    /// - [`SDL_RenderTexture9GridTiled`]
    pub fn SDL_RenderTexture9Grid(
        renderer: *mut SDL_Renderer,
        texture: *mut SDL_Texture,
        srcrect: *const SDL_FRect,
        left_width: ::core::ffi::c_float,
        right_width: ::core::ffi::c_float,
        top_height: ::core::ffi::c_float,
        bottom_height: ::core::ffi::c_float,
        scale: ::core::ffi::c_float,
        dstrect: *const SDL_FRect,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Perform a scaled copy using the 9-grid algorithm to the current rendering
    /// target at subpixel precision.
    ///
    /// The pixels in the texture are split into a 3x3 grid, using the different
    /// corner sizes for each corner, and the sides and center making up the
    /// remaining pixels. The corners are then scaled using `scale` and fit into
    /// the corners of the destination rectangle. The sides and center are then
    /// tiled into place to cover the remaining destination rectangle.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should copy parts of a texture.
    /// - `texture`: the source texture.
    /// - `srcrect`: the [`SDL_Rect`] structure representing the rectangle to be used
    ///   for the 9-grid, or NULL to use the entire texture.
    /// - `left_width`: the width, in pixels, of the left corners in `srcrect`.
    /// - `right_width`: the width, in pixels, of the right corners in `srcrect`.
    /// - `top_height`: the height, in pixels, of the top corners in `srcrect`.
    /// - `bottom_height`: the height, in pixels, of the bottom corners in
    ///   `srcrect`.
    /// - `scale`: the scale used to transform the corner of `srcrect` into the
    ///   corner of `dstrect`, or 0.0f for an unscaled copy.
    /// - `dstrect`: a pointer to the destination rectangle, or NULL for the
    ///   entire rendering target.
    /// - `tileScale`: the scale used to transform the borders and center of
    ///   `srcrect` into the borders and middle of `dstrect`, or
    ///   1.0f for an unscaled copy.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.4.0.
    ///
    /// ## See also
    /// - [`SDL_RenderTexture`]
    /// - [`SDL_RenderTexture9Grid`]
    pub fn SDL_RenderTexture9GridTiled(
        renderer: *mut SDL_Renderer,
        texture: *mut SDL_Texture,
        srcrect: *const SDL_FRect,
        left_width: ::core::ffi::c_float,
        right_width: ::core::ffi::c_float,
        top_height: ::core::ffi::c_float,
        bottom_height: ::core::ffi::c_float,
        scale: ::core::ffi::c_float,
        dstrect: *const SDL_FRect,
        tileScale: ::core::ffi::c_float,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Render a list of triangles, optionally using a texture and indices into the
    /// vertex array Color and alpha modulation is done per vertex
    /// ([`SDL_SetTextureColorMod`] and [`SDL_SetTextureAlphaMod`] are ignored).
    ///
    /// ## Parameters
    /// - `renderer`: the rendering context.
    /// - `texture`: (optional) The SDL texture to use.
    /// - `vertices`: vertices.
    /// - `num_vertices`: number of vertices.
    /// - `indices`: (optional) An array of integer indices into the 'vertices'
    ///   array, if NULL all vertices will be rendered in sequential
    ///   order.
    /// - `num_indices`: number of indices.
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
    /// - [`SDL_RenderGeometryRaw`]
    /// - [`SDL_SetRenderTextureAddressMode`]
    pub fn SDL_RenderGeometry(
        renderer: *mut SDL_Renderer,
        texture: *mut SDL_Texture,
        vertices: *const SDL_Vertex,
        num_vertices: ::core::ffi::c_int,
        indices: *const ::core::ffi::c_int,
        num_indices: ::core::ffi::c_int,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Render a list of triangles, optionally using a texture and indices into the
    /// vertex arrays Color and alpha modulation is done per vertex
    /// ([`SDL_SetTextureColorMod`] and [`SDL_SetTextureAlphaMod`] are ignored).
    ///
    /// ## Parameters
    /// - `renderer`: the rendering context.
    /// - `texture`: (optional) The SDL texture to use.
    /// - `xy`: vertex positions.
    /// - `xy_stride`: byte size to move from one element to the next element.
    /// - `color`: vertex colors (as [`SDL_FColor`]).
    /// - `color_stride`: byte size to move from one element to the next element.
    /// - `uv`: vertex normalized texture coordinates.
    /// - `uv_stride`: byte size to move from one element to the next element.
    /// - `num_vertices`: number of vertices.
    /// - `indices`: (optional) An array of indices into the 'vertices' arrays,
    ///   if NULL all vertices will be rendered in sequential order.
    /// - `num_indices`: number of indices.
    /// - `size_indices`: index size: 1 (byte), 2 (short), 4 (int).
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
    /// - [`SDL_RenderGeometry`]
    /// - [`SDL_SetRenderTextureAddressMode`]
    pub fn SDL_RenderGeometryRaw(
        renderer: *mut SDL_Renderer,
        texture: *mut SDL_Texture,
        xy: *const ::core::ffi::c_float,
        xy_stride: ::core::ffi::c_int,
        color: *const SDL_FColor,
        color_stride: ::core::ffi::c_int,
        uv: *const ::core::ffi::c_float,
        uv_stride: ::core::ffi::c_int,
        num_vertices: ::core::ffi::c_int,
        indices: *const ::core::ffi::c_void,
        num_indices: ::core::ffi::c_int,
        size_indices: ::core::ffi::c_int,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Set the texture addressing mode used in [`SDL_RenderGeometry()`].
    ///
    /// ## Parameters
    /// - `renderer`: the rendering context.
    /// - `u_mode`: the [`SDL_TextureAddressMode`] to use for horizontal texture
    ///   coordinates in [`SDL_RenderGeometry()`].
    /// - `v_mode`: the [`SDL_TextureAddressMode`] to use for vertical texture
    ///   coordinates in [`SDL_RenderGeometry()`].
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.4.0.
    ///
    /// ## See also
    /// - [`SDL_RenderGeometry`]
    /// - [`SDL_RenderGeometryRaw`]
    /// - [`SDL_GetRenderTextureAddressMode`]
    pub fn SDL_SetRenderTextureAddressMode(
        renderer: *mut SDL_Renderer,
        u_mode: SDL_TextureAddressMode,
        v_mode: SDL_TextureAddressMode,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Get the texture addressing mode used in [`SDL_RenderGeometry()`].
    ///
    /// ## Parameters
    /// - `renderer`: the rendering context.
    /// - `u_mode`: a pointer filled in with the [`SDL_TextureAddressMode`] to use
    ///   for horizontal texture coordinates in [`SDL_RenderGeometry()`],
    ///   may be NULL.
    /// - `v_mode`: a pointer filled in with the [`SDL_TextureAddressMode`] to use
    ///   for vertical texture coordinates in [`SDL_RenderGeometry()`], may
    ///   be NULL.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.4.0.
    ///
    /// ## See also
    /// - [`SDL_SetRenderTextureAddressMode`]
    pub fn SDL_GetRenderTextureAddressMode(
        renderer: *mut SDL_Renderer,
        u_mode: *mut SDL_TextureAddressMode,
        v_mode: *mut SDL_TextureAddressMode,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Read pixels from the current rendering target.
    ///
    /// The returned surface contains pixels inside the desired area clipped to the
    /// current viewport, and should be freed with [`SDL_DestroySurface()`].
    ///
    /// Note that this returns the actual pixels on the screen, so if you are using
    /// logical presentation you should use [`SDL_GetRenderLogicalPresentationRect()`]
    /// to get the area containing your content.
    ///
    /// **WARNING**: This is a very slow operation, and should not be used
    /// frequently. If you're using this on the main rendering target, it should be
    /// called after rendering and before [`SDL_RenderPresent()`].
    ///
    /// ## Parameters
    /// - `renderer`: the rendering context.
    /// - `rect`: an [`SDL_Rect`] structure representing the area to read, which will
    ///   be clipped to the current viewport, or NULL for the entire
    ///   viewport.
    ///
    /// ## Return value
    /// Returns a new [`SDL_Surface`] on success or NULL on failure; call
    ///   [`SDL_GetError()`] for more information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    pub fn SDL_RenderReadPixels(
        renderer: *mut SDL_Renderer,
        rect: *const SDL_Rect,
    ) -> *mut SDL_Surface;
}

unsafe extern "C" {
    /// Update the screen with any rendering performed since the previous call.
    ///
    /// SDL's rendering functions operate on a backbuffer; that is, calling a
    /// rendering function such as [`SDL_RenderLine()`] does not directly put a line on
    /// the screen, but rather updates the backbuffer. As such, you compose your
    /// entire scene and *present* the composed backbuffer to the screen as a
    /// complete picture.
    ///
    /// Therefore, when using SDL's rendering API, one does all drawing intended
    /// for the frame, and then calls this function once per frame to present the
    /// final drawing to the user.
    ///
    /// The backbuffer should be considered invalidated after each present; do not
    /// assume that previous contents will exist between frames. You are strongly
    /// encouraged to call [`SDL_RenderClear()`] to initialize the backbuffer before
    /// starting each new frame's drawing, even if you plan to overwrite every
    /// pixel.
    ///
    /// Please note, that in case of rendering to a texture - there is **no need**
    /// to call [`SDL_RenderPresent`] after drawing needed objects to a texture, and
    /// should not be done; you are only required to change back the rendering
    /// target to default via `SDL_SetRenderTarget(renderer, NULL)` afterwards, as
    /// textures by themselves do not have a concept of backbuffers. Calling
    /// [`SDL_RenderPresent`] while rendering to a texture will fail.
    ///
    /// ## Parameters
    /// - `renderer`: the rendering context.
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
    /// - [`SDL_CreateRenderer`]
    /// - [`SDL_RenderClear`]
    /// - [`SDL_RenderFillRect`]
    /// - [`SDL_RenderFillRects`]
    /// - [`SDL_RenderLine`]
    /// - [`SDL_RenderLines`]
    /// - [`SDL_RenderPoint`]
    /// - [`SDL_RenderPoints`]
    /// - [`SDL_RenderRect`]
    /// - [`SDL_RenderRects`]
    /// - [`SDL_SetRenderDrawBlendMode`]
    /// - [`SDL_SetRenderDrawColor`]
    pub fn SDL_RenderPresent(renderer: *mut SDL_Renderer) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Destroy the specified texture.
    ///
    /// Passing NULL or an otherwise invalid texture will set the SDL error message
    /// to "Invalid texture".
    ///
    /// ## Parameters
    /// - `texture`: the texture to destroy.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_CreateTexture`]
    /// - [`SDL_CreateTextureFromSurface`]
    pub fn SDL_DestroyTexture(texture: *mut SDL_Texture);
}

unsafe extern "C" {
    /// Destroy the rendering context for a window and free all associated
    /// textures.
    ///
    /// This should be called before destroying the associated window.
    ///
    /// ## Parameters
    /// - `renderer`: the rendering context.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_CreateRenderer`]
    pub fn SDL_DestroyRenderer(renderer: *mut SDL_Renderer);
}

unsafe extern "C" {
    /// Force the rendering context to flush any pending commands and state.
    ///
    /// You do not need to (and in fact, shouldn't) call this function unless you
    /// are planning to call into OpenGL/Direct3D/Metal/whatever directly, in
    /// addition to using an [`SDL_Renderer`].
    ///
    /// This is for a very-specific case: if you are using SDL's render API, and
    /// you plan to make OpenGL/D3D/whatever calls in addition to SDL render API
    /// calls. If this applies, you should call this function between calls to
    /// SDL's render API and the low-level API you're using in cooperation.
    ///
    /// In all other cases, you can ignore this function.
    ///
    /// This call makes SDL flush any pending rendering work it was queueing up to
    /// do later in a single batch, and marks any internal cached state as invalid,
    /// so it'll prepare all its state again later, from scratch.
    ///
    /// This means you do not need to save state in your rendering code to protect
    /// the SDL renderer. However, there lots of arbitrary pieces of Direct3D and
    /// OpenGL state that can confuse things; you should use your best judgment and
    /// be prepared to make changes if specific state needs to be protected.
    ///
    /// ## Parameters
    /// - `renderer`: the rendering context.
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
    pub fn SDL_FlushRenderer(renderer: *mut SDL_Renderer) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Get the CAMetalLayer associated with the given Metal renderer.
    ///
    /// This function returns `void *`, so SDL doesn't have to include Metal's
    /// headers, but it can be safely cast to a `CAMetalLayer *`.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer to query.
    ///
    /// ## Return value
    /// Returns a `CAMetalLayer *` on success, or NULL if the renderer isn't a
    ///   Metal renderer.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetRenderMetalCommandEncoder`]
    pub fn SDL_GetRenderMetalLayer(renderer: *mut SDL_Renderer) -> *mut ::core::ffi::c_void;
}

unsafe extern "C" {
    /// Get the Metal command encoder for the current frame.
    ///
    /// This function returns `void *`, so SDL doesn't have to include Metal's
    /// headers, but it can be safely cast to an `id<MTLRenderCommandEncoder>`.
    ///
    /// This will return NULL if Metal refuses to give SDL a drawable to render to,
    /// which might happen if the window is hidden/minimized/offscreen. This
    /// doesn't apply to command encoders for render targets, just the window's
    /// backbuffer. Check your return values!
    ///
    /// ## Parameters
    /// - `renderer`: the renderer to query.
    ///
    /// ## Return value
    /// Returns an `id<MTLRenderCommandEncoder>` on success, or NULL if the
    ///   renderer isn't a Metal renderer or there was an error.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    ///
    /// ## See also
    /// - [`SDL_GetRenderMetalLayer`]
    pub fn SDL_GetRenderMetalCommandEncoder(
        renderer: *mut SDL_Renderer,
    ) -> *mut ::core::ffi::c_void;
}

unsafe extern "C" {
    /// Add a set of synchronization semaphores for the current frame.
    ///
    /// The Vulkan renderer will wait for `wait_semaphore` before submitting
    /// rendering commands and signal `signal_semaphore` after rendering commands
    /// are complete for this frame.
    ///
    /// This should be called each frame that you want semaphore synchronization.
    /// The Vulkan renderer may have multiple frames in flight on the GPU, so you
    /// should have multiple semaphores that are used for synchronization. Querying
    /// [`SDL_PROP_RENDERER_VULKAN_SWAPCHAIN_IMAGE_COUNT_NUMBER`] will give you the
    /// maximum number of semaphores you'll need.
    ///
    /// ## Parameters
    /// - `renderer`: the rendering context.
    /// - `wait_stage_mask`: the VkPipelineStageFlags for the wait.
    /// - `wait_semaphore`: a VkSempahore to wait on before rendering the current
    ///   frame, or 0 if not needed.
    /// - `signal_semaphore`: a VkSempahore that SDL will signal when rendering
    ///   for the current frame is complete, or 0 if not
    ///   needed.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// It is **NOT** safe to call this function from two threads at
    ///   once.
    ///
    /// ## Availability
    /// This function is available since SDL 3.2.0.
    pub fn SDL_AddVulkanRenderSemaphores(
        renderer: *mut SDL_Renderer,
        wait_stage_mask: Uint32,
        wait_semaphore: Sint64,
        signal_semaphore: Sint64,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Toggle VSync of the given renderer.
    ///
    /// When a renderer is created, vsync defaults to [`SDL_RENDERER_VSYNC_DISABLED`].
    ///
    /// The `vsync` parameter can be 1 to synchronize present with every vertical
    /// refresh, 2 to synchronize present with every second vertical refresh, etc.,
    /// [`SDL_RENDERER_VSYNC_ADAPTIVE`] for late swap tearing (adaptive vsync), or
    /// [`SDL_RENDERER_VSYNC_DISABLED`] to disable. Not every value is supported by
    /// every driver, so you should check the return value to see whether the
    /// requested setting is supported.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer to toggle.
    /// - `vsync`: the vertical refresh sync interval.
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
    /// - [`SDL_GetRenderVSync`]
    pub fn SDL_SetRenderVSync(
        renderer: *mut SDL_Renderer,
        vsync: ::core::ffi::c_int,
    ) -> ::core::primitive::bool;
}

pub const SDL_RENDERER_VSYNC_DISABLED: ::core::ffi::c_int = (0 as ::core::ffi::c_int);

pub const SDL_RENDERER_VSYNC_ADAPTIVE: ::core::ffi::c_int = (-1_i32 as ::core::ffi::c_int);

unsafe extern "C" {
    /// Get VSync of the given renderer.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer to toggle.
    /// - `vsync`: an int filled with the current vertical refresh sync interval.
    ///   See [`SDL_SetRenderVSync()`] for the meaning of the value.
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
    /// - [`SDL_SetRenderVSync`]
    pub fn SDL_GetRenderVSync(
        renderer: *mut SDL_Renderer,
        vsync: *mut ::core::ffi::c_int,
    ) -> ::core::primitive::bool;
}

/// The size, in pixels, of a single [`SDL_RenderDebugText()`] character.
///
/// The font is monospaced and square, so this applies to all characters.
///
/// ## Availability
/// This macro is available since SDL 3.2.0.
///
/// ## See also
/// - [`SDL_RenderDebugText`]
pub const SDL_DEBUG_TEXT_FONT_CHARACTER_SIZE: ::core::primitive::i32 = 8;

unsafe extern "C" {
    /// Draw debug text to an [`SDL_Renderer`].
    ///
    /// This function will render a string of text to an [`SDL_Renderer`]. Note that
    /// this is a convenience function for debugging, with severe limitations, and
    /// not intended to be used for production apps and games.
    ///
    /// Among these limitations:
    ///
    /// - It accepts UTF-8 strings, but will only renders ASCII characters.
    /// - It has a single, tiny size (8x8 pixels). You can use logical presentation
    ///   or [`SDL_SetRenderScale()`] to adjust it.
    /// - It uses a simple, hardcoded bitmap font. It does not allow different font
    ///   selections and it does not support truetype, for proper scaling.
    /// - It does no word-wrapping and does not treat newline characters as a line
    ///   break. If the text goes out of the window, it's gone.
    ///
    /// For serious text rendering, there are several good options, such as
    /// SDL_ttf, stb_truetype, or other external libraries.
    ///
    /// On first use, this will create an internal texture for rendering glyphs.
    /// This texture will live until the renderer is destroyed.
    ///
    /// The text is drawn in the color specified by [`SDL_SetRenderDrawColor()`].
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should draw a line of text.
    /// - `x`: the x coordinate where the top-left corner of the text will draw.
    /// - `y`: the y coordinate where the top-left corner of the text will draw.
    /// - `str`: the string to render.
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
    /// - [`SDL_RenderDebugTextFormat`]
    /// - [`SDL_DEBUG_TEXT_FONT_CHARACTER_SIZE`]
    pub fn SDL_RenderDebugText(
        renderer: *mut SDL_Renderer,
        x: ::core::ffi::c_float,
        y: ::core::ffi::c_float,
        str: *const ::core::ffi::c_char,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Draw debug text to an [`SDL_Renderer`].
    ///
    /// This function will render a printf()-style format string to a renderer.
    /// Note that this is a convenience function for debugging, with severe
    /// limitations, and is not intended to be used for production apps and games.
    ///
    /// For the full list of limitations and other useful information, see
    /// [`SDL_RenderDebugText`].
    ///
    /// ## Parameters
    /// - `renderer`: the renderer which should draw the text.
    /// - `x`: the x coordinate where the top-left corner of the text will draw.
    /// - `y`: the y coordinate where the top-left corner of the text will draw.
    /// - `fmt`: the format string to draw.
    /// - `...`: additional parameters matching % tokens in the `fmt` string, if
    ///   any.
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
    /// - [`SDL_RenderDebugText`]
    /// - [`SDL_DEBUG_TEXT_FONT_CHARACTER_SIZE`]
    pub fn SDL_RenderDebugTextFormat(
        renderer: *mut SDL_Renderer,
        x: ::core::ffi::c_float,
        y: ::core::ffi::c_float,
        fmt: *const ::core::ffi::c_char,
        ...
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Set default scale mode for new textures for given renderer.
    ///
    /// When a renderer is created, scale_mode defaults to [`SDL_SCALEMODE_LINEAR`].
    ///
    /// ## Parameters
    /// - `renderer`: the renderer to update.
    /// - `scale_mode`: the scale mode to change to for new textures.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.4.0.
    ///
    /// ## See also
    /// - [`SDL_GetDefaultTextureScaleMode`]
    pub fn SDL_SetDefaultTextureScaleMode(
        renderer: *mut SDL_Renderer,
        scale_mode: SDL_ScaleMode,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Get default texture scale mode of the given renderer.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer to get data from.
    /// - `scale_mode`: a [`SDL_ScaleMode`] filled with current default scale mode.
    ///   See [`SDL_SetDefaultTextureScaleMode()`] for the meaning of
    ///   the value.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function should only be called on the main thread.
    ///
    /// ## Availability
    /// This function is available since SDL 3.4.0.
    ///
    /// ## See also
    /// - [`SDL_SetDefaultTextureScaleMode`]
    pub fn SDL_GetDefaultTextureScaleMode(
        renderer: *mut SDL_Renderer,
        scale_mode: *mut SDL_ScaleMode,
    ) -> ::core::primitive::bool;
}

/// A structure specifying the parameters of a GPU render state.
///
/// ## Availability
/// This struct is available since SDL 3.4.0.
///
/// ## See also
/// - [`SDL_CreateGPURenderState`]
#[repr(C)]
#[cfg_attr(feature = "debug-impls", derive(Debug))]
pub struct SDL_GPURenderStateCreateInfo {
    /// The fragment shader to use when this render state is active
    pub fragment_shader: *mut SDL_GPUShader,
    /// The number of additional fragment samplers to bind when this render state is active
    pub num_sampler_bindings: Sint32,
    /// Additional fragment samplers to bind when this render state is active
    pub sampler_bindings: *const SDL_GPUTextureSamplerBinding,
    /// The number of storage textures to bind when this render state is active
    pub num_storage_textures: Sint32,
    /// Storage textures to bind when this render state is active
    pub storage_textures: *const *mut SDL_GPUTexture,
    /// The number of storage buffers to bind when this render state is active
    pub num_storage_buffers: Sint32,
    /// Storage buffers to bind when this render state is active
    pub storage_buffers: *const *mut SDL_GPUBuffer,
    /// A properties ID for extensions. Should be 0 if no extensions are needed.
    pub props: SDL_PropertiesID,
}

impl ::core::default::Default for SDL_GPURenderStateCreateInfo {
    /// Initialize all fields to zero
    #[inline(always)]
    fn default() -> Self {
        unsafe { ::core::mem::MaybeUninit::<Self>::zeroed().assume_init() }
    }
}

unsafe extern "C" {
    /// Create custom GPU render state.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer to use.
    /// - `createinfo`: a struct describing the GPU render state to create.
    ///
    /// ## Return value
    /// Returns a custom GPU render state or NULL on failure; call [`SDL_GetError()`]
    ///   for more information.
    ///
    /// ## Thread safety
    /// This function should be called on the thread that created the
    ///   renderer.
    ///
    /// ## Availability
    /// This function is available since SDL 3.4.0.
    ///
    /// ## See also
    /// - [`SDL_SetGPURenderStateFragmentUniforms`]
    /// - [`SDL_SetGPURenderState`]
    /// - [`SDL_DestroyGPURenderState`]
    pub fn SDL_CreateGPURenderState(
        renderer: *mut SDL_Renderer,
        createinfo: *const SDL_GPURenderStateCreateInfo,
    ) -> *mut SDL_GPURenderState;
}

unsafe extern "C" {
    /// Set fragment shader uniform variables in a custom GPU render state.
    ///
    /// The data is copied and will be pushed using
    /// [`SDL_PushGPUFragmentUniformData()`] during draw call execution.
    ///
    /// ## Parameters
    /// - `state`: the state to modify.
    /// - `slot_index`: the fragment uniform slot to push data to.
    /// - `data`: client data to write.
    /// - `length`: the length of the data to write.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function should be called on the thread that created the
    ///   renderer.
    ///
    /// ## Availability
    /// This function is available since SDL 3.4.0.
    pub fn SDL_SetGPURenderStateFragmentUniforms(
        state: *mut SDL_GPURenderState,
        slot_index: Uint32,
        data: *const ::core::ffi::c_void,
        length: Uint32,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Set custom GPU render state.
    ///
    /// This function sets custom GPU render state for subsequent draw calls. This
    /// allows using custom shaders with the GPU renderer.
    ///
    /// ## Parameters
    /// - `renderer`: the renderer to use.
    /// - `state`: the state to to use, or NULL to clear custom GPU render state.
    ///
    /// ## Return value
    /// Returns true on success or false on failure; call [`SDL_GetError()`] for more
    ///   information.
    ///
    /// ## Thread safety
    /// This function should be called on the thread that created the
    ///   renderer.
    ///
    /// ## Availability
    /// This function is available since SDL 3.4.0.
    pub fn SDL_SetGPURenderState(
        renderer: *mut SDL_Renderer,
        state: *mut SDL_GPURenderState,
    ) -> ::core::primitive::bool;
}

unsafe extern "C" {
    /// Destroy custom GPU render state.
    ///
    /// ## Parameters
    /// - `state`: the state to destroy.
    ///
    /// ## Thread safety
    /// This function should be called on the thread that created the
    ///   renderer.
    ///
    /// ## Availability
    /// This function is available since SDL 3.4.0.
    ///
    /// ## See also
    /// - [`SDL_CreateGPURenderState`]
    pub fn SDL_DestroyGPURenderState(state: *mut SDL_GPURenderState);
}

/// A custom GPU render state.
///
/// ## Availability
/// This struct is available since SDL 3.4.0.
///
/// ## See also
/// - [`SDL_CreateGPURenderState`]
/// - [`SDL_SetGPURenderStateFragmentUniforms`]
/// - [`SDL_SetGPURenderState`]
/// - [`SDL_DestroyGPURenderState`]
#[repr(C)]
pub struct SDL_GPURenderState {
    _opaque: [::core::primitive::u8; 0],
}

/// A structure representing rendering state
///
/// ## Availability
/// This struct is available since SDL 3.2.0.
#[repr(C)]
pub struct SDL_Renderer {
    _opaque: [::core::primitive::u8; 0],
}

#[cfg(doc)]
use crate::everything::*;
