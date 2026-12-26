pub const METADATA_SDL_PixelType: Group = Group {
    module: "pixels",
    kind: GroupKind::Enum,
    name: "SDL_PixelType",
    short_name: "PixelType",
    doc: Some("Pixel type.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n"),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_PIXELTYPE_UNKNOWN",
            short_name: "UNKNOWN",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PIXELTYPE_INDEX1",
            short_name: "INDEX1",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PIXELTYPE_INDEX4",
            short_name: "INDEX4",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PIXELTYPE_INDEX8",
            short_name: "INDEX8",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PIXELTYPE_PACKED8",
            short_name: "PACKED8",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PIXELTYPE_PACKED16",
            short_name: "PACKED16",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PIXELTYPE_PACKED32",
            short_name: "PACKED32",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PIXELTYPE_ARRAYU8",
            short_name: "ARRAYU8",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PIXELTYPE_ARRAYU16",
            short_name: "ARRAYU16",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PIXELTYPE_ARRAYU32",
            short_name: "ARRAYU32",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PIXELTYPE_ARRAYF16",
            short_name: "ARRAYF16",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PIXELTYPE_ARRAYF32",
            short_name: "ARRAYF32",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PIXELTYPE_INDEX2",
            short_name: "INDEX2",
            doc: None,
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_BitmapOrder: Group = Group {
    module: "pixels",
    kind: GroupKind::Enum,
    name: "SDL_BitmapOrder",
    short_name: "BitmapOrder",
    doc: Some(
        "Bitmap pixel order, high bit -> low bit.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_BITMAPORDER_NONE",
            short_name: "NONE",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_BITMAPORDER_4321",
            short_name: "_4321",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_BITMAPORDER_1234",
            short_name: "_1234",
            doc: None,
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_PackedOrder: Group = Group {
    module: "pixels",
    kind: GroupKind::Enum,
    name: "SDL_PackedOrder",
    short_name: "PackedOrder",
    doc: Some(
        "Packed component order, high bit -> low bit.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_PACKEDORDER_NONE",
            short_name: "NONE",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDORDER_XRGB",
            short_name: "XRGB",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDORDER_RGBX",
            short_name: "RGBX",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDORDER_ARGB",
            short_name: "ARGB",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDORDER_RGBA",
            short_name: "RGBA",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDORDER_XBGR",
            short_name: "XBGR",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDORDER_BGRX",
            short_name: "BGRX",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDORDER_ABGR",
            short_name: "ABGR",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDORDER_BGRA",
            short_name: "BGRA",
            doc: None,
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_ArrayOrder: Group = Group {
    module: "pixels",
    kind: GroupKind::Enum,
    name: "SDL_ArrayOrder",
    short_name: "ArrayOrder",
    doc: Some(
        "Array component order, low byte -> high byte.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_ARRAYORDER_NONE",
            short_name: "NONE",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_ARRAYORDER_RGB",
            short_name: "RGB",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_ARRAYORDER_RGBA",
            short_name: "RGBA",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_ARRAYORDER_ARGB",
            short_name: "ARGB",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_ARRAYORDER_BGR",
            short_name: "BGR",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_ARRAYORDER_BGRA",
            short_name: "BGRA",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_ARRAYORDER_ABGR",
            short_name: "ABGR",
            doc: None,
            available_since: None,
        },
    ],
};
pub const METADATA_SDL_PackedLayout: Group = Group {
    module: "pixels",
    kind: GroupKind::Enum,
    name: "SDL_PackedLayout",
    short_name: "PackedLayout",
    doc: Some(
        "Packed component layout.\n\n## Availability\nThis enum is available since SDL 3.2.0.\n",
    ),
    available_since: Some(SDL_VERSIONNUM(3, 2, 0)),
    values: &[
        GroupValue {
            name: "SDL_PACKEDLAYOUT_NONE",
            short_name: "NONE",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDLAYOUT_332",
            short_name: "_332",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDLAYOUT_4444",
            short_name: "_4444",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDLAYOUT_1555",
            short_name: "_1555",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDLAYOUT_5551",
            short_name: "_5551",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDLAYOUT_565",
            short_name: "_565",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDLAYOUT_8888",
            short_name: "_8888",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDLAYOUT_2101010",
            short_name: "_2101010",
            doc: None,
            available_since: None,
        },
        GroupValue {
            name: "SDL_PACKEDLAYOUT_1010102",
            short_name: "_1010102",
            doc: None,
            available_since: None,
        },
    ],
};
