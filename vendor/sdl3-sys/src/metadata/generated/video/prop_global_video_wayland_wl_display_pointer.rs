pub const METADATA_SDL_PROP_GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER",
    short_name: "GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER",
    value: crate::video::SDL_PROP_GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER,
    ty: PropertyType::POINTER,
    doc: Some(
        "The pointer to the global `wl_display` object used by the Wayland video\nbackend.\n\nCan be set before the video subsystem is initialized to import an external\n`wl_display` object from an application or toolkit for use in SDL, or read\nafter initialization to export the `wl_display` used by the Wayland video\nbackend. Setting this property after the video subsystem has been\ninitialized has no effect, and reading it when the video subsystem is\nuninitialized will either return the user provided value, if one was set\nprior to initialization, or NULL. See docs/README-wayland.md for more\ninformation.\n\n## Availability\nThis macro is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
};
pub const METADATA_SDL_PROP_DISPLAY_HDR_ENABLED_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_DISPLAY_HDR_ENABLED_BOOLEAN",
    short_name: "DISPLAY_HDR_ENABLED_BOOLEAN",
    value: crate::video::SDL_PROP_DISPLAY_HDR_ENABLED_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_DISPLAY_KMSDRM_PANEL_ORIENTATION_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_DISPLAY_KMSDRM_PANEL_ORIENTATION_NUMBER",
    short_name: "DISPLAY_KMSDRM_PANEL_ORIENTATION_NUMBER",
    value: crate::video::SDL_PROP_DISPLAY_KMSDRM_PANEL_ORIENTATION_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_DISPLAY_WAYLAND_WL_OUTPUT_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_DISPLAY_WAYLAND_WL_OUTPUT_POINTER",
    short_name: "DISPLAY_WAYLAND_WL_OUTPUT_POINTER",
    value: crate::video::SDL_PROP_DISPLAY_WAYLAND_WL_OUTPUT_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_DISPLAY_WINDOWS_HMONITOR_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_DISPLAY_WINDOWS_HMONITOR_POINTER",
    short_name: "DISPLAY_WINDOWS_HMONITOR_POINTER",
    value: crate::video::SDL_PROP_DISPLAY_WINDOWS_HMONITOR_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_ALWAYS_ON_TOP_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_ALWAYS_ON_TOP_BOOLEAN",
    short_name: "WINDOW_CREATE_ALWAYS_ON_TOP_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_ALWAYS_ON_TOP_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_BORDERLESS_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_BORDERLESS_BOOLEAN",
    short_name: "WINDOW_CREATE_BORDERLESS_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_BORDERLESS_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_CONSTRAIN_POPUP_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_CONSTRAIN_POPUP_BOOLEAN",
    short_name: "WINDOW_CREATE_CONSTRAIN_POPUP_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_CONSTRAIN_POPUP_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_FOCUSABLE_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_FOCUSABLE_BOOLEAN",
    short_name: "WINDOW_CREATE_FOCUSABLE_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_FOCUSABLE_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_EXTERNAL_GRAPHICS_CONTEXT_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_EXTERNAL_GRAPHICS_CONTEXT_BOOLEAN",
    short_name: "WINDOW_CREATE_EXTERNAL_GRAPHICS_CONTEXT_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_EXTERNAL_GRAPHICS_CONTEXT_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_FLAGS_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_FLAGS_NUMBER",
    short_name: "WINDOW_CREATE_FLAGS_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_CREATE_FLAGS_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_FULLSCREEN_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_FULLSCREEN_BOOLEAN",
    short_name: "WINDOW_CREATE_FULLSCREEN_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_FULLSCREEN_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_HEIGHT_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_HEIGHT_NUMBER",
    short_name: "WINDOW_CREATE_HEIGHT_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_CREATE_HEIGHT_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_HIDDEN_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_HIDDEN_BOOLEAN",
    short_name: "WINDOW_CREATE_HIDDEN_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_HIDDEN_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_HIGH_PIXEL_DENSITY_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_HIGH_PIXEL_DENSITY_BOOLEAN",
    short_name: "WINDOW_CREATE_HIGH_PIXEL_DENSITY_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_HIGH_PIXEL_DENSITY_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_MAXIMIZED_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_MAXIMIZED_BOOLEAN",
    short_name: "WINDOW_CREATE_MAXIMIZED_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_MAXIMIZED_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_MENU_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_MENU_BOOLEAN",
    short_name: "WINDOW_CREATE_MENU_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_MENU_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_METAL_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_METAL_BOOLEAN",
    short_name: "WINDOW_CREATE_METAL_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_METAL_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_MINIMIZED_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_MINIMIZED_BOOLEAN",
    short_name: "WINDOW_CREATE_MINIMIZED_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_MINIMIZED_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_MODAL_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_MODAL_BOOLEAN",
    short_name: "WINDOW_CREATE_MODAL_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_MODAL_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_MOUSE_GRABBED_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_MOUSE_GRABBED_BOOLEAN",
    short_name: "WINDOW_CREATE_MOUSE_GRABBED_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_MOUSE_GRABBED_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_OPENGL_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_OPENGL_BOOLEAN",
    short_name: "WINDOW_CREATE_OPENGL_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_OPENGL_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_PARENT_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_PARENT_POINTER",
    short_name: "WINDOW_CREATE_PARENT_POINTER",
    value: crate::video::SDL_PROP_WINDOW_CREATE_PARENT_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_RESIZABLE_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_RESIZABLE_BOOLEAN",
    short_name: "WINDOW_CREATE_RESIZABLE_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_RESIZABLE_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_TITLE_STRING: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_TITLE_STRING",
    short_name: "WINDOW_CREATE_TITLE_STRING",
    value: crate::video::SDL_PROP_WINDOW_CREATE_TITLE_STRING,
    ty: PropertyType::STRING,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_TRANSPARENT_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_TRANSPARENT_BOOLEAN",
    short_name: "WINDOW_CREATE_TRANSPARENT_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_TRANSPARENT_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_TOOLTIP_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_TOOLTIP_BOOLEAN",
    short_name: "WINDOW_CREATE_TOOLTIP_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_TOOLTIP_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_UTILITY_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_UTILITY_BOOLEAN",
    short_name: "WINDOW_CREATE_UTILITY_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_UTILITY_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_VULKAN_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_VULKAN_BOOLEAN",
    short_name: "WINDOW_CREATE_VULKAN_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_VULKAN_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_WIDTH_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_WIDTH_NUMBER",
    short_name: "WINDOW_CREATE_WIDTH_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_CREATE_WIDTH_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_X_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_X_NUMBER",
    short_name: "WINDOW_CREATE_X_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_CREATE_X_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_Y_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_Y_NUMBER",
    short_name: "WINDOW_CREATE_Y_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_CREATE_Y_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_COCOA_WINDOW_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_COCOA_WINDOW_POINTER",
    short_name: "WINDOW_CREATE_COCOA_WINDOW_POINTER",
    value: crate::video::SDL_PROP_WINDOW_CREATE_COCOA_WINDOW_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_COCOA_VIEW_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_COCOA_VIEW_POINTER",
    short_name: "WINDOW_CREATE_COCOA_VIEW_POINTER",
    value: crate::video::SDL_PROP_WINDOW_CREATE_COCOA_VIEW_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_WINDOWSCENE_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_WINDOWSCENE_POINTER",
    short_name: "WINDOW_CREATE_WINDOWSCENE_POINTER",
    value: crate::video::SDL_PROP_WINDOW_CREATE_WINDOWSCENE_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_WAYLAND_SURFACE_ROLE_CUSTOM_BOOLEAN: Property =
    Property {
        module: "video",
        name: "SDL_PROP_WINDOW_CREATE_WAYLAND_SURFACE_ROLE_CUSTOM_BOOLEAN",
        short_name: "WINDOW_CREATE_WAYLAND_SURFACE_ROLE_CUSTOM_BOOLEAN",
        value: crate::video::SDL_PROP_WINDOW_CREATE_WAYLAND_SURFACE_ROLE_CUSTOM_BOOLEAN,
        ty: PropertyType::BOOLEAN,
        doc: None,
        available_since: None,
    };
pub const METADATA_SDL_PROP_WINDOW_CREATE_WAYLAND_CREATE_EGL_WINDOW_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_WAYLAND_CREATE_EGL_WINDOW_BOOLEAN",
    short_name: "WINDOW_CREATE_WAYLAND_CREATE_EGL_WINDOW_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_CREATE_WAYLAND_CREATE_EGL_WINDOW_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_WAYLAND_WL_SURFACE_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_WAYLAND_WL_SURFACE_POINTER",
    short_name: "WINDOW_CREATE_WAYLAND_WL_SURFACE_POINTER",
    value: crate::video::SDL_PROP_WINDOW_CREATE_WAYLAND_WL_SURFACE_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_WIN32_HWND_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_WIN32_HWND_POINTER",
    short_name: "WINDOW_CREATE_WIN32_HWND_POINTER",
    value: crate::video::SDL_PROP_WINDOW_CREATE_WIN32_HWND_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_WIN32_PIXEL_FORMAT_HWND_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_WIN32_PIXEL_FORMAT_HWND_POINTER",
    short_name: "WINDOW_CREATE_WIN32_PIXEL_FORMAT_HWND_POINTER",
    value: crate::video::SDL_PROP_WINDOW_CREATE_WIN32_PIXEL_FORMAT_HWND_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_X11_WINDOW_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_X11_WINDOW_NUMBER",
    short_name: "WINDOW_CREATE_X11_WINDOW_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_CREATE_X11_WINDOW_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_EMSCRIPTEN_CANVAS_ID_STRING: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_EMSCRIPTEN_CANVAS_ID_STRING",
    short_name: "WINDOW_CREATE_EMSCRIPTEN_CANVAS_ID_STRING",
    value: crate::video::SDL_PROP_WINDOW_CREATE_EMSCRIPTEN_CANVAS_ID_STRING,
    ty: PropertyType::STRING,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_CREATE_EMSCRIPTEN_KEYBOARD_ELEMENT_STRING: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_CREATE_EMSCRIPTEN_KEYBOARD_ELEMENT_STRING",
    short_name: "WINDOW_CREATE_EMSCRIPTEN_KEYBOARD_ELEMENT_STRING",
    value: crate::video::SDL_PROP_WINDOW_CREATE_EMSCRIPTEN_KEYBOARD_ELEMENT_STRING,
    ty: PropertyType::STRING,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_SHAPE_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_SHAPE_POINTER",
    short_name: "WINDOW_SHAPE_POINTER",
    value: crate::video::SDL_PROP_WINDOW_SHAPE_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_HDR_ENABLED_BOOLEAN: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_HDR_ENABLED_BOOLEAN",
    short_name: "WINDOW_HDR_ENABLED_BOOLEAN",
    value: crate::video::SDL_PROP_WINDOW_HDR_ENABLED_BOOLEAN,
    ty: PropertyType::BOOLEAN,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_SDR_WHITE_LEVEL_FLOAT: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_SDR_WHITE_LEVEL_FLOAT",
    short_name: "WINDOW_SDR_WHITE_LEVEL_FLOAT",
    value: crate::video::SDL_PROP_WINDOW_SDR_WHITE_LEVEL_FLOAT,
    ty: PropertyType::FLOAT,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_HDR_HEADROOM_FLOAT: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_HDR_HEADROOM_FLOAT",
    short_name: "WINDOW_HDR_HEADROOM_FLOAT",
    value: crate::video::SDL_PROP_WINDOW_HDR_HEADROOM_FLOAT,
    ty: PropertyType::FLOAT,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_ANDROID_WINDOW_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_ANDROID_WINDOW_POINTER",
    short_name: "WINDOW_ANDROID_WINDOW_POINTER",
    value: crate::video::SDL_PROP_WINDOW_ANDROID_WINDOW_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_ANDROID_SURFACE_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_ANDROID_SURFACE_POINTER",
    short_name: "WINDOW_ANDROID_SURFACE_POINTER",
    value: crate::video::SDL_PROP_WINDOW_ANDROID_SURFACE_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_UIKIT_WINDOW_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_UIKIT_WINDOW_POINTER",
    short_name: "WINDOW_UIKIT_WINDOW_POINTER",
    value: crate::video::SDL_PROP_WINDOW_UIKIT_WINDOW_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_UIKIT_METAL_VIEW_TAG_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_UIKIT_METAL_VIEW_TAG_NUMBER",
    short_name: "WINDOW_UIKIT_METAL_VIEW_TAG_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_UIKIT_METAL_VIEW_TAG_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_UIKIT_OPENGL_FRAMEBUFFER_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_UIKIT_OPENGL_FRAMEBUFFER_NUMBER",
    short_name: "WINDOW_UIKIT_OPENGL_FRAMEBUFFER_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_UIKIT_OPENGL_FRAMEBUFFER_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_UIKIT_OPENGL_RENDERBUFFER_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_UIKIT_OPENGL_RENDERBUFFER_NUMBER",
    short_name: "WINDOW_UIKIT_OPENGL_RENDERBUFFER_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_UIKIT_OPENGL_RENDERBUFFER_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_UIKIT_OPENGL_RESOLVE_FRAMEBUFFER_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_UIKIT_OPENGL_RESOLVE_FRAMEBUFFER_NUMBER",
    short_name: "WINDOW_UIKIT_OPENGL_RESOLVE_FRAMEBUFFER_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_UIKIT_OPENGL_RESOLVE_FRAMEBUFFER_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_KMSDRM_DEVICE_INDEX_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_KMSDRM_DEVICE_INDEX_NUMBER",
    short_name: "WINDOW_KMSDRM_DEVICE_INDEX_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_KMSDRM_DEVICE_INDEX_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_KMSDRM_DRM_FD_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_KMSDRM_DRM_FD_NUMBER",
    short_name: "WINDOW_KMSDRM_DRM_FD_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_KMSDRM_DRM_FD_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_KMSDRM_GBM_DEVICE_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_KMSDRM_GBM_DEVICE_POINTER",
    short_name: "WINDOW_KMSDRM_GBM_DEVICE_POINTER",
    value: crate::video::SDL_PROP_WINDOW_KMSDRM_GBM_DEVICE_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_COCOA_WINDOW_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_COCOA_WINDOW_POINTER",
    short_name: "WINDOW_COCOA_WINDOW_POINTER",
    value: crate::video::SDL_PROP_WINDOW_COCOA_WINDOW_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_COCOA_METAL_VIEW_TAG_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_COCOA_METAL_VIEW_TAG_NUMBER",
    short_name: "WINDOW_COCOA_METAL_VIEW_TAG_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_COCOA_METAL_VIEW_TAG_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_OPENVR_OVERLAY_ID_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_OPENVR_OVERLAY_ID_NUMBER",
    short_name: "WINDOW_OPENVR_OVERLAY_ID_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_OPENVR_OVERLAY_ID_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_VIVANTE_DISPLAY_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_VIVANTE_DISPLAY_POINTER",
    short_name: "WINDOW_VIVANTE_DISPLAY_POINTER",
    value: crate::video::SDL_PROP_WINDOW_VIVANTE_DISPLAY_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_VIVANTE_WINDOW_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_VIVANTE_WINDOW_POINTER",
    short_name: "WINDOW_VIVANTE_WINDOW_POINTER",
    value: crate::video::SDL_PROP_WINDOW_VIVANTE_WINDOW_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_VIVANTE_SURFACE_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_VIVANTE_SURFACE_POINTER",
    short_name: "WINDOW_VIVANTE_SURFACE_POINTER",
    value: crate::video::SDL_PROP_WINDOW_VIVANTE_SURFACE_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_WIN32_HWND_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_WIN32_HWND_POINTER",
    short_name: "WINDOW_WIN32_HWND_POINTER",
    value: crate::video::SDL_PROP_WINDOW_WIN32_HWND_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_WIN32_HDC_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_WIN32_HDC_POINTER",
    short_name: "WINDOW_WIN32_HDC_POINTER",
    value: crate::video::SDL_PROP_WINDOW_WIN32_HDC_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_WIN32_INSTANCE_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_WIN32_INSTANCE_POINTER",
    short_name: "WINDOW_WIN32_INSTANCE_POINTER",
    value: crate::video::SDL_PROP_WINDOW_WIN32_INSTANCE_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER",
    short_name: "WINDOW_WAYLAND_DISPLAY_POINTER",
    value: crate::video::SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_WAYLAND_SURFACE_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_WAYLAND_SURFACE_POINTER",
    short_name: "WINDOW_WAYLAND_SURFACE_POINTER",
    value: crate::video::SDL_PROP_WINDOW_WAYLAND_SURFACE_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_WAYLAND_VIEWPORT_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_WAYLAND_VIEWPORT_POINTER",
    short_name: "WINDOW_WAYLAND_VIEWPORT_POINTER",
    value: crate::video::SDL_PROP_WINDOW_WAYLAND_VIEWPORT_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_WAYLAND_EGL_WINDOW_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_WAYLAND_EGL_WINDOW_POINTER",
    short_name: "WINDOW_WAYLAND_EGL_WINDOW_POINTER",
    value: crate::video::SDL_PROP_WINDOW_WAYLAND_EGL_WINDOW_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_WAYLAND_XDG_SURFACE_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_WAYLAND_XDG_SURFACE_POINTER",
    short_name: "WINDOW_WAYLAND_XDG_SURFACE_POINTER",
    value: crate::video::SDL_PROP_WINDOW_WAYLAND_XDG_SURFACE_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_WAYLAND_XDG_TOPLEVEL_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_WAYLAND_XDG_TOPLEVEL_POINTER",
    short_name: "WINDOW_WAYLAND_XDG_TOPLEVEL_POINTER",
    value: crate::video::SDL_PROP_WINDOW_WAYLAND_XDG_TOPLEVEL_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_WAYLAND_XDG_TOPLEVEL_EXPORT_HANDLE_STRING: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_WAYLAND_XDG_TOPLEVEL_EXPORT_HANDLE_STRING",
    short_name: "WINDOW_WAYLAND_XDG_TOPLEVEL_EXPORT_HANDLE_STRING",
    value: crate::video::SDL_PROP_WINDOW_WAYLAND_XDG_TOPLEVEL_EXPORT_HANDLE_STRING,
    ty: PropertyType::STRING,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_WAYLAND_XDG_POPUP_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_WAYLAND_XDG_POPUP_POINTER",
    short_name: "WINDOW_WAYLAND_XDG_POPUP_POINTER",
    value: crate::video::SDL_PROP_WINDOW_WAYLAND_XDG_POPUP_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_WAYLAND_XDG_POSITIONER_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_WAYLAND_XDG_POSITIONER_POINTER",
    short_name: "WINDOW_WAYLAND_XDG_POSITIONER_POINTER",
    value: crate::video::SDL_PROP_WINDOW_WAYLAND_XDG_POSITIONER_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_X11_DISPLAY_POINTER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_X11_DISPLAY_POINTER",
    short_name: "WINDOW_X11_DISPLAY_POINTER",
    value: crate::video::SDL_PROP_WINDOW_X11_DISPLAY_POINTER,
    ty: PropertyType::POINTER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_X11_SCREEN_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_X11_SCREEN_NUMBER",
    short_name: "WINDOW_X11_SCREEN_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_X11_SCREEN_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_X11_WINDOW_NUMBER: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_X11_WINDOW_NUMBER",
    short_name: "WINDOW_X11_WINDOW_NUMBER",
    value: crate::video::SDL_PROP_WINDOW_X11_WINDOW_NUMBER,
    ty: PropertyType::NUMBER,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_EMSCRIPTEN_CANVAS_ID_STRING: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_EMSCRIPTEN_CANVAS_ID_STRING",
    short_name: "WINDOW_EMSCRIPTEN_CANVAS_ID_STRING",
    value: crate::video::SDL_PROP_WINDOW_EMSCRIPTEN_CANVAS_ID_STRING,
    ty: PropertyType::STRING,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_PROP_WINDOW_EMSCRIPTEN_KEYBOARD_ELEMENT_STRING: Property = Property {
    module: "video",
    name: "SDL_PROP_WINDOW_EMSCRIPTEN_KEYBOARD_ELEMENT_STRING",
    short_name: "WINDOW_EMSCRIPTEN_KEYBOARD_ELEMENT_STRING",
    value: crate::video::SDL_PROP_WINDOW_EMSCRIPTEN_KEYBOARD_ELEMENT_STRING,
    ty: PropertyType::STRING,
    doc: None,
    available_since: None,
};
pub const METADATA_SDL_DisplayID: Group = Group {
    module: "video",
    kind: GroupKind::Id,
    name: "SDL_DisplayID",
    short_name: "DisplayID",
    doc: Some(
        "This is a unique ID for a display for the time it is connected to the\nsystem, and is never reused for the lifetime of the application.\n\nIf the display is disconnected and reconnected, it will get a new ID.\n\nThe value 0 is an invalid ID.\n\n## Availability\nThis datatype is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[],
};
pub const METADATA_SDL_WindowID: Group = Group {
    module: "video",
    kind: GroupKind::Id,
    name: "SDL_WindowID",
    short_name: "WindowID",
    doc: Some(
        "This is a unique ID for a window.\n\nThe value 0 is an invalid ID.\n\n## Availability\nThis datatype is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[],
};
pub const METADATA_SDL_SystemTheme: Group = Group {
    module: "video",
    kind: GroupKind::Enum,
    name: "SDL_SystemTheme",
    short_name: "SystemTheme",
    doc: Some("System theme.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n"),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_SYSTEM_THEME_UNKNOWN",
            short_name: "UNKNOWN",
            doc: Some("Unknown system theme\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_SYSTEM_THEME_LIGHT",
            short_name: "LIGHT",
            doc: Some("Light colored system theme\n"),
            available_since: None,
        },
        GroupValue {
            name: "SDL_SYSTEM_THEME_DARK",
            short_name: "DARK",
            doc: Some("Dark colored system theme\n"),
            available_since: None,
        },
    ],
};
